//! Ledger: chart of accounts, journals and running balances (design doc "Books";
//! decisions 0002, 0003 #6 and #7; review S3 and S4).
//!
//! A journal goes draft, submitted, then approved by someone other than its maker.
//! An approver whose limit is under the journal's total escalates it to the next
//! level; the approval that clears the limit posts it, updating the running
//! balances in the same call. Posted journals never change: corrections are
//! reversals, which go through the same approval.

use crate::access::{self, cap};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountType {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
}

impl AccountType {
    pub fn key(self) -> &'static str {
        match self {
            AccountType::Asset => "asset",
            AccountType::Liability => "liability",
            AccountType::Equity => "equity",
            AccountType::Revenue => "revenue",
            AccountType::Expense => "expense",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        use AccountType::*;
        [Asset, Liability, Equity, Revenue, Expense]
            .into_iter()
            .find(|t| t.key() == k)
    }
}

/// Most lines one journal may hold (keeps replies well under 2 MiB).
pub const MAX_LINES: usize = 500;
/// Largest page of lines or journals a read returns.
pub const MAX_PAGE: u32 = 200;
/// A page stops adding journals once it holds this many lines, so a reply stays
/// well under ICP's 2 MiB limit (about 150 bytes a line in Candid). It always
/// holds at least one journal (at most MAX_LINES lines).
pub const MAX_PAGE_LINES: usize = 5_000;
/// Longest line memo, in characters (a journal memo is at most 500).
pub const MAX_LINE_MEMO: usize = 200;
/// A page also stops once its estimated Candid size passes this, so long memos
/// can't push a reply past 2 MiB. One journal is at most about 0.5 MB.
pub const MAX_PAGE_BYTES: usize = 1_000_000;

/// Longest review note, in characters. A journal has at most one review per
/// approver plus one send-back, so its review history stays small.
pub const MAX_NOTE: usize = 500;

fn check_note(note: &str) -> CoreResult<()> {
    if note.trim().chars().count() > MAX_NOTE {
        return Err(CoreError::Invalid("the note is too long".into()));
    }
    Ok(())
}

/// Rough Candid size of a journal: fixed fields plus memos and reviews.
fn reply_bytes(j: &Journal) -> usize {
    300 + j.memo.len()
        + j.lines.iter().map(|l| 100 + l.memo.len()).sum::<usize>()
        + j.reviews.iter().map(|r| 150 + r.note.len()).sum::<usize>()
}
/// Largest amount on one line: $1 billion, far above any real entry.
pub const MAX_LINE_CENTS: i64 = 100_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: i64,
    pub legal_entity_id: i64,
    pub code: String,
    pub name: String,
    pub account_type: AccountType,
    pub archived: bool,
    /// A bank or card account: the only kind a bank account maps to (#211).
    pub bank: bool,
}

/// Seeds the template chart for a new legal entity. Called by `org` when a
/// company is created, as the system part of that same change.
pub fn seed_chart(conn: &Connection, ctx: &Ctx, legal_entity_id: i64) -> CoreResult<usize> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO account (legal_entity_id, code, name, account_type, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (code, name, t) in crate::chart::US_SMALL_BUSINESS {
        stmt.execute((legal_entity_id, code, name, t.key(), ctx.now_ns as i64))?;
    }
    // Mark the bank and card accounts (#211). A migration before the column
    // existed seeds without it, and the migration that adds it marks them.
    let has_flag: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('account') WHERE name = 'bank')",
        [],
        |r| r.get(0),
    )?;
    if has_flag {
        for code in BANK_CODES {
            conn.execute(
                "UPDATE account SET bank = 1 WHERE legal_entity_id = ?1 AND code = ?2",
                (legal_entity_id, code),
            )?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ledger.seed_chart").node(legal_entity_id),
    )?;
    Ok(crate::chart::US_SMALL_BUSINESS.len())
}

fn entity_of_account(conn: &Connection, account_id: i64) -> CoreResult<(i64, bool)> {
    conn.query_row(
        "SELECT legal_entity_id, status = 'active' FROM account WHERE id = ?1",
        [account_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("account {account_id}")))
}

/// The company exists and is active: archived companies keep their history
/// readable but take no new accounts, journals or postings.
fn require_legal_entity(conn: &Connection, id: i64) -> CoreResult<()> {
    let kind: Option<(String, String)> = conn
        .query_row("SELECT kind, status FROM node WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    match kind {
        Some((k, _)) if k != "legal_entity" => {
            Err(CoreError::Invalid("books belong to a company".into()))
        }
        Some((_, status)) if status != "active" => Err(CoreError::Invalid(
            "this company is archived; restore it to change its books".into(),
        )),
        Some(_) => Ok(()),
        None => Err(CoreError::NotFound(format!("company {id}"))),
    }
}

/// Accounts of a company.
pub fn list_accounts(
    conn: &Connection,
    ctx: &Ctx,
    legal_entity_id: i64,
) -> CoreResult<Vec<Account>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, legal_entity_id)?;
    let mut stmt = conn.prepare_cached(
        "SELECT id, legal_entity_id, code, name, account_type, status, bank FROM account
         WHERE legal_entity_id = ?1 ORDER BY code",
    )?;
    let rows = stmt.query_map([legal_entity_id], |r| {
        Ok(Account {
            id: r.get(0)?,
            legal_entity_id: r.get(1)?,
            code: r.get(2)?,
            name: r.get(3)?,
            account_type: AccountType::from_key(&r.get::<_, String>(4)?)
                .unwrap_or(AccountType::Expense),
            archived: r.get::<_, String>(5)? == "archived",
            bank: r.get::<_, i64>(6)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[derive(Clone, Debug)]
pub struct AccountInput {
    pub legal_entity_id: i64,
    pub code: String,
    pub name: String,
    pub account_type: AccountType,
    /// A new bank or card account. Only the owner marks an existing account (#211).
    pub bank: bool,
}

/// Default chart accounts that are bank or card accounts.
pub const BANK_CODES: &[&str] = &["1000", "1010", "2100"];

/// Adds an account to a company's chart.
pub fn create_account(conn: &Connection, ctx: &Ctx, a: &AccountInput) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, a.legal_entity_id)?;
    require_legal_entity(conn, a.legal_entity_id)?;
    let code = a.code.trim();
    let name = a.name.trim();
    if code.is_empty()
        || code.len() > 12
        || !code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return Err(CoreError::Invalid(
            "an account code is 1 to 12 letters, digits, dots or dashes".into(),
        ));
    }
    if name.is_empty() || name.chars().count() > 120 {
        return Err(CoreError::Invalid(
            "an account name of 1 to 120 characters is required".into(),
        ));
    }
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM account WHERE legal_entity_id = ?1 AND code = ?2)",
        (a.legal_entity_id, code),
        |r| r.get(0),
    )?;
    if exists {
        return Err(CoreError::Invalid(format!("account {code} already exists")));
    }
    if a.bank && !matches!(a.account_type, AccountType::Asset | AccountType::Liability) {
        return Err(CoreError::Invalid(
            "a bank or card account is an asset or a liability".into(),
        ));
    }
    conn.execute(
        "INSERT INTO account (legal_entity_id, code, name, account_type, created_at_ns, bank)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (
            a.legal_entity_id,
            code,
            name,
            a.account_type.key(),
            ctx.now_ns as i64,
            a.bank as i64,
        ),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ledger.create_account")
            .node(a.legal_entity_id)
            .record(&format!("account:{id}"))
            .after(format!("{code}|{name}|{}", a.account_type.key()).as_bytes()),
    )?;
    Ok(id)
}

/// Marks an existing account as a bank or card account, or not. Owner only:
/// it decides what a bank account may post to (#211). Audited.
pub fn set_bank_flag(conn: &Connection, ctx: &Ctx, account_id: i64, bank: bool) -> CoreResult<()> {
    let (entity, _) = entity_of_account(conn, account_id)?;
    if !crate::ops::has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin marks bank and card accounts".into(),
        ));
    }
    let t: String = conn.query_row(
        "SELECT account_type FROM account WHERE id = ?1",
        [account_id],
        |r| r.get(0),
    )?;
    if bank && t != "asset" && t != "liability" {
        return Err(CoreError::Invalid(
            "a bank or card account is an asset or a liability".into(),
        ));
    }
    if !bank {
        let used: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM bank_account WHERE ledger_account_id = ?1
                 OR pending_ledger_account_id = ?1)",
            [account_id],
            |r| r.get(0),
        )?;
        if used {
            return Err(CoreError::Invalid(
                "a bank account maps to this account; change that first".into(),
            ));
        }
    }
    conn.execute(
        "UPDATE account SET bank = ?2 WHERE id = ?1",
        (account_id, bank as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ledger.set_bank_flag")
            .node(entity)
            .record(&format!("account:{account_id}"))
            .after(if bank { b"bank" } else { b"not bank" }),
    )?;
    Ok(())
}

