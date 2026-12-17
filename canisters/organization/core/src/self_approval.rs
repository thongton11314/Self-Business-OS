//! A second person checks the books only when there is one (decision 0083,
//! #643). While a company has two or more people who can work its books, a
//! journal, a bank rule, a line from an imported file and a reconciliation each
//! need someone other than the person who made them. When one person is the
//! only one, they approve their own work, and each such approval is audited as
//! `books.self_approve`, kept in `books_self_approval` and listed in the
//! month's CPA package.
//!
//! "Can work the books" means a grant in force that gives, at the company, one
//! of [`BOOK_CAPS`]. Read-only roles (an outside CPA) don't count. The hourly
//! timer records when a company switches between one and two or more
//! (`books_checks`, audited as `books.checks.on` / `books.checks.off`) and gives
//! each owner a reminder when checks turn on.

use crate::access::{self, cap, Cap, Role};
use crate::audit;
use crate::error::CoreResult;
use crate::Ctx;
use rusqlite::{params, Connection, OptionalExtension};

/// Capabilities that let someone make, post, approve or sign off bookkeeping.
pub const BOOK_CAPS: [Cap; 6] = [
    cap::LEDGER_DRAFT,
    cap::LEDGER_POST,
    cap::LEDGER_APPROVE,
    cap::BANK_OPERATE,
    cap::PERIOD_CLOSE,
    cap::PERIOD_SIGNOFF,
];

/// The audit action of a self-approval.
pub const SELF_APPROVE: &str = "books.self_approve";
const CHECKS_ON: &str = "books.checks.on";
const CHECKS_OFF: &str = "books.checks.off";

/// What was approved by its own maker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Journal,
    BankRule,
    ImportedLine,
    Reconciliation,
}

impl What {
    pub fn key(self) -> &'static str {
        match self {
            What::Journal => "journal",
            What::BankRule => "bank_rule",
            What::ImportedLine => "imported_line",
            What::Reconciliation => "reconciliation",
        }
    }
}

/// YYYYMM of a moment, in UTC.
fn period_of(now_ns: u64) -> u32 {
    let (y, m, _) = crate::localtime::civil_from_days((now_ns / 86_400_000_000_000) as i64);
    (y as u32) * 100 + m
}

