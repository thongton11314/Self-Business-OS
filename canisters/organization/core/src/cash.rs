//! Cash drawers (#92; decision 0014 "Cash sales", design doc module 7, mockup
//! board 20).
//!
//! Each location has one drawer with a float. Paid-outs come out of it during the
//! day, each with a receipt photo, and post as expenses. At close a manager counts
//! the drawer blind: the expected amount (float plus cash sales, less cash refunds
//! and paid-outs, as the point of sale has them at that moment) is shown only
//! after the count is in. Up to $10 off posts to cash over and short; more waits
//! for the owner, who gets a task. What is over the float is bagged for the bank
//! and moved to deposits in transit; the bag is matched when it shows in the bank
//! inbox (#89), and a bag not matched within 2 days gives the closer a reminder.
//!
//! Journals here are posted by the system for the person (source `cash_drawer`):
//! the controls are the blind count, the receipt on every paid-out and the
//! owner's review over $10. Business OS never moves money.

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, files, invoices, localtime, org, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Over or short up to this posts by itself ($10); more waits for the owner.
pub const ALLOWANCE_CENTS: i64 = 1_000;
/// Most a drawer's float can be ($5,000).
pub const MAX_FLOAT_CENTS: i64 = 500_000;
/// Most one paid-out can be ($1,000).
pub const MAX_PAID_OUT_CENTS: i64 = 100_000;
/// Most a count can be ($100,000).
pub const MAX_COUNT_CENTS: i64 = 10_000_000;
/// A bag not matched in the bank this long after close gets a reminder.
pub const BAG_REMINDER_NS: u64 = 2 * 24 * 3_600 * 1_000_000_000;
/// Days before a bank line a bag can have been closed and still match it.
pub const BAG_WINDOW_DAYS: i64 = 7;
const SOURCE: &str = "cash_drawer";
const CASH_DRAWERS: &str = "1050";
const DEPOSITS_IN_TRANSIT: &str = "1090";
const OVER_SHORT: &str = "6950";
const MAX_TEXT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawer {
    pub id: i64,
    pub unit_id: i64,
    pub unit_name: String,
    pub name: String,
    pub float_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawerInput {
    pub id: Option<i64>,
    pub unit_id: i64,
    pub name: String,
    pub float_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaidOutInput {
    pub drawer_id: i64,
    pub amount_cents: i64,
    pub description: String,
    pub account_id: i64,
    pub receipt_file_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaidOut {
    pub id: i64,
    pub amount_cents: i64,
    pub description: String,
    pub account_id: i64,
    pub receipt_file_id: i64,
    pub journal_id: i64,
    pub created_by: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Closed,
    Review,
    Reopened,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Closed => "closed",
            Status::Review => "review",
            Status::Reopened => "reopened",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "review" => Status::Review,
            "reopened" => Status::Reopened,
            _ => Status::Closed,
        }
    }
}

/// A drawer's close, with what was expected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Close {
    pub id: i64,
    pub drawer_id: i64,
    pub unit_id: i64,
    pub unit_name: String,
    pub day: String,
    pub float_cents: i64,
    pub cash_sales_cents: i64,
    pub cash_refunds_cents: i64,
    pub paid_out_cents: i64,
    pub expected_cents: i64,
    pub counted_cents: i64,
    /// Counted less expected: over when positive, short when negative.
    pub difference_cents: i64,
    pub note: Option<String>,
    pub status: Status,
    pub closed_by: String,
    pub reviewed_by: Option<String>,
    pub review_note: Option<String>,
    pub bag: Option<Bag>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bag {
    pub id: i64,
    pub amount_cents: i64,
    /// Matched to a bank line.
    pub deposited: bool,
    pub cancelled: bool,
}

/// A drawer's business day: its paid-outs and, once counted, its close. Before
/// the count nothing here gives the expected amount away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    pub drawer: Drawer,
    pub day: String,
    pub paid_outs: Vec<PaidOut>,
    pub close: Option<Close>,
    /// The caller may close this day (it is today or yesterday and not closed).
    pub can_close: bool,
}

// ---- helpers ----

fn allowed_here(conn: &Connection, ctx: &Ctx, c: access::Cap, unit: i64) -> CoreResult<bool> {
    if access::allows(conn, ctx, c, unit) {
        return Ok(true);
    }
    let entity: Option<Option<i64>> = conn
        .query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1",
            [unit],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(Some(e)) = entity {
        if access::allows(conn, ctx, c, e) {
            return Ok(true);
        }
    }
    Ok(org::root(conn)?.is_some_and(|r| access::allows(conn, ctx, c, r)))
}

fn require(conn: &Connection, ctx: &Ctx, c: access::Cap, unit: i64) -> CoreResult<()> {
    if allowed_here(conn, ctx, c, unit)? {
        Ok(())
    } else {
        Err(CoreError::Denied(format!("{} at node {unit}", c.key)))
    }
}

fn may_see(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    Ok(allowed_here(conn, ctx, cap::CASH_OPERATE, unit)?
        || allowed_here(conn, ctx, cap::CASH_REVIEW, unit)?)
}

