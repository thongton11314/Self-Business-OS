//! Periodic location reviews (#317, board 36).
//!
//! The owner sets the checklist and how often (monthly or quarterly). Each
//! active location gets a review for the current period, with its own copy of
//! the checklist, due on the period's last day. System checks (drawers
//! balanced, receipts attached, bank reconciled, timesheets approved) work out
//! their own result; an overseer of the location ticks the rest, adds notes and
//! signs off, which keeps the system results and locks the review. A review not
//! signed off 3 days after its due date goes to the location's nearest
//! overseer, and after 7 days to the owner, like a late directive.

use crate::access::{self, cap, Mode};
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

pub const MAX_ITEMS: usize = 20;
pub const MAX_NOTES: usize = 4000;
/// A drawer close within this many cents counts as balanced.
pub const BALANCED_CENTS: i64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Monthly,
    Quarterly,
}

impl Frequency {
    pub fn key(self) -> &'static str {
        match self {
            Frequency::Monthly => "monthly",
            Frequency::Quarterly => "quarterly",
        }
    }
    fn from_key(k: &str) -> Frequency {
        if k == "quarterly" {
            Frequency::Quarterly
        } else {
            Frequency::Monthly
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    Drawers,
    Receipts,
    Bank,
    Timesheets,
    Manual,
}

impl CheckKind {
    pub fn key(self) -> &'static str {
        match self {
            CheckKind::Drawers => "drawers",
            CheckKind::Receipts => "receipts",
            CheckKind::Bank => "bank",
            CheckKind::Timesheets => "timesheets",
            CheckKind::Manual => "manual",
        }
    }
    pub fn from_key(k: &str) -> CheckKind {
        match k {
            "drawers" => CheckKind::Drawers,
            "receipts" => CheckKind::Receipts,
            "bank" => CheckKind::Bank,
            "timesheets" => CheckKind::Timesheets,
            _ => CheckKind::Manual,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub kind: CheckKind,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub frequency: Frequency,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub position: u32,
    pub kind: CheckKind,
    pub label: String,
    pub done: bool,
    /// System checks: what they found. Reviewer items: their note.
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub id: i64,
    pub unit_id: i64,
    pub unit_name: String,
    pub period: String,
    pub starts_on: String,
    pub due_date: String,
    pub signed: bool,
    pub signed_by: Option<String>,
    pub signed_at_ns: Option<u64>,
    pub notes: String,
    pub items: Vec<Item>,
    /// The caller oversees the location and may tick, note and sign off.
    pub can_review: bool,
}

/// One line of "This period's reviews".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub id: i64,
    pub unit_id: i64,
    pub unit_name: String,
    pub period: String,
    pub due_date: String,
    pub signed: bool,
    pub signed_at_ns: Option<u64>,
    pub done: u32,
    pub total: u32,
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("reviews need a signed-in user".into()));
    }
    Ok(())
}

fn owner_only(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    if !crate::ops::has_owner_powers(conn, ctx).unwrap_or(false) {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin sets the review checklist".into(),
        ));
    }
    Ok(())
}