/// People who can work the books of `entity` now, sorted, each once. A Global
/// Admin can approve the books (0088) but doesn't count: they set the app up
/// rather than keep the books, so they don't stop a solo owner self-approving.
pub fn bookkeepers(conn: &Connection, entity: i64, now_ns: u64) -> CoreResult<Vec<String>> {
    let anc = access::ancestors(conn, entity)?;
    if anc.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<String> = access::all_active_grants(conn, now_ns)?
        .into_iter()
        .filter(|g| {
            g.role != Role::Admin
                && BOOK_CAPS
                    .iter()
                    .any(|c| g.has(*c) && access::grant_covers(g, *c, &anc))
        })
        .map(|g| g.principal)
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// True when the caller is the only person who can work `entity`'s books.
pub fn is_sole_bookkeeper(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<bool> {
    let people = bookkeepers(conn, entity, ctx.now_ns)?;
    Ok(people.len() == 1 && people[0] == ctx.actor)
}

/// Called where a second-person rule would refuse the maker. When the caller
/// is the company's only bookkeeper it records the self-approval and returns
/// true; otherwise it returns false and the caller refuses as before.
pub fn allow_own(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    what: What,
    record: &str,
) -> CoreResult<bool> {
    if !is_sole_bookkeeper(conn, ctx, entity)? {
        return Ok(false);
    }
    let period = match (what, record.split(':').collect::<Vec<_>>().as_slice()) {
        (What::Journal, ["journal", id]) => conn
            .query_row("SELECT period FROM journal WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?,
        (What::Reconciliation, [_, _, p]) => p.parse().ok(),
        _ => None,
    }
    .unwrap_or_else(|| period_of(ctx.now_ns));
    conn.execute(
        "INSERT INTO books_self_approval (legal_entity_id, what, record, period, actor, at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            entity,
            what.key(),
            record,
            period,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(SELF_APPROVE).node(entity).record(record),
    )?;
    Ok(true)
}

/// One person on a company's books, for Settings › Approvals.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bookkeeper {
    pub principal: String,
    pub name: String,
}

/// One company's checks (board 127).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyChecks {
    pub legal_entity_id: i64,
    pub name: String,
    pub bookkeepers: Vec<Bookkeeper>,
    /// Two or more people: a second person checks.
    pub second_person: bool,
    /// Self-approvals in the last 30 days.
    pub self_approved_recently: u32,
    /// When the timer last saw it switch, if ever.
    pub switched_at_ns: Option<u64>,
}

const RECENT_NS: u64 = 30 * 24 * 3600 * 1_000_000_000;

/// Each active company where the caller sets approval limits (the owner).
pub fn overview(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<CompanyChecks>> {
    let companies: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT id, name FROM node WHERE kind = 'legal_entity' AND status = 'active' ORDER BY name",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, name) in companies {
        if !access::allows(conn, ctx, cap::LIMITS_MANAGE, id) {
            continue;
        }
        let people = bookkeepers(conn, id, ctx.now_ns)?;
        let since = ctx.now_ns.saturating_sub(RECENT_NS) as i64;
        let recent: u32 = conn.query_row(
            "SELECT COUNT(*) FROM books_self_approval WHERE legal_entity_id = ?1 AND at_ns >= ?2",
            params![id, since],
            |r| r.get(0),
        )?;
        out.push(CompanyChecks {
            legal_entity_id: id,
            name,
            second_person: people.len() >= 2,
            bookkeepers: people
                .iter()
                .map(|p| {
                    Ok(Bookkeeper {
                        principal: p.clone(),
                        name: crate::handover::name_of(conn, p)?,
                    })
                })
                .collect::<CoreResult<_>>()?,
            self_approved_recently: recent,
            switched_at_ns: last_switch(conn, id)?.map(|(_, at)| at),
        });
    }
    if out.is_empty() {
        // Nobody else sees this screen; say so the usual way.
        access::authorize(
            conn,
            ctx,
            cap::LIMITS_MANAGE,
            crate::org::root(conn)?.unwrap_or(0),
        )?;
    }
    Ok(out)
}

/// The last switch the timer recorded: (checks on, at).
fn last_switch(conn: &Connection, entity: i64) -> CoreResult<Option<(bool, u64)>> {
    Ok(conn
        .query_row(
            "SELECT second_person, changed_at_ns FROM books_checks WHERE legal_entity_id = ?1",
            [entity],
            |r| Ok((r.get::<_, i64>(0)? == 1, r.get::<_, i64>(1)? as u64)),
        )
        .optional()?)
}

/// Hourly: records each company whose checks switched since the last run, and
/// gives each owner one reminder when a company's checks turn on. A company
/// never seen before is taken as "checks on" (the rule before 0083), so only a
/// solo company records anything the first time. Returns switches recorded.
pub fn check(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let companies: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT id, name FROM node WHERE kind = 'legal_entity' AND status = 'active'",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut switched = 0;
    for (id, name) in companies {
        let on_now = bookkeepers(conn, id, now_ns)?.len() >= 2;
        let was_on = last_switch(conn, id)?.is_none_or(|(on, _)| on);
        if on_now == was_on {
            continue;
        }
        conn.execute(
            "INSERT INTO books_checks (legal_entity_id, second_person, changed_at_ns) VALUES (?1, ?2, ?3)
             ON CONFLICT (legal_entity_id) DO UPDATE SET second_person = ?2, changed_at_ns = ?3",
            params![id, on_now as i64, now_ns as i64],
        )?;
        audit::record(
            conn,
            &ctx,
            &audit::Event::ok(if on_now { CHECKS_ON } else { CHECKS_OFF })
                .node(id)
                .record(&format!("legal_entity:{id}")),
        )?;
        switched += 1;
        if on_now {
            let owners: Vec<String> = conn
                .prepare_cached(
                    "SELECT DISTINCT principal FROM access_grant
                     WHERE role = ?1 AND revoked_at_ns IS NULL
                       AND valid_from_ns <= ?2 AND (valid_to_ns IS NULL OR valid_to_ns > ?2)",
                )?
                .query_map(params![Role::Owner.key(), now_ns as i64], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let title = format!(
                "{name} has a second person on its books now, so they check new entries (Settings, Approvals)"
            );
            for who in owners {
                conn.execute(
                    "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
                     VALUES (?1, 'reminder', ?2, NULL, ?3, ?4, 'system', ?5)",
                    params![who, &title, format!("books_checks:{id}:{now_ns}"), id, now_ns as i64],
                )?;
            }
        }
    }
    Ok(switched)
}

/// A self-approved entry in a month, for the CPA package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfApproved {
    pub at_ns: u64,
    pub who: String,
    pub what: String,
    pub amount_cents: Option<i64>,
}

/// at, actor, what, record, journal memo, journal total.
type SelfApprovalRow = (i64, String, String, String, Option<String>, Option<i64>);

/// Self-approvals that belong to `period`: journals dated in it, its
/// reconciliations, and rules and imported lines approved during it.
pub fn in_period(conn: &Connection, entity: i64, period: u32) -> CoreResult<Vec<SelfApproved>> {
    let rows: Vec<SelfApprovalRow> = conn
        .prepare_cached(
            "SELECT s.at_ns, s.actor, s.what, s.record, j.memo, j.total_cents
             FROM books_self_approval s
             LEFT JOIN journal j ON s.what = 'journal' AND s.record = 'journal:' || j.id
             WHERE s.legal_entity_id = ?1 AND s.period = ?2 ORDER BY s.id",
        )?
        .query_map(params![entity, period], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(at, actor, what, record, memo, total)| {
            let id = record.rsplit(':').next().unwrap_or_default().to_string();
            let what = match what.as_str() {
                "journal" => match memo.filter(|m| !m.is_empty()) {
                    Some(m) => format!("Journal {id}: {m}"),
                    None => format!("Journal {id}"),
                },
                "reconciliation" => format!(
                    "Bank reconciliation, account {}",
                    record.split(':').nth(1).unwrap_or_default()
                ),
                "bank_rule" => format!("Bank rule {id}"),
                _ => format!("Bank line {id} from an imported file"),
            };
            Ok(SelfApproved {
                at_ns: at as u64,
                who: crate::handover::name_of(conn, &actor)?,
                what,
                amount_cents: total,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Mode;
    use crate::fixture::*;

    #[test]
    fn a_global_admin_does_not_count_as_a_second_person_on_the_books() {
        // 0088: they may approve, but a solo owner still self-approves.
        let s = sample();
        assert!(authorize_ok(&s, ADMIN, s.company_b));
        assert_eq!(
            bookkeepers(&s.conn, s.company_b, NOW).unwrap(),
            vec![OWNER.to_string()]
        );
        assert!(is_sole_bookkeeper(&s.conn, &ctx(OWNER), s.company_b).unwrap());
    }

    fn authorize_ok(s: &Sample, who: &str, entity: i64) -> bool {
        crate::access::authorize(&s.conn, &ctx(who), cap::LEDGER_APPROVE, entity).is_ok()
    }

    #[test]
    fn a_company_with_staff_has_several_bookkeepers_and_a_solo_one_has_the_owner() {
        let s = sample();
        let a = bookkeepers(&s.conn, s.company_a, NOW).unwrap();
        assert!(a.contains(&OWNER.to_string()));
        assert!(a.contains(&ACCOUNTANT.to_string()));
        assert!(a.contains(&CONTROLLER.to_string()));
        assert!(!a.contains(&CPA.to_string()), "read-only CPA doesn't count");
        assert!(!a.contains(&MANAGER.to_string()));
        assert_eq!(
            bookkeepers(&s.conn, s.company_b, NOW).unwrap(),
            vec![OWNER.to_string()]
        );
        assert!(is_sole_bookkeeper(&s.conn, &ctx(OWNER), s.company_b).unwrap());
        assert!(!is_sole_bookkeeper(&s.conn, &ctx(OWNER), s.company_a).unwrap());
    }

    #[test]
    fn allow_own_records_only_for_the_sole_bookkeeper() {
        let s = sample();
        assert!(!allow_own(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            What::Journal,
            "journal:1"
        )
        .unwrap());
        assert!(allow_own(
            &s.conn,
            &ctx(OWNER),
            s.company_b,
            What::Journal,
            "journal:1"
        )
        .unwrap());
        let n: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = ?1 AND node_id = ?2",
                params![SELF_APPROVE, s.company_b],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        let kept: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM books_self_approval WHERE legal_entity_id = ?1",
                [s.company_b],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
    }

    #[test]
    fn the_timer_records_switches_once_and_reminds_the_owner_when_checks_turn_on() {
        let s = sample();
        // First run: Company B is solo, so checks go off; Company A stays on.
        assert_eq!(check(&s.conn, NOW).unwrap(), 1);
        assert_eq!(check(&s.conn, NOW + 1).unwrap(), 0);
        give(
            &s.conn,
            OWNER,
            ACCOUNTANT,
            Role::Accountant,
            s.company_b,
            Mode::Operate,
        );
        assert_eq!(check(&s.conn, NOW + 2).unwrap(), 1);
        let reminders: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND record LIKE 'books_checks:%'",
                [OWNER],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(reminders, 1);
        let o = overview(&s.conn, &ctx(OWNER)).unwrap();
        let b = o.iter().find(|c| c.legal_entity_id == s.company_b).unwrap();
        assert!(b.second_person);
        assert_eq!(b.switched_at_ns, Some(NOW + 2));
    }

    fn acct(s: &Sample, entity: i64, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                params![entity, code],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn supplies(s: &Sample, entity: i64, unit: i64) -> crate::ledger::JournalInput {
        let line = |account_id, debit_cents, credit_cents| crate::ledger::LineInput {
            account_id,
            unit_id: unit,
            debit_cents,
            credit_cents,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        };
        crate::ledger::JournalInput {
            legal_entity_id: entity,
            entry_date: "2026-11-15".into(),
            memo: "Oven repair".into(),
            lines: vec![
                line(acct(s, entity, "6200"), 184_000, 0),
                line(acct(s, entity, "1000"), 0, 184_000),
            ],
            submit: true,
        }
    }

    #[test]
    fn a_solo_owner_drafts_and_approves_their_own_journal_and_it_is_marked() {
        let s = sample();
        let o = ctx(OWNER);
        let id =
            crate::ledger::create_journal(&s.conn, &o, &supplies(&s, s.company_b, s.location_3))
                .unwrap();
        assert_eq!(
            crate::ledger::approve_journal(&s.conn, &o, id, "").unwrap(),
            crate::ledger::ApprovalOutcome::Posted
        );
        let own = in_period(&s.conn, s.company_b, 202611).unwrap();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].amount_cents, Some(184_000));
        assert!(own[0].what.contains("Oven repair"));
        // With staff on the books the owner still can't draft, and the
        // accountant still can't approve their own entry.
        assert!(crate::ledger::create_journal(
            &s.conn,
            &o,
            &supplies(&s, s.company_a, s.location_1)
        )
        .is_err());
        let a = ctx(ACCOUNTANT);
        let id =
            crate::ledger::create_journal(&s.conn, &a, &supplies(&s, s.company_a, s.location_1))
                .unwrap();
        assert!(matches!(
            crate::ledger::approve_journal(&s.conn, &a, id, ""),
            Err(crate::error::CoreError::Denied(_))
        ));
    }

    #[test]
    fn when_a_second_person_arrives_the_owner_no_longer_self_approves() {
        let s = sample();
        let o = ctx(OWNER);
        let id =
            crate::ledger::create_journal(&s.conn, &o, &supplies(&s, s.company_b, s.location_3))
                .unwrap();
        give(
            &s.conn,
            OWNER,
            ACCOUNTANT,
            Role::Accountant,
            s.company_b,
            Mode::Operate,
        );
        assert!(matches!(
            crate::ledger::approve_journal(&s.conn, &o, id, ""),
            Err(crate::error::CoreError::Denied(_))
        ));
        // The waiting journal goes to the new person.
        assert_eq!(
            crate::ledger::approve_journal(&s.conn, &ctx(ACCOUNTANT), id, "").unwrap(),
            crate::ledger::ApprovalOutcome::Posted
        );
        assert!(in_period(&s.conn, s.company_b, 202611).unwrap().is_empty());
    }

    #[test]
    fn a_read_only_cpa_does_not_count_but_any_role_that_works_the_books_does() {
        // Every role and mode, given at Company B: only those that can work
        // the books block the owner's self-approval.
        let mut tested = 0;
        for role in [
            Role::Admin,
            Role::FinanceController,
            Role::Accountant,
            Role::HrManager,
            Role::LocationManager,
            Role::Staff,
            Role::Cpa,
        ] {
            for mode in [Mode::Operate, Mode::Oversee] {
                let s = sample();
                let o = ctx(OWNER);
                let id = crate::ledger::create_journal(
                    &s.conn,
                    &o,
                    &supplies(&s, s.company_b, s.location_3),
                )
                .unwrap();
                let input = crate::access::GrantInput {
                    custom_role_id: None,
                    principal: STRANGER.into(),
                    role,
                    node_id: s.company_b,
                    mode,
                    valid_from_ns: None,
                    valid_to_ns: (role == Role::Cpa).then_some(LATER),
                };
                if role != Role::Admin
                    && crate::access::grant(&s.conn, &ctx(OWNER), &input).is_err()
                {
                    continue; // a pair the access rules don't allow
                }
                if role == Role::Admin {
                    give(&s.conn, OWNER, STRANGER, role, s.company_b, mode);
                }
                s.conn
                    .execute(
                        "UPDATE access_grant SET valid_from_ns = ?1 WHERE principal = ?2",
                        (NOW as i64, STRANGER),
                    )
                    .unwrap();
                let counts = bookkeepers(&s.conn, s.company_b, NOW)
                    .unwrap()
                    .iter()
                    .any(|p| p == STRANGER);
                let own = crate::ledger::approve_journal(&s.conn, &o, id, "");
                assert_eq!(own.is_err(), counts, "{role:?} {mode:?}");
                if role == Role::Cpa {
                    assert!(!counts, "a CPA is read-only");
                }
                if matches!(role, Role::Accountant | Role::FinanceController) {
                    tested += 1;
                    assert!(counts, "{role:?} {mode:?} works the books");
                }
            }
        }
        assert!(tested >= 2);
    }

    #[test]
    fn only_the_owner_sees_the_overview() {
        let s = sample();
        assert!(overview(&s.conn, &ctx(OWNER)).unwrap().len() >= 2);
        assert!(overview(&s.conn, &ctx(ACCOUNTANT)).is_err());
    }
}
