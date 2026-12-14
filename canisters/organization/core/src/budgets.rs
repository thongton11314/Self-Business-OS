//! Budgets by month (#311; decision 0035, mockup board 31).
//!
//! One budget per office or location and fiscal year, kept in versions. The
//! location manager (`budget.draft` at the location) or the owner drafts
//! amounts per revenue and expense account and month, then sends the draft for
//! approval. The owner (`budget.approve`) approves it or sends it back with a
//! note. An approved version is locked (database triggers); a change starts
//! the next version, copied from the newest one, and approving it supersedes
//! the old one. A company's budget is the sum of its units' approved budgets.
//!
//! Budgets are plans: nothing here touches the books.

use crate::access::{self, cap};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

/// Largest monthly amount on one line ($100 million), a sanity limit.
pub const MAX_CENTS: i64 = 10_000_000_000;
/// Longest note when sending back or approving.
pub const MAX_NOTE: usize = 500;
/// Cells one save may change (12 months times 400 accounts).
pub const MAX_CELLS: usize = 4_800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Draft,
    Submitted,
    Returned,
    Approved,
    Superseded,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Submitted => "submitted",
            Status::Returned => "returned",
            Status::Approved => "approved",
            Status::Superseded => "superseded",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "submitted" => Status::Submitted,
            "returned" => Status::Returned,
            "approved" => Status::Approved,
            "superseded" => Status::Superseded,
            _ => Status::Draft,
        }
    }
    /// Draft or sent back: the drafter may change it.
    pub fn editable(self) -> bool {
        matches!(self, Status::Draft | Status::Returned)
    }
}

/// One version, without its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: i64,
    pub version: u32,
    pub status: Status,
    pub note: String,
    pub updated_by: String,
    pub updated_at_ns: u64,
    pub decided_by: Option<String>,
    pub decided_at_ns: Option<u64>,
    pub money_in_cents: i64,
    pub money_out_cents: i64,
}

/// One account's amounts for the twelve months.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub account_id: i64,
    pub code: String,
    pub name: String,
    /// Revenue (money in); otherwise an expense.
    pub revenue: bool,
    pub months: Vec<i64>,
    /// The same months a year earlier, from the books.
    pub last_year: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    pub version: Version,
    pub unit_id: i64,
    pub unit_name: String,
    pub company_id: i64,
    pub year: u32,
    /// The twelve months (YYYYMM) of the fiscal year.
    pub periods: Vec<u32>,
    pub lines: Vec<Line>,
    pub can_edit: bool,
    pub can_decide: bool,
}

/// One cell to save.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub account_id: i64,
    pub period: u32,
    pub amount_cents: i64,
}

/// One unit's newest approved budget, in totals by month (a company's view).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitTotals {
    pub unit_id: i64,
    pub unit_name: String,
    /// None when the unit has no approved budget for the year.
    pub version: Option<u32>,
    /// A version waiting for the owner, if any.
    pub waiting: bool,
    pub money_in: Vec<i64>,
    pub money_out: Vec<i64>,
}

struct Unit {
    id: i64,
    name: String,
    company: i64,
    fy_start: u32,
}

