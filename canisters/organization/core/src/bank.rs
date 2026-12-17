//! Bank accounts and the bank inbox (#87; design doc "Bank connections",
//! "Bank review", module 9; review S7).
//!
//! Every bank works on day one through file import: the browser reads a CSV, OFX
//! or Excel file, applies the bank's saved column mapping, and sends the lines in
//! batches that each fit one call (`start_import`, then `import_batch` per batch).
//! Batches already stored are remembered, so an interrupted import resumes where it
//! stopped. Feeds (#88) put their lines in the same inbox through [`insert_line`].
//! A line is stored once per bank account: by the provider's id when it has one,
//! else by date, amount, description and its occurrence in the file.
//!
//! Accountants operate at their company (`bank.operate`); controllers, the owner
//! and the CPA read (`bank.read`). Admins are not bankers. Every change is audited.

use crate::access::{self, cap};
use crate::{audit, ledger, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

pub const MAX_TEXT_LEN: usize = 120;
pub const MAX_DESCRIPTION_LEN: usize = 300;
/// Most lines in one batch. The browser also keeps a batch under 1 MiB.
pub const MAX_BATCH_ROWS: usize = 2_000;
/// Most batches in one import (2,000,000 lines; far above any real statement).
pub const MAX_BATCHES: u32 = 1_000;
/// Most lines one inbox page returns.
pub const MAX_PAGE: u32 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountKind {
    Checking,
    Savings,
    CreditCard,
}

impl AccountKind {
    pub fn key(self) -> &'static str {
        match self {
            AccountKind::Checking => "checking",
            AccountKind::Savings => "savings",
            AccountKind::CreditCard => "credit_card",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "savings" => AccountKind::Savings,
            "credit_card" => AccountKind::CreditCard,
            _ => AccountKind::Checking,
        }
    }
}

/// How the bank's files read: which column holds what. Amounts come from one
/// signed column, or from separate money-out and money-in columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub date_column: String,
    pub description_column: String,
    pub amount_column: Option<String>,
    pub debit_column: Option<String>,
    pub credit_column: Option<String>,
    pub id_column: Option<String>,
    /// For example `MM/DD/YYYY` or `YYYY-MM-DD`; the browser parses dates with it.
    pub date_format: String,
    /// With one amount column: true when the bank shows money out as negative.
    pub money_out_negative: bool,
}

/// The location or office an account belongs to from a date on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitFrom {
    pub effective_on: String,
    pub unit_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAccount {
    pub id: i64,
    pub legal_entity_id: i64,
    pub name: String,
    pub institution: String,
    pub last4: String,
    pub kind: AccountKind,
    pub ledger_account_id: i64,
    /// A changed books account waiting its 24 hours, and when it takes effect (#211).
    pub pending_ledger: Option<(i64, u64)>,
    pub archived: bool,
    /// Oldest first.
    pub units: Vec<UnitFrom>,
    pub mapping: Option<Mapping>,
    /// Lines waiting in the inbox.
    pub new_lines: u64,
}

/// A new account (`id: None`, with its first location) or changed details.
#[derive(Clone, Debug)]
pub struct AccountInput {
    pub id: Option<i64>,
    pub legal_entity_id: i64,
    pub name: String,
    pub institution: String,
    pub last4: String,
    pub kind: AccountKind,
    pub ledger_account_id: i64,
    /// Required for a new account.
    pub first_unit: Option<UnitFrom>,
}

/// One line of a file, already mapped by the browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportRow {
    pub posted_on: String,
    /// Positive is money in, negative money out.
    pub amount_cents: i64,
    pub description: String,
    pub provider_id: Option<String>,
    /// 1 for the first line in the file with this date, amount and description,
    /// 2 for the second, and so on.
    pub occurrence: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportProgress {
    pub import_id: i64,
    pub total_batches: u32,
    pub done_batches: Vec<u32>,
    pub lines_new: u64,
    pub lines_duplicate: u64,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    File,
    SimpleFin,
    Plaid,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::File => "file",
            Source::SimpleFin => "simplefin",
            Source::Plaid => "plaid",
        }
    }
    pub(crate) fn from_key(k: &str) -> Self {
        match k {
            "simplefin" => Source::SimpleFin,
            "plaid" => Source::Plaid,
            _ => Source::File,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStatus {
    New,
    Matched,
    Categorized,
    Excluded,
}

impl LineStatus {
    pub fn key(self) -> &'static str {
        match self {
            LineStatus::New => "new",
            LineStatus::Matched => "matched",
            LineStatus::Categorized => "categorized",
            LineStatus::Excluded => "excluded",
        }
    }
    pub fn from_key(k: &str) -> Self {
        match k {
            "matched" => LineStatus::Matched,
            "categorized" => LineStatus::Categorized,
            "excluded" => LineStatus::Excluded,
            _ => LineStatus::New,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankLine {
    pub id: i64,
    pub bank_account_id: i64,
    pub posted_on: String,
    pub amount_cents: i64,
    pub description: String,
    pub source: Source,
    pub status: LineStatus,
}

/// Which inbox lines to list. Newest first, paged by `before_id`.
#[derive(Clone, Debug, Default)]
pub struct LineFilter {
    pub bank_account_id: Option<i64>,
    pub status: Option<LineStatus>,
    pub before_id: Option<i64>,
    pub limit: u32,
}

// ---- helpers ----

fn text(t: &str, what: &str, required: bool, max: usize) -> CoreResult<String> {
    let t = t.trim();
    if (required && t.is_empty()) || t.chars().count() > max || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} is {}up to {max} characters",
            if required { "1 to " } else { "" }
        )));
    }
    Ok(t.to_string())
}