/// Archives or restores an account. Archived accounts take no new lines; their
/// history and balances stay.
pub fn set_account_archived(
    conn: &Connection,
    ctx: &Ctx,
    account_id: i64,
    archived: bool,
) -> CoreResult<()> {
    let (entity, _) = entity_of_account(conn, account_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, entity)?;
    conn.execute(
        "UPDATE account SET status = ?2 WHERE id = ?1",
        (account_id, if archived { "archived" } else { "active" }),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if archived {
            "ledger.archive_account"
        } else {
            "ledger.restore_account"
        })
        .node(entity)
        .record(&format!("account:{account_id}")),
    )?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineInput {
    pub account_id: i64,
    pub unit_id: i64,
    pub debit_cents: i64,
    pub credit_cents: i64,
    pub memo: String,
    pub business_line_id: Option<i64>,
    pub program_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalInput {
    pub legal_entity_id: i64,
    /// YYYY-MM-DD.
    pub entry_date: String,
    pub memo: String,
    pub lines: Vec<LineInput>,
    /// Submit for approval right away (one call for the usual case).
    pub submit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Draft,
    Submitted,
    Escalated,
    Posted,
    Rejected,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Submitted => "submitted",
            Status::Escalated => "escalated",
            Status::Posted => "posted",
            Status::Rejected => "rejected",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "draft" => Status::Draft,
            "submitted" => Status::Submitted,
            "escalated" => Status::Escalated,
            "posted" => Status::Posted,
            _ => Status::Rejected,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub id: i64,
    pub legal_entity_id: i64,
    pub entry_date: String,
    pub period: u32,
    pub memo: String,
    pub status: Status,
    pub total_cents: i64,
    pub created_by: String,
    pub reverses_journal_id: Option<i64>,
    pub reversed_by_journal_id: Option<i64>,
    /// The other company's half of an intercompany entry (#297).
    pub partner_journal_id: Option<i64>,
    pub lines: Vec<LineInput>,
    /// Approvals, escalations and send-backs with their notes, oldest first.
    pub reviews: Vec<Review>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub reviewer: String,
    /// approved, escalated or rejected.
    pub decision: String,
    pub note: String,
    pub at_ns: u64,
}

/// Parses YYYY-MM-DD and returns its period YYYYMM.
pub fn period_of(date: &str) -> CoreResult<u32> {
    let bad = || CoreError::Invalid(format!("dates are YYYY-MM-DD, got {date}"));
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return Err(bad());
    }
    let num = |s: &str| s.parse::<u32>().map_err(|_| bad());
    let (y, m, d) = (num(&date[0..4])?, num(&date[5..7])?, num(&date[8..10])?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return Err(bad()),
    };
    if !(2000..=2100).contains(&y) || d == 0 || d > days {
        return Err(bad());
    }
    Ok(y * 100 + m)
}

fn validate_lines(conn: &Connection, entity: i64, lines: &[LineInput]) -> CoreResult<i64> {
    if lines.len() < 2 || lines.len() > MAX_LINES {
        return Err(CoreError::Invalid(format!(
            "a journal has 2 to {MAX_LINES} lines"
        )));
    }
    let (mut debits, mut credits) = (0i64, 0i64);
    for (i, l) in lines.iter().enumerate() {
        let n = i + 1;
        let one_side = (l.debit_cents > 0) != (l.credit_cents > 0);
        if l.debit_cents < 0 || l.credit_cents < 0 || !one_side {
            return Err(CoreError::Invalid(format!(
                "line {n}: enter a debit or a credit, not both"
            )));
        }
        if l.debit_cents > MAX_LINE_CENTS || l.credit_cents > MAX_LINE_CENTS {
            return Err(CoreError::Invalid(format!("line {n}: amount too large")));
        }
        if l.memo.trim().chars().count() > MAX_LINE_MEMO {
            return Err(CoreError::Invalid(format!("line {n}: memo is too long")));
        }
        let (acct_entity, active) = entity_of_account(conn, l.account_id)?;
        if acct_entity != entity {
            return Err(CoreError::Invalid(format!(
                "line {n}: account is in another company"
            )));
        }
        if !active {
            return Err(CoreError::Invalid(format!("line {n}: account is archived")));
        }
        let unit: Option<(Option<i64>, String, String)> = conn
            .query_row(
                "SELECT legal_entity_id, kind, status FROM node WHERE id = ?1",
                [l.unit_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        match unit {
            Some((Some(le), kind, status))
                if le == entity && kind != "legal_entity" && kind != "organization" =>
            {
                if status != "active" {
                    return Err(CoreError::Invalid(format!(
                        "line {n}: location is archived"
                    )));
                }
            }
            _ => {
                return Err(CoreError::Invalid(format!(
                    "line {n}: pick a location or office of this company"
                )))
            }
        }
        debits += l.debit_cents;
        credits += l.credit_cents;
    }
    if debits != credits {
        return Err(CoreError::Invalid(format!(
            "debits and credits differ by {} cents",
            (debits - credits).abs()
        )));
    }
    Ok(debits)
}

fn journal_digest(j: &JournalInput) -> Vec<u8> {
    format!("{}|{}|{:?}", j.legal_entity_id, j.entry_date, j.lines).into_bytes()
}

fn insert_journal(
    conn: &Connection,
    ctx: &Ctx,
    j: &JournalInput,
    total: i64,
    reverses: Option<i64>,
    source: &str,
) -> CoreResult<i64> {
    let period = period_of(&j.entry_date)?;
    crate::period::check_postable(conn, j.legal_entity_id, period, source, ctx.now_ns)?;
    let memo = j.memo.trim();
    if memo.chars().count() > 500 {
        return Err(CoreError::Invalid("memo is too long".into()));
    }
    let status = if j.submit {
        Status::Submitted
    } else {
        Status::Draft
    };
    conn.execute(
        "INSERT INTO journal (legal_entity_id, entry_date, period, memo, status, total_cents,
                              created_by, created_at_ns, reverses_journal_id, source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        (
            j.legal_entity_id,
            &j.entry_date,
            period,
            memo,
            status.key(),
            total,
            &ctx.actor,
            ctx.now_ns as i64,
            reverses,
            source,
        ),
    )?;
    let id = conn.last_insert_rowid();
    let mut stmt = conn.prepare_cached(
        "INSERT INTO journal_line (journal_id, account_id, unit_id, debit_cents, credit_cents,
                                   memo, business_line_id, program_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for l in &j.lines {
        stmt.execute((
            id,
            l.account_id,
            l.unit_id,
            l.debit_cents,
            l.credit_cents,
            l.memo.trim(),
            l.business_line_id,
            l.program_id,
        ))?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if reverses.is_some() {
            "ledger.reverse"
        } else {
            "ledger.create_journal"
        })
        .node(j.legal_entity_id)
        .record(&format!("journal:{id}"))
        .after(&journal_digest(j)),
    )?;
    Ok(id)
}

/// The id of a company's account by its code (for system postings that follow
/// the template chart).
pub(crate) fn account_id_by_code(conn: &Connection, entity: i64, code: &str) -> CoreResult<i64> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, status FROM account WHERE legal_entity_id = ?1 AND code = ?2",
            (entity, code),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((id, s)) if s == "active" => Ok(id),
        Some(_) => Err(CoreError::Invalid(format!(
            "account {code} is archived; restore it so sales can post"
        ))),
        None => Err(CoreError::Invalid(format!(
            "account {code} is missing from the chart; add it so sales can post"
        ))),
    }
}

