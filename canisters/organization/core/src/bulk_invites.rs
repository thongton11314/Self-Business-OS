//! Invite people from a spreadsheet (#325; board 37, decision 0038).
//!
//! The browser reads the CSV or Excel file and sends its rows as text. Every row
//! is resolved here (place by name, role by label, end date) and then goes
//! through `invitations::create`, the same function a single invite uses, so the
//! rights, limits, approval and audit are identical. `check` runs every row
//! inside a savepoint that is rolled back, so the preview gives exactly the
//! answer a send would, and nothing is kept. `send` keeps the rows that pass.
//! Admin and Owner can't be bulk invited.

use crate::access::{Mode, Role};
use crate::invitations::{self, InviteInput, Status, CODE_BYTES};
use crate::{audit, email, localtime, CoreError, CoreResult, Ctx};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

/// Rows one upload may hold.
pub const MAX_ROWS: usize = 200;
const DAY_NS: u64 = 86_400 * 1_000_000_000;

/// One row as written in the file.
#[derive(Clone, Debug, Default)]
pub struct BulkRow {
    /// Line number in the file, shown back to the person.
    pub line: u32,
    pub email: String,
    pub role: String,
    pub place: String,
    /// Optional: "Operate" or "Oversee". Blank picks the one the role allows.
    pub mode: String,
    /// Optional end of access, YYYY-MM-DD (required for a CPA).
    pub ends: String,
}

/// What happened to one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowResult {
    pub line: u32,
    pub email: String,
    /// The place and role it resolved to, when it did.
    pub node_id: Option<i64>,
    pub role: Option<Role>,
    /// None when the row is ready (check) or was sent (send).
    pub problem: Option<String>,
    /// The invite made by `send`.
    pub invite_id: Option<i64>,
    pub awaiting_approval: bool,
}

fn role_of(text: &str) -> Result<Role, String> {
    let t = text.trim().to_lowercase().replace(['_', '-'], " ");
    if t.is_empty() {
        return Err("Role is missing".into());
    }
    let role = Role::ALL
        .into_iter()
        .find(|r| invitations::role_label(*r).to_lowercase() == t || r.key().replace('_', " ") == t)
        .ok_or_else(|| format!("No role named {}", text.trim()))?;
    if matches!(role, Role::Owner | Role::Admin) {
        return Err("Global Admin and Owner roles can't be bulk invited".into());
    }
    Ok(role)
}

fn mode_of(text: &str, role: Role) -> Result<Mode, String> {
    let wanted = if role.allows_mode(Mode::Oversee) {
        Mode::Oversee
    } else {
        Mode::Operate
    };
    match text.trim().to_lowercase().as_str() {
        "" => Ok(wanted),
        t => match Mode::from_key(t) {
            Some(m) if m == wanted => Ok(m),
            Some(_) => Err(format!(
                "{} access is {}",
                invitations::role_label(role),
                wanted.key()
            )),
            None => Err(format!(
                "Mode must be Operate or Oversee, not {}",
                text.trim()
            )),
        },
    }
}

/// End of the given day (UTC), in nanoseconds.
fn ends_of(text: &str, now_ns: u64) -> Result<Option<u64>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let bad = || format!("End date {t} isn't a date (use YYYY-MM-DD)");
    if t.len() != 10 || t.as_bytes()[4] != b'-' || t.as_bytes()[7] != b'-' {
        return Err(bad());
    }
    let day = localtime::day_number(t).ok_or_else(bad)?;
    if localtime::add_days(t, 0).as_deref() != Some(t) || day < 0 {
        return Err(bad());
    }
    let end = (day as u64 + 1) * DAY_NS;
    if end <= now_ns {
        return Err(format!("End date {t} has passed"));
    }
    Ok(Some(end))
}

/// Active places by lower-case name; a name used twice maps to None.
fn places(conn: &Connection) -> CoreResult<HashMap<String, Option<i64>>> {
    let mut s = conn
        .prepare("SELECT id, name FROM node WHERE status = 'active' AND kind <> 'organization'")?;
    let mut out: HashMap<String, Option<i64>> = HashMap::new();
    for row in s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, name) = row?;
        out.entry(name.trim().to_lowercase())
            .and_modify(|v| *v = None)
            .or_insert(Some(id));
    }
    Ok(out)
}