fn column(c: &Option<String>, what: &str) -> CoreResult<Option<String>> {
    c.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| text(s, what, true, MAX_TEXT_LEN))
        .transpose()
}

/// A description as stored: control characters become spaces, runs of spaces
/// collapse, and it is cut to the maximum length.
pub fn clean_description(d: &str) -> String {
    let spaced: String = d
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_DESCRIPTION_LEN)
        .collect()
}

/// The key that makes a line unique in its account.
pub fn dedup_key(
    posted_on: &str,
    amount_cents: i64,
    description: &str,
    provider_id: Option<&str>,
    occurrence: u32,
) -> [u8; 32] {
    match provider_id {
        Some(id) => audit::digest(format!("id|{id}").as_bytes()),
        None => audit::digest(
            format!(
                "line|{posted_on}|{amount_cents}|{}|{occurrence}",
                clean_description(description).to_lowercase()
            )
            .as_bytes(),
        ),
    }
}

/// The company an account is in, and whether it is archived.
fn account_head(conn: &Connection, id: i64) -> CoreResult<(i64, bool)> {
    conn.query_row(
        "SELECT legal_entity_id, archived FROM bank_account WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("bank account {id}")))
}

/// Checks `bank.operate` at the account's company and that it isn't archived.
fn operable(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<i64> {
    let (entity, archived) = account_head(conn, id)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    if archived {
        return Err(CoreError::Invalid("that bank account is archived".into()));
    }
    Ok(entity)
}

fn require_company(conn: &Connection, id: i64) -> CoreResult<()> {
    let row: Option<(String, String)> = conn
        .query_row("SELECT kind, status FROM node WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    match row {
        Some((k, s)) if k == "legal_entity" && s == "active" => Ok(()),
        Some((k, _)) if k == "legal_entity" => Err(CoreError::Invalid(
            "this company is archived; restore it first".into(),
        )),
        _ => Err(CoreError::Invalid(
            "bank accounts belong to a company".into(),
        )),
    }
}

/// The ledger account a bank account posts to: an active asset (bank) or
/// liability (credit card) account of the same company.
fn check_ledger_account(conn: &Connection, entity: i64, id: i64) -> CoreResult<()> {
    let row: Option<(i64, String, String, bool)> = conn
        .query_row(
            "SELECT legal_entity_id, account_type, status, bank FROM account WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)),
        )
        .optional()?;
    match row {
        Some((e, t, s, bank))
            if e == entity && s == "active" && bank && (t == "asset" || t == "liability") =>
        {
            Ok(())
        }
        _ => Err(CoreError::Invalid(
            "pick an active bank or card account from this company's chart (the owner marks which accounts are bank or card accounts)".into(),
        )),
    }
}

/// The unit is a location or office of the company, and active.
fn check_unit(conn: &Connection, entity: i64, u: &UnitFrom) -> CoreResult<()> {
    ledger::period_of(&u.effective_on)?;
    let row: Option<(Option<i64>, String, String)> = conn
        .query_row(
            "SELECT legal_entity_id, kind, status FROM node WHERE id = ?1",
            [u.unit_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match row {
        Some((Some(e), kind, status))
            if e == entity
                && kind != "legal_entity"
                && kind != "organization"
                && status == "active" =>
        {
            Ok(())
        }
        _ => Err(CoreError::Invalid(
            "pick an active location or office of this company".into(),
        )),
    }
}

/// The unit an account belongs to on `date` (the latest assignment on or before
/// it, else the first).
pub fn unit_on(conn: &Connection, bank_account_id: i64, date: &str) -> CoreResult<Option<i64>> {
    let on_or_before: Option<i64> = conn
        .query_row(
            "SELECT unit_id FROM bank_account_unit WHERE bank_account_id = ?1
               AND effective_on <= ?2 ORDER BY effective_on DESC LIMIT 1",
            (bank_account_id, date),
            |r| r.get(0),
        )
        .optional()?;
    if on_or_before.is_some() {
        return Ok(on_or_before);
    }
    Ok(conn
        .query_row(
            "SELECT unit_id FROM bank_account_unit WHERE bank_account_id = ?1
             ORDER BY effective_on LIMIT 1",
            [bank_account_id],
            |r| r.get(0),
        )
        .optional()?)
}

fn units_of(conn: &Connection, id: i64) -> CoreResult<Vec<UnitFrom>> {
    let mut stmt = conn.prepare_cached(
        "SELECT effective_on, unit_id FROM bank_account_unit WHERE bank_account_id = ?1
         ORDER BY effective_on",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(UnitFrom {
            effective_on: r.get(0)?,
            unit_id: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn mapping_of(conn: &Connection, id: i64) -> CoreResult<Option<Mapping>> {
    Ok(conn
        .query_row(
            "SELECT date_column, description_column, amount_column, debit_column, credit_column,
                    id_column, date_format, money_out_negative
             FROM bank_mapping WHERE bank_account_id = ?1",
            [id],
            |r| {
                Ok(Mapping {
                    date_column: r.get(0)?,
                    description_column: r.get(1)?,
                    amount_column: r.get(2)?,
                    debit_column: r.get(3)?,
                    credit_column: r.get(4)?,
                    id_column: r.get(5)?,
                    date_format: r.get(6)?,
                    money_out_negative: r.get(7)?,
                })
            },
        )
        .optional()?)
}

fn accounts(conn: &Connection, entity: i64, id: Option<i64>) -> CoreResult<Vec<BankAccount>> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.id, a.legal_entity_id, a.name, a.institution, a.last4, a.kind,
                a.ledger_account_id, a.archived,
                (SELECT COUNT(*) FROM bank_line l WHERE l.bank_account_id = a.id AND l.status = 'new'),
                a.pending_ledger_account_id, a.pending_from_ns
         FROM bank_account a
         WHERE a.legal_entity_id = ?1 AND (?2 IS NULL OR a.id = ?2)
         ORDER BY a.archived, lower(a.name)",
    )?;
    let rows = stmt
        .query_map((entity, id), |r| {
            Ok(BankAccount {
                id: r.get(0)?,
                legal_entity_id: r.get(1)?,
                name: r.get(2)?,
                institution: r.get(3)?,
                last4: r.get(4)?,
                kind: AccountKind::from_key(&r.get::<_, String>(5)?),
                ledger_account_id: r.get(6)?,
                archived: r.get(7)?,
                units: Vec::new(),
                mapping: None,
                new_lines: r.get::<_, i64>(8)? as u64,
                pending_ledger: match (r.get::<_, Option<i64>>(9)?, r.get::<_, Option<i64>>(10)?) {
                    (Some(l), Some(t)) => Some((l, t as u64)),
                    _ => None,
                },
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|mut a| {
            a.units = units_of(conn, a.id)?;
            a.mapping = mapping_of(conn, a.id)?;
            Ok(a)
        })
        .collect()
}

/// One account, for other modules (feeds, matching). No access check.
pub(crate) fn account(conn: &Connection, id: i64) -> CoreResult<BankAccount> {
    let (entity, _) = account_head(conn, id)?;
    accounts(conn, entity, Some(id))?
        .pop()
        .ok_or_else(|| CoreError::NotFound(format!("bank account {id}")))
}

// ---- accounts ----

/// A company's bank and card accounts, archived ones last.
pub fn list_accounts(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<BankAccount>> {
    access::authorize(conn, ctx, cap::BANK_READ, entity)?;
    accounts(conn, entity, None)
}

/// Adds an account (with its first location) or changes its details. Returns its id.
pub fn save_account(conn: &Connection, ctx: &Ctx, a: &AccountInput) -> CoreResult<i64> {
    let entity = match a.id {
        Some(id) => {
            let e = operable(conn, ctx, id)?;
            if e != a.legal_entity_id {
                return Err(CoreError::Invalid(
                    "a bank account can't move to another company".into(),
                ));
            }
            e
        }
        None => {
            access::authorize(conn, ctx, cap::BANK_OPERATE, a.legal_entity_id)?;
            a.legal_entity_id
        }
    };
    require_company(conn, entity)?;
    let name = text(&a.name, "an account name", true, MAX_TEXT_LEN)?;
    let institution = text(&a.institution, "the bank's name", false, MAX_TEXT_LEN)?;
    let last4 = a.last4.trim().to_string();
    if !(last4.is_empty() || (last4.len() == 4 && last4.chars().all(|c| c.is_ascii_digit()))) {
        return Err(CoreError::Invalid(
            "keep only the last 4 digits of the account number".into(),
        ));
    }
    check_ledger_account(conn, entity, a.ledger_account_id)?;
    let before = a.id.map(|id| account(conn, id)).transpose()?;
    let id = match a.id {
        None => {
            let first = a.first_unit.as_ref().ok_or_else(|| {
                CoreError::Invalid("a new bank account needs its location".into())
            })?;
            check_unit(conn, entity, first)?;
            conn.execute(
                "INSERT INTO bank_account (legal_entity_id, name, institution, last4, kind,
                     ledger_account_id, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    entity,
                    name,
                    institution,
                    last4,
                    a.kind.key(),
                    a.ledger_account_id,
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            let id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO bank_account_unit (bank_account_id, effective_on, unit_id)
                 VALUES (?1, ?2, ?3)",
                (id, &first.effective_on, first.unit_id),
            )?;
            id
        }
        Some(id) => {
            conn.execute(
                "UPDATE bank_account SET name = ?2, institution = ?3, last4 = ?4, kind = ?5,
                     updated_by = ?6, updated_at_ns = ?7
                 WHERE id = ?1",
                rusqlite::params![
                    id,
                    name,
                    institution,
                    last4,
                    a.kind.key(),
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            let current = before.as_ref().map(|b| b.ledger_account_id);
            let pending = before.as_ref().and_then(|b| b.pending_ledger.map(|p| p.0));
            if current == Some(a.ledger_account_id) {
                // Back to the current account: any waiting change is dropped.
                conn.execute(
                    "UPDATE bank_account SET pending_ledger_account_id = NULL,
                         pending_from_ns = NULL, pending_by = NULL WHERE id = ?1",
                    [id],
                )?;
            } else if pending != Some(a.ledger_account_id) {
                request_ledger_change(conn, ctx, entity, id, &name, a.ledger_account_id)?;
            }
            id
        }
    };
    let after = format!("{:?}", account(conn, id)?);
    let mut e = audit::Event::ok("bank.save_account")
        .node(entity)
        .record(&format!("bank_account:{id}"))
        .after(after.as_bytes());
    let b = before.map(|b| format!("{b:?}"));
    if let Some(b) = &b {
        e = e.before(b.as_bytes());
    }
    audit::record(conn, ctx, &e)?;
    Ok(id)
}

/// How long a changed books account waits before it takes effect (#211).
pub const LEDGER_CHANGE_WAIT_NS: u64 = 24 * 3_600 * 1_000_000_000;

/// Starts the 24-hour wait for a bank account's new books account and emails
/// the owner, who can cancel it.
fn request_ledger_change(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    id: i64,
    name: &str,
    ledger: i64,
) -> CoreResult<()> {
    let from = ctx.now_ns + LEDGER_CHANGE_WAIT_NS;
    conn.execute(
        "UPDATE bank_account SET pending_ledger_account_id = ?2, pending_from_ns = ?3,
             pending_by = ?4 WHERE id = ?1",
        rusqlite::params![id, ledger, from as i64, &ctx.actor],
    )?;
    let (code, account_name): (String, String) = conn.query_row(
        "SELECT code, name FROM account WHERE id = ?1",
        [ledger],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.ledger_change.request")
            .node(entity)
            .record(&format!("bank_account:{id}"))
            .after(format!("{ledger}|{from}").as_bytes()),
    )?;
    crate::email::notify_owner(
        conn,
        ctx,
        "A bank account's books account is changing",
        &format!(
            "The bank account \"{name}\" will post to {code} {account_name} in 24 hours. \
             If you didn't expect this, open Bank › Accounts in Business OS and cancel the change."
        ),
    )?;
    Ok(())
}

/// Cancels a waiting books account change (`bank.operate`). Audited.
pub fn cancel_ledger_change(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let entity = operable(conn, ctx, id)?;
    let n = conn.execute(
        "UPDATE bank_account SET pending_ledger_account_id = NULL, pending_from_ns = NULL,
             pending_by = NULL WHERE id = ?1 AND pending_ledger_account_id IS NOT NULL",
        [id],
    )?;
    if n == 0 {
        return Err(CoreError::Invalid("no change is waiting".into()));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.ledger_change.cancel")
            .node(entity)
            .record(&format!("bank_account:{id}")),
    )?;
    Ok(())
}

/// Puts waiting books account changes into effect once their 24 hours pass.
/// System only (the hourly timer). Returns how many took effect.
pub fn apply_due_ledger_changes(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let due: Vec<(i64, i64, i64, String)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, legal_entity_id, pending_ledger_account_id, pending_by FROM bank_account
             WHERE pending_ledger_account_id IS NOT NULL AND pending_from_ns <= ?1",
        )?;
        let rows = stmt.query_map([now_ns as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let ctx = Ctx {
        actor: audit::SYSTEM_ACTOR.into(),
        now_ns,
    };
    let mut n = 0;
    for (id, entity, ledger, by) in due {
        // Still a bank or card account of the company? Otherwise drop the change.
        if check_ledger_account(conn, entity, ledger).is_ok() {
            conn.execute(
                "UPDATE bank_account SET ledger_account_id = ?2 WHERE id = ?1",
                (id, ledger),
            )?;
            n += 1;
        }
        conn.execute(
            "UPDATE bank_account SET pending_ledger_account_id = NULL, pending_from_ns = NULL,
                 pending_by = NULL WHERE id = ?1",
            [id],
        )?;
        audit::record(
            conn,
            &ctx,
            &audit::Event::ok("bank.ledger_change.apply")
                .node(entity)
                .record(&format!("bank_account:{id}"))
                .after(format!("{ledger}|{by}").as_bytes()),
        )?;
    }
    Ok(n)
}

/// Moves an account to another location or office from a date on. The same date
/// replaces that day's assignment.
pub fn assign_unit(conn: &Connection, ctx: &Ctx, id: i64, u: &UnitFrom) -> CoreResult<()> {
    let entity = operable(conn, ctx, id)?;
    check_unit(conn, entity, u)?;
    conn.execute(
        "INSERT INTO bank_account_unit (bank_account_id, effective_on, unit_id) VALUES (?1, ?2, ?3)
         ON CONFLICT (bank_account_id, effective_on) DO UPDATE SET unit_id = ?3",
        (id, &u.effective_on, u.unit_id),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.assign_unit")
            .node(entity)
            .record(&format!("bank_account:{id}"))
            .after(format!("{}|{}", u.effective_on, u.unit_id).as_bytes()),
    )?;
    Ok(())
}

/// Archives (closed at the bank) or restores an account. Its lines stay.
pub fn set_archived(conn: &Connection, ctx: &Ctx, id: i64, archived: bool) -> CoreResult<()> {
    let (entity, _) = account_head(conn, id)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    conn.execute(
        "UPDATE bank_account SET archived = ?2, updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1",
        rusqlite::params![id, archived, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if archived {
            "bank.archive_account"
        } else {
            "bank.restore_account"
        })
        .node(entity)
        .record(&format!("bank_account:{id}")),
    )?;
    Ok(())
}

/// Saves how this bank's files read, for the next import.
pub fn save_mapping(conn: &Connection, ctx: &Ctx, id: i64, m: &Mapping) -> CoreResult<()> {
    let entity = operable(conn, ctx, id)?;
    let date = text(&m.date_column, "the date column", true, MAX_TEXT_LEN)?;
    let desc = text(
        &m.description_column,
        "the description column",
        true,
        MAX_TEXT_LEN,
    )?;
    let amount = column(&m.amount_column, "the amount column")?;
    let debit = column(&m.debit_column, "the money-out column")?;
    let credit = column(&m.credit_column, "the money-in column")?;
    let id_col = column(&m.id_column, "the transaction id column")?;
    if amount.is_none() && (debit.is_none() || credit.is_none()) {
        return Err(CoreError::Invalid(
            "pick an amount column, or both a money-out and a money-in column".into(),
        ));
    }
    let format = text(&m.date_format, "the date format", true, 20)?;
    conn.execute(
        "INSERT INTO bank_mapping (bank_account_id, date_column, description_column, amount_column,
             debit_column, credit_column, id_column, date_format, money_out_negative,
             updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (bank_account_id) DO UPDATE SET date_column = ?2, description_column = ?3,
             amount_column = ?4, debit_column = ?5, credit_column = ?6, id_column = ?7,
             date_format = ?8, money_out_negative = ?9, updated_by = ?10, updated_at_ns = ?11",
        rusqlite::params![
            id,
            date,
            desc,
            amount,
            debit,
            credit,
            id_col,
            format,
            m.money_out_negative,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.save_mapping")
            .node(entity)
            .record(&format!("bank_account:{id}")),
    )?;
    Ok(())
}

// ---- lines ----

/// Stores one line in an account's inbox unless it is already there. Returns
/// true when it was new. Used by file import and by feeds (#88); the caller
/// has checked access.
pub(crate) fn insert_line(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    row: &ImportRow,
    source: Source,
    import_id: Option<i64>,
) -> CoreResult<bool> {
    ledger::period_of(&row.posted_on)?;
    crate::reconcile::require_unlocked(conn, bank_account_id, &row.posted_on)?;
    if row.amount_cents == 0 || row.amount_cents.unsigned_abs() > ledger::MAX_LINE_CENTS as u64 {
        return Err(CoreError::Invalid(
            "an amount is not zero and at most $1,000,000,000".into(),
        ));
    }
    let description = clean_description(&row.description);
    if description.is_empty() {
        return Err(CoreError::Invalid("a line needs a description".into()));
    }
    let provider_id = row
        .provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if provider_id.is_some_and(|p| p.len() > 200 || p.chars().any(char::is_control)) {
        return Err(CoreError::Invalid(
            "a transaction id is up to 200 characters".into(),
        ));
    }
    if row.occurrence == 0 || row.occurrence > 10_000 {
        return Err(CoreError::Invalid(
            "a line's occurrence is 1 to 10,000".into(),
        ));
    }
    let key = dedup_key(
        &row.posted_on,
        row.amount_cents,
        &description,
        provider_id,
        row.occurrence,
    );
    let n = conn.execute(
        "INSERT OR IGNORE INTO bank_line (bank_account_id, posted_on, amount_cents, description,
             provider_id, source, import_id, dedup_key, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            bank_account_id,
            row.posted_on,
            row.amount_cents,
            description,
            provider_id,
            source.key(),
            import_id,
            key.as_slice(),
            ctx.now_ns as i64
        ],
    )?;
    Ok(n == 1)
}

fn progress(conn: &Connection, import_id: i64) -> CoreResult<ImportProgress> {
    let (total, new, dup, status): (u32, i64, i64, String) = conn
        .query_row(
            "SELECT total_batches, lines_new, lines_duplicate, status FROM bank_import WHERE id = ?1",
            [import_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("import {import_id}")))?;
    let mut stmt = conn.prepare_cached(
        "SELECT batch_index FROM bank_import_batch WHERE import_id = ?1 ORDER BY batch_index",
    )?;
    let done = stmt
        .query_map([import_id], |r| r.get(0))?
        .collect::<Result<Vec<u32>, _>>()?;
    Ok(ImportProgress {
        import_id,
        total_batches: total,
        done_batches: done,
        lines_new: new as u64,
        lines_duplicate: dup as u64,
        finished: status == "done",
    })
}

/// Starts importing a file into an account, or returns the unfinished import of
/// the same file so the browser sends only the batches still missing.
pub fn start_import(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    file_name: &str,
    file_digest: &[u8],
    total_batches: u32,
) -> CoreResult<ImportProgress> {
    let entity = operable(conn, ctx, bank_account_id)?;
    let file_name = text(file_name, "the file name", true, 200)?;
    if file_digest.len() != 32 {
        return Err(CoreError::Invalid("the file digest is 32 bytes".into()));
    }
    if total_batches == 0 || total_batches > MAX_BATCHES {
        return Err(CoreError::Invalid(format!(
            "an import has 1 to {MAX_BATCHES} batches"
        )));
    }
    let running: Option<(i64, u32)> = conn
        .query_row(
            "SELECT id, total_batches FROM bank_import
             WHERE bank_account_id = ?1 AND file_digest = ?2 AND status = 'running'
             ORDER BY id DESC LIMIT 1",
            (bank_account_id, file_digest),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((id, total)) = running {
        if total == total_batches {
            return progress(conn, id);
        }
    }
    conn.execute(
        "INSERT INTO bank_import (bank_account_id, file_name, file_digest, total_batches, status,
             created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, 'running', ?5, ?6)",
        rusqlite::params![
            bank_account_id,
            file_name,
            file_digest,
            total_batches,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.start_import")
            .node(entity)
            .record(&format!("bank_import:{id}"))
            .after(file_digest),
    )?;
    progress(conn, id)
}

/// Stores one batch of an import. A batch sent twice stores nothing the second
/// time; a line already in the account (from this or an earlier file, or a feed)
/// is counted as a duplicate and skipped. The import finishes with its last batch.
pub fn import_batch(
    conn: &Connection,
    ctx: &Ctx,
    import_id: i64,
    batch_index: u32,
    rows: &[ImportRow],
) -> CoreResult<ImportProgress> {
    let (account_id, total, status): (i64, u32, String) = conn
        .query_row(
            "SELECT bank_account_id, total_batches, status FROM bank_import WHERE id = ?1",
            [import_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("import {import_id}")))?;
    let entity = operable(conn, ctx, account_id)?;
    if batch_index >= total {
        return Err(CoreError::Invalid(format!(
            "batch {batch_index} is past the end of this import"
        )));
    }
    if rows.is_empty() || rows.len() > MAX_BATCH_ROWS {
        return Err(CoreError::Invalid(format!(
            "a batch has 1 to {MAX_BATCH_ROWS} lines"
        )));
    }
    let seen = conn.execute(
        "INSERT OR IGNORE INTO bank_import_batch (import_id, batch_index) VALUES (?1, ?2)",
        (import_id, batch_index),
    )?;
    if seen == 0 || status == "done" {
        return progress(conn, import_id);
    }
    let (mut new, mut dup) = (0i64, 0i64);
    for (i, row) in rows.iter().enumerate() {
        match insert_line(conn, ctx, account_id, row, Source::File, Some(import_id)) {
            Ok(true) => new += 1,
            Ok(false) => dup += 1,
            Err(CoreError::Invalid(m)) => {
                return Err(CoreError::Invalid(format!("line {}: {m}", i + 1)))
            }
            Err(e) => return Err(e),
        }
    }
    let done: u32 = conn.query_row(
        "SELECT COUNT(*) FROM bank_import_batch WHERE import_id = ?1",
        [import_id],
        |r| r.get(0),
    )?;
    let finished = done == total;
    conn.execute(
        "UPDATE bank_import SET lines_new = lines_new + ?2, lines_duplicate = lines_duplicate + ?3,
             status = ?4, finished_at_ns = ?5
         WHERE id = ?1",
        rusqlite::params![
            import_id,
            new,
            dup,
            if finished { "done" } else { "running" },
            finished.then_some(ctx.now_ns as i64)
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.import_batch")
            .node(entity)
            .record(&format!("bank_import:{import_id}"))
            .after(format!("batch:{batch_index};new:{new};duplicate:{dup}").as_bytes()),
    )?;
    progress(conn, import_id)
}

/// Inbox lines of a company, newest first.
pub fn list_lines(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    f: &LineFilter,
) -> CoreResult<Vec<BankLine>> {
    access::authorize(conn, ctx, cap::BANK_READ, entity)?;
    let limit = f.limit.clamp(1, MAX_PAGE);
    let mut stmt = conn.prepare_cached(
        "SELECT l.id, l.bank_account_id, l.posted_on, l.amount_cents, l.description, l.source,
                l.status
         FROM bank_line l JOIN bank_account a ON a.id = l.bank_account_id
         WHERE a.legal_entity_id = ?1
           AND (?2 IS NULL OR l.bank_account_id = ?2)
           AND (?3 IS NULL OR l.status = ?3)
           AND (?4 IS NULL OR l.id < ?4)
         ORDER BY l.id DESC LIMIT ?5",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![
            entity,
            f.bank_account_id,
            f.status.map(LineStatus::key),
            f.before_id,
            limit
        ],
        |r| {
            Ok(BankLine {
                id: r.get(0)?,
                bank_account_id: r.get(1)?,
                posted_on: r.get(2)?,
                amount_cents: r.get(3)?,
                description: r.get(4)?,
                source: Source::from_key(&r.get::<_, String>(5)?),
                status: LineStatus::from_key(&r.get::<_, String>(6)?),
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, ADMIN, CONTROLLER, CPA, MANAGER, OWNER};

    fn ledger_account(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                (s.company_a, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    fn new_account(s: &Sample) -> i64 {
        save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating checking".into(),
                institution: "Sample Bank".into(),
                last4: "1234".into(),
                kind: AccountKind::Checking,
                ledger_account_id: ledger_account(s, "1000"),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap()
    }

    fn row(date: &str, cents: i64, desc: &str, occurrence: u32) -> ImportRow {
        ImportRow {
            posted_on: date.into(),
            amount_cents: cents,
            description: desc.into(),
            provider_id: None,
            occurrence,
        }
    }

    fn file_rows(n: usize) -> Vec<ImportRow> {
        (0..n)
            .map(|i| {
                row(
                    &format!("2026-{:02}-{:02}", 1 + i % 12, 1 + i % 28),
                    -(100 + i as i64),
                    &format!("Card purchase {i}"),
                    1,
                )
            })
            .collect()
    }

    fn import(
        s: &Sample,
        account: i64,
        digest: u8,
        rows: &[ImportRow],
        per: usize,
    ) -> ImportProgress {
        let batches: Vec<&[ImportRow]> = rows.chunks(per).collect();
        let a = ctx(ACCOUNTANT);
        let p = start_import(
            &s.conn,
            &a,
            account,
            "statement.csv",
            &[digest; 32],
            batches.len() as u32,
        )
        .unwrap();
        let mut last = p.clone();
        for (i, b) in batches.iter().enumerate() {
            if !p.done_batches.contains(&(i as u32)) {
                last = import_batch(&s.conn, &a, p.import_id, i as u32, b).unwrap();
            }
        }
        last
    }

    #[test]
    fn accountants_add_accounts_and_others_read_or_are_denied() {
        let s = sample();
        let id = new_account(&s);
        let list = list_accounts(&s.conn, &ctx(CONTROLLER), s.company_a).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);
        assert_eq!(list[0].units[0].unit_id, s.location_1);
        assert!(list_accounts(&s.conn, &ctx(CPA), s.company_a).is_ok());
        assert!(list_accounts(&s.conn, &ctx(OWNER), s.company_a).is_ok());
        assert!(list_accounts(&s.conn, &ctx(ADMIN), s.company_a).is_ok());
        for who in [MANAGER] {
            assert!(matches!(
                list_accounts(&s.conn, &ctx(who), s.company_a),
                Err(CoreError::Denied(_))
            ));
        }
        // Readers can't change anything.
        assert!(matches!(
            set_archived(&s.conn, &ctx(CONTROLLER), id, true),
            Err(CoreError::Denied(_))
        ));
        // Another company's accountant view is denied.
        assert!(matches!(
            list_accounts(&s.conn, &ctx(ACCOUNTANT), s.company_b),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn account_rules() {
        let s = sample();
        let a = ctx(ACCOUNTANT);
        let mut input = AccountInput {
            id: None,
            legal_entity_id: s.company_a,
            name: "Card".into(),
            institution: String::new(),
            last4: "12345".into(),
            kind: AccountKind::CreditCard,
            ledger_account_id: ledger_account(&s, "2100"),
            first_unit: Some(UnitFrom {
                effective_on: "2026-01-01".into(),
                unit_id: s.location_1,
            }),
        };
        assert!(
            save_account(&s.conn, &a, &input).is_err(),
            "full account numbers refused"
        );
        input.last4 = "9876".into();
        input.ledger_account_id = ledger_account(&s, "6100");
        assert!(
            save_account(&s.conn, &a, &input).is_err(),
            "rent is no bank account"
        );
        input.ledger_account_id = ledger_account(&s, "2100");
        input.first_unit = Some(UnitFrom {
            effective_on: "2026-01-01".into(),
            unit_id: s.location_3,
        });
        assert!(
            save_account(&s.conn, &a, &input).is_err(),
            "other company's location"
        );
        input.first_unit = None;
        assert!(
            save_account(&s.conn, &a, &input).is_err(),
            "location required"
        );
        input.first_unit = Some(UnitFrom {
            effective_on: "2026-01-01".into(),
            unit_id: s.location_1,
        });
        let id = save_account(&s.conn, &a, &input).unwrap();
        // Moves to Location 2 from March; lines before stay with Location 1.
        assign_unit(
            &s.conn,
            &a,
            id,
            &UnitFrom {
                effective_on: "2026-03-01".into(),
                unit_id: s.location_2,
            },
        )
        .unwrap();
        assert_eq!(
            unit_on(&s.conn, id, "2026-02-28").unwrap(),
            Some(s.location_1)
        );
        assert_eq!(
            unit_on(&s.conn, id, "2026-03-01").unwrap(),
            Some(s.location_2)
        );
        assert_eq!(
            unit_on(&s.conn, id, "2025-12-01").unwrap(),
            Some(s.location_1)
        );
        set_archived(&s.conn, &a, id, true).unwrap();
        assert!(start_import(&s.conn, &a, id, "f.csv", &[1; 32], 1).is_err());
    }

    /// Acceptance criterion: the same file twice duplicates nothing.
    #[test]
    fn the_same_file_twice_duplicates_nothing() {
        let s = sample();
        let id = new_account(&s);
        let mut rows = file_rows(50);
        // Two identical coffees on one day are two lines.
        rows.push(row("2026-05-02", -450, "Coffee", 1));
        rows.push(row("2026-05-02", -450, "Coffee", 2));
        let first = import(&s, id, 7, &rows, 20);
        assert!(first.finished);
        assert_eq!((first.lines_new, first.lines_duplicate), (52, 0));
        // A new upload of the same file is a new import; every line is a duplicate.
        let second = import(&s, id, 7, &rows, 20);
        assert_ne!(second.import_id, first.import_id);
        assert_eq!((second.lines_new, second.lines_duplicate), (0, 52));
        let lines = list_lines(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            &LineFilter {
                limit: 500,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(lines.len(), 52);
        assert_eq!(
            list_accounts(&s.conn, &ctx(OWNER), s.company_a).unwrap()[0].new_lines,
            52
        );
    }

    #[test]
    fn provider_ids_win_over_date_and_amount() {
        let s = sample();
        let id = new_account(&s);
        let a = ctx(ACCOUNTANT);
        let mut r = row("2026-05-02", 10_000, "Deposit", 1);
        r.provider_id = Some("FIT-1".into());
        assert!(insert_line(&s.conn, &a, id, &r, Source::File, None).unwrap());
        // The bank corrected the description; same id, so the same line.
        r.description = "Deposit, branch 12".into();
        assert!(!insert_line(&s.conn, &a, id, &r, Source::File, None).unwrap());
        r.provider_id = Some("FIT-2".into());
        assert!(insert_line(&s.conn, &a, id, &r, Source::File, None).unwrap());
    }

    /// Acceptance criterion: a 5,000-line file lands in batches and resumes if
    /// interrupted.
    #[test]
    fn a_5000_line_file_lands_in_batches_and_resumes() {
        let s = sample();
        let id = new_account(&s);
        let rows = file_rows(5_000);
        let batches: Vec<&[ImportRow]> = rows.chunks(1_000).collect();
        let a = ctx(ACCOUNTANT);
        let p = start_import(&s.conn, &a, id, "year.csv", &[9; 32], 5).unwrap();
        import_batch(&s.conn, &a, p.import_id, 0, batches[0]).unwrap();
        import_batch(&s.conn, &a, p.import_id, 1, batches[1]).unwrap();
        // The browser closes. Batch 2 was sent but its call failed: a bad row
        // rolls the whole batch back.
        let mut broken = batches[2].to_vec();
        broken[500].posted_on = "2026-02-30".into();
        let failed = {
            let tx = s.conn.unchecked_transaction().unwrap();
            let r = import_batch(&tx, &a, p.import_id, 2, &broken);
            drop(tx); // rolled back, as the canister's transaction would be
            r
        };
        assert!(matches!(failed, Err(CoreError::Invalid(m)) if m.starts_with("line 501")));
        // Starting again with the same file returns the unfinished import.
        let again = start_import(&s.conn, &a, id, "year.csv", &[9; 32], 5).unwrap();
        assert_eq!(again.import_id, p.import_id);
        assert_eq!(again.done_batches, vec![0, 1]);
        assert!(!again.finished);
        // A batch sent twice stores nothing the second time.
        let twice = import_batch(&s.conn, &a, p.import_id, 1, batches[1]).unwrap();
        assert_eq!(twice.lines_new, 2_000);
        for i in 2..5 {
            import_batch(&s.conn, &a, p.import_id, i, batches[i as usize]).unwrap();
        }
        let done = start_import(&s.conn, &a, id, "year.csv", &[9; 32], 5).unwrap();
        assert_ne!(
            done.import_id, p.import_id,
            "a finished import isn't resumed"
        );
        let total: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM bank_line", [], |r| r.get(0))
            .unwrap();
        assert_eq!(total, 5_000);
    }

    #[test]
    fn malformed_rows_are_refused_with_their_line_number() {
        let s = sample();
        let id = new_account(&s);
        let a = ctx(ACCOUNTANT);
        let p = start_import(&s.conn, &a, id, "f.csv", &[3; 32], 1).unwrap();
        for bad in [
            row("02/01/2026", -100, "x", 1),
            row("2026-02-01", 0, "x", 1),
            row("2026-02-01", -100, "   ", 1),
            row("2026-02-01", -100, "x", 0),
        ] {
            let tx = s.conn.unchecked_transaction().unwrap();
            let r = import_batch(&tx, &a, p.import_id, 0, &[bad]);
            drop(tx);
            assert!(matches!(r, Err(CoreError::Invalid(m)) if m.starts_with("line 1")));
        }
        assert!(
            import_batch(&s.conn, &a, p.import_id, 1, &[row("2026-02-01", 5, "x", 1)]).is_err()
        );
    }

    #[test]
    fn descriptions_are_cleaned() {
        assert_eq!(
            clean_description("  ACME\t\tSTORE\n #12 "),
            "ACME STORE #12"
        );
        assert_eq!(
            clean_description(&"x".repeat(400)).len(),
            MAX_DESCRIPTION_LEN
        );
        assert_eq!(
            dedup_key("2026-01-01", 5, "Acme  Store", None, 1),
            dedup_key("2026-01-01", 5, "acme store", None, 1)
        );
    }

    #[test]
    fn mappings_are_saved_per_account() {
        let s = sample();
        let id = new_account(&s);
        let a = ctx(ACCOUNTANT);
        let mut m = Mapping {
            date_column: "Date".into(),
            description_column: "Description".into(),
            amount_column: None,
            debit_column: Some("Withdrawals".into()),
            credit_column: None,
            id_column: None,
            date_format: "MM/DD/YYYY".into(),
            money_out_negative: true,
        };
        assert!(
            save_mapping(&s.conn, &a, id, &m).is_err(),
            "needs both columns"
        );
        m.credit_column = Some("Deposits".into());
        save_mapping(&s.conn, &a, id, &m).unwrap();
        let got = list_accounts(&s.conn, &a, s.company_a).unwrap()[0]
            .mapping
            .clone();
        assert_eq!(got, Some(m));
    }

    /// Hostile import batches (#48): too many rows, long or odd text, impossible
    /// dates and amounts. A refused batch stores nothing, and nothing panics.
    #[test]
    fn hostile_import_batches_are_refused_whole() {
        let mut s = sample();
        let account = new_account(&s);
        let a = ctx(ACCOUNTANT);
        let lines = |s: &Sample| -> i64 {
            s.conn
                .query_row("SELECT count(*) FROM bank_line", [], |r| r.get(0))
                .unwrap()
        };
        let p = start_import(&s.conn, &a, account, "hostile.csv", &[9; 32], MAX_BATCHES).unwrap();
        let too_many: Vec<ImportRow> = (0..=MAX_BATCH_ROWS as i64)
            .map(|i| row("2026-03-01", i + 1, "x", 1))
            .collect();
        let long = "x".repeat(MAX_DESCRIPTION_LEN + 1);
        let hostile: Vec<Vec<ImportRow>> = vec![
            too_many,
            vec![],
            vec![
                row("2026-03-01", 100, "ok", 1),
                row("2026-03-02", 200, &long, 1),
            ],
            vec![
                row("2026-03-01", 100, "ok", 1),
                row("2026-02-30", 5, "bad date", 1),
            ],
            vec![row("2026-03-01", 100, "ok", 1), row("", 5, "no date", 1)],
            vec![
                row("2026-03-01", 100, "ok", 1),
                row("2026-03-01", i64::MIN, "min", 1),
            ],
            vec![
                row("2026-03-01", 100, "ok", 1),
                row("2026-03-01", 0, "zero", 0),
            ],
            vec![ImportRow {
                provider_id: Some("p".repeat(10_000)),
                ..row("2026-03-01", 100, "ok", 1)
            }],
        ];
        for (i, rows) in hostile.iter().enumerate() {
            let before = lines(&s);
            let r = crate::with_tx(&mut s.conn, |tx| {
                import_batch(tx, &a, p.import_id, i as u32, rows)
            });
            if r.is_err() {
                assert_eq!(lines(&s), before, "batch {i} left lines behind");
            }
            if i == 5 {
                assert!(r.is_err(), "the smallest i64 is refused, not wrapped");
            }
        }
        // A batch index past the end is refused too.
        assert!(import_batch(
            &s.conn,
            &a,
            p.import_id,
            MAX_BATCHES,
            &[row("2026-03-01", 1, "x", 1)]
        )
        .is_err());
    }
}