/// The place, its company and its time zone, for a location.
fn place(conn: &Connection, unit: i64) -> CoreResult<(String, i64, String)> {
    let row: Option<(String, Option<i64>, String, String)> = conn
        .query_row(
            "SELECT name, legal_entity_id, time_zone, kind FROM node WHERE id = ?1",
            [unit],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    match row {
        Some((name, Some(entity), tz, kind)) if kind != "legal_entity" => Ok((name, entity, tz)),
        _ => Err(CoreError::NotFound(format!("location {unit}"))),
    }
}

fn drawer_row(conn: &Connection, id: i64) -> CoreResult<Drawer> {
    conn.query_row(
        "SELECT d.id, d.unit_id, n.name, d.name, d.float_cents FROM cash_drawer d
         JOIN node n ON n.id = d.unit_id WHERE d.id = ?1 AND d.archived = 0",
        [id],
        |r| {
            Ok(Drawer {
                id: r.get(0)?,
                unit_id: r.get(1)?,
                unit_name: r.get(2)?,
                name: r.get(3)?,
                float_cents: r.get(4)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("cash drawer {id}")))
}

fn clean_text(t: &str, what: &str, required: bool) -> CoreResult<Option<String>> {
    let t = t.trim();
    if t.is_empty() {
        return if required {
            Err(CoreError::Invalid(format!("{what} is required")))
        } else {
            Ok(None)
        };
    }
    if t.chars().count() > MAX_TEXT || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} is one line of up to {MAX_TEXT} characters"
        )));
    }
    Ok(Some(t.to_string()))
}

fn today(ctx: &Ctx, tz: &str) -> String {
    localtime::local_date(ctx.now_ns, tz)
}

fn line(account: i64, unit: i64, cents: i64, debit: bool, memo: &str) -> LineInput {
    LineInput {
        account_id: account,
        unit_id: unit,
        debit_cents: if debit { cents } else { 0 },
        credit_cents: if debit { 0 } else { cents },
        memo: memo.to_string(),
        business_line_id: None,
        program_id: None,
    }
}

/// Posts debit `dr` / credit `cr` for `cents` at the location.
#[allow(clippy::too_many_arguments)]
fn post_pair(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    unit: i64,
    date: &str,
    dr: i64,
    cr: i64,
    cents: i64,
    memo: &str,
) -> CoreResult<i64> {
    ledger::post_system_journal(
        conn,
        &Ctx::system(ctx.now_ns),
        &JournalInput {
            legal_entity_id: entity,
            entry_date: date.to_string(),
            memo: memo.to_string(),
            lines: vec![
                line(dr, unit, cents, true, memo),
                line(cr, unit, cents, false, memo),
            ],
            submit: true,
        },
        SOURCE,
    )
}