/// Posts a journal the system makes from a read-only outside source (a
/// point-of-sale day, #90). There is no human maker, so there is nobody to
/// approve it under four eyes; the control is matching the deposit in the bank
/// inbox. Only the system actor (timers) can call it, so no person's path skips
/// approval. Lines are checked like any journal.
pub(crate) fn post_system_journal(
    conn: &Connection,
    ctx: &Ctx,
    j: &JournalInput,
    source: &str,
) -> CoreResult<i64> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied(
            "only the system posts journals without approval".into(),
        ));
    }
    require_legal_entity(conn, j.legal_entity_id)?;
    let total = validate_lines(conn, j.legal_entity_id, &j.lines)?;
    let id = insert_journal(
        conn,
        ctx,
        &JournalInput {
            submit: true,
            ..j.clone()
        },
        total,
        None,
        source,
    )?;
    post(conn, ctx, id)?;
    Ok(id)
}

/// Creates a journal (draft, or submitted for approval).
pub fn create_journal(conn: &Connection, ctx: &Ctx, j: &JournalInput) -> CoreResult<i64> {
    create_journal_with_source(conn, ctx, j, "manual")
}

/// Creates a journal from another part of the app (`source`: "opening",
/// "bank_import", "bill" and so on; lowercase letters and underscores). The
/// month's close status decides whether that source may post (#95).
pub fn create_journal_with_source(
    conn: &Connection,
    ctx: &Ctx,
    j: &JournalInput,
    source: &str,
) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, j.legal_entity_id)?;
    require_legal_entity(conn, j.legal_entity_id)?;
    if source.is_empty()
        || source.len() > 32
        || !source.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
    {
        return Err(CoreError::Invalid(format!(
            "unknown journal source {source}"
        )));
    }
    let total = validate_lines(conn, j.legal_entity_id, &j.lines)?;
    insert_journal(conn, ctx, j, total, None, source)
}

/// Posts a journal from a subledger at once (`source`: "invoice",
/// "invoice_payment", "invoice_credit"), without a second approver: the
/// document behind it carries its own controls (credits over the limit go to the
/// owner; decision 0016: no approval to send an invoice). Needs `ledger.post`.
/// Closed months refuse it like any post. Returns the journal id.
pub fn post_subledger_journal(
    conn: &Connection,
    ctx: &Ctx,
    j: &JournalInput,
    source: &str,
) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_POST, j.legal_entity_id)?;
    let id = create_journal_with_source(
        conn,
        ctx,
        &JournalInput {
            submit: true,
            ..j.clone()
        },
        source,
    )?;
    post(conn, ctx, id)?;
    Ok(id)
}

/// Posts a journal that an approval already covers: the owner approving a
/// client credit over the accountant's limit (#86). The owner oversees and has
/// no `ledger.post` in a company's books, so this skips the posting capability;
/// the caller must have authorized the approval capability first. Lines are
/// checked and closed months refuse it like any post.
pub(crate) fn post_approved_journal(
    conn: &Connection,
    ctx: &Ctx,
    j: &JournalInput,
    source: &str,
) -> CoreResult<i64> {
    require_legal_entity(conn, j.legal_entity_id)?;
    let total = validate_lines(conn, j.legal_entity_id, &j.lines)?;
    let id = insert_journal(
        conn,
        ctx,
        &JournalInput {
            submit: true,
            ..j.clone()
        },
        total,
        None,
        source,
    )?;
    post(conn, ctx, id)?;
    Ok(id)
}