/// The checklist and how often.
pub fn template(conn: &Connection) -> CoreResult<Template> {
    let f: String = conn.query_row(
        "SELECT frequency FROM review_setting WHERE id = 1",
        [],
        |r| r.get(0),
    )?;
    let checks = conn
        .prepare_cached(
            "SELECT kind, label FROM review_check WHERE active = 1 ORDER BY position, id",
        )?
        .query_map([], |r| {
            Ok(Check {
                kind: CheckKind::from_key(&r.get::<_, String>(0)?),
                label: r.get(1)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Template {
        frequency: Frequency::from_key(&f),
        checks,
    })
}

/// The owner replaces the checklist and frequency. Open reviews keep theirs;
/// the next period's reviews use the new one.
pub fn set_template(conn: &Connection, ctx: &Ctx, t: &Template) -> CoreResult<()> {
    signed_in(ctx)?;
    owner_only(conn, ctx)?;
    if t.checks.is_empty() || t.checks.len() > MAX_ITEMS {
        return Err(CoreError::Invalid(format!(
            "1 to {MAX_ITEMS} checklist items"
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for c in &t.checks {
        let l = c.label.trim();
        if l.is_empty() || l.chars().count() > 120 || l.contains(['\r', '\n']) {
            return Err(CoreError::Invalid(
                "each item is one line of up to 120 characters".into(),
            ));
        }
        if c.kind != CheckKind::Manual && !seen.insert(c.kind.key()) {
            return Err(CoreError::Invalid("each system check appears once".into()));
        }
    }
    let before = template(conn)?;
    conn.execute(
        "UPDATE review_setting SET frequency = ?1, updated_by = ?2, updated_at_ns = ?3 WHERE id = 1",
        params![t.frequency.key(), ctx.actor, ctx.now_ns as i64],
    )?;
    conn.execute("UPDATE review_check SET active = 0", [])?;
    for (i, c) in t.checks.iter().enumerate() {
        conn.execute(
            "INSERT INTO review_check (position, kind, label) VALUES (?1, ?2, ?3)",
            params![i as i64 + 1, c.kind.key(), c.label.trim()],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("review.template")
            .record("review_setting:1")
            .before(format!("{before:?}").as_bytes())
            .after(format!("{t:?}").as_bytes()),
    )?;
    Ok(())
}

/// The period containing `day`, with its first and last days.
pub fn period_of(day: &str, f: Frequency) -> Option<(String, String, String)> {
    let n = localtime::day_number(day)?;
    let (y, m, _) = localtime::civil_from_days(n);
    let (key, first_month, months) = match f {
        Frequency::Monthly => (format!("{y:04}-{m:02}"), m, 1),
        Frequency::Quarterly => {
            let q = (m - 1) / 3 + 1;
            (format!("{y:04}-Q{q}"), (q - 1) * 3 + 1, 3)
        }
    };
    let start = localtime::days_from_civil(y, first_month, 1);
    let (ny, nm) = if first_month + months > 12 {
        (y + 1, first_month + months - 12)
    } else {
        (y, first_month + months)
    };
    let end = localtime::days_from_civil(ny, nm, 1) - 1;
    let date = |d: i64| {
        let (y, m, dd) = localtime::civil_from_days(d);
        format!("{y:04}-{m:02}-{dd:02}")
    };
    Some((key, date(start), date(end)))
}

fn today(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    Ok(localtime::local_date(
        now_ns,
        &crate::home::org_time_zone(conn)?,
    ))
}

/// Opens this period's review for every active location that has none, each
/// with a copy of the checklist. Returns how many were opened.
pub fn open_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let t = template(conn)?;
    let day = today(conn, now_ns)?;
    let Some((key, start, end)) = period_of(&day, t.frequency) else {
        return Ok(0);
    };
    let units: Vec<i64> = conn
        .prepare_cached(
            "SELECT n.id FROM node n JOIN node c ON c.id = n.legal_entity_id
             WHERE n.kind = 'location' AND n.status = 'active' AND c.status = 'active'
               AND NOT EXISTS (SELECT 1 FROM review r WHERE r.unit_id = n.id AND r.period = ?1)
             ORDER BY n.id",
        )?
        .query_map([&key], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for u in &units {
        conn.execute(
            "INSERT INTO review (unit_id, period, starts_on, due_date, created_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![u, key, start, end, now_ns as i64],
        )?;
        let id = conn.last_insert_rowid();
        for (i, c) in t.checks.iter().enumerate() {
            conn.execute(
                "INSERT INTO review_item (review_id, position, kind, label) VALUES (?1, ?2, ?3, ?4)",
                params![id, i as i64 + 1, c.kind.key(), c.label],
            )?;
        }
    }
    Ok(units.len() as u32)
}

fn money(c: i64) -> String {
    crate::invoices::money(c)
}

/// What a system check finds for a location over `from` to `to`.
pub fn system_check(
    conn: &Connection,
    kind: CheckKind,
    unit: i64,
    from: &str,
    to: &str,
) -> CoreResult<(bool, String)> {
    Ok(match kind {
        CheckKind::Drawers => {
            let (closes, off, waiting): (i64, i64, i64) = conn.query_row(
                "SELECT count(*),
                        coalesce(sum(abs(c.counted_cents - c.expected_cents) > ?4), 0),
                        coalesce(sum(c.status = 'review'), 0)
                 FROM cash_close c JOIN cash_drawer d ON d.id = c.drawer_id
                 WHERE d.unit_id = ?1 AND c.business_day BETWEEN ?2 AND ?3
                   AND c.status <> 'reopened'",
                params![unit, from, to, BALANCED_CENTS],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if closes == 0 {
                (true, "No drawer closes in this period.".into())
            } else if off == 0 && waiting == 0 {
                (
                    true,
                    format!(
                        "{closes} of {closes} closes within {}.",
                        money(BALANCED_CENTS)
                    ),
                )
            } else {
                (
                    false,
                    format!(
                        "{} of {closes} closes within {}; {waiting} waiting for review.",
                        closes - off,
                        money(BALANCED_CENTS)
                    ),
                )
            }
        }
        CheckKind::Receipts => {
            let missing: Vec<(String, i64, String)> = conn
                .prepare_cached(
                    "SELECT vendor, amount_cents, spent_on FROM claim
                     WHERE location_id = ?1 AND spent_on BETWEEN ?2 AND ?3 AND file_id IS NULL
                       AND status IN ('submitted', 'approved', 'reimbursed')
                     ORDER BY spent_on",
                )?
                .query_map(params![unit, from, to], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<Result<_, _>>()?;
            match missing.first() {
                None => (true, "Every expense claim has its receipt.".into()),
                Some((vendor, cents, day)) => (
                    false,
                    format!(
                        "{} missing, the first {} {vendor} on {day}.",
                        missing.len(),
                        money(*cents)
                    ),
                ),
            }
        }
        CheckKind::Bank => {
            // Last month before the period ends, for every account of the company.
            let end_period = crate::home::period_of(to);
            let month = crate::home::previous_period(end_period);
            let (accounts, done): (i64, i64) = conn.query_row(
                "SELECT count(*), coalesce(sum(EXISTS (
                     SELECT 1 FROM bank_reconciliation r WHERE r.bank_account_id = a.id
                       AND r.period = ?2 AND r.signed_off_at_ns IS NOT NULL)), 0)
                 FROM bank_account a JOIN node n ON n.legal_entity_id = a.legal_entity_id
                 WHERE n.id = ?1 AND a.archived = 0",
                params![unit, month],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            let label = format!("{:04}-{:02}", month / 100, month % 100);
            if accounts == 0 {
                (true, "No bank accounts connected.".into())
            } else if done == accounts {
                (
                    true,
                    format!("All {accounts} accounts signed off for {label}."),
                )
            } else {
                (
                    false,
                    format!("{done} of {accounts} accounts signed off for {label}."),
                )
            }
        }
        CheckKind::Timesheets => {
            let waiting: i64 = conn.query_row(
                "SELECT count(*) FROM timesheet WHERE place_id = ?1
                   AND week_start BETWEEN date(?2, '-6 days') AND ?3
                   AND status <> 'approved'",
                params![unit, from, to],
                |r| r.get(0),
            )?;
            if waiting == 0 {
                (true, "Every timesheet is approved.".into())
            } else {
                (false, format!("{waiting} timesheets still waiting."))
            }
        }
        CheckKind::Manual => (false, String::new()),
    })
}

/// May the caller review this location? Oversee access that reaches it.
fn reviews_here(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    let anc = access::ancestors(conn, unit)?;
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .iter()
        .any(|g| g.mode == Mode::Oversee && anc.contains(&g.node_id)))
}

/// Overseers, and people who read the location's reports, may read its review.
fn reads_here(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    Ok(reviews_here(conn, ctx, unit)?
        || access::allows(conn, ctx, cap::REPORTS_READ, unit)
        || access::allows(conn, ctx, cap::LEDGER_READ, unit))
}

/// unit, period, starts on, due, status, signed by, signed at, notes.
type ReviewRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<i64>,
    String,
);

fn row(conn: &Connection, id: i64) -> CoreResult<ReviewRow> {
    conn.query_row(
        "SELECT unit_id, period, starts_on, due_date, status, signed_by, signed_at_ns, notes
         FROM review WHERE id = ?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("review {id}")))
}

/// One review with its items; open reviews show live system results.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Review> {
    signed_in(ctx)?;
    let (unit, period, start, due, status, by, at, notes) = row(conn, id)?;
    if !reads_here(conn, ctx, unit)? {
        return Err(CoreError::Denied(format!("review {id}")));
    }
    let signed = status == "signed";
    let to = std::cmp::min(due.clone(), today(conn, ctx.now_ns)?);
    let raw: Vec<(u32, String, String, bool, String)> = conn
        .prepare_cached(
            "SELECT position, kind, label, done, detail FROM review_item
             WHERE review_id = ?1 ORDER BY position",
        )?
        .query_map([id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut items = Vec::new();
    for (position, kind, label, done, detail) in raw {
        let kind = CheckKind::from_key(&kind);
        let (done, detail) = if kind != CheckKind::Manual && !signed {
            system_check(conn, kind, unit, &start, &to)?
        } else {
            (done, detail)
        };
        items.push(Item {
            position,
            kind,
            label,
            done,
            detail,
        });
    }
    Ok(Review {
        id,
        unit_id: unit,
        unit_name: crate::org::get(conn, unit)?.name,
        period,
        starts_on: start,
        due_date: due,
        signed,
        signed_by: by,
        signed_at_ns: at.map(|v| v as u64),
        notes,
        items,
        can_review: !signed && reviews_here(conn, ctx, unit)?,
    })
}

/// Reviews for a period (the current one by default) at locations the caller
/// can read, each with how many items are done.
pub fn list(conn: &Connection, ctx: &Ctx, period: Option<&str>) -> CoreResult<Vec<Summary>> {
    signed_in(ctx)?;
    let key = match period {
        Some(p) => p.to_string(),
        None => {
            let f = template(conn)?.frequency;
            period_of(&today(conn, ctx.now_ns)?, f)
                .map(|p| p.0)
                .unwrap_or_default()
        }
    };
    let ids: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT r.id, r.unit_id FROM review r JOIN node n ON n.id = r.unit_id
             WHERE r.period = ?1 ORDER BY n.name, r.id",
        )?
        .query_map([&key], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, unit) in ids {
        if !reads_here(conn, ctx, unit)? {
            continue;
        }
        let r = get(conn, ctx, id)?;
        out.push(Summary {
            id,
            unit_id: unit,
            unit_name: r.unit_name,
            period: r.period,
            due_date: r.due_date,
            signed: r.signed,
            signed_at_ns: r.signed_at_ns,
            done: r.items.iter().filter(|i| i.done).count() as u32,
            total: r.items.len() as u32,
        });
    }
    Ok(out)
}

fn editable(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<i64> {
    signed_in(ctx)?;
    let (unit, _, _, _, status, ..) = row(conn, id)?;
    if !reviews_here(conn, ctx, unit)? {
        return Err(CoreError::Denied(
            "an overseer of the location reviews it".into(),
        ));
    }
    if status == "signed" {
        return Err(CoreError::Invalid(
            "the review is signed off and locked".into(),
        ));
    }
    Ok(unit)
}

/// The reviewer ticks or unticks one of their items, with an optional note.
pub fn set_item(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    position: u32,
    done: bool,
    note: &str,
) -> CoreResult<()> {
    let unit = editable(conn, ctx, id)?;
    let kind: Option<String> = conn
        .query_row(
            "SELECT kind FROM review_item WHERE review_id = ?1 AND position = ?2",
            params![id, position],
            |r| r.get(0),
        )
        .optional()?;
    match kind.as_deref() {
        None => return Err(CoreError::NotFound(format!("item {position}"))),
        Some("manual") => {}
        Some(_) => return Err(CoreError::Invalid("system checks tick themselves".into())),
    }
    let note = note.trim();
    if note.chars().count() > 500 {
        return Err(CoreError::Invalid("a note of up to 500 characters".into()));
    }
    conn.execute(
        "UPDATE review_item SET done = ?3, detail = ?4, done_by = ?5, done_at_ns = ?6
         WHERE review_id = ?1 AND position = ?2",
        params![id, position, done, note, ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("review.item")
            .node(unit)
            .record(&format!("review:{id}"))
            .after(format!("{position}|{done}").as_bytes()),
    )?;
    Ok(())
}

/// The reviewer's notes on the whole review.
pub fn set_notes(conn: &Connection, ctx: &Ctx, id: i64, notes: &str) -> CoreResult<()> {
    editable(conn, ctx, id)?;
    if notes.chars().count() > MAX_NOTES {
        return Err(CoreError::Invalid(format!(
            "notes of up to {MAX_NOTES} characters"
        )));
    }
    conn.execute(
        "UPDATE review SET notes = ?2 WHERE id = ?1",
        params![id, notes.trim()],
    )?;
    Ok(())
}

/// Signs off: every reviewer item ticked; system results are kept as found and
/// the review locks.
pub fn sign_off(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let unit = editable(conn, ctx, id)?;
    let r = get(conn, ctx, id)?;
    let left = r
        .items
        .iter()
        .filter(|i| i.kind == CheckKind::Manual && !i.done)
        .count();
    if left > 0 {
        return Err(CoreError::Invalid(format!(
            "{left} reviewer items still need a tick"
        )));
    }
    for i in r.items.iter().filter(|i| i.kind != CheckKind::Manual) {
        conn.execute(
            "UPDATE review_item SET done = ?3, detail = ?4, done_by = 'system', done_at_ns = ?5
             WHERE review_id = ?1 AND position = ?2",
            params![id, i.position, i.done, i.detail, ctx.now_ns as i64],
        )?;
    }
    conn.execute(
        "UPDATE review SET status = 'signed', signed_by = ?2, signed_at_ns = ?3 WHERE id = ?1",
        params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    crate::tasks::finish_record(conn, ctx, &format!("review:{id}"))?;
    let failed: Vec<&str> = r
        .items
        .iter()
        .filter(|i| i.kind != CheckKind::Manual && !i.done)
        .map(|i| i.label.as_str())
        .collect();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("review.signoff")
            .node(unit)
            .record(&format!("review:{id}"))
            .after(format!("{}|failed:{}", r.period, failed.join(";")).as_bytes()),
    )?;
    Ok(())
}

/// Hourly: opens this period's reviews, and sends ones not signed off by their
/// due date up the tree (3 days: nearest overseer; 7: the owner), each once.
/// Returns how many were opened plus how many moved.
pub fn check(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let mut n = open_due(conn, now_ns)?;
    let ctx = Ctx::system(now_ns);
    let day = today(conn, now_ns)?;
    let late: Vec<(i64, i64, String, String, i64)> = conn
        .prepare_cached(
            "SELECT r.id, r.unit_id, r.period, r.due_date, r.escalation FROM review r
             WHERE r.status = 'open' AND r.escalation < 2 AND r.due_date < ?1",
        )?
        .query_map([&day], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, unit, period, due, level) in late {
        let days = crate::directives::days_late(&due, &day);
        let (to, new_level) = if days >= crate::directives::TO_OWNER_DAYS {
            (crate::directives::owner_of(conn, now_ns)?, 2)
        } else if days >= crate::directives::TO_MANAGER_DAYS && level < 1 {
            (
                crate::directives::overseer_of(conn, unit, &|_| false, now_ns)?,
                1,
            )
        } else {
            continue;
        };
        conn.execute(
            "UPDATE review SET escalation = ?2 WHERE id = ?1",
            params![id, new_level],
        )?;
        if let Some(to) = &to {
            let name = crate::org::get(conn, unit)?.name;
            conn.execute(
                "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
                 VALUES (?1, 'reminder', ?2, ?3, ?4, ?5, 'system', ?6)",
                // The title names no day count: it would freeze at the
                // count on the day it was written (#518). The due date
                // lets Tasks show the real lateness.
                params![
                    to,
                    format!("The {period} review of {name} isn't signed off"),
                    due,
                    format!("review:{id}"),
                    unit,
                    now_ns as i64
                ],
            )?;
        }
        audit::record(
            conn,
            &ctx,
            &audit::Event::ok("review.escalate")
                .node(unit)
                .record(&format!("review:{id}"))
                .after(format!("{new_level}|{to:?}").as_bytes()),
        )?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Role;
    use crate::fixture::*;
    use crate::org::NodeKind;

    // 2027-11-10 (Wednesday) 12:00 UTC.
    const WED: u64 = 1_825_848_000 * 1_000_000_000;
    const DAY: u64 = 86_400 * 1_000_000_000;

    fn at(actor: &str, now: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: now,
        }
    }

    /// Lan oversees Region North over Location 1; this month's reviews open.
    fn world() -> (Sample, i64) {
        let s = sample();
        let o = ctx(OWNER);
        let north = crate::groups::create(&s.conn, &o, NodeKind::Region, "North", None).unwrap();
        crate::groups::set_member(&s.conn, &o, s.location_1, Some(north)).unwrap();
        give(
            &s.conn,
            OWNER,
            "lan",
            Role::FinanceController,
            north,
            Mode::Oversee,
        );
        check(&s.conn, WED).unwrap();
        let id: i64 = s
            .conn
            .query_row(
                "SELECT id FROM review WHERE unit_id = ?1",
                [s.location_1],
                |r| r.get(0),
            )
            .unwrap();
        (s, id)
    }

    #[test]
    fn periods_cover_the_month_or_the_quarter() {
        assert_eq!(
            period_of("2027-11-10", Frequency::Monthly).unwrap(),
            ("2027-11".into(), "2027-11-01".into(), "2027-11-30".into())
        );
        assert_eq!(
            period_of("2027-11-10", Frequency::Quarterly).unwrap(),
            ("2027-Q4".into(), "2027-10-01".into(), "2027-12-31".into())
        );
        assert_eq!(
            period_of("2028-02-03", Frequency::Monthly).unwrap().2,
            "2028-02-29"
        );
    }

    #[test]
    fn system_checks_show_results_and_only_reviewer_items_need_a_tick() {
        let (s, id) = world();
        let r = get(&s.conn, &at("lan", WED), id).unwrap();
        assert_eq!(r.items.len(), 6);
        assert!(r.can_review);
        let drawers = &r.items[0];
        assert!(drawers.done && drawers.detail.contains("No drawer closes"));
        // Reviewer items start unticked; system items can't be ticked by hand.
        assert!(!r.items[4].done && r.items[4].kind == CheckKind::Manual);
        assert!(set_item(&s.conn, &at("lan", WED), id, 1, true, "").is_err());
        // Sign-off waits for the reviewer items.
        assert!(sign_off(&s.conn, &at("lan", WED), id).is_err());
        set_item(&s.conn, &at("lan", WED), id, 5, true, "Walked it Nov 9").unwrap();
        set_item(&s.conn, &at("lan", WED), id, 6, true, "").unwrap();
        // A location manager reads it but doesn't review it.
        assert!(get(&s.conn, &at(MANAGER, WED), id).is_ok_and(|r| !r.can_review));
        assert!(set_item(&s.conn, &at(MANAGER, WED), id, 5, false, "").is_err());
        let summary = list(&s.conn, &at("lan", WED), None).unwrap();
        assert_eq!(summary.len(), 1, "only her region's location");
        assert_eq!(summary[0].done, summary[0].total);
    }

    #[test]
    fn failing_system_checks_say_what_they_found() {
        let (s, id) = world();
        s.conn
            .execute(
                "INSERT INTO person (display_name, updated_by, updated_at_ns) VALUES ('Huy', 'x', 0)",
                [],
            )
            .unwrap();
        let person = s.conn.last_insert_rowid();
        s.conn
            .execute(
                "INSERT INTO timesheet (person_id, place_id, week_start, status, minutes,
                     overtime_minutes, needs_owner, submitted_by, submitted_at_ns)
                 VALUES (?1, ?2, '2027-11-01', 'submitted', 600, 0, 0, 'x', 0)",
                params![person, s.location_1],
            )
            .unwrap();
        let r = get(&s.conn, &at("lan", WED), id).unwrap();
        let ts = r
            .items
            .iter()
            .find(|i| i.kind == CheckKind::Timesheets)
            .unwrap();
        assert!(!ts.done);
        assert_eq!(ts.detail, "1 timesheets still waiting.");
        // Signing off keeps the failed result as found.
        set_item(&s.conn, &at("lan", WED), id, 5, true, "").unwrap();
        set_item(&s.conn, &at("lan", WED), id, 6, true, "").unwrap();
        sign_off(&s.conn, &at("lan", WED), id).unwrap();
        s.conn
            .execute("UPDATE timesheet SET status = 'approved'", [])
            .unwrap();
        let r = get(&s.conn, &at("lan", WED), id).unwrap();
        let ts = r
            .items
            .iter()
            .find(|i| i.kind == CheckKind::Timesheets)
            .unwrap();
        assert!(!ts.done, "kept as it was at sign-off");
    }

    #[test]
    fn sign_off_locks_the_review_and_is_audited() {
        let (s, id) = world();
        set_item(&s.conn, &at("lan", WED), id, 5, true, "").unwrap();
        set_item(&s.conn, &at("lan", WED), id, 6, true, "").unwrap();
        set_notes(&s.conn, &at("lan", WED), id, "All good").unwrap();
        sign_off(&s.conn, &at("lan", WED), id).unwrap();
        let r = get(&s.conn, &at("lan", WED + DAY), id).unwrap();
        assert!(r.signed && !r.can_review);
        assert_eq!(r.signed_by.as_deref(), Some("lan"));
        assert!(set_item(&s.conn, &at("lan", WED), id, 5, false, "").is_err());
        assert!(set_notes(&s.conn, &at("lan", WED), id, "x").is_err());
        let n: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action = 'review.signoff'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn a_changed_checklist_leaves_open_reviews_as_they_were() {
        let (s, id) = world();
        set_template(
            &s.conn,
            &ctx(OWNER),
            &Template {
                frequency: Frequency::Quarterly,
                checks: vec![Check {
                    kind: CheckKind::Manual,
                    label: "Fire extinguishers checked".into(),
                }],
            },
        )
        .unwrap();
        assert_eq!(get(&s.conn, &at("lan", WED), id).unwrap().items.len(), 6);
        assert!(set_template(&s.conn, &at("lan", WED), &template(&s.conn).unwrap()).is_err());
    }

    #[test]
    fn a_late_review_goes_to_the_nearest_overseer_then_the_owner() {
        let (s, _) = world();
        let tasks = |who: &str| -> i64 {
            s.conn
                .query_row(
                    "SELECT count(*) FROM task WHERE assignee = ?1 AND record LIKE 'review:%'",
                    [who],
                    |r| r.get(0),
                )
                .unwrap()
        };
        // Due Nov 30 (a Tuesday); Dec 3 is 3 days late.
        check(&s.conn, WED + 22 * DAY).unwrap();
        assert_eq!(tasks("lan"), 0);
        check(&s.conn, WED + 23 * DAY).unwrap();
        assert!(tasks("lan") >= 1);
        check(&s.conn, WED + 27 * DAY).unwrap();
        assert!(tasks(OWNER) >= 1);
        // The reminder carries the review's due date, not a frozen count (#518).
        let (title, due, path): (String, String, String) = s
            .conn
            .query_row(
                "SELECT title, due_date, record FROM task WHERE assignee = ?1 AND record LIKE 'review:%'",
                [OWNER],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(!title.contains("days late"), "{title}");
        assert_eq!(due, "2027-11-30");
        assert_eq!(
            crate::tasks::record_path(&path).as_deref(),
            Some("/oversight?tab=reviews")
        );
    }
}