/// Per-row randomness from one fresh seed: SHA-256(seed, row index).
fn row_random(seed: &[u8; CODE_BYTES], i: usize) -> [u8; CODE_BYTES] {
    let mut h = Sha256::new();
    h.update(seed);
    h.update((i as u64).to_be_bytes());
    h.finalize().into()
}

fn run(
    conn: &Connection,
    ctx: &Ctx,
    rows: &[BulkRow],
    needs_approval: bool,
    app_origin: &str,
    seed: &[u8; CODE_BYTES],
    keep: bool,
) -> CoreResult<Vec<RowResult>> {
    if rows.is_empty() {
        return Err(CoreError::Invalid("the file has no rows".into()));
    }
    if rows.len() > MAX_ROWS {
        return Err(CoreError::Invalid(format!(
            "a file can hold at most {MAX_ROWS} rows; this one has {}",
            rows.len()
        )));
    }
    invitations::valid_origin(app_origin)?;
    let names = places(conn)?;
    let mut seen: HashMap<(String, &'static str, i64), u32> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let mut res = RowResult {
            line: row.line,
            email: row.email.trim().to_string(),
            node_id: None,
            role: None,
            problem: None,
            invite_id: None,
            awaiting_approval: false,
        };
        let resolved = (|| -> Result<InviteInput, String> {
            if res.email.is_empty() {
                return Err("Email is missing".into());
            }
            let email =
                email::valid_address(&res.email).map_err(|_| "Email looks wrong".to_string())?;
            let role = role_of(&row.role)?;
            res.role = Some(role);
            let place = row.place.trim();
            if place.is_empty() {
                return Err("Place is missing".into());
            }
            let node = match names.get(&place.to_lowercase()) {
                Some(Some(id)) => *id,
                Some(None) => return Err(format!("Two places are named {place}")),
                None => return Err(format!("No place named {place}")),
            };
            res.node_id = Some(node);
            let mode = mode_of(&row.mode, role)?;
            let ends = ends_of(&row.ends, ctx.now_ns)?;
            if let Some(first) = seen.insert((email.to_lowercase(), role.key(), node), row.line) {
                return Err(format!("Same person, role and place as line {first}"));
            }
            Ok(InviteInput {
                email: Some(email),
                role,
                node_id: node,
                mode,
                grant_valid_to_ns: ends,
                needs_approval,
                app_origin: app_origin.to_string(),
                // Spreadsheet rows have no language column yet (#274): English.
                language: crate::mail_text::Lang::En,
            })
        })();
        match resolved {
            Err(p) => res.problem = Some(p),
            Ok(input) => {
                // A savepoint per row: a refused row leaves nothing behind, and
                // a check rolls back even the rows that pass.
                conn.execute_batch("SAVEPOINT bulk_invite_row")?;
                match invitations::create(conn, ctx, &input, row_random(seed, i)) {
                    Ok(issued) if keep => {
                        conn.execute_batch("RELEASE bulk_invite_row")?;
                        res.invite_id = Some(issued.id);
                        res.awaiting_approval = issued.status == Status::AwaitingApproval;
                    }
                    Ok(_) => {
                        conn.execute_batch("ROLLBACK TO bulk_invite_row; RELEASE bulk_invite_row")?;
                    }
                    Err(e) => {
                        conn.execute_batch("ROLLBACK TO bulk_invite_row; RELEASE bulk_invite_row")?;
                        res.problem = Some(match e {
                            CoreError::Denied(_) | CoreError::NotFound(_) => {
                                "You can't give this role at this place".to_string()
                            }
                            CoreError::Invalid(m) => {
                                let mut c = m.chars();
                                c.next()
                                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                                    .unwrap_or_default()
                            }
                            other => return Err(other),
                        });
                    }
                }
            }
        }
        out.push(res);
    }
    Ok(out)
}