/// Posts the mirror of a journal (debits and credits swapped) on `date`.
fn post_opposite(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    journal: i64,
    date: &str,
    memo: &str,
) -> CoreResult<i64> {
    let mut stmt = conn.prepare_cached(
        "SELECT account_id, unit_id, debit_cents, credit_cents FROM journal_line
         WHERE journal_id = ?1 ORDER BY id",
    )?;
    let lines = stmt
        .query_map([journal], |r| {
            Ok(LineInput {
                account_id: r.get(0)?,
                unit_id: r.get(1)?,
                debit_cents: r.get(3)?,
                credit_cents: r.get(2)?,
                memo: memo.to_string(),
                business_line_id: None,
                program_id: None,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    ledger::post_system_journal(
        conn,
        &Ctx::system(ctx.now_ns),
        &JournalInput {
            legal_entity_id: entity,
            entry_date: date.to_string(),
            memo: memo.to_string(),
            lines,
            submit: true,
        },
        SOURCE,
    )
}

fn money(c: i64) -> String {
    invoices::money(c)
}

// ---- drawers ----

/// The drawers at a location (or every location the caller may see).
pub fn drawers(conn: &Connection, ctx: &Ctx, unit: Option<i64>) -> CoreResult<Vec<Drawer>> {
    if let Some(u) = unit {
        if !may_see(conn, ctx, u)? {
            return Err(CoreError::Denied(format!("cash.operate at node {u}")));
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT d.id FROM cash_drawer d JOIN node n ON n.id = d.unit_id
         WHERE d.archived = 0 AND (?1 IS NULL OR d.unit_id = ?1) ORDER BY lower(n.name), d.id",
    )?;
    let ids = stmt
        .query_map([unit], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        let d = drawer_row(conn, id)?;
        if may_see(conn, ctx, d.unit_id)? {
            out.push(d);
        }
    }
    Ok(out)
}

/// Adds a location's drawer or changes its name and float. A location has one.
pub fn save_drawer(conn: &Connection, ctx: &Ctx, input: &DrawerInput) -> CoreResult<i64> {
    require(conn, ctx, cap::CASH_OPERATE, input.unit_id)?;
    place(conn, input.unit_id)?;
    let name = clean_text(&input.name, "a name", true)?.unwrap_or_default();
    if !(0..=MAX_FLOAT_CENTS).contains(&input.float_cents) {
        return Err(CoreError::Invalid(format!(
            "the float is $0 to {}",
            money(MAX_FLOAT_CENTS)
        )));
    }
    let id = match input.id {
        None => {
            let exists: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM cash_drawer WHERE unit_id = ?1 AND archived = 0)",
                [input.unit_id],
                |r| r.get(0),
            )?;
            if exists {
                return Err(CoreError::Invalid(
                    "this location already has a cash drawer".into(),
                ));
            }
            conn.execute(
                "INSERT INTO cash_drawer (unit_id, name, float_cents, created_by, created_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    input.unit_id,
                    &name,
                    input.float_cents,
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            let d = drawer_row(conn, id)?;
            if d.unit_id != input.unit_id {
                return Err(CoreError::Invalid("a drawer stays at its location".into()));
            }
            // The float is cash the business owns: whoever runs the drawer
            // doesn't change it alone, or the difference could leave unseen (#199).
            if d.float_cents != input.float_cents {
                if !allowed_here(conn, ctx, cap::CASH_REVIEW, d.unit_id)? {
                    return Err(CoreError::Denied(
                        "the owner changes a drawer's float".into(),
                    ));
                }
                crate::email::notify_owner(
                    conn,
                    ctx,
                    "A cash drawer's float changed",
                    &format!(
                        "{} changed the float of {} from {} to {}.",
                        ctx.actor,
                        d.name,
                        money(d.float_cents),
                        money(input.float_cents)
                    ),
                )?;
            }
            conn.execute(
                "UPDATE cash_drawer SET name = ?2, float_cents = ?3 WHERE id = ?1",
                rusqlite::params![id, &name, input.float_cents],
            )?;
            id
        }
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("cash.drawer.save")
            .node(input.unit_id)
            .record(&format!("cash_drawer:{id}"))
            .after(format!("float={}", input.float_cents).as_bytes()),
    )?;
    Ok(id)
}

fn open_close(conn: &Connection, drawer: i64, day: &str) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM cash_close WHERE drawer_id = ?1 AND business_day = ?2
               AND status != 'reopened'",
            rusqlite::params![drawer, day],
            |r| r.get(0),
        )
        .optional()?)
}

// ---- paid-outs ----

/// Takes cash out of the drawer today for a business expense, with its receipt
/// photo (the caller's own upload). Posts the expense at the location.
pub fn add_paid_out(conn: &Connection, ctx: &Ctx, input: &PaidOutInput) -> CoreResult<i64> {
    let d = drawer_row(conn, input.drawer_id)?;
    require(conn, ctx, cap::CASH_OPERATE, d.unit_id)?;
    let (_, entity, tz) = place(conn, d.unit_id)?;
    let day = today(ctx, &tz);
    if open_close(conn, d.id, &day)?.is_some() {
        return Err(CoreError::Invalid(
            "today's drawer is closed; reopen it to add a paid-out".into(),
        ));
    }
    if !(1..=MAX_PAID_OUT_CENTS).contains(&input.amount_cents) {
        return Err(CoreError::Invalid(format!(
            "a paid-out is $0.01 to {}",
            money(MAX_PAID_OUT_CENTS)
        )));
    }
    let description = clean_text(&input.description, "a description", true)?.unwrap_or_default();
    let ok: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM account WHERE id = ?1 AND legal_entity_id = ?2
             AND account_type = 'expense' AND status = 'active')",
        rusqlite::params![input.account_id, entity],
        |r| r.get(0),
    )?;
    if !ok {
        return Err(CoreError::Invalid(
            "pick an expense account of this company".into(),
        ));
    }
    // Within the person's expense limit, like a petty cash purchase, and one
    // receipt per paid-out (#199).
    if let Some(limit) = crate::petty_cash::purchase_limit(conn, ctx, entity, d.unit_id)? {
        if input.amount_cents > limit {
            return Err(CoreError::Invalid(format!(
                "over your expense limit of {}; ask someone with a higher limit",
                money(limit)
            )));
        }
    }
    if files::used_as_receipt(conn, input.receipt_file_id)? {
        return Err(CoreError::Invalid(
            "that receipt is already on another expense".into(),
        ));
    }
    let f = files::get(conn, input.receipt_file_id)?;
    if f.owner != ctx.actor {
        return Err(CoreError::Denied("attach a receipt you uploaded".into()));
    }
    if !f.stored {
        return Err(CoreError::Invalid(
            "that receipt hasn't finished uploading".into(),
        ));
    }
    let cash = ledger::account_id_by_code(conn, entity, CASH_DRAWERS)?;
    let journal = post_pair(
        conn,
        ctx,
        entity,
        d.unit_id,
        &day,
        input.account_id,
        cash,
        input.amount_cents,
        &format!("Paid out of {}: {description}", d.name),
    )?;
    conn.execute(
        "INSERT INTO cash_paid_out (drawer_id, business_day, amount_cents, description, account_id,
             receipt_file_id, journal_id, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            d.id,
            &day,
            input.amount_cents,
            &description,
            input.account_id,
            input.receipt_file_id,
            journal,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("cash.paid_out")
            .node(d.unit_id)
            .record(&format!("cash_paid_out:{id}"))
            .after(format!("amount={}", input.amount_cents).as_bytes()),
    )?;
    Ok(id)
}