/// The journal's company, month and source, for the close check.
fn period_and_source(conn: &Connection, id: i64) -> CoreResult<(i64, u32, String)> {
    Ok(conn.query_row(
        "SELECT legal_entity_id, period, source FROM journal WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

fn check_period(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let (entity, period, source) = period_and_source(conn, id)?;
    crate::period::check_postable(conn, entity, period, &source, ctx.now_ns)
}

fn load_head(conn: &Connection, id: i64) -> CoreResult<(i64, Status, i64, String, Option<i64>)> {
    conn.query_row(
        "SELECT legal_entity_id, status, total_cents, created_by, reverses_journal_id
         FROM journal WHERE id = ?1",
        [id],
        |r| {
            Ok((
                r.get(0)?,
                Status::from_key(&r.get::<_, String>(1)?),
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("journal {id}")))
}

/// Submits a draft for approval. Only its maker can.
pub fn submit_journal(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let (entity, status, _, maker, _) = load_head(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, entity)?;
    require_legal_entity(conn, entity)?;
    if maker != ctx.actor {
        return Err(CoreError::Denied(
            "only the person who made a draft submits it".into(),
        ));
    }
    if status != Status::Draft {
        return Err(CoreError::Invalid("only drafts can be submitted".into()));
    }
    check_period(conn, ctx, id)?;
    conn.execute(
        "UPDATE journal SET status = 'submitted' WHERE id = ?1",
        [id],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ledger.submit")
            .node(entity)
            .record(&format!("journal:{id}")),
    )?;
    Ok(())
}

/// The caller's journal approval limit at a company: the highest of their roles
/// that carry `ledger.approve` there. `None` means no limit.
fn approval_limit(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Option<i64>> {
    let anc = access::ancestors(conn, entity)?;
    let limits: Vec<Option<i64>> = access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .into_iter()
        .filter(|g| {
            g.has(cap::LEDGER_APPROVE)
                && access::mode_covers(g.mode, cap::LEDGER_APPROVE, g.node_id, &anc)
        })
        .map(|g| crate::limits::limit_for(conn, entity, crate::limits::LimitKind::Journal, g.role))
        .collect::<CoreResult<_>>()?;
    if limits.is_empty() {
        return Err(CoreError::Denied("ledger.approve needs a grant".into()));
    }
    Ok(if limits.contains(&None) {
        None
    } else {
        limits.into_iter().flatten().max()
    })
}

/// What an approval did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalOutcome {
    /// Within the approver's limit: posted and balances updated.
    Posted,
    /// Over the approver's limit: waits for someone with a higher limit.
    Escalated,
}

/// Approves a submitted journal. The maker can never approve their own entry.
pub fn approve_journal(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    note: &str,
) -> CoreResult<ApprovalOutcome> {
    approve_journal_checked(conn, ctx, id, None, note)
}

/// Approves only if the total is still the one the approver saw
/// (`expected_total_cents`), so an approval card can never approve a different
/// amount (decision 0003 #13).
pub fn approve_journal_checked(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    expected_total_cents: Option<i64>,
    note: &str,
) -> CoreResult<ApprovalOutcome> {
    let (entity, status, total, maker, _) = load_head(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_APPROVE, entity)?;
    require_legal_entity(conn, entity)?;
    check_note(note)?;
    if expected_total_cents.is_some_and(|e| e != total) {
        return Err(CoreError::Invalid(
            "the amount changed; reload before approving".into(),
        ));
    }
    if maker == ctx.actor
        && !crate::self_approval::allow_own(
            conn,
            ctx,
            entity,
            crate::self_approval::What::Journal,
            &format!("journal:{id}"),
        )?
    {
        return Err(CoreError::Denied(
            "you cannot approve your own entry".into(),
        ));
    }
    if !matches!(status, Status::Submitted | Status::Escalated) {
        return Err(CoreError::Invalid(
            "only submitted journals can be approved".into(),
        ));
    }
    let already: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM journal_review WHERE journal_id = ?1 AND reviewer = ?2)",
        (id, &ctx.actor),
        |r| r.get(0),
    )?;
    if already {
        return Err(CoreError::Invalid(
            "you already reviewed this journal".into(),
        ));
    }
    let limit = approval_limit(conn, ctx, entity)?;
    let mut within = limit.is_none_or(|l| total <= l);
    let mut pair = vec![(id, entity)];
    // An intercompany entry (#297) is approved as one: the approver needs
    // ledger.approve in both companies, and each company's limit must cover its
    // own half (the stricter one decides).
    if let Some(p) = partner_of(conn, id)? {
        let (p_entity, p_status, p_total, p_maker, _) = load_head(conn, p)?;
        access::authorize(conn, ctx, cap::LEDGER_APPROVE, p_entity)?;
        require_legal_entity(conn, p_entity)?;
        if p_maker == ctx.actor
            && !crate::self_approval::allow_own(
                conn,
                ctx,
                p_entity,
                crate::self_approval::What::Journal,
                &format!("journal:{p}"),
            )?
        {
            return Err(CoreError::Denied(
                "you cannot approve your own entry".into(),
            ));
        }
        if p_status != status {
            return Err(CoreError::Invalid(
                "the other company's half isn't waiting for the same approval".into(),
            ));
        }
        let p_limit = approval_limit(conn, ctx, p_entity)?;
        within &= p_limit.is_none_or(|l| p_total <= l);
        pair.push((p, p_entity));
    }
    let decision = if within { "approved" } else { "escalated" };
    for &(j, e) in &pair {
        conn.execute(
            "INSERT INTO journal_review (journal_id, reviewer, decision, note, at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            (j, &ctx.actor, decision, note.trim(), ctx.now_ns as i64),
        )?;
        if within {
            post(conn, ctx, j)?;
        } else {
            conn.execute("UPDATE journal SET status = 'escalated' WHERE id = ?1", [j])?;
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("ledger.escalate")
                    .node(e)
                    .record(&format!("journal:{j}")),
            )?;
        }
    }
    Ok(if within {
        ApprovalOutcome::Posted
    } else {
        ApprovalOutcome::Escalated
    })
}

/// The other half of an intercompany entry, if this journal is one (#297).
pub(crate) fn partner_of(conn: &Connection, id: i64) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT partner_journal_id FROM journal WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// Sends a submitted journal back to its maker with a note. It stays visible as
/// rejected; the maker enters a new one.
pub fn reject_journal(conn: &Connection, ctx: &Ctx, id: i64, note: &str) -> CoreResult<()> {
    let (entity, status, _, maker, _) = load_head(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_APPROVE, entity)?;
    check_note(note)?;
    if maker == ctx.actor {
        return Err(CoreError::Denied("you cannot review your own entry".into()));
    }
    if !matches!(status, Status::Submitted | Status::Escalated) {
        return Err(CoreError::Invalid(
            "only submitted journals can be sent back".into(),
        ));
    }
    let mut pair = vec![(id, entity)];
    // Sending back one half of an intercompany entry sends back both (#297).
    if let Some(p) = partner_of(conn, id)? {
        let (p_entity, p_status, _, _, _) = load_head(conn, p)?;
        access::authorize(conn, ctx, cap::LEDGER_APPROVE, p_entity)?;
        if matches!(p_status, Status::Submitted | Status::Escalated) {
            pair.push((p, p_entity));
        }
    }
    for (j, e) in pair {
        conn.execute(
            "INSERT INTO journal_review (journal_id, reviewer, decision, note, at_ns)
             VALUES (?1, ?2, 'rejected', ?3, ?4)",
            (j, &ctx.actor, note.trim(), ctx.now_ns as i64),
        )?;
        conn.execute("UPDATE journal SET status = 'rejected' WHERE id = ?1", [j])?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("ledger.reject")
                .node(e)
                .record(&format!("journal:{j}")),
        )?;
    }
    Ok(())
}

/// Posts an approved journal: freezes it and updates running balances.
fn post(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let (entity, _, _, _, reverses) = load_head(conn, id)?;
    check_period(conn, ctx, id)?;
    conn.execute(
        "UPDATE journal SET status = 'posted', posted_at_ns = ?2 WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    conn.execute(
        "INSERT INTO balance (legal_entity_id, unit_id, account_id, period, debit_cents, credit_cents)
         SELECT j.legal_entity_id, l.unit_id, l.account_id, j.period,
                SUM(l.debit_cents), SUM(l.credit_cents)
         FROM journal_line l JOIN journal j ON j.id = l.journal_id
         WHERE l.journal_id = ?1
         GROUP BY l.unit_id, l.account_id
         ON CONFLICT (legal_entity_id, period, unit_id, account_id) DO UPDATE SET
             debit_cents = debit_cents + excluded.debit_cents,
             credit_cents = credit_cents + excluded.credit_cents",
        [id],
    )?;
    for (kind, col) in [("line", "business_line_id"), ("program", "program_id")] {
        conn.execute(
            &format!(
                "INSERT INTO tag_balance (legal_entity_id, tag_kind, tag_id, account_id, period,
                                          debit_cents, credit_cents)
                 SELECT j.legal_entity_id, '{kind}', l.{col}, l.account_id, j.period,
                        SUM(l.debit_cents), SUM(l.credit_cents)
                 FROM journal_line l JOIN journal j ON j.id = l.journal_id
                 WHERE l.journal_id = ?1 AND l.{col} IS NOT NULL
                 GROUP BY l.{col}, l.account_id
                 ON CONFLICT (legal_entity_id, tag_kind, tag_id, period, account_id) DO UPDATE SET
                     debit_cents = debit_cents + excluded.debit_cents,
                     credit_cents = credit_cents + excluded.credit_cents"
            ),
            [id],
        )?;
    }
    if let Some(orig) = reverses {
        conn.execute(
            "UPDATE journal SET reversed_by_journal_id = ?2 WHERE id = ?1",
            (orig, id),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ledger.post")
            .node(entity)
            .record(&format!("journal:{id}")),
    )?;
    Ok(())
}

/// Starts a reversal of a posted journal: a submitted journal with every line
/// swapped, dated `entry_date`. It posts through the normal approval, and both
/// journals stay visible.
pub fn reverse_journal(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    entry_date: &str,
    memo: &str,
) -> CoreResult<i64> {
    let rid = start_reversal(conn, ctx, id, entry_date, memo)?;
    // Reversing one half of an intercompany entry reverses both (#297); the two
    // reversals are themselves a pair and are approved together.
    if let Some(p) = partner_of(conn, id)? {
        let prid = start_reversal(conn, ctx, p, entry_date, memo)?;
        link_partners(conn, rid, prid)?;
    }
    Ok(rid)
}

/// Ties two journals together as the halves of one intercompany entry.
pub(crate) fn link_partners(conn: &Connection, a: i64, b: i64) -> CoreResult<()> {
    conn.execute(
        "UPDATE journal SET partner_journal_id = ?2 WHERE id = ?1",
        (a, b),
    )?;
    conn.execute(
        "UPDATE journal SET partner_journal_id = ?2 WHERE id = ?1",
        (b, a),
    )?;
    Ok(())
}

fn start_reversal(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    entry_date: &str,
    memo: &str,
) -> CoreResult<i64> {
    let original = get_journal_unchecked(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, original.legal_entity_id)?;
    require_legal_entity(conn, original.legal_entity_id)?;
    if original.status != Status::Posted {
        return Err(CoreError::Invalid(
            "only posted journals can be reversed".into(),
        ));
    }
    if original.reversed_by_journal_id.is_some() || original.reverses_journal_id.is_some() {
        return Err(CoreError::Invalid(
            "this journal is already part of a reversal".into(),
        ));
    }
    let pending: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM journal WHERE reverses_journal_id = ?1 AND status != 'rejected')",
        [id],
        |r| r.get(0),
    )?;
    if pending {
        return Err(CoreError::Invalid(
            "a reversal of this journal is already waiting".into(),
        ));
    }
    let lines: Vec<LineInput> = original
        .lines
        .iter()
        .map(|l| LineInput {
            debit_cents: l.credit_cents,
            credit_cents: l.debit_cents,
            ..l.clone()
        })
        .collect();
    let input = JournalInput {
        legal_entity_id: original.legal_entity_id,
        entry_date: entry_date.to_string(),
        memo: if memo.trim().is_empty() {
            format!("Reversal of journal {id}")
        } else {
            memo.to_string()
        },
        lines,
        submit: true,
    };
    let total = validate_lines(conn, input.legal_entity_id, &input.lines)?;
    insert_journal(conn, ctx, &input, total, Some(id), "manual")
}

/// Reverses a posted journal at once, for a module whose own approval covers
/// it: a corrected payroll register replacing a posted one (#261). The caller
/// must have authorized that approval. Closed months refuse it like any post.
pub(crate) fn post_approved_reversal(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    entry_date: &str,
    memo: &str,
    source: &str,
) -> CoreResult<i64> {
    let original = get_journal_unchecked(conn, id)?;
    require_legal_entity(conn, original.legal_entity_id)?;
    if original.partner_journal_id.is_some() {
        return Err(CoreError::Invalid(format!(
            "journal {id} is half of an intercompany entry; reverse it from Books"
        )));
    }
    if original.status != Status::Posted
        || original.reversed_by_journal_id.is_some()
        || original.reverses_journal_id.is_some()
    {
        return Err(CoreError::Invalid(format!(
            "journal {id} can't be reversed: it isn't posted or is already part of a reversal"
        )));
    }
    let input = JournalInput {
        legal_entity_id: original.legal_entity_id,
        entry_date: entry_date.to_string(),
        memo: memo.to_string(),
        lines: original
            .lines
            .iter()
            .map(|l| LineInput {
                debit_cents: l.credit_cents,
                credit_cents: l.debit_cents,
                ..l.clone()
            })
            .collect(),
        submit: true,
    };
    let total = validate_lines(conn, input.legal_entity_id, &input.lines)?;
    let rid = insert_journal(conn, ctx, &input, total, Some(id), source)?;
    post(conn, ctx, rid)?;
    Ok(rid)
}