fn unit(conn: &Connection, id: i64) -> CoreResult<Unit> {
    conn.query_row(
        "SELECT n.id, n.name, n.legal_entity_id, le.fiscal_year_start_month
         FROM node n JOIN legal_entity le ON le.node_id = n.legal_entity_id
         WHERE n.id = ?1 AND n.kind IN ('holding_office', 'head_office', 'location')",
        [id],
        |r| {
            Ok(Unit {
                id: r.get(0)?,
                name: r.get(1)?,
                company: r.get(2)?,
                fy_start: r.get(3)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::Invalid("pick an office or location".into()))
}

/// The twelve months (YYYYMM) of the fiscal year starting in `year`.
pub fn periods(year: u32, fy_start: u32) -> Vec<u32> {
    (0..12)
        .map(|i| {
            let m = fy_start - 1 + i;
            (year + m / 12) * 100 + m % 12 + 1
        })
        .collect()
}

fn check_year(year: u32) -> CoreResult<()> {
    if !(2000..=2100).contains(&year) {
        return Err(CoreError::Invalid(
            "pick a year between 2000 and 2100".into(),
        ));
    }
    Ok(())
}

/// Reading a unit's budget: anyone who can read its reports or draft its budget.
pub(crate) fn authorize_read(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<()> {
    if access::allows(conn, ctx, cap::BUDGET_DRAFT, unit)
        || access::allows(conn, ctx, cap::BUDGET_APPROVE, unit)
    {
        return Ok(());
    }
    crate::reports::authorize_unit(conn, ctx, unit)
}

struct Row {
    unit_id: i64,
    year: u32,
    version: Version,
    submitted_by: Option<String>,
}

fn load(conn: &Connection, id: i64) -> CoreResult<Row> {
    conn.query_row(
        "SELECT id, unit_id, year, version, status, note, updated_by, updated_at_ns,
                decided_by, decided_at_ns, submitted_by
         FROM budget WHERE id = ?1",
        [id],
        |r| {
            Ok(Row {
                unit_id: r.get(1)?,
                year: r.get(2)?,
                version: Version {
                    id: r.get(0)?,
                    version: r.get(3)?,
                    status: Status::parse(&r.get::<_, String>(4)?),
                    note: r.get(5)?,
                    updated_by: r.get(6)?,
                    updated_at_ns: r.get::<_, i64>(7)? as u64,
                    decided_by: r.get(8)?,
                    decided_at_ns: r.get::<_, Option<i64>>(9)?.map(|v| v as u64),
                    money_in_cents: 0,
                    money_out_cents: 0,
                },
                submitted_by: r.get(10)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound("budget".into()))
}

/// Money in and out of a version.
fn totals(conn: &Connection, id: i64) -> CoreResult<(i64, i64)> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(CASE WHEN a.account_type = 'revenue' THEN l.amount_cents END), 0),
                COALESCE(SUM(CASE WHEN a.account_type = 'expense' THEN l.amount_cents END), 0)
         FROM budget_line l JOIN account a ON a.id = l.account_id WHERE l.budget_id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// A unit's versions for a year, newest first, and whether the caller may draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionList {
    pub versions: Vec<Version>,
    pub can_draft: bool,
}

/// Every version of a unit's budget for a year, newest first.
pub fn versions(conn: &Connection, ctx: &Ctx, unit_id: i64, year: u32) -> CoreResult<VersionList> {
    check_year(year)?;
    let u = unit(conn, unit_id)?;
    authorize_read(conn, ctx, u.id)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM budget WHERE unit_id = ?1 AND year = ?2 ORDER BY version DESC",
        )?
        .query_map(params![u.id, year], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let versions = ids
        .into_iter()
        .map(|id| {
            let mut v = load(conn, id)?.version;
            (v.money_in_cents, v.money_out_cents) = totals(conn, id)?;
            Ok(v)
        })
        .collect::<CoreResult<Vec<_>>>()?;
    Ok(VersionList {
        versions,
        can_draft: access::allows(conn, ctx, cap::BUDGET_DRAFT, u.id),
    })
}

/// Net by account and month for a unit, from the running balances: revenue as
/// credits minus debits, expenses as debits minus credits.
fn actuals(conn: &Connection, u: &Unit, from: u32, to: u32) -> CoreResult<Vec<(i64, u32, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT b.account_id, b.period,
                CASE WHEN a.account_type = 'revenue' THEN SUM(b.credit_cents - b.debit_cents)
                     ELSE SUM(b.debit_cents - b.credit_cents) END
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id = ?1 AND b.unit_id = ?2 AND b.period BETWEEN ?3 AND ?4
           AND a.account_type IN ('revenue', 'expense')
         GROUP BY b.account_id, b.period",
    )?;
    let rows = stmt
        .query_map(params![u.company, u.id, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// A budget with its lines: every active revenue and expense account of the
/// company, with the version's amounts and last year's actuals.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Budget> {
    let row = load(conn, id)?;
    let u = unit(conn, row.unit_id)?;
    authorize_read(conn, ctx, u.id)?;
    let months = periods(row.year, u.fy_start);
    let last = periods(row.year - 1, u.fy_start);
    let mut lines: Vec<Line> = conn
        .prepare_cached(
            "SELECT id, code, name, account_type FROM account
             WHERE legal_entity_id = ?1 AND account_type IN ('revenue', 'expense')
               AND (status = 'active' OR id IN (SELECT account_id FROM budget_line WHERE budget_id = ?2))
             ORDER BY account_type DESC, code",
        )?
        .query_map(params![u.company, id], |r| {
            Ok(Line {
                account_id: r.get(0)?,
                code: r.get(1)?,
                name: r.get(2)?,
                revenue: r.get::<_, String>(3)? == "revenue",
                months: vec![0; 12],
                last_year: vec![0; 12],
            })
        })?
        .collect::<Result<_, _>>()?;
    let index = |lines: &[Line], account: i64| lines.iter().position(|l| l.account_id == account);
    let cells: Vec<(i64, u32, i64)> = conn
        .prepare_cached(
            "SELECT account_id, period, amount_cents FROM budget_line WHERE budget_id = ?1",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (account, period, cents) in cells {
        if let (Some(i), Some(m)) = (
            index(&lines, account),
            months.iter().position(|p| *p == period),
        ) {
            lines[i].months[m] = cents;
        }
    }
    for (account, period, cents) in actuals(conn, &u, last[0], last[11])? {
        if let (Some(i), Some(m)) = (
            index(&lines, account),
            last.iter().position(|p| *p == period),
        ) {
            lines[i].last_year[m] = cents;
        }
    }
    let mut version = row.version;
    (version.money_in_cents, version.money_out_cents) = totals(conn, id)?;
    let can_edit = version.status.editable() && access::allows(conn, ctx, cap::BUDGET_DRAFT, u.id);
    let can_decide =
        version.status == Status::Submitted && access::allows(conn, ctx, cap::BUDGET_APPROVE, u.id);
    Ok(Budget {
        version,
        unit_id: u.id,
        unit_name: u.name,
        company_id: u.company,
        year: row.year,
        periods: months,
        lines,
        can_edit,
        can_decide,
    })
}

/// Starts a draft for a unit and year: version 1, or the next version copied
/// from the newest one. Returns the open version if one exists.
pub fn start(conn: &Connection, ctx: &Ctx, unit_id: i64, year: u32) -> CoreResult<i64> {
    check_year(year)?;
    let u = unit(conn, unit_id)?;
    access::authorize(conn, ctx, cap::BUDGET_DRAFT, u.id)?;
    let open: Option<i64> = conn
        .query_row(
            "SELECT id FROM budget WHERE unit_id = ?1 AND year = ?2
               AND status IN ('draft', 'submitted', 'returned')",
            params![u.id, year],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = open {
        return Ok(id);
    }
    let newest: Option<(i64, u32)> = conn
        .query_row(
            "SELECT id, version FROM budget WHERE unit_id = ?1 AND year = ?2
             ORDER BY version DESC LIMIT 1",
            params![u.id, year],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let version = newest.map_or(1, |(_, v)| v + 1);
    conn.execute(
        "INSERT INTO budget (unit_id, year, version, status, created_by, created_at_ns,
                             updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, 'draft', ?4, ?5, ?4, ?5)",
        params![u.id, year, version, ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    if let Some((from, _)) = newest {
        conn.execute(
            "INSERT INTO budget_line (budget_id, account_id, period, amount_cents)
             SELECT ?1, account_id, period, amount_cents FROM budget_line WHERE budget_id = ?2",
            params![id, from],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("budget.start")
            .node(u.id)
            .record(&format!("budget:{id}")),
    )?;
    Ok(id)
}

/// The open version the caller may change.
fn editable(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<(Row, Unit)> {
    let row = load(conn, id)?;
    let u = unit(conn, row.unit_id)?;
    access::authorize(conn, ctx, cap::BUDGET_DRAFT, u.id)?;
    if !row.version.status.editable() {
        return Err(CoreError::Invalid(match row.version.status {
            Status::Submitted => {
                "this version is waiting for approval; ask the owner to send it back to change it"
                    .into()
            }
            _ => "this version is approved and locked; start a new version to change it".into(),
        }));
    }
    Ok((row, u))
}

fn touch(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    conn.execute(
        "UPDATE budget SET updated_by = ?2, updated_at_ns = ?3 WHERE id = ?1",
        params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    Ok(())
}

/// Saves amounts. A zero removes the cell.
pub fn save(conn: &Connection, ctx: &Ctx, id: i64, cells: &[Cell]) -> CoreResult<()> {
    let (row, u) = editable(conn, ctx, id)?;
    if cells.len() > MAX_CELLS {
        return Err(CoreError::Invalid(format!(
            "save at most {MAX_CELLS} amounts at a time"
        )));
    }
    let months = periods(row.year, u.fy_start);
    for c in cells {
        if !months.contains(&c.period) {
            return Err(CoreError::Invalid(format!(
                "{} isn't in this fiscal year",
                c.period
            )));
        }
        if !(0..=MAX_CENTS).contains(&c.amount_cents) {
            return Err(CoreError::Invalid(
                "amounts must be between $0 and $100,000,000 a month".into(),
            ));
        }
        let ok: bool = conn.query_row(
            "SELECT COUNT(*) FROM account WHERE id = ?1 AND legal_entity_id = ?2
               AND account_type IN ('revenue', 'expense')",
            params![c.account_id, u.company],
            |r| r.get::<_, i64>(0).map(|n| n > 0),
        )?;
        if !ok {
            return Err(CoreError::Invalid(
                "budgets take this company's revenue and expense accounts".into(),
            ));
        }
        if c.amount_cents == 0 {
            conn.execute(
                "DELETE FROM budget_line WHERE budget_id = ?1 AND account_id = ?2 AND period = ?3",
                params![id, c.account_id, c.period],
            )?;
        } else {
            conn.execute(
                "INSERT INTO budget_line (budget_id, account_id, period, amount_cents)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (budget_id, account_id, period) DO UPDATE SET amount_cents = excluded.amount_cents",
                params![id, c.account_id, c.period, c.amount_cents],
            )?;
        }
    }
    touch(conn, ctx, id)
}

/// Replaces every amount with last year's actual for the same account and
/// month, changed by `percent` (-100 to 200) and rounded to whole dollars.
/// Months or accounts with no activity, or a net below zero, become empty.
pub fn fill_from_last_year(conn: &Connection, ctx: &Ctx, id: i64, percent: i32) -> CoreResult<()> {
    let (row, u) = editable(conn, ctx, id)?;
    if !(-100..=200).contains(&percent) {
        return Err(CoreError::Invalid(
            "pick a change between -100% and 200%".into(),
        ));
    }
    let months = periods(row.year, u.fy_start);
    let last = periods(row.year - 1, u.fy_start);
    conn.execute("DELETE FROM budget_line WHERE budget_id = ?1", [id])?;
    for (account, period, cents) in actuals(conn, &u, last[0], last[11])? {
        let Some(m) = last.iter().position(|p| *p == period) else {
            continue;
        };
        // Round half up to whole dollars.
        let scaled = i128::from(cents) * i128::from(100 + percent);
        let dollars = (scaled + 5_000) / 10_000;
        let amount = (dollars * 100).min(i128::from(MAX_CENTS)) as i64;
        if amount > 0 {
            conn.execute(
                "INSERT INTO budget_line (budget_id, account_id, period, amount_cents)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, account, months[m], amount],
            )?;
        }
    }
    touch(conn, ctx, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("budget.fill")
            .node(u.id)
            .record(&format!("budget:{id}"))
            .after(format!("{percent}%").as_bytes()),
    )?;
    Ok(())
}

/// Sends a draft to the owner. The owner is emailed and sees it in Tasks.
pub fn submit(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let (row, u) = editable(conn, ctx, id)?;
    conn.execute(
        "UPDATE budget SET status = 'submitted', submitted_by = ?2, submitted_at_ns = ?3,
                updated_by = ?2, updated_at_ns = ?3
         WHERE id = ?1",
        params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("budget.submit")
            .node(u.id)
            .record(&format!("budget:{id}")),
    )?;
    if !crate::ops::is_owner(conn, ctx)? {
        crate::email::notify_owner(
            conn,
            ctx,
            "A budget is waiting for you",
            &format!(
                "The {} budget for {}, version {}, is waiting for your approval in Business OS \
                 (Plans, Budgets).",
                fiscal_label(row.year, u.fy_start),
                u.name,
                row.version.version
            ),
        )?;
    }
    Ok(())
}

/// "2027", or "2026-27" for a fiscal year that doesn't start in January.
pub fn fiscal_label(year: u32, fy_start: u32) -> String {
    if fy_start == 1 {
        year.to_string()
    } else {
        format!("{year}-{:02}", (year + 1) % 100)
    }
}

/// Approves a waiting version (superseding the one approved before it) or
/// sends it back with a note.
pub fn decide(conn: &Connection, ctx: &Ctx, id: i64, approve: bool, note: &str) -> CoreResult<()> {
    let row = load(conn, id)?;
    let u = unit(conn, row.unit_id)?;
    access::authorize(conn, ctx, cap::BUDGET_APPROVE, u.id)?;
    if row.version.status != Status::Submitted {
        return Err(CoreError::Invalid(
            "this version isn't waiting for approval".into(),
        ));
    }
    let note = note.trim();
    if note.chars().count() > MAX_NOTE {
        return Err(CoreError::Invalid(format!(
            "keep the note under {MAX_NOTE} characters"
        )));
    }
    if !approve && note.is_empty() {
        return Err(CoreError::Invalid(
            "say what to change when sending a budget back".into(),
        ));
    }
    if approve {
        conn.execute(
            "UPDATE budget SET status = 'superseded'
             WHERE unit_id = ?1 AND year = ?2 AND status = 'approved'",
            params![u.id, row.year],
        )?;
    }
    conn.execute(
        "UPDATE budget SET status = ?2, note = ?3, decided_by = ?4, decided_at_ns = ?5
         WHERE id = ?1",
        params![
            id,
            if approve {
                Status::Approved
            } else {
                Status::Returned
            }
            .key(),
            note,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if approve {
            "budget.approve"
        } else {
            "budget.return"
        })
        .node(u.id)
        .record(&format!("budget:{id}")),
    )?;
    if let Some(by) = row.submitted_by.filter(|b| *b != ctx.actor) {
        let to: Option<String> = conn
            .query_row(
                "SELECT work_email FROM person WHERE principal = ?1 AND work_email IS NOT NULL",
                [&by],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(to) = to {
            let what = if approve { "approved" } else { "sent back" };
            let mut text = format!(
                "The {} budget for {}, version {}, was {what}.",
                fiscal_label(row.year, u.fy_start),
                u.name,
                row.version.version
            );
            if !note.is_empty() {
                text.push_str(&format!(" Note: {note}"));
            }
            crate::email::enqueue(
                conn,
                ctx,
                "budget",
                &to,
                &format!("Budget {what}"),
                &text,
                None,
            )?;
        }
    }
    Ok(())
}

/// A version waiting for the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub id: i64,
    pub unit_id: i64,
    pub unit_name: String,
    pub year_label: String,
    pub version: u32,
    pub sent_at_ns: u64,
}

/// Budgets waiting for the caller's approval, oldest first.
pub fn waiting(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Waiting>> {
    let rows: Vec<(i64, i64, String, u32, u32, u32, i64)> = conn
        .prepare_cached(
            "SELECT b.id, b.unit_id, n.name, b.year, b.version, le.fiscal_year_start_month,
                    b.submitted_at_ns
             FROM budget b JOIN node n ON n.id = b.unit_id
             JOIN legal_entity le ON le.node_id = n.legal_entity_id
             WHERE b.status = 'submitted' ORDER BY b.submitted_at_ns",
        )?
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .filter(|r| access::allows(conn, ctx, cap::BUDGET_APPROVE, r.1))
        .map(|(id, unit_id, unit_name, year, version, fy, at)| Waiting {
            id,
            unit_id,
            unit_name,
            year_label: fiscal_label(year, fy),
            version,
            sent_at_ns: at as u64,
        })
        .collect())
}

/// A company's budget: each office and location's newest approved version in
/// totals by month.
pub fn company(
    conn: &Connection,
    ctx: &Ctx,
    company_id: i64,
    year: u32,
) -> CoreResult<Vec<UnitTotals>> {
    check_year(year)?;
    let fy: u32 = conn
        .query_row(
            "SELECT fiscal_year_start_month FROM legal_entity WHERE node_id = ?1",
            [company_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::Invalid("pick a company".into()))?;
    if !access::allows(conn, ctx, cap::LEDGER_READ, company_id)
        && !access::allows(conn, ctx, cap::BUDGET_APPROVE, company_id)
    {
        return Err(CoreError::Denied(
            "you can't see this company's budgets".into(),
        ));
    }
    let months = periods(year, fy);
    let units: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT id, name FROM node WHERE legal_entity_id = ?1 AND status = 'active'
               AND kind IN ('holding_office', 'head_office', 'location') ORDER BY kind, name",
        )?
        .query_map([company_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (unit_id, unit_name) in units {
        let approved: Option<(i64, u32)> = conn
            .query_row(
                "SELECT id, version FROM budget WHERE unit_id = ?1 AND year = ?2 AND status = 'approved'",
                params![unit_id, year],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let waiting: bool = conn.query_row(
            "SELECT COUNT(*) FROM budget WHERE unit_id = ?1 AND year = ?2 AND status = 'submitted'",
            params![unit_id, year],
            |r| r.get::<_, i64>(0).map(|n| n > 0),
        )?;
        let mut money_in = vec![0; 12];
        let mut money_out = vec![0; 12];
        if let Some((id, _)) = approved {
            let cells: Vec<(u32, bool, i64)> = conn
                .prepare_cached(
                    "SELECT l.period, a.account_type = 'revenue', SUM(l.amount_cents)
                     FROM budget_line l JOIN account a ON a.id = l.account_id
                     WHERE l.budget_id = ?1 GROUP BY l.period, a.account_type",
                )?
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?;
            for (period, revenue, cents) in cells {
                if let Some(m) = months.iter().position(|p| *p == period) {
                    if revenue {
                        money_in[m] += cents;
                    } else {
                        money_out[m] += cents;
                    }
                }
            }
        }
        out.push(UnitTotals {
            unit_id,
            unit_name,
            version: approved.map(|(_, v)| v),
            waiting,
            money_in,
            money_out,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, ACCOUNTANT, CPA, MANAGER, OWNER, STAFF};

    fn account(c: &Connection, company: i64, kind: &str) -> i64 {
        c.query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = ?2
             ORDER BY code LIMIT 1",
            params![company, kind],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn fiscal_months() {
        assert_eq!(periods(2027, 1)[0], 202701);
        assert_eq!(periods(2027, 1)[11], 202712);
        assert_eq!(periods(2026, 7)[0], 202607);
        assert_eq!(periods(2026, 7)[6], 202701);
        assert_eq!(fiscal_label(2026, 7), "2026-27");
    }

    #[test]
    fn draft_submit_approve_and_lock() {
        let s = sample();
        let c = &s.conn;
        let sales = account(c, s.company_a, "revenue");
        let rent = account(c, s.company_a, "expense");
        // The manager drafts their location; not someone else's.
        let id = start(c, &ctx(MANAGER), s.location_1, 2027).unwrap();
        assert!(matches!(
            start(c, &ctx(MANAGER), s.location_2, 2027),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            start(c, &ctx(STAFF), s.location_1, 2027),
            Err(CoreError::Denied(_))
        ));
        // Starting again returns the open draft.
        assert_eq!(start(c, &ctx(MANAGER), s.location_1, 2027).unwrap(), id);
        save(
            c,
            &ctx(MANAGER),
            id,
            &[
                Cell {
                    account_id: sales,
                    period: 202701,
                    amount_cents: 3_800_000,
                },
                Cell {
                    account_id: rent,
                    period: 202701,
                    amount_cents: 950_000,
                },
            ],
        )
        .unwrap();
        // Out of year, negative, or another company's account: refused.
        let other = account(c, s.company_b, "revenue");
        for bad in [
            Cell {
                account_id: sales,
                period: 202801,
                amount_cents: 1,
            },
            Cell {
                account_id: sales,
                period: 202702,
                amount_cents: -1,
            },
            Cell {
                account_id: other,
                period: 202702,
                amount_cents: 1,
            },
        ] {
            assert!(matches!(
                save(c, &ctx(MANAGER), id, &[bad]),
                Err(CoreError::Invalid(_))
            ));
        }
        let b = get(c, &ctx(MANAGER), id).unwrap();
        assert!(b.can_edit && !b.can_decide);
        assert_eq!(b.version.money_in_cents, 3_800_000);
        assert_eq!(b.version.money_out_cents, 950_000);
        assert_eq!(
            b.lines
                .iter()
                .find(|l| l.account_id == sales)
                .unwrap()
                .months[0],
            3_800_000
        );

        submit(c, &ctx(MANAGER), id).unwrap();
        // Waiting: the manager can't change it; only the owner decides.
        assert!(save(
            c,
            &ctx(MANAGER),
            id,
            &[Cell {
                account_id: sales,
                period: 202701,
                amount_cents: 1
            }]
        )
        .is_err());
        assert!(matches!(
            decide(c, &ctx(MANAGER), id, true, ""),
            Err(CoreError::Denied(_))
        ));
        assert_eq!(waiting(c, &ctx(OWNER)).unwrap().len(), 1);
        assert!(waiting(c, &ctx(MANAGER)).unwrap().is_empty());
        // Sending back needs a note, and reopens it for the manager.
        assert!(decide(c, &ctx(OWNER), id, false, " ").is_err());
        decide(c, &ctx(OWNER), id, false, "Supplies look low").unwrap();
        assert_eq!(
            get(c, &ctx(MANAGER), id).unwrap().version.status,
            Status::Returned
        );
        save(
            c,
            &ctx(MANAGER),
            id,
            &[Cell {
                account_id: rent,
                period: 202702,
                amount_cents: 950_000,
            }],
        )
        .unwrap();
        submit(c, &ctx(MANAGER), id).unwrap();
        decide(c, &ctx(OWNER), id, true, "").unwrap();

        // Approved: locked, even directly in the database.
        assert!(save(
            c,
            &ctx(OWNER),
            id,
            &[Cell {
                account_id: rent,
                period: 202703,
                amount_cents: 1
            }]
        )
        .is_err());
        assert!(c
            .execute("DELETE FROM budget_line WHERE budget_id = ?1", [id])
            .is_err());
        // A change starts version 2 from version 1; approving it supersedes 1.
        let v2 = start(c, &ctx(MANAGER), s.location_1, 2027).unwrap();
        assert_ne!(v2, id);
        let b2 = get(c, &ctx(MANAGER), v2).unwrap();
        assert_eq!(b2.version.version, 2);
        assert_eq!(b2.version.money_out_cents, 1_900_000);
        submit(c, &ctx(MANAGER), v2).unwrap();
        decide(c, &ctx(OWNER), v2, true, "").unwrap();
        let vs = versions(c, &ctx(MANAGER), s.location_1, 2027).unwrap();
        assert!(vs.can_draft);
        assert!(
            !versions(c, &ctx(CPA), s.location_1, 2027)
                .unwrap()
                .can_draft
        );
        assert_eq!(
            vs.versions.iter().map(|v| v.status).collect::<Vec<_>>(),
            [Status::Approved, Status::Superseded]
        );

        // The company view sums approved versions; readers of the books see it.
        let co = company(c, &ctx(CPA), s.company_a, 2027).unwrap();
        let l1 = co.iter().find(|u| u.unit_id == s.location_1).unwrap();
        assert_eq!(
            (l1.version, l1.money_in[0], l1.money_out[1]),
            (Some(2), 3_800_000, 950_000)
        );
        assert!(co
            .iter()
            .find(|u| u.unit_id == s.location_2)
            .unwrap()
            .version
            .is_none());
        assert!(matches!(
            company(c, &ctx(MANAGER), s.company_a, 2027),
            Err(CoreError::Denied(_))
        ));
        // Staff can't read budgets.
        assert!(get(c, &ctx(STAFF), id).is_err());
        assert!(get(c, &ctx(ACCOUNTANT), id).is_ok());
        let events: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action IN ('budget.submit', 'budget.approve', 'budget.return')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(events, 6);
    }

    #[test]
    fn fill_from_last_year_rounds_to_dollars() {
        let s = sample();
        let c = &s.conn;
        let sales = account(c, s.company_a, "revenue");
        let rent = account(c, s.company_a, "expense");
        for (account, period, debit, credit) in [
            (sales, 202601, 0, 1_000_050),
            (sales, 202602, 10_000, 510_000),
            (rent, 202601, 300_000, 0),
            (rent, 202603, 0, 50_000),
        ] {
            c.execute(
                "INSERT INTO balance (legal_entity_id, unit_id, account_id, period, debit_cents, credit_cents)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![s.company_a, s.location_1, account, period, debit, credit],
            )
            .unwrap();
        }
        let id = start(c, &ctx(MANAGER), s.location_1, 2027).unwrap();
        fill_from_last_year(c, &ctx(MANAGER), id, 3).unwrap();
        let b = get(c, &ctx(MANAGER), id).unwrap();
        let line = |a| b.lines.iter().find(|l| l.account_id == a).unwrap().clone();
        // $10,000.50 × 1.03 = $10,300.515 → $10,301; $5,000 × 1.03 = $5,150.
        assert_eq!(line(sales).months[..2], [1_030_100, 515_000]);
        assert_eq!(line(sales).last_year[..2], [1_000_050, 500_000]);
        // $3,000 rent; a net credit on an expense stays empty.
        assert_eq!(line(rent).months[..3], [309_000, 0, 0]);
        assert!(fill_from_last_year(c, &ctx(MANAGER), id, 300).is_err());
    }
}