/// Checks every row without sending or keeping anything.
pub fn check(
    conn: &Connection,
    ctx: &Ctx,
    rows: &[BulkRow],
    app_origin: &str,
) -> CoreResult<Vec<RowResult>> {
    run(conn, ctx, rows, false, app_origin, &[0; CODE_BYTES], false)
}

/// Sends an invite for every row that passes; the others say why not. The owner
/// is emailed a summary and the batch is audited.
pub fn send(
    conn: &Connection,
    ctx: &Ctx,
    rows: &[BulkRow],
    needs_approval: bool,
    app_origin: &str,
    seed: [u8; CODE_BYTES],
) -> CoreResult<Vec<RowResult>> {
    let out = run(conn, ctx, rows, needs_approval, app_origin, &seed, true)?;
    let sent = out.iter().filter(|r| r.invite_id.is_some()).count();
    let refused = out.len() - sent;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invite.bulk").after(
            format!(
                "rows:{}|sent:{sent}|refused:{refused}|approval:{needs_approval}",
                out.len()
            )
            .as_bytes(),
        ),
    )?;
    if sent > 0 {
        email::notify_owner(
            conn,
            ctx,
            &format!("{sent} invites sent from a spreadsheet"),
            &format!(
                "{} sent {sent} invites from a spreadsheet{}{}. See them in Admin, Invitations.",
                ctx.actor,
                if needs_approval {
                    ", each waiting for approval"
                } else {
                    ""
                },
                if refused > 0 {
                    format!("; {refused} rows were left out")
                } else {
                    String::new()
                },
            ),
        )?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, MANAGER, OWNER};

    const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";

    fn row(line: u32, email: &str, role: &str, place: &str) -> BulkRow {
        BulkRow {
            line,
            email: email.into(),
            role: role.into(),
            place: place.into(),
            ..Default::default()
        }
    }

    fn file() -> Vec<BulkRow> {
        vec![
            row(2, "mia@example.com", "Location manager", "Location 1"),
            row(3, "huy@example.com", "Staff", "location 2"),
            row(4, "an@example", "Staff", "Location 2"),
            row(5, "kim@example.com", "accountant", "Company A"),
            row(6, "tom@example.com", "Staff", "Tacomaa"),
            row(7, "cpa@example.com", "CPA", "Company A"),
            row(8, "mia@example.com", "Staff", "Location 3"),
        ]
    }

    fn invites(s: &Sample) -> i64 {
        s.conn
            .query_row("SELECT count(*) FROM staff_invite", [], |r| r.get(0))
            .unwrap()
    }

    fn problems(out: &[RowResult]) -> Vec<(u32, String)> {
        out.iter()
            .filter_map(|r| r.problem.clone().map(|p| (r.line, p)))
            .collect()
    }

    #[test]
    fn check_says_what_is_wrong_and_keeps_nothing() {
        let s = sample();
        let out = check(&s.conn, &ctx(OWNER), &file(), ORIGIN).unwrap();
        assert_eq!(out.len(), 7);
        let p = problems(&out);
        assert_eq!(p.len(), 3, "{p:?}");
        assert_eq!(p[0], (4, "Email looks wrong".into()));
        assert_eq!(p[1], (6, "No place named Tacomaa".into()));
        assert_eq!(p[2].0, 7, "a CPA needs an end date: {p:?}");
        assert_eq!(
            out[1].node_id,
            Some(s.location_2),
            "names match in any case"
        );
        assert_eq!(invites(&s), 0);
        let emails: i64 = s
            .conn
            .query_row("SELECT count(*) FROM email_outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(emails, 0, "a check sends nothing");
    }

    #[test]
    fn send_makes_ordinary_invites_for_ready_rows() {
        let s = sample();
        email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let out = send(&s.conn, &ctx(OWNER), &file(), true, ORIGIN, [7; CODE_BYTES]).unwrap();
        let sent: Vec<_> = out.iter().filter(|r| r.invite_id.is_some()).collect();
        assert_eq!(sent.len(), 4);
        assert!(sent.iter().all(|r| r.awaiting_approval));
        assert_eq!(invites(&s), 4);
        let audits: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action IN ('invite.create', 'invite.bulk')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audits, 5, "one per invite and one for the batch");
        let summary: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM email_outbox WHERE subject = '4 invites sent from a spreadsheet'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(summary, 1);
    }

    #[test]
    fn rows_beyond_your_rights_are_refused_and_the_rest_go() {
        let s = sample();
        let rows = vec![
            row(2, "a@example.com", "Staff", "Location 1"),
            row(3, "b@example.com", "Staff", "Location 2"),
            row(4, "c@example.com", "Admin", "Location 1"),
            row(5, "d@example.com", "Owner", "Location 1"),
        ];
        let out = send(
            &s.conn,
            &ctx(MANAGER),
            &rows,
            false,
            ORIGIN,
            [1; CODE_BYTES],
        )
        .unwrap();
        assert!(out[0].invite_id.is_some(), "{:?}", out[0]);
        assert_eq!(
            out[1].problem.as_deref(),
            Some("You can't give this role at this place")
        );
        assert_eq!(
            out[2].problem.as_deref(),
            Some("Global Admin and Owner roles can't be bulk invited")
        );
        assert_eq!(
            out[3].problem.as_deref(),
            Some("Global Admin and Owner roles can't be bulk invited")
        );
        assert_eq!(invites(&s), 1);
    }

    #[test]
    fn duplicates_modes_dates_and_limits() {
        let s = sample();
        let mut a = row(2, "x@example.com", "Staff", "Location 1");
        let b = row(3, "X@example.com", "Staff", "Location 1");
        let mut c = row(4, "y@example.com", "Finance controller", "Company A");
        c.mode = "Operate".into();
        let mut d = row(5, "z@example.com", "CPA", "Company A");
        d.ends = "2020-01-01".into();
        let mut e = row(6, "w@example.com", "CPA", "Company A");
        e.ends = "2099-02-30".into();
        a.mode = "operate".into();
        let later = Ctx {
            actor: OWNER.into(),
            now_ns: 1_825_848_000 * 1_000_000_000,
        };
        let out = check(&s.conn, &later, &[a, b, c, d, e], ORIGIN).unwrap();
        assert_eq!(out[0].problem, None);
        assert_eq!(
            out[1].problem.as_deref(),
            Some("Same person, role and place as line 2")
        );
        assert_eq!(
            out[2].problem.as_deref(),
            Some("Finance controller access is oversee")
        );
        assert_eq!(
            out[3].problem.as_deref(),
            Some("End date 2020-01-01 has passed")
        );
        assert!(out[4].problem.as_deref().unwrap().contains("isn't a date"));

        let many = vec![row(2, "a@example.com", "Staff", "Location 1"); MAX_ROWS + 1];
        assert!(matches!(
            check(&s.conn, &ctx(OWNER), &many, ORIGIN),
            Err(CoreError::Invalid(_))
        ));
        assert!(check(&s.conn, &ctx(OWNER), &[], ORIGIN).is_err());
    }

    #[test]
    fn two_places_with_one_name_are_refused() {
        let s = sample();
        s.conn
            .execute(
                "UPDATE node SET name = 'Location 1' WHERE id = ?1",
                [s.location_2],
            )
            .unwrap();
        let out = check(
            &s.conn,
            &ctx(OWNER),
            &[row(2, "a@example.com", "Staff", "Location 1")],
            ORIGIN,
        )
        .unwrap();
        assert_eq!(
            out[0].problem.as_deref(),
            Some("Two places are named Location 1")
        );
    }

    #[test]
    fn a_cpa_with_an_end_date_is_invited_for_oversee() {
        let s = sample();
        let mut r = row(2, "cpa@example.com", "CPA", "Company A");
        r.ends = "2099-12-31".into();
        let out = send(&s.conn, &ctx(OWNER), &[r], false, ORIGIN, [3; CODE_BYTES]).unwrap();
        let id = out[0].invite_id.expect("sent");
        let (mode, to): (String, i64) = s
            .conn
            .query_row(
                "SELECT mode, grant_valid_to_ns FROM staff_invite WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(mode, "oversee");
        assert_eq!(
            to as u64,
            (localtime::day_number("2099-12-31").unwrap() as u64 + 1) * DAY_NS
        );
    }
}