fn get_journal_unchecked(conn: &Connection, id: i64) -> CoreResult<Journal> {
    let mut j = conn
        .query_row(
            "SELECT id, legal_entity_id, entry_date, period, memo, status, total_cents,
                    created_by, reverses_journal_id, reversed_by_journal_id, partner_journal_id
             FROM journal WHERE id = ?1",
            [id],
            |r| {
                Ok(Journal {
                    id: r.get(0)?,
                    legal_entity_id: r.get(1)?,
                    entry_date: r.get(2)?,
                    period: r.get(3)?,
                    memo: r.get(4)?,
                    status: Status::from_key(&r.get::<_, String>(5)?),
                    total_cents: r.get(6)?,
                    created_by: r.get(7)?,
                    reverses_journal_id: r.get(8)?,
                    reversed_by_journal_id: r.get(9)?,
                    partner_journal_id: r.get(10)?,
                    lines: Vec::new(),
                    reviews: Vec::new(),
                })
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("journal {id}")))?;
    let mut stmt = conn.prepare_cached(
        "SELECT account_id, unit_id, debit_cents, credit_cents, memo, business_line_id, program_id
         FROM journal_line WHERE journal_id = ?1 ORDER BY id",
    )?;
    j.lines = stmt
        .query_map([id], |r| {
            Ok(LineInput {
                account_id: r.get(0)?,
                unit_id: r.get(1)?,
                debit_cents: r.get(2)?,
                credit_cents: r.get(3)?,
                memo: r.get(4)?,
                business_line_id: r.get(5)?,
                program_id: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare_cached(
        "SELECT reviewer, decision, note, at_ns FROM journal_review
         WHERE journal_id = ?1 ORDER BY id",
    )?;
    j.reviews = stmt
        .query_map([id], |r| {
            Ok(Review {
                reviewer: r.get(0)?,
                decision: r.get(1)?,
                note: r.get(2)?,
                at_ns: r.get::<_, i64>(3)? as u64,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(j)
}

/// Gives a chart to companies that don't have one yet: those created before
/// the ledger existed (upgrade from schema 3). Runs inside the migration.
pub fn seed_missing_charts(conn: &Connection, ctx: &Ctx) -> CoreResult<usize> {
    let ids: Vec<i64> = conn
        .prepare(
            "SELECT id FROM node WHERE kind = 'legal_entity'
               AND NOT EXISTS (SELECT 1 FROM account WHERE legal_entity_id = node.id)
             ORDER BY id",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &ids {
        seed_chart(conn, ctx, *id)?;
    }
    Ok(ids.len())
}

/// One journal with its lines.
pub fn get_journal(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Journal> {
    let j = get_journal_unchecked(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_READ, j.legal_entity_id)?;
    Ok(j)
}

/// Journals of a company, newest first, a page at a time (keyset: pass the last
/// id you saw as `before_id`).
pub fn list_journals(
    conn: &Connection,
    ctx: &Ctx,
    legal_entity_id: i64,
    status: Option<Status>,
    before_id: Option<i64>,
    limit: u32,
) -> CoreResult<Vec<Journal>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, legal_entity_id)?;
    let limit = limit.clamp(1, MAX_PAGE);
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM journal
         WHERE legal_entity_id = ?1 AND (?2 IS NULL OR status = ?2) AND id < ?3
         ORDER BY id DESC LIMIT ?4",
    )?;
    let ids: Vec<i64> = stmt
        .query_map(
            (
                legal_entity_id,
                status.map(Status::key),
                before_id.unwrap_or(i64::MAX),
                limit,
            ),
            |r| r.get(0),
        )?
        .collect::<Result<_, _>>()?;
    let mut page = Vec::new();
    let (mut lines, mut bytes) = (0, 0);
    for id in ids {
        let j = get_journal_unchecked(conn, id)?;
        let size = reply_bytes(&j);
        if !page.is_empty()
            && (lines + j.lines.len() > MAX_PAGE_LINES || bytes + size > MAX_PAGE_BYTES)
        {
            break;
        }
        lines += j.lines.len();
        bytes += size;
        page.push(j);
    }
    Ok(page)
}

/// A trial balance row: one account's totals over the periods asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BalanceRow {
    pub account_id: i64,
    pub debit_cents: i64,
    pub credit_cents: i64,
}

/// Trial balance for a company, or one of its units, over periods `from..=to`
/// (YYYYMM). Reads only the running balances.
pub fn trial_balance(
    conn: &Connection,
    ctx: &Ctx,
    legal_entity_id: i64,
    unit_id: Option<i64>,
    from_period: u32,
    to_period: u32,
) -> CoreResult<Vec<BalanceRow>> {
    access::authorize(
        conn,
        ctx,
        cap::LEDGER_READ,
        unit_id.unwrap_or(legal_entity_id),
    )
    .or_else(|_| access::authorize(conn, ctx, cap::LEDGER_READ, legal_entity_id))?;
    if let Some(u) = unit_id {
        let le: Option<Option<i64>> = conn
            .query_row("SELECT legal_entity_id FROM node WHERE id = ?1", [u], |r| {
                r.get(0)
            })
            .optional()?;
        if le.flatten() != Some(legal_entity_id) {
            return Err(CoreError::Invalid(
                "that location is not in this company".into(),
            ));
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT account_id, SUM(debit_cents), SUM(credit_cents) FROM balance
         WHERE legal_entity_id = ?1 AND period BETWEEN ?2 AND ?3
           AND (?4 IS NULL OR unit_id = ?4)
         GROUP BY account_id ORDER BY account_id",
    )?;
    let rows = stmt.query_map((legal_entity_id, from_period, to_period, unit_id), |r| {
        Ok(BalanceRow {
            account_id: r.get(0)?,
            debit_cents: r.get(1)?,
            credit_cents: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// One posted line in the general ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LedgerLine {
    pub line_id: i64,
    pub journal_id: i64,
    pub entry_date: String,
    pub period: u32,
    pub source: String,
    pub journal_memo: String,
    pub line_memo: String,
    pub account_id: i64,
    pub unit_id: i64,
    pub debit_cents: i64,
    pub credit_cents: i64,
}

/// Filter for [`general_ledger`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LedgerQuery {
    pub legal_entity_id: i64,
    /// One account, or every account.
    pub account_id: Option<i64>,
    /// One office or location, or the whole company.
    pub unit_id: Option<i64>,
    pub from_period: u32,
    pub to_period: u32,
    /// Keyset paging: the last line id you saw.
    pub before_line_id: Option<i64>,
    pub limit: u32,
}

/// Checks a unit belongs to the company.
pub fn require_unit_of(conn: &Connection, entity: i64, unit_id: i64) -> CoreResult<()> {
    let le: Option<Option<i64>> = conn
        .query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1",
            [unit_id],
            |r| r.get(0),
        )
        .optional()?;
    if le.flatten() != Some(entity) {
        return Err(CoreError::Invalid(
            "that location is not in this company".into(),
        ));
    }
    Ok(())
}

/// Posted lines, newest first, a page at a time (at most [`MAX_PAGE`] lines).
/// Callers check access first; [`general_ledger`] is the guarded version.
pub fn ledger_lines_unchecked(conn: &Connection, q: &LedgerQuery) -> CoreResult<Vec<LedgerLine>> {
    if let Some(a) = q.account_id {
        let (entity, _) = entity_of_account(conn, a)?;
        if entity != q.legal_entity_id {
            return Err(CoreError::Invalid(
                "that account is in another company".into(),
            ));
        }
    }
    let limit = q.limit.clamp(1, MAX_PAGE);
    // Walk the lines newest first: by account through its index, otherwise by
    // line id. Either way the scan stops after one page (benchmarked, #97).
    // Plain equality (not "?4 IS NULL OR ..."), so SQLite can seek the index.
    let (from, account) = if q.account_id.is_some() {
        (
            "journal_line l INDEXED BY journal_line_account CROSS JOIN journal j ON j.id = l.journal_id",
            "l.account_id = ?4",
        )
    } else {
        (
            "journal_line l CROSS JOIN journal j ON j.id = l.journal_id",
            "?4 IS NULL",
        )
    };
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT l.id, j.id, j.entry_date, j.period, j.source, j.memo, l.memo, l.account_id,
                l.unit_id, l.debit_cents, l.credit_cents
         FROM {from}
         WHERE j.legal_entity_id = ?1 AND j.status = 'posted'
           AND j.period BETWEEN ?2 AND ?3
           AND {account}
           AND (?5 IS NULL OR l.unit_id = ?5)
           AND l.id < ?6
         ORDER BY l.id DESC LIMIT ?7"
    ))?;
    let rows = stmt.query_map(
        (
            q.legal_entity_id,
            q.from_period,
            q.to_period,
            q.account_id,
            q.unit_id,
            q.before_line_id.unwrap_or(i64::MAX),
            limit,
        ),
        |r| {
            Ok(LedgerLine {
                line_id: r.get(0)?,
                journal_id: r.get(1)?,
                entry_date: r.get(2)?,
                period: r.get(3)?,
                source: r.get(4)?,
                journal_memo: r.get(5)?,
                line_memo: r.get(6)?,
                account_id: r.get(7)?,
                unit_id: r.get(8)?,
                debit_cents: r.get(9)?,
                credit_cents: r.get(10)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The general ledger of a company or one of its locations: posted lines,
/// newest first, keyset paged.
pub fn general_ledger(
    conn: &Connection,
    ctx: &Ctx,
    q: &LedgerQuery,
) -> CoreResult<Vec<LedgerLine>> {
    // A location manager drills down at their own location (`reports.read`, #97).
    match q.unit_id {
        Some(u) => {
            crate::reports::authorize_unit(conn, ctx, u)?;
            require_unit_of(conn, q.legal_entity_id, u)?;
        }
        None => {
            access::authorize(conn, ctx, cap::LEDGER_READ, q.legal_entity_id)?;
        }
    }
    ledger_lines_unchecked(conn, q)
}

/// Renames an account. Accountant.
pub fn rename_account(conn: &Connection, ctx: &Ctx, account_id: i64, name: &str) -> CoreResult<()> {
    let (entity, _) = entity_of_account(conn, account_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, entity)?;
    require_legal_entity(conn, entity)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(CoreError::Invalid(
            "an account name of 1 to 120 characters is required".into(),
        ));
    }
    let before: String = conn.query_row(
        "SELECT name FROM account WHERE id = ?1",
        [account_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "UPDATE account SET name = ?2 WHERE id = ?1",
        (account_id, name),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("ledger.rename_account")
            .node(entity)
            .record(&format!("account:{account_id}"))
            .before(before.as_bytes())
            .after(name.as_bytes()),
    )?;
    Ok(())
}

/// Sum of all debits minus all credits in the running balances. Always zero
/// unless something is badly wrong (post-deploy invariant, review S10).
pub fn imbalance_cents(conn: &Connection) -> CoreResult<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(debit_cents) - SUM(credit_cents), 0) FROM balance",
        [],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    fn acct(s: &Sample, entity: i64, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                (entity, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    fn line(account_id: i64, unit_id: i64, debit: i64, credit: i64) -> LineInput {
        LineInput {
            account_id,
            unit_id,
            debit_cents: debit,
            credit_cents: credit,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        }
    }

    /// Supplies paid from the bank at Location 1.
    fn supplies(s: &Sample, cents: i64) -> JournalInput {
        JournalInput {
            legal_entity_id: s.company_a,
            entry_date: "2026-11-15".into(),
            memo: "Supplies".into(),
            lines: vec![
                line(acct(s, s.company_a, "6200"), s.location_1, cents, 0),
                line(acct(s, s.company_a, "1000"), s.location_1, 0, cents),
            ],
            submit: true,
        }
    }

    fn denied<T: std::fmt::Debug>(r: CoreResult<T>) -> bool {
        matches!(r, Err(CoreError::Denied(_)))
    }

    #[test]
    fn new_companies_get_the_template_chart() {
        let s = sample();
        let a = list_accounts(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap();
        assert_eq!(a.len(), crate::chart::US_SMALL_BUSINESS.len());
        assert!(denied(list_accounts(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_b
        )));
        // A Global Admin reads the books like the owner (0088).
        assert!(list_accounts(&s.conn, &ctx(ADMIN), s.company_a).is_ok());
    }

    #[test]
    fn approved_journal_posts_and_balances_stay_at_zero() {
        let s = sample();
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 12_000)).unwrap();
        assert_eq!(imbalance_cents(&s.conn).unwrap(), 0);
        let out = approve_journal(&s.conn, &ctx(CONTROLLER), id, "ok").unwrap();
        assert_eq!(out, ApprovalOutcome::Posted);
        let tb =
            trial_balance(&s.conn, &ctx(ACCOUNTANT), s.company_a, None, 202611, 202611).unwrap();
        let supplies_row = tb
            .iter()
            .find(|r| r.account_id == acct(&s, s.company_a, "6200"))
            .unwrap();
        assert_eq!(supplies_row.debit_cents, 12_000);
        assert_eq!(imbalance_cents(&s.conn).unwrap(), 0);
        let by_loc2 = trial_balance(
            &s.conn,
            &ctx(CONTROLLER),
            s.company_a,
            Some(s.location_2),
            202601,
            202612,
        )
        .unwrap();
        assert!(by_loc2.is_empty());
    }

    #[test]
    fn unbalanced_and_malformed_journals_are_rejected() {
        let s = sample();
        let a = ctx(ACCOUNTANT);
        let mut j = supplies(&s, 100);
        j.lines[1].credit_cents = 99;
        assert!(matches!(
            create_journal(&s.conn, &a, &j),
            Err(CoreError::Invalid(_))
        ));
        let mut j = supplies(&s, 100);
        j.lines[0].credit_cents = 100;
        assert!(matches!(
            create_journal(&s.conn, &a, &j),
            Err(CoreError::Invalid(_))
        ));
        let mut j = supplies(&s, 100);
        j.lines.truncate(1);
        assert!(matches!(
            create_journal(&s.conn, &a, &j),
            Err(CoreError::Invalid(_))
        ));
        let mut j = supplies(&s, 100);
        j.lines[0].unit_id = s.location_3; // another company's location
        assert!(matches!(
            create_journal(&s.conn, &a, &j),
            Err(CoreError::Invalid(_))
        ));
        let mut j = supplies(&s, 100);
        j.lines[0].account_id = acct(&s, s.company_b, "6200");
        assert!(matches!(
            create_journal(&s.conn, &a, &j),
            Err(CoreError::Invalid(_))
        ));
        let mut j = supplies(&s, 100);
        j.entry_date = "2026-02-30".into();
        assert!(matches!(
            create_journal(&s.conn, &a, &j),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn makers_never_approve_their_own_entries() {
        let s = sample();
        let o = "owner-operating-a";
        give(
            &s.conn,
            OWNER,
            o,
            crate::access::Role::Accountant,
            s.company_a,
            crate::access::Mode::Operate,
        );
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 50_00)).unwrap();
        let before = audit::count(&s.conn).unwrap();
        assert!(denied(approve_journal(&s.conn, &ctx(ACCOUNTANT), id, "")));
        assert_eq!(
            audit::count(&s.conn).unwrap(),
            before,
            "core leaves denial audit to the caller"
        );
        assert_eq!(
            approve_journal(&s.conn, &ctx(o), id, "").unwrap(),
            ApprovalOutcome::Posted
        );
    }

    #[test]
    fn over_the_accountant_limit_goes_to_the_controller_then_the_owner() {
        let s = sample();
        let second = "accountant-two";
        give(
            &s.conn,
            ADMIN,
            second,
            crate::access::Role::Accountant,
            s.company_a,
            crate::access::Mode::Operate,
        );
        // $7,000: over the accountant's $5,000, within the controller's $25,000.
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 700_000)).unwrap();
        assert_eq!(
            approve_journal(&s.conn, &ctx(second), id, "").unwrap(),
            ApprovalOutcome::Escalated
        );
        assert!(matches!(
            approve_journal(&s.conn, &ctx(second), id, ""),
            Err(CoreError::Invalid(_))
        ));
        assert_eq!(imbalance_cents(&s.conn).unwrap(), 0);
        assert_eq!(
            approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap(),
            ApprovalOutcome::Posted
        );
        // $30,000: only the owner can post it.
        let big = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 3_000_000)).unwrap();
        assert_eq!(
            approve_journal(&s.conn, &ctx(CONTROLLER), big, "").unwrap(),
            ApprovalOutcome::Escalated
        );
        assert_eq!(
            approve_journal(&s.conn, &ctx(OWNER), big, "").unwrap(),
            ApprovalOutcome::Posted
        );
    }

    #[test]
    fn a_lowered_limit_sends_the_journal_to_the_next_level() {
        use crate::limits::{self, LimitKind};
        let s = sample();
        let second = "accountant-two";
        give(
            &s.conn,
            ADMIN,
            second,
            crate::access::Role::Accountant,
            s.company_a,
            crate::access::Mode::Operate,
        );
        // $400 is within the default $5,000, but the owner lowers it to $100.
        limits::set(
            &s.conn,
            &ctx(OWNER),
            s.company_a,
            LimitKind::Journal,
            crate::access::Role::Accountant,
            Some(10_000),
        )
        .unwrap();
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 40_000)).unwrap();
        assert_eq!(
            approve_journal(&s.conn, &ctx(second), id, "").unwrap(),
            ApprovalOutcome::Escalated
        );
        assert_eq!(
            approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap(),
            ApprovalOutcome::Posted
        );
    }

    #[test]
    fn posted_journals_change_only_by_reversal() {
        let s = sample();
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 80_00)).unwrap();
        approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap();
        assert!(s
            .conn
            .execute(
                "UPDATE journal_line SET debit_cents = 1 WHERE journal_id = ?1",
                [id]
            )
            .is_err());
        assert!(s
            .conn
            .execute("DELETE FROM journal_line WHERE journal_id = ?1", [id])
            .is_err());
        let rev = reverse_journal(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-20", "").unwrap();
        assert!(matches!(
            reverse_journal(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-20", ""),
            Err(CoreError::Invalid(_))
        ));
        approve_journal(&s.conn, &ctx(CONTROLLER), rev, "").unwrap();
        let orig = get_journal(&s.conn, &ctx(CPA), id).unwrap();
        assert_eq!(orig.reversed_by_journal_id, Some(rev));
        assert_eq!(orig.status, Status::Posted, "both stay visible");
        let tb = trial_balance(&s.conn, &ctx(CPA), s.company_a, None, 202611, 202611).unwrap();
        assert!(tb.iter().all(|r| r.debit_cents == r.credit_cents));
        assert!(matches!(
            reverse_journal(&s.conn, &ctx(ACCOUNTANT), rev, "2026-11-21", ""),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn oversee_cannot_create_and_staff_cannot_read() {
        let s = sample();
        assert!(denied(create_journal(
            &s.conn,
            &ctx(CONTROLLER),
            &supplies(&s, 1)
        )));
        assert!(denied(create_journal(
            &s.conn,
            &ctx(MANAGER),
            &supplies(&s, 1)
        )));
        assert!(denied(trial_balance(
            &s.conn,
            &ctx(STAFF),
            s.company_a,
            Some(s.location_1),
            202601,
            202612
        )));
        assert!(denied(trial_balance(
            &s.conn,
            &ctx(MANAGER),
            s.company_a,
            Some(s.location_1),
            202601,
            202612
        )));
    }

    #[test]
    fn drafts_send_back_and_archived_accounts() {
        let s = sample();
        let mut j = supplies(&s, 10_00);
        j.submit = false;
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &j).unwrap();
        assert!(matches!(
            approve_journal(&s.conn, &ctx(CONTROLLER), id, ""),
            Err(CoreError::Invalid(_))
        ));
        submit_journal(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        reject_journal(&s.conn, &ctx(CONTROLLER), id, "wrong location").unwrap();
        assert_eq!(
            get_journal(&s.conn, &ctx(ACCOUNTANT), id).unwrap().status,
            Status::Rejected
        );
        let supplies_acct = acct(&s, s.company_a, "6200");
        set_account_archived(&s.conn, &ctx(ACCOUNTANT), supplies_acct, true).unwrap();
        assert!(matches!(
            create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1)),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn tags_roll_up_separately() {
        let s = sample();
        let mut j = supplies(&s, 40_00);
        j.lines[0].business_line_id = Some(7);
        j.lines[0].program_id = Some(3);
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &j).unwrap();
        approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap();
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM tag_balance", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        let rows: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM balance", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 2, "tags don't multiply balance rows");
    }

    #[test]
    fn keyset_pages_never_repeat() {
        let s = sample();
        for _ in 0..5 {
            create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1_00)).unwrap();
        }
        let p1 = list_journals(&s.conn, &ctx(ACCOUNTANT), s.company_a, None, None, 3).unwrap();
        let p2 = list_journals(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            None,
            p1.last().map(|j| j.id),
            3,
        )
        .unwrap();
        assert_eq!(p1.len(), 3);
        assert_eq!(p2.len(), 2);
        assert!(p2.iter().all(|j| p1.iter().all(|k| k.id != j.id)));
    }

    #[test]
    fn periods_come_from_dates() {
        assert_eq!(period_of("2026-12-31").unwrap(), 202612);
        assert_eq!(period_of("2028-02-29").unwrap(), 202802);
        assert!(period_of("2026-02-29").is_err());
        assert!(period_of("2026-13-01").is_err());
        assert!(period_of("26-1-1").is_err());
    }

    /// Property: any set of balanced journals keeps the books balanced, overall
    /// and in every period.
    #[test]
    fn random_balanced_journals_keep_the_trial_balance_at_zero() {
        let s = sample();
        let accounts: Vec<i64> = list_accounts(&s.conn, &ctx(ACCOUNTANT), s.company_a)
            .unwrap()
            .into_iter()
            .map(|a| a.id)
            .collect();
        let units = [s.head_office_a, s.location_1, s.location_2];
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut rnd = |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        for _ in 0..150 {
            let n = 2 + rnd(6) as usize;
            let mut lines = Vec::new();
            let mut total = 0;
            for _ in 0..n - 1 {
                let amt = 1 + rnd(400_000) as i64;
                total += amt;
                let a = accounts[rnd(accounts.len() as u64) as usize];
                let u = units[rnd(3) as usize];
                lines.push(if rnd(2) == 0 {
                    line(a, u, amt, 0)
                } else {
                    line(a, u, 0, amt)
                });
            }
            let net: i64 = lines.iter().map(|l| l.debit_cents - l.credit_cents).sum();
            let a = accounts[rnd(accounts.len() as u64) as usize];
            let u = units[rnd(3) as usize];
            if net == 0 {
                continue;
            }
            lines.push(if net > 0 {
                line(a, u, 0, net)
            } else {
                line(a, u, -net, 0)
            });
            let _ = total;
            let j = JournalInput {
                legal_entity_id: s.company_a,
                entry_date: format!("2026-{:02}-{:02}", 1 + rnd(12), 1 + rnd(28)),
                memo: String::new(),
                lines,
                submit: true,
            };
            let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &j).unwrap();
            approve_journal(&s.conn, &ctx(OWNER), id, "").unwrap();
        }
        assert_eq!(imbalance_cents(&s.conn).unwrap(), 0);
        let per_unit_period: Vec<(i64, i64)> = s
            .conn
            .prepare("SELECT SUM(debit_cents), SUM(credit_cents) FROM balance GROUP BY period")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(!per_unit_period.is_empty());
        assert!(per_unit_period.iter().all(|(d, c)| d == c));
    }

    #[test]
    fn a_page_stops_before_it_gets_too_big_for_a_reply() {
        let s = sample();
        let a = |code| acct(&s, s.company_a, code);
        let big = |n: usize| JournalInput {
            legal_entity_id: s.company_a,
            entry_date: "2026-11-15".into(),
            memo: "Big".into(),
            lines: (0..n)
                .map(|i| {
                    if i % 2 == 0 {
                        line(a("6200"), s.location_1, 100, 0)
                    } else {
                        line(a("1000"), s.location_1, 0, 100)
                    }
                })
                .collect(),
            submit: false,
        };
        for _ in 0..12 {
            create_journal(&s.conn, &ctx(ACCOUNTANT), &big(MAX_LINES)).unwrap();
        }
        let page = list_journals(&s.conn, &ctx(ACCOUNTANT), s.company_a, None, None, 50).unwrap();
        assert_eq!(page.len(), MAX_PAGE_LINES / MAX_LINES);
        let next = list_journals(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            None,
            page.last().map(|j| j.id),
            50,
        )
        .unwrap();
        assert_eq!(next.len(), 2, "the rest come on the next page");
    }

    #[test]
    fn posted_journals_take_no_new_or_moved_lines() {
        let s = sample();
        let posted = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1_000)).unwrap();
        approve_journal(&s.conn, &ctx(CONTROLLER), posted, "ok").unwrap();
        let draft = {
            let mut j = supplies(&s, 2_000);
            j.submit = false;
            create_journal(&s.conn, &ctx(ACCOUNTANT), &j).unwrap()
        };
        let a = acct(&s, s.company_a, "6200");
        assert!(s
            .conn
            .execute(
                "INSERT INTO journal_line (journal_id, account_id, unit_id, debit_cents)
                 VALUES (?1, ?2, ?3, 5)",
                (posted, a, s.location_1),
            )
            .is_err());
        assert!(s
            .conn
            .execute(
                "UPDATE journal_line SET journal_id = ?1 WHERE journal_id = ?2",
                (posted, draft),
            )
            .is_err());
    }

    #[test]
    fn archived_companies_keep_history_but_take_no_new_entries() {
        let s = sample();
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1_000)).unwrap();
        crate::org::set_archived(&s.conn, &ctx(ADMIN), s.company_a, true).unwrap();
        assert!(matches!(
            create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1_000)),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            approve_journal(&s.conn, &ctx(CONTROLLER), id, "ok"),
            Err(CoreError::Invalid(_))
        ));
        assert!(get_journal(&s.conn, &ctx(ACCOUNTANT), id).is_ok());
        assert!(list_accounts(&s.conn, &ctx(ACCOUNTANT), s.company_a).is_ok());
    }

    #[test]
    fn long_memos_are_refused_and_pages_stay_small() {
        let s = sample();
        let mut j = supplies(&s, 1_000);
        j.lines[0].memo = "x".repeat(MAX_LINE_MEMO + 1);
        assert!(matches!(
            create_journal(&s.conn, &ctx(ACCOUNTANT), &j),
            Err(CoreError::Invalid(_))
        ));
        // Journals full of the longest memos (4-byte characters) still page
        // under the byte budget.
        let a = |code| acct(&s, s.company_a, code);
        let memo = "\u{1F4B0}".repeat(MAX_LINE_MEMO);
        let fat = JournalInput {
            legal_entity_id: s.company_a,
            entry_date: "2026-11-15".into(),
            memo: "\u{1F4B0}".repeat(500),
            lines: (0..MAX_LINES)
                .map(|i| LineInput {
                    memo: memo.clone(),
                    ..if i % 2 == 0 {
                        line(a("6200"), s.location_1, 100, 0)
                    } else {
                        line(a("1000"), s.location_1, 0, 100)
                    }
                })
                .collect(),
            submit: false,
        };
        for _ in 0..4 {
            create_journal(&s.conn, &ctx(ACCOUNTANT), &fat).unwrap();
        }
        let page = list_journals(&s.conn, &ctx(ACCOUNTANT), s.company_a, None, None, 50).unwrap();
        let bytes: usize = page.iter().map(reply_bytes).sum();
        assert!(!page.is_empty() && bytes <= MAX_PAGE_BYTES, "{bytes}");
        assert!(page.len() < 4);
    }

    #[test]
    fn a_rejection_note_reaches_the_maker() {
        let s = sample();
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1_000)).unwrap();
        reject_journal(&s.conn, &ctx(CONTROLLER), id, "Wrong location").unwrap();
        let j = get_journal(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert_eq!(j.status, Status::Rejected);
        assert_eq!(j.reviews.len(), 1);
        assert_eq!(j.reviews[0].decision, "rejected");
        assert_eq!(j.reviews[0].note, "Wrong location");
    }

    #[test]
    fn upgrading_from_schema_three_gives_existing_companies_a_chart() {
        use crate::migrate;
        // A schema-3 database with a company, built by applying only 1 to 3.
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        for (v, sql) in &migrate::MIGRATIONS[..3] {
            conn.execute_batch(sql).unwrap();
            migrate::current(&conn).unwrap();
            conn.execute(
                "INSERT INTO schema_migration (version, applied_at_ns) VALUES (?1, 0)",
                [*v as i64],
            )
            .unwrap();
        }
        let sys = Ctx::system(NOW);
        access::bootstrap_owner(&conn, &sys, OWNER, "Org", "America/Chicago").unwrap();
        conn.execute(
            "INSERT INTO node (parent_id, kind, name, time_zone, status, created_at_ns, updated_at_ns)
             SELECT id, 'legal_entity', 'Old Co', 'America/Chicago', 'active', 0, 0 FROM node
             WHERE parent_id IS NULL",
            [],
        )
        .unwrap();
        let old_co = conn.last_insert_rowid();
        migrate::run(&mut conn, &sys).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM account WHERE legal_entity_id = ?1",
                [old_co],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n as usize, crate::chart::US_SMALL_BUSINESS.len());
    }

    #[test]
    fn review_notes_have_a_limit() {
        let s = sample();
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &supplies(&s, 1_000)).unwrap();
        let long = "x".repeat(MAX_NOTE + 1);
        for r in [
            reject_journal(&s.conn, &ctx(CONTROLLER), id, &long),
            approve_journal(&s.conn, &ctx(CONTROLLER), id, &long).map(|_| ()),
        ] {
            assert!(matches!(r, Err(CoreError::Invalid(_))), "{r:?}");
        }
    }

    #[test]
    fn general_ledger_pages_posted_lines_newest_first() {
        let s = sample();
        let (cash, rent) = (acct(&s, s.company_a, "1000"), acct(&s, s.company_a, "6100"));
        for i in 0..5 {
            let id = create_journal(
                &s.conn,
                &ctx(ACCOUNTANT),
                &JournalInput {
                    legal_entity_id: s.company_a,
                    entry_date: "2026-11-02".into(),
                    memo: format!("rent {i}"),
                    lines: vec![
                        line(
                            rent,
                            if i % 2 == 0 {
                                s.location_1
                            } else {
                                s.location_2
                            },
                            100,
                            0,
                        ),
                        line(cash, s.location_1, 0, 100),
                    ],
                    submit: true,
                },
            )
            .unwrap();
            if i < 4 {
                approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap();
            }
        }
        let q = LedgerQuery {
            legal_entity_id: s.company_a,
            account_id: Some(rent),
            from_period: 202611,
            to_period: 202611,
            limit: 3,
            ..Default::default()
        };
        let page = general_ledger(&s.conn, &ctx(CPA), &q).unwrap();
        assert_eq!(page.len(), 3, "only posted lines, three to a page");
        assert_eq!(page[0].journal_memo, "rent 3");
        let next = general_ledger(
            &s.conn,
            &ctx(CPA),
            &LedgerQuery {
                before_line_id: Some(page[2].line_id),
                ..q.clone()
            },
        )
        .unwrap();
        assert_eq!(next.len(), 1);
        let l2 = general_ledger(
            &s.conn,
            &ctx(CPA),
            &LedgerQuery {
                unit_id: Some(s.location_2),
                ..q.clone()
            },
        )
        .unwrap();
        assert_eq!(l2.len(), 2);
        assert!(general_ledger(&s.conn, &ctx(STAFF), &q).is_err());
        assert!(general_ledger(
            &s.conn,
            &ctx(CPA),
            &LedgerQuery {
                unit_id: Some(s.location_3),
                ..q
            }
        )
        .is_err());
    }

    #[test]
    fn accounts_can_be_renamed_by_the_accountant() {
        let s = sample();
        let rent = acct(&s, s.company_a, "6100");
        rename_account(&s.conn, &ctx(ACCOUNTANT), rent, "Rent and CAM").unwrap();
        assert!(rename_account(&s.conn, &ctx(CPA), rent, "x").is_err());
        assert!(rename_account(&s.conn, &ctx(ACCOUNTANT), rent, " ").is_err());
        let name: String = s
            .conn
            .query_row("SELECT name FROM account WHERE id = ?1", [rent], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(name, "Rent and CAM");
    }
}
