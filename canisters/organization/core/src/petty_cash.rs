//! Petty cash per location (#145; design doc module 8, "optional petty cash per
//! location", split from #84).
//!
//! A location can have one petty cash fund. Accountants and the owner set it up
//! and top it up from a bank account of the company (debit 1060 Petty cash,
//! credit the bank's ledger account). Location managers record small cash
//! purchases with a receipt photo, within their expense limit (debit the expense
//! at the location, credit petty cash). A count that differs from the balance
//! posts the difference to 6950 Cash over and short.
//!
//! Journals are posted by the system for the person (source `petty_cash`): the
//! controls are the expense limit, the receipt on every purchase and the audit
//! trail. Business OS never moves money; a top-up records cash someone took out.

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, bills, files, invoices, localtime, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Most one purchase can be ($1,000), whatever the limit.
pub const MAX_PURCHASE_CENTS: i64 = 100_000;
/// Most one top-up can be ($5,000).
pub const MAX_TOP_UP_CENTS: i64 = 500_000;
/// Most a count can be ($100,000).
pub const MAX_COUNT_CENTS: i64 = 10_000_000;
/// Entries shown with a fund.
pub const RECENT: i64 = 50;
const SOURCE: &str = "petty_cash";
const PETTY_CASH: &str = "1060";
const OVER_SHORT: &str = "6950";
const MAX_TEXT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fund {
    pub id: i64,
    pub unit_id: i64,
    pub unit_name: String,
    pub name: String,
    pub balance_cents: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Purchase,
    TopUp,
    Count,
}