fn paid_outs(conn: &Connection, drawer: i64, day: &str) -> CoreResult<Vec<PaidOut>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, amount_cents, description, account_id, receipt_file_id, journal_id, created_by
         FROM cash_paid_out WHERE drawer_id = ?1 AND business_day = ?2 ORDER BY id",
    )?;
    let rows = stmt.query_map(rusqlite::params![drawer, day], |r| {
        Ok(PaidOut {
            id: r.get(0)?,
            amount_cents: r.get(1)?,
            description: r.get(2)?,
            account_id: r.get(3)?,
            receipt_file_id: r.get(4)?,
            journal_id: r.get(5)?,
            created_by: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---- closing ----

fn close_row(conn: &Connection, id: i64) -> CoreResult<Close> {
    let mut c = conn
        .query_row(
            "SELECT c.id, c.drawer_id, d.unit_id, n.name, c.business_day, c.float_cents,
                    c.cash_sales_cents, c.cash_refunds_cents, c.paid_out_cents, c.expected_cents,
                    c.counted_cents, c.note, c.status, c.closed_by, c.reviewed_by, c.review_note
             FROM cash_close c JOIN cash_drawer d ON d.id = c.drawer_id
             JOIN node n ON n.id = d.unit_id WHERE c.id = ?1",
            [id],
            |r| {
                let expected: i64 = r.get(9)?;
                let counted: i64 = r.get(10)?;
                Ok(Close {
                    id: r.get(0)?,
                    drawer_id: r.get(1)?,
                    unit_id: r.get(2)?,
                    unit_name: r.get(3)?,
                    day: r.get(4)?,
                    float_cents: r.get(5)?,
                    cash_sales_cents: r.get(6)?,
                    cash_refunds_cents: r.get(7)?,
                    paid_out_cents: r.get(8)?,
                    expected_cents: expected,
                    counted_cents: counted,
                    difference_cents: counted - expected,
                    note: r.get(11)?,
                    status: Status::from_key(&r.get::<_, String>(12)?),
                    closed_by: r.get(13)?,
                    reviewed_by: r.get(14)?,
                    review_note: r.get(15)?,
                    bag: None,
                })
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("cash close {id}")))?;
    c.bag = conn
        .query_row(
            "SELECT b.id, b.amount_cents, b.cancelled,
                    EXISTS (SELECT 1 FROM bank_match m WHERE m.kind = 'cash_bag' AND m.ref_id = b.id)
             FROM cash_bag b WHERE b.close_id = ?1",
            [id],
            |r| {
                Ok(Bag {
                    id: r.get(0)?,
                    amount_cents: r.get(1)?,
                    cancelled: r.get::<_, i64>(2)? == 1,
                    deposited: r.get(3)?,
                })
            },
        )
        .optional()?;
    Ok(c)
}

/// A drawer's day. `day` defaults to today at the location.
pub fn day(conn: &Connection, ctx: &Ctx, drawer_id: i64, day: Option<&str>) -> CoreResult<Day> {
    let d = drawer_row(conn, drawer_id)?;
    if !may_see(conn, ctx, d.unit_id)? {
        return Err(CoreError::Denied(format!(
            "cash.operate at node {}",
            d.unit_id
        )));
    }
    let (_, _, tz) = place(conn, d.unit_id)?;
    let today = today(ctx, &tz);
    let day = match day.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            localtime::day_number(s)
                .ok_or_else(|| CoreError::Invalid("the day must be YYYY-MM-DD".into()))?;
            s.to_string()
        }
        None => today.clone(),
    };
    let close = match open_close(conn, d.id, &day)? {
        Some(id) => Some(close_row(conn, id)?),
        None => None,
    };
    let can_close = close.is_none()
        && closable(&today, &day)
        && allowed_here(conn, ctx, cap::CASH_OPERATE, d.unit_id)?;
    Ok(Day {
        paid_outs: paid_outs(conn, d.id, &day)?,
        drawer: d,
        day,
        close,
        can_close,
    })
}

/// A day can be closed on the day or the next (a close after midnight).
fn closable(today: &str, day: &str) -> bool {
    day == today || localtime::add_days(day, 1).as_deref() == Some(today)
}

fn cash_sales(conn: &Connection, unit: i64, day: &str) -> CoreResult<(i64, i64)> {
    Ok(conn.query_row(
        "SELECT coalesce(sum(CASE WHEN bucket = 'cash' THEN amount_cents END), 0),
                coalesce(sum(CASE WHEN bucket = 'refunds_cash' THEN amount_cents END), 0)
         FROM pos_entry WHERE unit_id = ?1 AND for_day = ?2",
        rusqlite::params![unit, day],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

/// People who review a close over the allowance: the owners, never the closer.
pub(crate) fn owners(conn: &Connection, now_ns: u64, except: &str) -> CoreResult<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT principal FROM access_grant
         WHERE role = 'owner' AND revoked_at_ns IS NULL AND valid_from_ns <= ?1
           AND (valid_to_ns IS NULL OR valid_to_ns > ?1) AND principal != ?2
         ORDER BY principal",
    )?;
    let rows = stmt.query_map(rusqlite::params![now_ns as i64, except], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn post_over_short(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    c: &Close,
    memo: &str,
) -> CoreResult<Option<i64>> {
    let diff = c.difference_cents;
    if diff == 0 {
        return Ok(None);
    }
    let cash = ledger::account_id_by_code(conn, entity, CASH_DRAWERS)?;
    let os = ledger::account_id_by_code(conn, entity, OVER_SHORT)?;
    let (dr, cr) = if diff > 0 { (cash, os) } else { (os, cash) };
    Ok(Some(post_pair(
        conn,
        ctx,
        entity,
        c.unit_id,
        &c.day,
        dr,
        cr,
        diff.abs(),
        memo,
    )?))
}

/// Closes a drawer's day with the blind count. Returns the close, now with what
/// was expected. Up to $10 off posts to cash over and short; more needs a note
/// and waits for the owner.
pub fn close(
    conn: &Connection,
    ctx: &Ctx,
    drawer_id: i64,
    day: &str,
    counted_cents: i64,
    note: &str,
) -> CoreResult<Close> {
    let d = drawer_row(conn, drawer_id)?;
    require(conn, ctx, cap::CASH_OPERATE, d.unit_id)?;
    let (place_name, entity, tz) = place(conn, d.unit_id)?;
    localtime::day_number(day)
        .ok_or_else(|| CoreError::Invalid("the day must be YYYY-MM-DD".into()))?;
    if !closable(&today(ctx, &tz), day) {
        return Err(CoreError::Invalid(
            "a drawer closes on its day or the morning after".into(),
        ));
    }
    if open_close(conn, d.id, day)?.is_some() {
        return Err(CoreError::Invalid(
            "this drawer is already closed for that day".into(),
        ));
    }
    if !(0..=MAX_COUNT_CENTS).contains(&counted_cents) {
        return Err(CoreError::Invalid(format!(
            "the count is $0 to {}",
            money(MAX_COUNT_CENTS)
        )));
    }
    let note = clean_text(note, "a note", false)?;
    let (sales, refunds) = cash_sales(conn, d.unit_id, day)?;
    let paid: i64 = paid_outs(conn, d.id, day)?
        .iter()
        .map(|p| p.amount_cents)
        .sum();
    let expected = d.float_cents + sales - refunds - paid;
    let diff = counted_cents - expected;
    let review = diff.abs() > ALLOWANCE_CENTS;
    if review && note.is_none() {
        return Err(CoreError::Invalid(format!(
            "the drawer is {} {}: add a note for the owner",
            money(diff.abs()),
            if diff < 0 { "short" } else { "over" }
        )));
    }
    let status = if review {
        Status::Review
    } else {
        Status::Closed
    };
    conn.execute(
        "INSERT INTO cash_close (drawer_id, business_day, float_cents, cash_sales_cents,
             cash_refunds_cents, paid_out_cents, expected_cents, counted_cents, note, status,
             closed_by, closed_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        rusqlite::params![
            d.id,
            day,
            d.float_cents,
            sales,
            refunds,
            paid,
            expected,
            counted_cents,
            &note,
            status.key(),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let c = close_row(conn, id)?;
    if !review {
        if let Some(j) = post_over_short(
            conn,
            ctx,
            entity,
            &c,
            &format!("Cash over and short, {} {day}", d.name),
        )? {
            conn.execute(
                "UPDATE cash_close SET over_short_journal_id = ?2 WHERE id = ?1",
                rusqlite::params![id, j],
            )?;
        }
    }
    let bag = counted_cents - d.float_cents;
    if bag > 0 {
        let transit = ledger::account_id_by_code(conn, entity, DEPOSITS_IN_TRANSIT)?;
        let cash = ledger::account_id_by_code(conn, entity, CASH_DRAWERS)?;
        let j = post_pair(
            conn,
            ctx,
            entity,
            d.unit_id,
            day,
            transit,
            cash,
            bag,
            &format!("Cash deposit bag, {} {day}", d.name),
        )?;
        conn.execute(
            "INSERT INTO cash_bag (close_id, amount_cents, journal_id, created_at_ns)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![id, bag, j, ctx.now_ns as i64],
        )?;
    }
    if review {
        let title = format!(
            "Cash drawer at {place_name} was {} {} on {day}: review it",
            money(diff.abs()),
            if diff < 0 { "short" } else { "over" }
        );
        for who in owners(conn, ctx.now_ns, &ctx.actor)? {
            tasks::assign(
                conn,
                ctx,
                &who,
                &title,
                &format!("cash_close:{id}"),
                Some(d.unit_id),
                Some(&today(ctx, &tz)),
            )?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("cash.close")
            .node(d.unit_id)
            .record(&format!("cash_close:{id}"))
            .after(
                format!(
                    "counted={counted_cents} expected={expected} status={}",
                    status.key()
                )
                .as_bytes(),
            ),
    )?;
    close_row(conn, id)
}

/// Closes waiting for the caller's review: more than $10 off, at places where
/// they hold `cash.review`, never their own.
pub fn to_review(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Close>> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.id, d.unit_id FROM cash_close c JOIN cash_drawer d ON d.id = c.drawer_id
         WHERE c.status = 'review' AND c.closed_by != ?1 ORDER BY c.closed_at_ns",
    )?;
    let rows = stmt
        .query_map([&ctx.actor], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (id, unit) in rows {
        if allowed_here(conn, ctx, cap::CASH_REVIEW, unit)? {
            out.push(close_row(conn, id)?);
        }
    }
    Ok(out)
}

/// The owner accepts a close that was more than $10 off: posts it to cash over
/// and short with their note. Never one's own close.
pub fn review(conn: &Connection, ctx: &Ctx, close_id: i64, note: &str) -> CoreResult<Close> {
    let c = close_row(conn, close_id)?;
    require(conn, ctx, cap::CASH_REVIEW, c.unit_id)?;
    if c.closed_by == ctx.actor {
        return Err(CoreError::Denied(
            "someone else reviews a close you counted".into(),
        ));
    }
    if c.status != Status::Review {
        return Err(CoreError::Invalid(
            "this close isn't waiting for review".into(),
        ));
    }
    let note = clean_text(note, "a note", false)?;
    let (_, entity, _) = place(conn, c.unit_id)?;
    let j = post_over_short(
        conn,
        ctx,
        entity,
        &c,
        &format!("Cash over and short, {} {} (reviewed)", c.unit_name, c.day),
    )?;
    conn.execute(
        "UPDATE cash_close SET status = 'closed', over_short_journal_id = ?2, reviewed_by = ?3,
             reviewed_at_ns = ?4, review_note = ?5 WHERE id = ?1",
        rusqlite::params![close_id, j, &ctx.actor, ctx.now_ns as i64, &note],
    )?;
    tasks::finish_record(conn, ctx, &format!("cash_close:{close_id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("cash.review")
            .node(c.unit_id)
            .record(&format!("cash_close:{close_id}")),
    )?;
    close_row(conn, close_id)
}

/// Reopens a close (a miscount): reverses what it posted and cancels its bag, so
/// the day can be counted again. Not once the bag is matched in the bank.
pub fn reopen(conn: &Connection, ctx: &Ctx, close_id: i64) -> CoreResult<()> {
    let c = close_row(conn, close_id)?;
    require(conn, ctx, cap::CASH_REVIEW, c.unit_id)?;
    if c.status == Status::Reopened {
        return Ok(());
    }
    if c.bag.as_ref().is_some_and(|b| b.deposited) {
        return Err(CoreError::Invalid(
            "the deposit bag is already matched in the bank; undo that match first".into(),
        ));
    }
    let (_, entity, _) = place(conn, c.unit_id)?;
    let memo = format!("Reopened cash close, {} {}", c.unit_name, c.day);
    let os: Option<i64> = conn.query_row(
        "SELECT over_short_journal_id FROM cash_close WHERE id = ?1",
        [close_id],
        |r| r.get(0),
    )?;
    if let Some(j) = os {
        post_opposite(conn, ctx, entity, j, &c.day, &memo)?;
    }
    if let Some(b) = c.bag.as_ref().filter(|b| !b.cancelled) {
        let j: i64 = conn.query_row(
            "SELECT journal_id FROM cash_bag WHERE id = ?1",
            [b.id],
            |r| r.get(0),
        )?;
        post_opposite(conn, ctx, entity, j, &c.day, &memo)?;
        conn.execute("UPDATE cash_bag SET cancelled = 1 WHERE id = ?1", [b.id])?;
    }
    conn.execute(
        "UPDATE cash_close SET status = 'reopened', reviewed_by = coalesce(reviewed_by, ?2),
             reviewed_at_ns = coalesce(reviewed_at_ns, ?3) WHERE id = ?1",
        rusqlite::params![close_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &format!("cash_close:{close_id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("cash.reopen")
            .node(c.unit_id)
            .record(&format!("cash_close:{close_id}")),
    )?;
    Ok(())
}

// ---- deposit bags in the bank inbox (#89) ----

/// A bag waiting for the bank, for the bank inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingBag {
    pub id: i64,
    pub unit_id: i64,
    pub label: String,
    pub day: String,
    pub amount_cents: i64,
}

fn waiting_sql() -> &'static str {
    "SELECT b.id, d.unit_id, n.name, c.business_day, b.amount_cents
     FROM cash_bag b JOIN cash_close c ON c.id = b.close_id
     JOIN cash_drawer d ON d.id = c.drawer_id JOIN node n ON n.id = d.unit_id
     WHERE b.cancelled = 0
       AND NOT EXISTS (SELECT 1 FROM bank_match m WHERE m.kind = 'cash_bag' AND m.ref_id = b.id)"
}

fn waiting_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<WaitingBag> {
    let day: String = r.get(3)?;
    Ok(WaitingBag {
        id: r.get(0)?,
        unit_id: r.get(1)?,
        label: format!("Cash deposit bag, {} {day}", r.get::<_, String>(2)?),
        day,
        amount_cents: r.get(4)?,
    })
}

/// Bags of `entity` for exactly `amount`, closed in the week up to `on`.
pub fn bag_candidates(
    conn: &Connection,
    entity: i64,
    amount: i64,
    on: &str,
) -> CoreResult<Vec<WaitingBag>> {
    let from = localtime::add_days(on, -BAG_WINDOW_DAYS)
        .ok_or_else(|| CoreError::Invalid("bad date".into()))?;
    let mut stmt = conn.prepare_cached(&format!(
        "{} AND n.legal_entity_id = ?1 AND b.amount_cents = ?2
           AND c.business_day BETWEEN ?3 AND ?4 ORDER BY c.business_day DESC",
        waiting_sql()
    ))?;
    let rows = stmt.query_map(rusqlite::params![entity, amount, from, on], waiting_row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The bag a bank line of `amount` deposits, checked: waiting, of `entity`, for
/// exactly that amount.
pub fn bag_for_deposit(
    conn: &Connection,
    bag_id: i64,
    entity: i64,
    amount: i64,
) -> CoreResult<WaitingBag> {
    let mut stmt = conn.prepare_cached(&format!(
        "{} AND b.id = ?1 AND n.legal_entity_id = ?2",
        waiting_sql()
    ))?;
    let bag = stmt
        .query_row(rusqlite::params![bag_id, entity], waiting_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("cash bag {bag_id}")))?;
    if bag.amount_cents != amount {
        return Err(CoreError::Invalid(format!(
            "the bag holds {}, not the line's {}",
            money(bag.amount_cents),
            money(amount)
        )));
    }
    Ok(bag)
}

/// Gives the person who closed the drawer a reminder for each bag not matched
/// in the bank 2 days after close, once. System only (the hourly timer).
pub fn remind_bags(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let mut stmt = conn.prepare_cached(&format!(
        "{} AND b.reminded_at_ns IS NULL AND c.closed_at_ns <= ?1",
        waiting_sql().replace(
            "SELECT b.id, d.unit_id, n.name, c.business_day, b.amount_cents",
            "SELECT b.id, d.unit_id, n.name, c.business_day, b.amount_cents, c.closed_by, n.time_zone"
        )
    ))?;
    let rows = stmt
        .query_map([now_ns.saturating_sub(BAG_REMINDER_NS) as i64], |r| {
            Ok((
                waiting_row(r)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut n = 0;
    for (bag, who, tz) in rows {
        let title = format!(
            "{} of {} isn't in the bank yet: take it to the bank",
            bag.label,
            money(bag.amount_cents)
        );
        tasks::assign(
            conn,
            &ctx,
            &who,
            &title,
            &format!("cash_bag:{}", bag.id),
            Some(bag.unit_id),
            Some(&localtime::local_date(now_ns, &tz)),
        )?;
        conn.execute(
            "UPDATE cash_bag SET reminded_at_ns = ?2 WHERE id = ?1",
            rusqlite::params![bag.id, now_ns as i64],
        )?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::fixture::{
        ctx, give, sample, Sample, ACCOUNTANT, CONTROLLER, MANAGER, OWNER, STAFF,
    };

    /// 2026-05-11 15:00 UTC (10 AM in Chicago).
    const T: u64 = 1_778_511_600 * 1_000_000_000;
    const DAY: &str = "2026-05-11";

    fn at(who: &str, now: u64) -> Ctx {
        Ctx {
            now_ns: now,
            ..ctx(who)
        }
    }

    fn drawer(s: &Sample) -> i64 {
        save_drawer(
            &s.conn,
            &at(MANAGER, T),
            &DrawerInput {
                id: None,
                unit_id: s.location_1,
                name: "Front desk".into(),
                float_cents: 20_000,
            },
        )
        .unwrap()
    }

    fn cash_sale(s: &Sample, id: &str, bucket: &str, cents: i64) {
        s.conn
            .execute(
                "INSERT INTO pos_entry (unit_id, external_id, bucket, for_day, business_day,
                     amount_cents, created_at_ns) VALUES (?1, ?2, ?3, ?4, ?4, ?5, 0)",
                rusqlite::params![s.location_1, id, bucket, DAY, cents],
            )
            .unwrap();
    }

    fn receipt(s: &Sample, who: &str) -> i64 {
        s.conn
            .execute(
                "INSERT INTO file (owner_principal, node_id, kind, name, mime, size, sha256,
                     status, created_at_ns)
                 VALUES (?1, ?2, 'receipt', 'r.jpg', 'image/jpeg', 10, randomblob(32), 'stored', 0)",
                rusqlite::params![who, s.location_1],
            )
            .unwrap();
        s.conn.last_insert_rowid()
    }

    fn expense(s: &Sample) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '6200'",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn balance(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                 JOIN journal j ON j.id = l.journal_id JOIN account a ON a.id = l.account_id
                 WHERE a.code = ?1 AND a.legal_entity_id = ?2 AND j.status = 'posted'",
                rusqlite::params![code, s.company_a],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn open_tasks(s: &Sample, who: &str) -> Vec<(String, String)> {
        let mut stmt = s
            .conn
            .prepare("SELECT title, record FROM task WHERE assignee = ?1 AND done_at_ns IS NULL")
            .unwrap();
        stmt.query_map([who], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    #[test]
    fn only_managers_and_the_owner_run_drawers() {
        let s = sample();
        let id = drawer(&s);
        let input = DrawerInput {
            id: None,
            unit_id: s.location_1,
            name: "Second".into(),
            float_cents: 0,
        };
        assert!(matches!(
            save_drawer(&s.conn, &at(MANAGER, T), &input),
            Err(CoreError::Invalid(_))
        ));
        for who in [STAFF, ACCOUNTANT, CONTROLLER] {
            assert!(
                matches!(
                    day(&s.conn, &at(who, T), id, None),
                    Err(CoreError::Denied(_))
                ) == (who != CONTROLLER),
                "{who}"
            );
            assert!(close(&s.conn, &at(who, T), id, DAY, 20_000, "").is_err());
        }
        // The controller oversees: sees the day but can't close it.
        let d = day(&s.conn, &at(CONTROLLER, T), id, None).unwrap();
        assert!(!d.can_close);
        assert!(day(&s.conn, &at(MANAGER, T), id, None).unwrap().can_close);
    }

    #[test]
    fn the_float_and_paid_outs_have_a_second_person() {
        let s = sample();
        let id = drawer(&s);
        let change = |who: &str, float: i64| {
            save_drawer(
                &s.conn,
                &at(who, T),
                &DrawerInput {
                    id: Some(id),
                    unit_id: s.location_1,
                    name: "Front desk".into(),
                    float_cents: float,
                },
            )
        };
        // The manager renames it but doesn't change the float alone (#199).
        change(MANAGER, 20_000).unwrap();
        assert!(matches!(change(MANAGER, 10_000), Err(CoreError::Denied(_))));
        change(OWNER, 10_000).unwrap();
        // A paid-out over the manager's $500 expense limit, and a receipt
        // already used, are refused.
        let paid = |cents, file| {
            add_paid_out(
                &s.conn,
                &at(MANAGER, T),
                &PaidOutInput {
                    drawer_id: id,
                    amount_cents: cents,
                    description: "Supplies".into(),
                    account_id: expense(&s),
                    receipt_file_id: file,
                },
            )
        };
        assert!(matches!(
            paid(60_000, receipt(&s, MANAGER)),
            Err(CoreError::Invalid(_))
        ));
        let r = receipt(&s, MANAGER);
        paid(1_000, r).unwrap();
        assert!(matches!(paid(1_000, r), Err(CoreError::Invalid(_))));
    }

    #[test]
    fn a_small_short_posts_and_the_bag_moves_to_transit() {
        let s = sample();
        let id = drawer(&s);
        cash_sale(&s, "A", "cash", 37_000);
        let m = at(MANAGER, T);
        // A paid-out needs the manager's own stored receipt.
        let p = PaidOutInput {
            drawer_id: id,
            amount_cents: 2_400,
            description: "Cleaning supplies".into(),
            account_id: expense(&s),
            receipt_file_id: receipt(&s, OWNER),
        };
        assert!(matches!(
            add_paid_out(&s.conn, &m, &p),
            Err(CoreError::Denied(_))
        ));
        add_paid_out(
            &s.conn,
            &m,
            &PaidOutInput {
                receipt_file_id: receipt(&s, MANAGER),
                ..p
            },
        )
        .unwrap();
        // Before the count, the day shows nothing expected.
        let before = day(&s.conn, &m, id, None).unwrap();
        assert!(before.close.is_none() && before.can_close);
        // Expected $546; counted $541: $5 short, within the allowance.
        let c = close(&s.conn, &m, id, DAY, 54_100, "").unwrap();
        assert_eq!(
            (c.expected_cents, c.difference_cents, c.status),
            (54_600, -500, Status::Closed)
        );
        assert_eq!(balance(&s, "6950"), 500);
        assert_eq!(balance(&s, "6200"), 2_400);
        // $341 over the float goes in the bag.
        assert_eq!(c.bag.as_ref().unwrap().amount_cents, 34_100);
        assert_eq!(balance(&s, "1090"), 34_100);
        assert!(matches!(
            close(&s.conn, &m, id, DAY, 54_100, ""),
            Err(CoreError::Invalid(_))
        ));
        assert!(add_paid_out(
            &s.conn,
            &m,
            &PaidOutInput {
                drawer_id: id,
                amount_cents: 100,
                description: "More".into(),
                account_id: expense(&s),
                receipt_file_id: receipt(&s, MANAGER),
            }
        )
        .is_err());
        assert!(open_tasks(&s, OWNER).is_empty());
    }

    #[test]
    fn a_15_dollar_short_waits_for_the_owner() {
        let s = sample();
        let id = drawer(&s);
        cash_sale(&s, "A", "cash", 30_000);
        cash_sale(&s, "B", "refunds_cash", 1_000);
        let m = at(MANAGER, T);
        // Expected $490; counted $475: $15 short needs a note.
        assert!(close(&s.conn, &m, id, DAY, 47_500, "").is_err());
        let c = close(&s.conn, &m, id, DAY, 47_500, "Gave wrong change").unwrap();
        assert_eq!(c.status, Status::Review);
        assert_eq!(balance(&s, "6950"), 0, "nothing posts before the review");
        let tasks = open_tasks(&s, OWNER);
        assert_eq!(tasks.len(), 1);
        assert!(tasks[0].0.contains("$15.00 short"), "{}", tasks[0].0);
        assert_eq!(tasks[0].1, format!("cash_close:{}", c.id));
        // The controller and the owner see it; the manager can't review their own.
        assert_eq!(to_review(&s.conn, &at(CONTROLLER, T)).unwrap().len(), 1);
        assert!(to_review(&s.conn, &m).unwrap().is_empty());
        assert!(review(&s.conn, &m, c.id, "").is_err());
        let done = review(&s.conn, &at(OWNER, T), c.id, "Talked to the team").unwrap();
        assert_eq!(done.status, Status::Closed);
        assert_eq!(balance(&s, "6950"), 1_500);
        assert!(open_tasks(&s, OWNER).is_empty());
    }

    #[test]
    fn a_reopened_drawer_is_reversed_and_counted_again() {
        let s = sample();
        let id = drawer(&s);
        cash_sale(&s, "A", "cash", 10_000);
        let m = at(MANAGER, T);
        let c = close(&s.conn, &m, id, DAY, 29_000, "").unwrap();
        assert_eq!(c.difference_cents, -1_000);
        assert!(reopen(&s.conn, &m, c.id).is_err(), "managers don't reopen");
        reopen(&s.conn, &at(OWNER, T), c.id).unwrap();
        assert_eq!((balance(&s, "6950"), balance(&s, "1090")), (0, 0));
        let again = close(&s.conn, &m, id, DAY, 30_000, "").unwrap();
        assert_eq!(again.difference_cents, 0);
        assert_eq!(again.bag.unwrap().amount_cents, 10_000);
        assert_eq!(balance(&s, "1090"), 10_000);
    }

    #[test]
    fn a_bag_not_deposited_in_2_days_raises_a_reminder_once() {
        let s = sample();
        let id = drawer(&s);
        cash_sale(&s, "A", "cash", 15_000);
        let c = close(&s.conn, &at(MANAGER, T), id, DAY, 35_000, "").unwrap();
        let bag = c.bag.unwrap();
        assert_eq!(
            bag_candidates(&s.conn, s.company_a, 15_000, "2026-05-12")
                .unwrap()
                .len(),
            1
        );
        assert!(bag_for_deposit(&s.conn, bag.id, s.company_a, 14_000).is_err());
        assert!(bag_for_deposit(&s.conn, bag.id, s.company_b, 15_000).is_err());
        assert_eq!(remind_bags(&s.conn, T + BAG_REMINDER_NS / 2).unwrap(), 0);
        assert_eq!(remind_bags(&s.conn, T + BAG_REMINDER_NS).unwrap(), 1);
        assert_eq!(remind_bags(&s.conn, T + 2 * BAG_REMINDER_NS).unwrap(), 0);
        let tasks = open_tasks(&s, MANAGER);
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].1, format!("cash_bag:{}", bag.id));
    }

    #[test]
    fn a_day_closes_on_the_day_or_the_morning_after() {
        let s = sample();
        let id = drawer(&s);
        let m = at(MANAGER, T + 24 * 3_600 * 1_000_000_000);
        assert!(close(&s.conn, &m, id, DAY, 20_000, "").is_ok());
        let late = at(MANAGER, T + 2 * 24 * 3_600 * 1_000_000_000);
        assert!(close(&s.conn, &late, id, "2026-05-10", 20_000, "").is_err());
        give(
            &s.conn,
            OWNER,
            "manager-2",
            Role::LocationManager,
            s.location_2,
            Mode::Operate,
        );
        assert!(matches!(
            close(&s.conn, &at("manager-2", T), id, DAY, 1, ""),
            Err(CoreError::Denied(_))
        ));
    }
}