impl EntryKind {
    pub fn key(self) -> &'static str {
        match self {
            EntryKind::Purchase => "purchase",
            EntryKind::TopUp => "top_up",
            EntryKind::Count => "count",
        }
    }

    fn from_key(k: &str) -> Self {
        match k {
            "purchase" => EntryKind::Purchase,
            "top_up" => EntryKind::TopUp,
            _ => EntryKind::Count,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub kind: EntryKind,
    pub entry_date: String,
    /// The change to the balance: negative for a purchase.
    pub amount_cents: i64,
    pub description: String,
    pub account_id: Option<i64>,
    pub receipt_file_id: Option<i64>,
    pub bank_account_id: Option<i64>,
    pub counted_cents: Option<i64>,
    pub journal_id: Option<i64>,
    pub created_by: String,
    /// A count more than $10 off that waits for review: the difference it found.
    pub pending_cents: Option<i64>,
}

/// A fund with its latest entries and what the caller may do with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FundDetail {
    pub fund: Fund,
    pub entries: Vec<Entry>,
    pub can_purchase: bool,
    pub can_manage: bool,
    /// The caller's largest purchase here: `None` is no limit.
    pub purchase_limit_cents: Option<i64>,
    /// The caller may review counts waiting here (not their own).
    pub can_review: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseInput {
    pub fund_id: i64,
    pub amount_cents: i64,
    pub description: String,
    pub account_id: i64,
    pub receipt_file_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopUpInput {
    pub fund_id: i64,
    pub amount_cents: i64,
    pub bank_account_id: i64,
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

fn can_purchase(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    Ok(allowed_here(conn, ctx, cap::CASH_OPERATE, unit)?
        || allowed_here(conn, ctx, cap::LEDGER_POST, unit)?)
}

fn can_manage(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    allowed_here(conn, ctx, cap::LEDGER_POST, unit)
}

fn may_see(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<bool> {
    Ok(can_purchase(conn, ctx, unit)? || allowed_here(conn, ctx, cap::LEDGER_READ, unit)?)
}

/// An active location's name, company and time zone.
fn place(conn: &Connection, unit: i64) -> CoreResult<(String, i64, String)> {
    let row: Option<(String, Option<i64>, String, String, String)> = conn
        .query_row(
            "SELECT name, legal_entity_id, time_zone, kind, status FROM node WHERE id = ?1",
            [unit],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    match row {
        Some((_, _, _, _, status)) if status != "active" => Err(CoreError::Invalid(
            "this location is archived; petty cash is closed".into(),
        )),
        Some((name, Some(entity), tz, kind, _)) if kind != "legal_entity" => Ok((name, entity, tz)),
        _ => Err(CoreError::NotFound(format!("location {unit}"))),
    }
}

fn balance(conn: &Connection, fund: i64) -> CoreResult<i64> {
    Ok(conn.query_row(
        "SELECT coalesce(sum(amount_cents), 0) FROM petty_cash_entry WHERE fund_id = ?1",
        [fund],
        |r| r.get(0),
    )?)
}

fn fund_row(conn: &Connection, id: i64) -> CoreResult<Fund> {
    let f = conn
        .query_row(
            "SELECT f.id, f.unit_id, n.name, f.name FROM petty_cash_fund f
             JOIN node n ON n.id = f.unit_id WHERE f.id = ?1 AND f.archived = 0",
            [id],
            |r| {
                Ok(Fund {
                    id: r.get(0)?,
                    unit_id: r.get(1)?,
                    unit_name: r.get(2)?,
                    name: r.get(3)?,
                    balance_cents: 0,
                })
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("petty cash fund {id}")))?;
    Ok(Fund {
        balance_cents: balance(conn, id)?,
        ..f
    })
}

fn clean_text(t: &str, what: &str) -> CoreResult<String> {
    let t = t.trim();
    if t.is_empty() {
        return Err(CoreError::Invalid(format!("{what} is required")));
    }
    if t.chars().count() > MAX_TEXT || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} is one line of up to {MAX_TEXT} characters"
        )));
    }
    Ok(t.to_string())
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

fn money(c: i64) -> String {
    invoices::money(c)
}

/// The caller's largest purchase at a location: the best expense limit among
/// the grants that let them record one there. `None` is no limit.
pub(crate) fn purchase_limit(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    unit: i64,
) -> CoreResult<Option<i64>> {
    let mut best: Option<Option<i64>> = None;
    for c in [cap::CASH_OPERATE, cap::LEDGER_POST] {
        if let Ok(l) = bills::limit_through(conn, ctx, c, entity, unit) {
            best = Some(match (best, l) {
                (Some(None), _) | (_, None) => None,
                (Some(Some(a)), Some(b)) => Some(a.max(b)),
                (None, Some(b)) => Some(b),
            });
        }
    }
    best.ok_or_else(|| CoreError::Denied(format!("cash.operate at node {unit}")))
}

#[allow(clippy::too_many_arguments)]
fn insert_entry(
    conn: &Connection,
    ctx: &Ctx,
    fund: i64,
    kind: EntryKind,
    date: &str,
    amount: i64,
    description: &str,
    account: Option<i64>,
    receipt: Option<i64>,
    bank: Option<i64>,
    counted: Option<i64>,
    journal: Option<i64>,
) -> CoreResult<i64> {
    conn.execute(
        "INSERT INTO petty_cash_entry (fund_id, kind, entry_date, amount_cents, description,
             account_id, receipt_file_id, bank_account_id, counted_cents, journal_id,
             created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        rusqlite::params![
            fund,
            kind.key(),
            date,
            amount,
            description,
            account,
            receipt,
            bank,
            counted,
            journal,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

// ---- funds ----

/// The funds at a location (or every location the caller may see).
pub fn funds(conn: &Connection, ctx: &Ctx, unit: Option<i64>) -> CoreResult<Vec<Fund>> {
    if let Some(u) = unit {
        if !may_see(conn, ctx, u)? {
            return Err(CoreError::Denied(format!("cash.operate at node {u}")));
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT f.id FROM petty_cash_fund f JOIN node n ON n.id = f.unit_id
         WHERE f.archived = 0 AND (?1 IS NULL OR f.unit_id = ?1) ORDER BY lower(n.name), f.id",
    )?;
    let ids = stmt
        .query_map([unit], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        let f = fund_row(conn, id)?;
        if may_see(conn, ctx, f.unit_id)? {
            out.push(f);
        }
    }
    Ok(out)
}

/// Sets up a location's petty cash fund (accountants and the owner). It starts
/// at $0; a top-up puts the first cash in.
pub fn open_fund(conn: &Connection, ctx: &Ctx, unit: i64, name: &str) -> CoreResult<i64> {
    require(conn, ctx, cap::LEDGER_POST, unit)?;
    place(conn, unit)?;
    let name = clean_text(name, "a name")?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM petty_cash_fund WHERE unit_id = ?1 AND archived = 0)",
        [unit],
        |r| r.get(0),
    )?;
    if exists {
        return Err(CoreError::Invalid(
            "this location already has petty cash".into(),
        ));
    }
    conn.execute(
        "INSERT INTO petty_cash_fund (unit_id, name, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![unit, &name, &ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("petty_cash.open")
            .node(unit)
            .record(&format!("petty_cash_fund:{id}")),
    )?;
    Ok(id)
}

/// A fund with its latest entries, newest first.
pub fn fund(conn: &Connection, ctx: &Ctx, fund_id: i64) -> CoreResult<FundDetail> {
    let f = fund_row(conn, fund_id)?;
    if !may_see(conn, ctx, f.unit_id)? {
        return Err(CoreError::Denied(format!(
            "cash.operate at node {}",
            f.unit_id
        )));
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, kind, entry_date, amount_cents, description, account_id, receipt_file_id,
                bank_account_id, counted_cents, journal_id, created_by, pending_cents
         FROM petty_cash_entry WHERE fund_id = ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let entries = stmt
        .query_map(rusqlite::params![fund_id, RECENT], |r| {
            Ok(Entry {
                id: r.get(0)?,
                kind: EntryKind::from_key(&r.get::<_, String>(1)?),
                entry_date: r.get(2)?,
                amount_cents: r.get(3)?,
                description: r.get(4)?,
                account_id: r.get(5)?,
                receipt_file_id: r.get(6)?,
                bank_account_id: r.get(7)?,
                counted_cents: r.get(8)?,
                journal_id: r.get(9)?,
                created_by: r.get(10)?,
                pending_cents: r.get(11)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let purchase = can_purchase(conn, ctx, f.unit_id)?;
    let entity: i64 = conn.query_row(
        "SELECT legal_entity_id FROM node WHERE id = ?1",
        [f.unit_id],
        |r| r.get(0),
    )?;
    let limit = if purchase {
        purchase_limit(conn, ctx, entity, f.unit_id)?
    } else {
        Some(0)
    };
    Ok(FundDetail {
        can_review: allowed_here(conn, ctx, cap::CASH_REVIEW, f.unit_id)?,
        can_manage: can_manage(conn, ctx, f.unit_id)?,
        can_purchase: purchase,
        purchase_limit_cents: limit,
        fund: f,
        entries,
    })
}

// ---- entries ----

/// Records a cash purchase with its receipt photo (the caller's own upload):
/// debit the expense at the location, credit petty cash. Within the caller's
/// expense limit and the cash in the fund.
pub fn purchase(conn: &Connection, ctx: &Ctx, input: &PurchaseInput) -> CoreResult<i64> {
    let f = fund_row(conn, input.fund_id)?;
    if !can_purchase(conn, ctx, f.unit_id)? {
        return Err(CoreError::Denied(format!(
            "cash.operate at node {}",
            f.unit_id
        )));
    }
    let (_, entity, tz) = place(conn, f.unit_id)?;
    if !(1..=MAX_PURCHASE_CENTS).contains(&input.amount_cents) {
        return Err(CoreError::Invalid(format!(
            "a petty cash purchase is $0.01 to {}",
            money(MAX_PURCHASE_CENTS)
        )));
    }
    if let Some(limit) = purchase_limit(conn, ctx, entity, f.unit_id)? {
        if input.amount_cents > limit {
            return Err(CoreError::Invalid(format!(
                "over your expense limit of {}",
                money(limit)
            )));
        }
    }
    if input.amount_cents > f.balance_cents {
        return Err(CoreError::Invalid(format!(
            "petty cash has only {}; top it up first",
            money(f.balance_cents)
        )));
    }
    let description = clean_text(&input.description, "a description")?;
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
    if files::used_as_receipt(conn, input.receipt_file_id)? {
        return Err(CoreError::Invalid(
            "that receipt is already on another expense".into(),
        ));
    }
    let file = files::get(conn, input.receipt_file_id)?;
    if file.owner != ctx.actor {
        return Err(CoreError::Denied("attach a receipt you uploaded".into()));
    }
    if !file.stored {
        return Err(CoreError::Invalid(
            "that receipt hasn't finished uploading".into(),
        ));
    }
    let date = localtime::local_date(ctx.now_ns, &tz);
    let petty = ledger::account_id_by_code(conn, entity, PETTY_CASH)?;
    let journal = post_pair(
        conn,
        ctx,
        entity,
        f.unit_id,
        &date,
        input.account_id,
        petty,
        input.amount_cents,
        &format!("Petty cash, {}: {description}", f.name),
    )?;
    let id = insert_entry(
        conn,
        ctx,
        f.id,
        EntryKind::Purchase,
        &date,
        -input.amount_cents,
        &description,
        Some(input.account_id),
        Some(input.receipt_file_id),
        None,
        None,
        Some(journal),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("petty_cash.purchase")
            .node(f.unit_id)
            .record(&format!("petty_cash_entry:{id}"))
            .after(format!("amount={}", input.amount_cents).as_bytes()),
    )?;
    Ok(id)
}

/// Records cash taken from a bank account of the company into the fund
/// (accountants and the owner): debit petty cash, credit the bank.
pub fn top_up(conn: &Connection, ctx: &Ctx, input: &TopUpInput) -> CoreResult<i64> {
    let f = fund_row(conn, input.fund_id)?;
    require(conn, ctx, cap::LEDGER_POST, f.unit_id)?;
    let (_, entity, tz) = place(conn, f.unit_id)?;
    if !(1..=MAX_TOP_UP_CENTS).contains(&input.amount_cents) {
        return Err(CoreError::Invalid(format!(
            "a top-up is $0.01 to {}",
            money(MAX_TOP_UP_CENTS)
        )));
    }
    let bank: Option<(i64, String)> = conn
        .query_row(
            "SELECT ledger_account_id, name FROM bank_account
             WHERE id = ?1 AND legal_entity_id = ?2 AND archived = 0
               AND kind IN ('checking', 'savings')",
            rusqlite::params![input.bank_account_id, entity],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((bank_ledger, bank_name)) = bank else {
        return Err(CoreError::Invalid(
            "pick a checking or savings account of this company".into(),
        ));
    };
    let date = localtime::local_date(ctx.now_ns, &tz);
    let petty = ledger::account_id_by_code(conn, entity, PETTY_CASH)?;
    let memo = format!("Petty cash top-up, {}, from {bank_name}", f.name);
    let journal = post_pair(
        conn,
        ctx,
        entity,
        f.unit_id,
        &date,
        petty,
        bank_ledger,
        input.amount_cents,
        &memo,
    )?;
    let id = insert_entry(
        conn,
        ctx,
        f.id,
        EntryKind::TopUp,
        &date,
        input.amount_cents,
        &format!("Top-up from {bank_name}"),
        None,
        None,
        Some(input.bank_account_id),
        None,
        Some(journal),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("petty_cash.top_up")
            .node(f.unit_id)
            .record(&format!("petty_cash_entry:{id}"))
            .after(format!("amount={}", input.amount_cents).as_bytes()),
    )?;
    Ok(id)
}

/// Records a count of the fund (accountants and the owner). A difference from
/// the balance posts to cash over and short; a match posts nothing. Both are
/// kept and audited.
pub fn count(conn: &Connection, ctx: &Ctx, fund_id: i64, counted_cents: i64) -> CoreResult<i64> {
    let f = fund_row(conn, fund_id)?;
    require(conn, ctx, cap::LEDGER_POST, f.unit_id)?;
    let (_, entity, tz) = place(conn, f.unit_id)?;
    if !(0..=MAX_COUNT_CENTS).contains(&counted_cents) {
        return Err(CoreError::Invalid(format!(
            "a count is $0 to {}",
            money(MAX_COUNT_CENTS)
        )));
    }
    let diff = counted_cents - f.balance_cents;
    let date = localtime::local_date(ctx.now_ns, &tz);
    // More than $10 off waits for someone else's review, like a drawer (#199).
    if diff.abs() > crate::cash::ALLOWANCE_CENTS {
        let description = format!(
            "Counted, {} {}: waiting for review",
            money(diff.abs()),
            if diff < 0 { "short" } else { "over" }
        );
        let id = insert_entry(
            conn,
            ctx,
            f.id,
            EntryKind::Count,
            &date,
            0,
            &description,
            None,
            None,
            None,
            Some(counted_cents),
            None,
        )?;
        conn.execute(
            "UPDATE petty_cash_entry SET pending_cents = ?2 WHERE id = ?1",
            (id, diff),
        )?;
        let title = format!("Petty cash at {} {description}", f.unit_name);
        for who in crate::cash::owners(conn, ctx.now_ns, &ctx.actor)? {
            crate::tasks::assign(
                conn,
                ctx,
                &who,
                &title,
                &format!("petty_cash_entry:{id}"),
                Some(f.unit_id),
                Some(&date),
            )?;
        }
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("petty_cash.count.review")
                .node(f.unit_id)
                .record(&format!("petty_cash_entry:{id}"))
                .after(format!("counted={counted_cents} difference={diff}").as_bytes()),
        )?;
        return Ok(id);
    }
    let journal = if diff == 0 {
        None
    } else {
        let petty = ledger::account_id_by_code(conn, entity, PETTY_CASH)?;
        let over_short = ledger::account_id_by_code(conn, entity, OVER_SHORT)?;
        let (dr, cr, memo) = if diff > 0 {
            (petty, over_short, format!("Petty cash over, {}", f.name))
        } else {
            (over_short, petty, format!("Petty cash short, {}", f.name))
        };
        Some(post_pair(
            conn,
            ctx,
            entity,
            f.unit_id,
            &date,
            dr,
            cr,
            diff.abs(),
            &memo,
        )?)
    };
    let description = match diff {
        0 => "Counted, matched".to_string(),
        d if d > 0 => format!("Counted, {} over", money(d)),
        d => format!("Counted, {} short", money(-d)),
    };
    let id = insert_entry(
        conn,
        ctx,
        f.id,
        EntryKind::Count,
        &date,
        diff,
        &description,
        None,
        None,
        None,
        Some(counted_cents),
        journal,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("petty_cash.count")
            .node(f.unit_id)
            .record(&format!("petty_cash_entry:{id}"))
            .after(format!("counted={counted_cents} difference={diff}").as_bytes()),
    )?;
    Ok(id)
}

/// Accepts a count that was more than $10 off: posts the difference to cash
/// over and short. `cash.review` at the location, never one's own count (#199).
pub fn review_count(conn: &Connection, ctx: &Ctx, entry_id: i64) -> CoreResult<()> {
    let (fund_id, by, pending, date): (i64, String, Option<i64>, String) = conn
        .query_row(
            "SELECT fund_id, created_by, pending_cents, entry_date FROM petty_cash_entry
             WHERE id = ?1 AND kind = 'count'",
            [entry_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("petty cash count {entry_id}")))?;
    let f = fund_row(conn, fund_id)?;
    require(conn, ctx, cap::CASH_REVIEW, f.unit_id)?;
    if by == ctx.actor {
        return Err(CoreError::Denied(
            "someone else reviews a count you made".into(),
        ));
    }
    let Some(diff) = pending else {
        return Err(CoreError::Invalid(
            "this count isn't waiting for review".into(),
        ));
    };
    let (_, entity, _) = place(conn, f.unit_id)?;
    let petty = ledger::account_id_by_code(conn, entity, PETTY_CASH)?;
    let over_short = ledger::account_id_by_code(conn, entity, OVER_SHORT)?;
    let (dr, cr, memo) = if diff > 0 {
        (
            petty,
            over_short,
            format!("Petty cash over, {} (reviewed)", f.name),
        )
    } else {
        (
            over_short,
            petty,
            format!("Petty cash short, {} (reviewed)", f.name),
        )
    };
    let j = post_pair(
        conn,
        ctx,
        entity,
        f.unit_id,
        &date,
        dr,
        cr,
        diff.abs(),
        &memo,
    )?;
    conn.execute(
        "UPDATE petty_cash_entry SET amount_cents = ?2, journal_id = ?3, pending_cents = NULL,
             reviewed_by = ?4, reviewed_at_ns = ?5, description = ?6 WHERE id = ?1",
        rusqlite::params![
            entry_id,
            diff,
            j,
            &ctx.actor,
            ctx.now_ns as i64,
            format!(
                "Counted, {} {}, reviewed",
                money(diff.abs()),
                if diff < 0 { "short" } else { "over" }
            )
        ],
    )?;
    crate::tasks::finish_record(conn, ctx, &format!("petty_cash_entry:{entry_id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("petty_cash.review")
            .node(f.unit_id)
            .record(&format!("petty_cash_entry:{entry_id}")),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
