//! Bank matching and rules (#89; design doc "Bank review", module 9).
//!
//! Every bank line ends in one of three states: matched (to bills, invoices, a
//! day's card deposit or a journal already in the books), categorized (to an
//! account, by a person or a rule) or excluded. Matching a bill or invoice records
//! its payment on the line's date from the bank account's ledger account, so the
//! books and the bill agree; a card deposit moves the day's expected deposit out
//! of deposits in transit. A journal already in the books is only linked.
//!
//! Accountants (`bank.operate` and `ledger.post` at the company) match. Rules they
//! set ("descriptions containing COMCAST are Internet, Location B") categorize new
//! lines as they arrive, posted by the system and marked with the rule.

use crate::access::{self, cap};
use crate::bank::{self, LineStatus};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, bills, invoices, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Days around a line's date a suggestion may be.
const WINDOW_DAYS: i64 = 7;
const DEPOSITS_IN_TRANSIT: &str = "1090";
const MAX_SUGGESTIONS: usize = 5;
const MAX_OPEN: usize = 50;
const MAX_PARTS: usize = 20;

/// What a bank line can match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Bill(i64),
    Invoice(i64),
    /// A location's card deposit for a business day.
    SalesDeposit {
        unit_id: i64,
        day: String,
    },
    /// A posted journal that already moved the bank account.
    Journal(i64),
    /// A location's cash deposit bag (cash drawers, #92).
    CashBag(i64),
}

impl Target {
    fn kind(&self) -> &'static str {
        match self {
            Target::Bill(_) => "bill",
            Target::Invoice(_) => "invoice",
            Target::SalesDeposit { .. } => "sales_deposit",
            Target::Journal(_) => "journal",
            Target::CashBag(_) => "cash_bag",
        }
    }
}

/// A candidate for a line: exact amount (suggestions) or anything open in the
/// line's direction (for splits).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub target: Target,
    pub label: String,
    pub date: String,
    /// What is still open on it (or the journal's bank amount).
    pub open_cents: i64,
}

/// One part of a match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub target: Target,
    pub amount_cents: i64,
}

/// How a line was matched or categorized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub kind: String,
    pub ref_id: i64,
    pub ref_day: Option<String>,
    pub amount_cents: i64,
    pub journal_id: Option<i64>,
    pub rule_id: Option<i64>,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detail {
    pub line: bank::BankLine,
    pub matches: Vec<Match>,
    /// Exact-amount candidates, closest date first (new lines only).
    pub suggestions: Vec<Candidate>,
    /// Open bills or invoices in the line's direction, for a split.
    pub open: Vec<Candidate>,
    /// Close matches with the difference to book, and card days that add up
    /// together (#639), after the exact ones.
    pub close: Vec<Close>,
}

/// A close match (#639, board 122): what it pays, the difference to book in
/// the same step, and the account prefilled for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Close {
    pub label: String,
    pub date: String,
    pub parts: Vec<Part>,
    /// Positive: a cost (a fee taken from a deposit, a charge added to a
    /// payment), booked as a debit. Negative: extra money, booked as a credit.
    /// Zero for card days that add up exactly.
    pub difference_cents: i64,
    /// Prefilled account and place for the difference.
    pub account_id: Option<i64>,
    pub unit_id: Option<i64>,
    /// Who usually takes such a fee ("Square", "Stripe"), when the line says.
    pub processor: Option<String>,
    /// An approved "do this next time" rule chose the account.
    pub rule_id: Option<i64>,
}

/// The difference booked with a close match: where it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub account_id: i64,
    pub unit_id: Option<i64>,
    /// Must equal what the parts and the line leave over (see `Close`).
    pub cents: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    In,
    Out,
    Any,
}

impl Direction {
    pub fn key(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
            Direction::Any => "any",
        }
    }
    pub(crate) fn from_key(k: &str) -> Self {
        match k {
            "in" => Direction::In,
            "out" => Direction::Out,
            _ => Direction::Any,
        }
    }
    pub(crate) fn fits(self, amount: i64) -> bool {
        match self {
            Direction::In => amount > 0,
            Direction::Out => amount < 0,
            Direction::Any => true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub id: Option<i64>,
    pub legal_entity_id: i64,
    pub bank_account_id: Option<i64>,
    pub contains: String,
    pub direction: Direction,
    pub account_id: i64,
    pub unit_id: Option<i64>,
    pub archived: bool,
    pub lines_matched: u64,
    /// Someone other than its last editor approved it, so it also files lines
    /// from imported files (#211). Ignored when saving.
    pub approved: bool,
    /// Books the difference of a close match instead of filing whole lines
    /// (#639): "do this next time" for a fee. Never files a line by itself.
    pub for_difference: bool,
}

// ---- helpers ----

pub(crate) struct Head {
    pub(crate) line: bank::BankLine,
    pub(crate) entity: i64,
    pub(crate) ledger_account: i64,
    /// Who imported the file the line came from, if it came from a file.
    imported_by: Option<String>,
}

pub(crate) fn head(conn: &Connection, line_id: i64) -> CoreResult<Head> {
    let row = conn
        .query_row(
            "SELECT l.id, l.bank_account_id, l.posted_on, l.amount_cents, l.description,
                    l.source, l.status, a.legal_entity_id, a.ledger_account_id, i.created_by
             FROM bank_line l JOIN bank_account a ON a.id = l.bank_account_id
             LEFT JOIN bank_import i ON i.id = l.import_id AND l.source = 'file'
             WHERE l.id = ?1",
            [line_id],
            |r| {
                Ok((
                    bank::BankLine {
                        id: r.get(0)?,
                        bank_account_id: r.get(1)?,
                        posted_on: r.get(2)?,
                        amount_cents: r.get(3)?,
                        description: r.get(4)?,
                        source: bank::Source::from_key(&r.get::<_, String>(5)?),
                        status: LineStatus::from_key(&r.get::<_, String>(6)?),
                    },
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                    r.get::<_, Option<String>>(9)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("bank line {line_id}")))?;
    Ok(Head {
        line: row.0,
        entity: row.1,
        ledger_account: row.2,
        imported_by: row.3,
    })
}

/// `bank.operate` and `ledger.post` at the company, or the owner as the second
/// person (#435). Keep the returned step alive until the entries are posted.
fn operate(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<access::BankStep> {
    access::bank_step(conn, ctx, entity)
}

fn set_status(conn: &Connection, line_id: i64, s: LineStatus) -> CoreResult<()> {
    conn.execute(
        "UPDATE bank_line SET status = ?2 WHERE id = ?1",
        (line_id, s.key()),
    )?;
    Ok(())
}

pub(crate) fn account_code(conn: &Connection, entity: i64, code: &str) -> CoreResult<i64> {
    conn.query_row(
        "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
        (entity, code),
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("account {code}")))
}

fn unit_for(conn: &Connection, h: &Head, unit: Option<i64>) -> CoreResult<i64> {
    match unit {
        Some(u) => {
            ledger::require_unit_of(conn, h.entity, u)?;
            Ok(u)
        }
        None => bank::unit_on(conn, h.line.bank_account_id, &h.line.posted_on)?.ok_or_else(|| {
            CoreError::Invalid("the bank account has no location on that date; pick one".into())
        }),
    }
}

/// The journal moving the bank account by the line's amount against `other`.
fn line_journal(h: &Head, other: i64, unit: i64, memo: &str) -> JournalInput {
    let amount = h.line.amount_cents.abs();
    let money_in = h.line.amount_cents > 0;
    let l = |acct: i64, debit: bool| LineInput {
        account_id: acct,
        unit_id: unit,
        debit_cents: if debit { amount } else { 0 },
        credit_cents: if debit { 0 } else { amount },
        memo: memo.to_string(),
        business_line_id: None,
        program_id: None,
    };
    JournalInput {
        legal_entity_id: h.entity,
        entry_date: h.line.posted_on.clone(),
        memo: memo.to_string(),
        lines: vec![l(h.ledger_account, money_in), l(other, !money_in)],
        submit: true,
    }
}

#[allow(clippy::too_many_arguments)]
fn insert_match(
    conn: &Connection,
    ctx: &Ctx,
    line_id: i64,
    kind: &str,
    ref_id: i64,
    ref_day: Option<&str>,
    amount: i64,
    journal: Option<i64>,
    rule: Option<i64>,
) -> CoreResult<()> {
    conn.execute(
        "INSERT INTO bank_match (bank_line_id, kind, ref_id, ref_day, amount_cents, journal_id,
             rule_id, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            line_id,
            kind,
            ref_id,
            ref_day,
            amount,
            journal,
            rule,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            CoreError::Invalid("that deposit or journal is already matched to another line".into())
        }
        e => e.into(),
    })?;
    Ok(())
}

fn days_between(a: &str, b: &str) -> CoreResult<i64> {
    Ok((ledger_day(a)? - ledger_day(b)?).abs())
}

fn ledger_day(d: &str) -> CoreResult<i64> {
    // Days since 2000-01-01 via the invoices date helper's inverse.
    let base = "2000-01-01";
    let mut lo = 0i64;
    let mut hi = 60_000i64;
    while lo < hi {
        let mid = (lo + hi) / 2;
        if invoices::add_days(base, mid)?.as_str() < d {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    Ok(lo)
}

// ---- candidates ----

fn bill_candidates(conn: &Connection, h: &Head, exact: bool) -> CoreResult<Vec<Candidate>> {
    // Money out pays bills; money in is a vendor's refund on a credit.
    let kind = if h.line.amount_cents < 0 {
        "bill"
    } else {
        "credit"
    };
    let mut stmt = conn.prepare_cached(
        "SELECT b.id, v.name, coalesce(b.vendor_ref, ''), b.due_date, b.total_cents - b.paid_cents
         FROM bill b JOIN vendor v ON v.id = b.vendor_id
         WHERE b.legal_entity_id = ?1 AND b.kind = ?2 AND b.status = 'posted'
           AND (?3 = 0 OR b.total_cents - b.paid_cents = ?4)
         ORDER BY b.due_date LIMIT 200",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![h.entity, kind, exact as i64, h.line.amount_cents.abs()],
        |r| {
            let vref: String = r.get(2)?;
            Ok(Candidate {
                target: Target::Bill(r.get(0)?),
                label: format!(
                    "{} {}{}",
                    if kind == "bill" {
                        "Bill from"
                    } else {
                        "Credit from"
                    },
                    r.get::<_, String>(1)?,
                    if vref.is_empty() {
                        String::new()
                    } else {
                        format!(" ({vref})")
                    }
                ),
                date: r.get(3)?,
                open_cents: r.get(4)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn invoice_candidates(conn: &Connection, h: &Head, exact: bool) -> CoreResult<Vec<Candidate>> {
    if h.line.amount_cents < 0 {
        return Ok(vec![]);
    }
    let mut stmt = conn.prepare_cached(
        "SELECT i.id, c.name, coalesce(i.number, 0), coalesce(i.due_date, ''),
                i.total_cents - i.paid_cents - i.credited_cents
         FROM invoice i JOIN client c ON c.id = i.client_id
         WHERE i.legal_entity_id = ?1 AND i.status = 'sent'
           AND (?2 = 0 OR i.total_cents - i.paid_cents - i.credited_cents = ?3)
         ORDER BY i.due_date LIMIT 200",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![h.entity, exact as i64, h.line.amount_cents],
        |r| {
            Ok(Candidate {
                target: Target::Invoice(r.get(0)?),
                label: format!(
                    "Invoice {} to {}",
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(1)?
                ),
                date: r.get(3)?,
                open_cents: r.get(4)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn deposit_candidates(conn: &Connection, h: &Head) -> CoreResult<Vec<Candidate>> {
    if h.line.amount_cents < 0 {
        return Ok(vec![]);
    }
    let earliest = invoices::add_days(&h.line.posted_on, -WINDOW_DAYS)?;
    let mut stmt = conn.prepare_cached(
        "SELECT d.unit_id, n.name, d.business_day, d.expected_deposit_cents
         FROM pos_day d JOIN node n ON n.id = d.unit_id
         WHERE n.legal_entity_id = ?1 AND d.expected_deposit_cents = ?2
           AND d.business_day BETWEEN ?3 AND ?4
           AND NOT EXISTS (SELECT 1 FROM bank_match m WHERE m.kind = 'sales_deposit'
                           AND m.ref_id = d.unit_id AND m.ref_day = d.business_day)
         ORDER BY d.business_day DESC",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![h.entity, h.line.amount_cents, earliest, h.line.posted_on],
        |r| {
            let unit: i64 = r.get(0)?;
            let day: String = r.get(2)?;
            Ok(Candidate {
                label: format!("Card deposit, {} sales of {day}", r.get::<_, String>(1)?),
                target: Target::SalesDeposit {
                    unit_id: unit,
                    day: day.clone(),
                },
                date: day,
                open_cents: r.get(3)?,
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Posted journals that moved the bank account by exactly the line's amount and
/// aren't matched yet (a payment recorded on a bill, a journal the accountant entered).
fn journal_candidates(conn: &Connection, h: &Head) -> CoreResult<Vec<Candidate>> {
    let from = invoices::add_days(&h.line.posted_on, -WINDOW_DAYS)?;
    let to = invoices::add_days(&h.line.posted_on, WINDOW_DAYS)?;
    let mut stmt = conn.prepare_cached(
        "SELECT j.id, j.memo, j.entry_date, sum(l.debit_cents - l.credit_cents) AS net
         FROM journal j JOIN journal_line l ON l.journal_id = j.id
         WHERE j.legal_entity_id = ?1 AND j.status = 'posted' AND l.account_id = ?2
           AND j.entry_date BETWEEN ?3 AND ?4
           AND j.source NOT IN ('bank_deposit', 'bank_line', 'bank_rule', 'bank_undo')
           AND NOT EXISTS (SELECT 1 FROM bank_match m WHERE m.journal_id = j.id
                           OR (m.kind = 'journal' AND m.ref_id = j.id))
           AND NOT EXISTS (SELECT 1 FROM bank_check c WHERE c.journal_id = j.id)
         GROUP BY j.id HAVING net = ?5
         ORDER BY j.entry_date",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![h.entity, h.ledger_account, from, to, h.line.amount_cents],
        |r| {
            Ok(Candidate {
                target: Target::Journal(r.get(0)?),
                label: format!("Journal: {}", r.get::<_, String>(1)?),
                date: r.get(2)?,
                open_cents: r.get::<_, i64>(3)?.abs(),
            })
        },
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Cash deposit bags (#92) closed in the week before the line, for exactly its amount.
fn bag_candidates(conn: &Connection, h: &Head) -> CoreResult<Vec<Candidate>> {
    if h.line.amount_cents < 0 {
        return Ok(vec![]);
    }
    Ok(
        crate::cash::bag_candidates(conn, h.entity, h.line.amount_cents, &h.line.posted_on)?
            .into_iter()
            .map(|b| Candidate {
                target: Target::CashBag(b.id),
                label: b.label,
                date: b.day,
                open_cents: b.amount_cents,
            })
            .collect(),
    )
}

/// Outstanding paper checks (#302) for the line's amount on its bank account.
/// A check whose number is in the line's description comes first.
pub(crate) fn check_candidates(conn: &Connection, h: &Head) -> CoreResult<Vec<Candidate>> {
    if h.line.amount_cents >= 0 {
        return Ok(vec![]);
    }
    let checks = crate::checks::outstanding_for(
        conn,
        h.line.bank_account_id,
        -h.line.amount_cents,
        &h.line.posted_on,
    )?;
    let named = |n: i64| {
        h.line
            .description
            .split(|c: char| !c.is_ascii_digit())
            .any(|w| w.trim_start_matches('0') == n.to_string())
    };
    let mut out: Vec<(bool, Candidate)> = checks
        .into_iter()
        .map(|(journal, number, payee, issued_on)| {
            (
                named(number),
                Candidate {
                    target: Target::Journal(journal),
                    label: format!("Check {number} to {payee}"),
                    date: issued_on,
                    open_cents: -h.line.amount_cents,
                },
            )
        })
        .collect();
    out.sort_by_key(|(n, _)| !n);
    Ok(out.into_iter().map(|(_, c)| c).collect())
}

pub(crate) fn suggestions(conn: &Connection, h: &Head) -> CoreResult<Vec<Candidate>> {
    let checks = check_candidates(conn, h)?;
    let mut all = deposit_candidates(conn, h)?;
    all.extend(bag_candidates(conn, h)?);
    all.extend(journal_candidates(conn, h)?);
    all.extend(bill_candidates(conn, h, true)?);
    all.extend(invoice_candidates(conn, h, true)?);
    let mut keyed = all
        .into_iter()
        .map(|c| Ok((days_between(&c.date, &h.line.posted_on).unwrap_or(9_999), c)))
        .collect::<CoreResult<Vec<_>>>()?;
    keyed.sort_by_key(|(d, _)| *d);
    Ok(checks
        .into_iter()
        .chain(keyed.into_iter().map(|(_, c)| c))
        .take(MAX_SUGGESTIONS)
        .collect())
}

fn matches_of(conn: &Connection, line_id: i64) -> CoreResult<Vec<Match>> {
    let mut stmt = conn.prepare_cached(
        "SELECT m.kind, m.ref_id, m.ref_day, m.amount_cents, m.journal_id, m.rule_id,
                CASE m.kind
                  WHEN 'bill' THEN (SELECT 'Bill from ' || v.name FROM bill b
                                    JOIN vendor v ON v.id = b.vendor_id WHERE b.id = m.ref_id)
                  WHEN 'invoice' THEN (SELECT 'Invoice ' || coalesce(i.number, '') || ' to ' || c.name
                                    FROM invoice i JOIN client c ON c.id = i.client_id
                                    WHERE i.id = m.ref_id)
                  WHEN 'sales_deposit' THEN (SELECT 'Card deposit, ' || n.name || ' sales of ' || m.ref_day
                                    FROM node n WHERE n.id = m.ref_id)
                  WHEN 'journal' THEN (SELECT 'Journal: ' || j.memo FROM journal j WHERE j.id = m.ref_id)
                  WHEN 'cash_bag' THEN (SELECT 'Cash deposit bag, ' || n.name || ' ' || c.business_day
                                    FROM cash_bag b JOIN cash_close c ON c.id = b.close_id
                                    JOIN cash_drawer d ON d.id = c.drawer_id
                                    JOIN node n ON n.id = d.unit_id WHERE b.id = m.ref_id)
                  ELSE (SELECT a.code || ' ' || a.name FROM account a WHERE a.id = m.ref_id)
                END
         FROM bank_match m WHERE m.bank_line_id = ?1 ORDER BY m.id",
    )?;
    let rows = stmt.query_map([line_id], |r| {
        Ok(Match {
            kind: r.get(0)?,
            ref_id: r.get(1)?,
            ref_day: r.get(2)?,
            amount_cents: r.get(3)?,
            journal_id: r.get(4)?,
            rule_id: r.get(5)?,
            label: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A line with how it was matched, and for a new line what it could match.
pub fn detail(conn: &Connection, ctx: &Ctx, line_id: i64) -> CoreResult<Detail> {
    let h = head(conn, line_id)?;
    access::authorize(conn, ctx, cap::BANK_READ, h.entity)?;
    let new = h.line.status == LineStatus::New;
    let operator = access::allows(conn, ctx, cap::BANK_OPERATE, h.entity);
    let (suggestions, open) = if new && operator {
        let mut open = bill_candidates(conn, &h, false)?;
        open.extend(invoice_candidates(conn, &h, false)?);
        open.truncate(MAX_OPEN);
        (suggestions(conn, &h)?, open)
    } else {
        (vec![], vec![])
    };
    let close = if new && operator {
        close_offers(conn, &h)?
    } else {
        vec![]
    };
    Ok(Detail {
        matches: matches_of(conn, line_id)?,
        line: h.line,
        suggestions,
        open,
        close,
    })
}

/// A line from an imported file is filed by someone other than whoever
/// imported it, so one person can't post through the inbox alone (#211). The
/// owner may file their own imports: in a business with one accountant, the
/// owner is the second person.
fn require_second_hand(conn: &Connection, ctx: &Ctx, h: &Head) -> CoreResult<()> {
    if h.imported_by.as_deref() == Some(ctx.actor.as_str())
        && !crate::ops::has_owner_powers(conn, ctx)?
        && !crate::self_approval::allow_own(
            conn,
            ctx,
            h.entity,
            crate::self_approval::What::ImportedLine,
            &format!("bank_line:{}", h.line.id),
        )?
    {
        return Err(CoreError::Denied(
            "you imported this file, so someone else files its lines".into(),
        ));
    }
    Ok(())
}

fn require_new(conn: &Connection, h: &Head) -> CoreResult<()> {
    crate::reconcile::require_unlocked(conn, h.line.bank_account_id, &h.line.posted_on)?;
    if h.line.status != LineStatus::New {
        return Err(CoreError::Invalid(
            "that line is already matched, categorized or excluded; undo it first".into(),
        ));
    }
    Ok(())
}

// ---- matching ----

/// Matches a new line to one or more bills, invoices, a card deposit or a
/// journal. The parts add up to the line's amount. Bills and invoices get a
/// payment on the line's date from the bank account; a card deposit moves out of
/// deposits in transit; a journal is only linked.
pub fn match_line(conn: &Connection, ctx: &Ctx, line_id: i64, parts: &[Part]) -> CoreResult<()> {
    match_line_with(conn, ctx, line_id, parts, None)
}

/// Matches a line like `match_line`, booking a small difference (a card fee, a
/// wire charge) to an account in the same step (#639). The difference stays
/// within the close range of what the parts add up to.
pub fn match_line_with(
    conn: &Connection,
    ctx: &Ctx,
    line_id: i64,
    parts: &[Part],
    difference: Option<&Difference>,
) -> CoreResult<()> {
    let h = head(conn, line_id)?;
    let _step = operate(conn, ctx, h.entity)?;
    require_new(conn, &h)?;
    require_second_hand(conn, ctx, &h)?;
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return Err(CoreError::Invalid(format!(
            "match a line to 1 to {MAX_PARTS} items"
        )));
    }
    if parts.iter().any(|p| p.amount_cents <= 0) {
        return Err(CoreError::Invalid("each part is more than $0".into()));
    }
    let total: i64 = parts.iter().map(|p| p.amount_cents).sum();
    let leftover = leftover(&h, total);
    let diff = difference.map(|d| d.cents).unwrap_or(0);
    if diff != 0 && diff.abs() > close_range(total) {
        return Err(CoreError::Invalid(format!(
            "a difference of {} is more than a close match allows ({})",
            invoices::money(diff.abs()),
            invoices::money(close_range(total))
        )));
    }
    if difference.is_some() && (diff == 0 || diff != leftover) {
        return Err(CoreError::Invalid(format!(
            "the difference is {}, not {}",
            invoices::money(leftover),
            invoices::money(diff)
        )));
    }
    if difference.is_none() && total != h.line.amount_cents.abs() {
        return Err(CoreError::Invalid(format!(
            "the parts add up to {}, not the line's {}",
            invoices::money(total),
            invoices::money(h.line.amount_cents.abs())
        )));
    }
    let money_in = h.line.amount_cents > 0;
    for p in parts {
        let (ref_id, day, journal) = match &p.target {
            Target::Bill(id) => {
                let entity: Option<(i64, String)> = conn
                    .query_row(
                        "SELECT legal_entity_id, kind FROM bill WHERE id = ?1",
                        [id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                match entity {
                    Some((e, kind)) if e == h.entity && (kind == "credit") == money_in => {}
                    Some(_) => {
                        return Err(CoreError::Invalid(if money_in {
                            "money in matches a vendor credit, not a bill".into()
                        } else {
                            "money out matches a bill of this company".into()
                        }))
                    }
                    None => return Err(CoreError::NotFound(format!("bill {id}"))),
                }
                let j = bills::record_payment(
                    conn,
                    ctx,
                    *id,
                    &h.line.posted_on,
                    p.amount_cents,
                    h.ledger_account,
                )?;
                (*id, None, Some(j))
            }
            Target::Invoice(id) => {
                if !money_in {
                    return Err(CoreError::Invalid("invoices are paid by money in".into()));
                }
                let e: Option<i64> = conn
                    .query_row(
                        "SELECT legal_entity_id FROM invoice WHERE id = ?1",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if e != Some(h.entity) {
                    return Err(CoreError::NotFound(format!("invoice {id}")));
                }
                let j = invoices::record_payment(
                    conn,
                    ctx,
                    *id,
                    &h.line.posted_on,
                    p.amount_cents,
                    Some(h.ledger_account),
                )?;
                (*id, None, Some(j))
            }
            Target::SalesDeposit { unit_id, day } => {
                // One deposit can cover neighbouring days at one place (#639).
                let one_place = parts.iter().all(|q| {
                    matches!(&q.target, Target::SalesDeposit { unit_id: u, .. } if u == unit_id)
                });
                if !money_in || !one_place || parts.len() > MAX_DEPOSIT_DAYS {
                    return Err(CoreError::Invalid(
                        "a card deposit matches money in for up to 3 days at one place".into(),
                    ));
                }
                let expected: Option<i64> = conn
                    .query_row(
                        "SELECT d.expected_deposit_cents FROM pos_day d JOIN node n ON n.id = d.unit_id
                         WHERE d.unit_id = ?1 AND d.business_day = ?2 AND n.legal_entity_id = ?3",
                        rusqlite::params![unit_id, day, h.entity],
                        |r| r.get(0),
                    )
                    .optional()?;
                if expected != Some(p.amount_cents) {
                    return Err(CoreError::Invalid(
                        "the line isn't that day's expected card deposit".into(),
                    ));
                }
                let transit = account_code(conn, h.entity, DEPOSITS_IN_TRANSIT)?;
                let mut j = line_journal(&h, transit, *unit_id, &format!("Card deposit for {day}"));
                // Each day clears its own expected deposit; a fee or a second
                // day is booked by its own part or the difference.
                for l in &mut j.lines {
                    if l.debit_cents > 0 {
                        l.debit_cents = p.amount_cents;
                    } else {
                        l.credit_cents = p.amount_cents;
                    }
                }
                j.lines[0].unit_id = *unit_id;
                let id = ledger::post_subledger_journal(conn, ctx, &j, "bank_deposit")?;
                (*unit_id, Some(day.as_str()), Some(id))
            }
            Target::CashBag(id) => {
                if !money_in || parts.len() != 1 {
                    return Err(CoreError::Invalid(
                        "a cash bag matches one whole line of money in".into(),
                    ));
                }
                let bag = crate::cash::bag_for_deposit(conn, *id, h.entity, p.amount_cents)?;
                let transit = account_code(conn, h.entity, DEPOSITS_IN_TRANSIT)?;
                let mut j = line_journal(&h, transit, bag.unit_id, &bag.label);
                j.lines[0].unit_id = bag.unit_id;
                let journal = ledger::post_subledger_journal(conn, ctx, &j, "bank_deposit")?;
                (*id, None, Some(journal))
            }
            Target::Journal(id) => {
                if crate::checks::is_voided_check(conn, *id)? {
                    return Err(CoreError::Invalid(
                        "that check was voided; it can't clear".into(),
                    ));
                }
                if parts.len() != 1 {
                    return Err(CoreError::Invalid(
                        "a journal matches one whole line".into(),
                    ));
                }
                let net: Option<(i64, String)> = conn
                    .query_row(
                        "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0), j.status
                         FROM journal j LEFT JOIN journal_line l
                              ON l.journal_id = j.id AND l.account_id = ?2
                         WHERE j.id = ?1 AND j.legal_entity_id = ?3",
                        rusqlite::params![id, h.ledger_account, h.entity],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                match net {
                    Some((n, status)) if n == h.line.amount_cents && status == "posted" => {}
                    Some(_) => {
                        return Err(CoreError::Invalid(
                            "that journal didn't move this bank account by the line's amount"
                                .into(),
                        ))
                    }
                    None => return Err(CoreError::NotFound(format!("journal {id}"))),
                }
                (*id, None, None)
            }
        };
        insert_match(
            conn,
            ctx,
            line_id,
            p.target.kind(),
            ref_id,
            day,
            p.amount_cents,
            journal,
            None,
        )?;
    }
    if let Some(d) = difference {
        require_category(conn, &h, d.account_id)?;
        let unit = unit_for(conn, &h, d.unit_id)?;
        let amount = d.cents.abs();
        // A cost is a debit to the account and a credit to the bank.
        let cost = d.cents > 0;
        let l = |acct: i64, debit: bool| LineInput {
            account_id: acct,
            unit_id: unit,
            debit_cents: if debit { amount } else { 0 },
            credit_cents: if debit { 0 } else { amount },
            memo: format!("Difference on {}", h.line.description),
            business_line_id: None,
            program_id: None,
        };
        let j = ledger::post_subledger_journal(
            conn,
            ctx,
            &JournalInput {
                legal_entity_id: h.entity,
                entry_date: h.line.posted_on.clone(),
                memo: format!("Difference on {}", h.line.description),
                lines: vec![l(d.account_id, cost), l(h.ledger_account, !cost)],
                submit: true,
            },
            "bank_line",
        )?;
        insert_match(
            conn,
            ctx,
            line_id,
            "category",
            d.account_id,
            None,
            amount,
            Some(j),
            None,
        )?;
    }
    set_status(conn, line_id, LineStatus::Matched)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.match")
            .node(h.entity)
            .record(&format!("bank_line:{line_id}"))
            .after(format!("parts={} difference={diff}", parts.len()).as_bytes()),
    )?;
    Ok(())
}

/// Up to this many neighbouring days in one card deposit.
const MAX_DEPOSIT_DAYS: usize = 3;
/// A close match is within 5% or $100 of what it pays, whichever is smaller.
const CLOSE_MAX_CENTS: i64 = 10_000;

pub(crate) fn close_range(cents: i64) -> i64 {
    (cents.abs() / 20).min(CLOSE_MAX_CENTS)
}

/// What the parts leave over against the line, as a cost (positive) or extra
/// money (negative): money in short of an invoice is a fee taken; money out
/// above a bill is a charge added.
fn leftover(h: &Head, parts_total: i64) -> i64 {
    if h.line.amount_cents > 0 {
        parts_total - h.line.amount_cents
    } else {
        -h.line.amount_cents - parts_total
    }
}

/// Fee takers a bank line names, and the account their fees go to.
const PROCESSORS: &[(&str, &str, &str)] = &[
    ("square", "Square", "5200"),
    ("sq *", "Square", "5200"),
    ("stripe", "Stripe", "5200"),
    ("paypal", "PayPal", "5200"),
    ("wire", "Bank wire", "6700"),
];

/// Close matches for a new line, after the exact ones (#639): one open bill,
/// invoice or card day within the close range, with the difference and a
/// prefilled account; and 2 or 3 neighbouring card days at one place that add
/// up to the deposit exactly.
pub(crate) fn close_offers(conn: &Connection, h: &Head) -> CoreResult<Vec<Close>> {
    let desc = h.line.description.to_lowercase();
    let processor = PROCESSORS.iter().find(|(k, _, _)| desc.contains(k));
    let rule: Option<(i64, i64, Option<i64>)> = conn
        .query_row(
            "SELECT id, account_id, unit_id FROM bank_rule
             WHERE legal_entity_id = ?1 AND for_difference = 1 AND archived = 0
               AND approved_by IS NOT NULL AND instr(?2, contains) > 0
               AND (bank_account_id IS NULL OR bank_account_id = ?3)
             ORDER BY length(contains) DESC LIMIT 1",
            rusqlite::params![h.entity, desc, h.line.bank_account_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let fee_account = |cost: bool| -> CoreResult<(Option<i64>, Option<i64>, Option<i64>)> {
        if let Some((id, acct, unit)) = rule {
            return Ok((Some(acct), unit, Some(id)));
        }
        if !cost {
            return Ok((None, None, None));
        }
        let code = processor.map(|p| p.2).unwrap_or("6700");
        Ok((account_code(conn, h.entity, code).ok(), None, None))
    };
    let mut out = Vec::new();
    let mut near: Vec<Candidate> = bill_candidates(conn, h, false)?;
    near.extend(invoice_candidates(conn, h, false)?);
    near.extend(near_deposit_days(conn, h)?);
    for c in near {
        let d = leftover(h, c.open_cents);
        if d == 0 || d.abs() > close_range(c.open_cents) {
            continue;
        }
        let (account_id, unit_id, rule_id) = fee_account(d > 0)?;
        out.push(Close {
            label: c.label,
            date: c.date,
            parts: vec![Part {
                target: c.target,
                amount_cents: c.open_cents,
            }],
            difference_cents: d,
            account_id,
            unit_id,
            processor: processor.map(|p| p.1.to_string()),
            rule_id,
        });
    }
    out.extend(deposit_runs(conn, h)?);
    out.truncate(MAX_SUGGESTIONS);
    Ok(out)
}

/// Unmatched card days at the company's places in the week before a deposit.
fn open_days(conn: &Connection, h: &Head) -> CoreResult<Vec<(i64, String, String, i64)>> {
    let earliest = invoices::add_days(&h.line.posted_on, -WINDOW_DAYS)?;
    let mut stmt = conn.prepare_cached(
        "SELECT d.unit_id, n.name, d.business_day, d.expected_deposit_cents
         FROM pos_day d JOIN node n ON n.id = d.unit_id
         WHERE n.legal_entity_id = ?1 AND d.business_day BETWEEN ?2 AND ?3
           AND d.expected_deposit_cents > 0
           AND NOT EXISTS (SELECT 1 FROM bank_match m WHERE m.kind = 'sales_deposit'
                           AND m.ref_id = d.unit_id AND m.ref_day = d.business_day)
         ORDER BY d.unit_id, d.business_day",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![h.entity, earliest, h.line.posted_on],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Single card days close to the deposit (not exact: those are suggestions).
fn near_deposit_days(conn: &Connection, h: &Head) -> CoreResult<Vec<Candidate>> {
    if h.line.amount_cents <= 0 {
        return Ok(vec![]);
    }
    Ok(open_days(conn, h)?
        .into_iter()
        .filter(|(_, _, _, cents)| *cents != h.line.amount_cents)
        .map(|(unit_id, name, day, cents)| Candidate {
            label: format!("Card deposit, {name} sales of {day}"),
            target: Target::SalesDeposit {
                unit_id,
                day: day.clone(),
            },
            date: day,
            open_cents: cents,
        })
        .collect())
}

/// 2 or 3 neighbouring card days at one place that add up to the deposit to
/// the cent (a deposit covering a weekend).
fn deposit_runs(conn: &Connection, h: &Head) -> CoreResult<Vec<Close>> {
    if h.line.amount_cents <= 0 {
        return Ok(vec![]);
    }
    let days = open_days(conn, h)?;
    let mut out = Vec::new();
    for start in 0..days.len() {
        let (unit, name, first, _) = &days[start];
        let mut total = 0;
        for end in start..(start + MAX_DEPOSIT_DAYS).min(days.len()) {
            let (u, _, day, cents) = &days[end];
            if u != unit || (end > start && days_between(&days[end - 1].2, day)? != 1) {
                break;
            }
            total += cents;
            if end > start && total == h.line.amount_cents {
                out.push(Close {
                    label: format!(
                        "Card deposit, {name} sales of {first} to {day} ({} days)",
                        end - start + 1
                    ),
                    date: day.clone(),
                    parts: days[start..=end]
                        .iter()
                        .map(|(u, _, d, c)| Part {
                            target: Target::SalesDeposit {
                                unit_id: *u,
                                day: d.clone(),
                            },
                            amount_cents: *c,
                        })
                        .collect(),
                    difference_cents: 0,
                    account_id: None,
                    unit_id: None,
                    processor: None,
                    rule_id: None,
                });
            }
        }
    }
    Ok(out)
}

fn require_category(conn: &Connection, h: &Head, account_id: i64) -> CoreResult<()> {
    let t: Option<String> = conn
        .query_row(
            "SELECT account_type FROM account WHERE id = ?1 AND legal_entity_id = ?2 AND status = 'active'",
            (account_id, h.entity),
            |r| r.get(0),
        )
        .optional()?;
    if t.is_none() || account_id == h.ledger_account {
        return Err(CoreError::Invalid(
            "pick an active account of this company other than the bank account".into(),
        ));
    }
    Ok(())
}

/// Files a new line to an account (an expense, revenue, owner draw...) at a
/// location: posts the bank side and the account side on the line's date.
pub fn categorize(
    conn: &Connection,
    ctx: &Ctx,
    line_id: i64,
    account_id: i64,
    unit_id: Option<i64>,
    memo: &str,
) -> CoreResult<i64> {
    let h = head(conn, line_id)?;
    let _step = operate(conn, ctx, h.entity)?;
    require_new(conn, &h)?;
    require_second_hand(conn, ctx, &h)?;
    require_category(conn, &h, account_id)?;
    let unit = unit_for(conn, &h, unit_id)?;
    let memo = memo.trim();
    if memo.chars().count() > 200 || memo.chars().any(char::is_control) {
        return Err(CoreError::Invalid("a memo is up to 200 characters".into()));
    }
    let memo = if memo.is_empty() {
        h.line.description.clone()
    } else {
        memo.to_string()
    };
    let j = ledger::post_subledger_journal(
        conn,
        ctx,
        &line_journal(&h, account_id, unit, &memo),
        "bank_line",
    )?;
    insert_match(
        conn,
        ctx,
        line_id,
        "category",
        account_id,
        None,
        h.line.amount_cents.abs(),
        Some(j),
        None,
    )?;
    set_status(conn, line_id, LineStatus::Categorized)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.categorize")
            .node(h.entity)
            .record(&format!("bank_line:{line_id}"))
            .after(format!("account={account_id} unit={unit}").as_bytes()),
    )?;
    Ok(j)
}

/// Leaves a new line out of the books (a transfer already entered, a line the
/// bank sent twice).
pub fn exclude(conn: &Connection, ctx: &Ctx, line_id: i64) -> CoreResult<()> {
    let h = head(conn, line_id)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, h.entity)?;
    require_new(conn, &h)?;
    set_status(conn, line_id, LineStatus::Excluded)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.exclude")
            .node(h.entity)
            .record(&format!("bank_line:{line_id}")),
    )?;
    Ok(())
}

/// Puts a line back in the inbox. A category or card deposit is reversed on the
/// line's date and a journal link removed; a bill or invoice payment stays, so
/// undo it on the bill or invoice first (*choice*: payments are their own record).
pub fn undo(conn: &Connection, ctx: &Ctx, line_id: i64) -> CoreResult<()> {
    let h = head(conn, line_id)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, h.entity)?;
    crate::reconcile::require_unlocked(conn, h.line.bank_account_id, &h.line.posted_on)?;
    if h.line.status == LineStatus::New {
        return Ok(());
    }
    if let Some(other) = transfer_partner(conn, line_id)? {
        return undo_transfer(conn, ctx, line_id, other);
    }
    let matches = matches_of(conn, line_id)?;
    if matches
        .iter()
        .any(|m| m.kind == "bill" || m.kind == "invoice")
    {
        return Err(CoreError::Invalid(
            "this line recorded a bill or invoice payment; reverse the payment's journal in the books, then exclude the line"
                .into(),
        ));
    }
    let _step = if matches.iter().any(|m| m.journal_id.is_some()) {
        Some(operate(conn, ctx, h.entity)?)
    } else {
        None
    };
    for m in &matches {
        if let Some(j) = m.journal_id {
            post_opposite(conn, ctx, h.entity, j, &h.line.posted_on, line_id)?;
        }
    }
    conn.execute("DELETE FROM bank_match WHERE bank_line_id = ?1", [line_id])?;
    set_status(conn, line_id, LineStatus::New)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.unmatch")
            .node(h.entity)
            .record(&format!("bank_line:{line_id}")),
    )?;
    Ok(())
}

/// Posts the mirror of a journal this module posted (debits and credits
/// swapped) on the line's date, so an undo leaves the books as they were.
fn post_opposite(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    journal: i64,
    date: &str,
    line_id: i64,
) -> CoreResult<i64> {
    let mut stmt = conn.prepare_cached(
        "SELECT account_id, unit_id, debit_cents, credit_cents, memo, business_line_id, program_id
         FROM journal_line WHERE journal_id = ?1 ORDER BY id",
    )?;
    let lines = stmt
        .query_map([journal], |r| {
            Ok(LineInput {
                account_id: r.get(0)?,
                unit_id: r.get(1)?,
                debit_cents: r.get(3)?,
                credit_cents: r.get(2)?,
                memo: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                business_line_id: r.get(5)?,
                program_id: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    ledger::post_subledger_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: entity,
            entry_date: date.to_string(),
            memo: format!("Undo bank line {line_id}"),
            lines,
            submit: true,
        },
        "bank_undo",
    )
}

// ---- transfers between accounts (#296) ----

/// Days apart the two sides of a transfer may be.
const TRANSFER_DAYS: i64 = 5;
/// How long a side filed in transit waits for the other one.
const IN_TRANSIT_DAYS: i64 = 30;
const TRANSFERS_IN_TRANSIT: &str = "1095";

/// A new line on another of your bank accounts that looks like the other side
/// of a transfer: the opposite amount within 5 days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferCandidate {
    pub line: bank::BankLine,
    pub bank_account_name: String,
    pub legal_entity_id: i64,
    pub company_name: String,
    /// Already filed to 1095 Transfers in transit: matching clears it.
    pub in_transit: bool,
}

/// Other sides for a new line, closest date first. Only accounts the caller can
/// file in are offered.
pub fn transfer_candidates(
    conn: &Connection,
    ctx: &Ctx,
    line_id: i64,
) -> CoreResult<Vec<TransferCandidate>> {
    let h = head(conn, line_id)?;
    access::authorize(conn, ctx, cap::BANK_READ, h.entity)?;
    if h.line.status != LineStatus::New {
        return Ok(vec![]);
    }
    let mut stmt = conn.prepare_cached(
        "SELECT l.id, a.name, a.legal_entity_id, n.name
         FROM bank_line l JOIN bank_account a ON a.id = l.bank_account_id
         JOIN node n ON n.id = a.legal_entity_id
         WHERE l.status = 'new' AND l.amount_cents = ?1 AND l.bank_account_id != ?2
           AND abs(julianday(l.posted_on) - julianday(?3)) <= ?4
         ORDER BY abs(julianday(l.posted_on) - julianday(?3)), l.id
         LIMIT 20",
    )?;
    let rows = stmt
        .query_map(
            rusqlite::params![
                -h.line.amount_cents,
                h.line.bank_account_id,
                &h.line.posted_on,
                TRANSFER_DAYS
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    // Sides already filed in transit in this company come first: matching
    // clears 1095.
    if let Ok(transit) = account_code(conn, h.entity, TRANSFERS_IN_TRANSIT) {
        for (id, name) in in_transit_sides(conn, &h, transit)? {
            out.push(TransferCandidate {
                line: head(conn, id)?.line,
                bank_account_name: name,
                legal_entity_id: h.entity,
                company_name: conn.query_row(
                    "SELECT name FROM node WHERE id = ?1",
                    [h.entity],
                    |r| r.get(0),
                )?,
                in_transit: true,
            });
        }
    }
    for (id, name, entity, company) in rows {
        if !access::allows(conn, ctx, cap::BANK_OPERATE, entity) {
            continue;
        }
        out.push(TransferCandidate {
            line: head(conn, id)?.line,
            bank_account_name: name,
            legal_entity_id: entity,
            company_name: company,
            in_transit: false,
        });
    }
    Ok(out)
}

/// Lines on the company's other accounts filed to Transfers in transit, with
/// the opposite amount within 30 days, not yet cleared.
fn in_transit_sides(conn: &Connection, h: &Head, transit: i64) -> CoreResult<Vec<(i64, String)>> {
    let rows = conn
        .prepare_cached(
            "SELECT l.id, a.name FROM bank_line l
             JOIN bank_account a ON a.id = l.bank_account_id
             JOIN bank_match m ON m.bank_line_id = l.id AND m.kind = 'category' AND m.ref_id = ?1
             WHERE l.status = 'categorized' AND a.legal_entity_id = ?2 AND l.amount_cents = ?3
               AND l.bank_account_id != ?4
               AND abs(julianday(l.posted_on) - julianday(?5)) <= ?6
               AND l.id NOT IN (SELECT out_line_id FROM bank_transfer
                                UNION SELECT in_line_id FROM bank_transfer)
             ORDER BY abs(julianday(l.posted_on) - julianday(?5)), l.id
             LIMIT 5",
        )?
        .query_map(
            rusqlite::params![
                transit,
                h.entity,
                -h.line.amount_cents,
                h.line.bank_account_id,
                &h.line.posted_on,
                IN_TRANSIT_DAYS
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Clears a side filed in transit with the new line that is its other side:
/// the new line is filed to 1095 too, so the account nets to zero, and the two
/// are tied so undoing either undoes both.
fn clear_in_transit(
    conn: &Connection,
    ctx: &Ctx,
    new: &Head,
    filed: &Head,
) -> CoreResult<Vec<i64>> {
    let transit = account_code(conn, new.entity, TRANSFERS_IN_TRANSIT)?;
    if filed.entity != new.entity
        || !in_transit_sides(conn, new, transit)?
            .iter()
            .any(|(id, _)| *id == filed.line.id)
    {
        return Err(CoreError::Invalid(
            "that line isn't a transfer in transit waiting for this one".into(),
        ));
    }
    let j = categorize(
        conn,
        ctx,
        new.line.id,
        transit,
        None,
        "Transfer in transit cleared",
    )?;
    let (out, inn) = if new.line.amount_cents < 0 {
        (new.line.id, filed.line.id)
    } else {
        (filed.line.id, new.line.id)
    };
    conn.execute(
        "INSERT INTO bank_transfer (out_line_id, in_line_id, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4)",
        (out, inn, &ctx.actor, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.transfer_matched")
            .node(new.entity)
            .record(&format!("bank_line:{}", new.line.id)),
    )?;
    Ok(vec![j])
}

fn bank_line_input(acct: i64, unit: i64, debit: i64, credit: i64, memo: &str) -> LineInput {
    LineInput {
        account_id: acct,
        unit_id: unit,
        debit_cents: debit,
        credit_cents: credit,
        memo: memo.to_string(),
        business_line_id: None,
        program_id: None,
    }
}

/// Matches two new lines as one transfer: money out of one of your accounts and
/// the same amount into another within 5 days. Within one company it posts one
/// journal between the two bank accounts; between companies it posts an
/// intercompany pair (1400 Due from in the paying company, 2450 Due to in the
/// receiving one). Needs filing rights in both companies. Returns the journals.
pub fn match_transfer(
    conn: &Connection,
    ctx: &Ctx,
    line_a: i64,
    line_b: i64,
) -> CoreResult<Vec<i64>> {
    let (a, b) = (head(conn, line_a)?, head(conn, line_b)?);
    // One side already filed in transit: clear it.
    match (a.line.status, b.line.status) {
        (LineStatus::New, LineStatus::Categorized) => return clear_in_transit(conn, ctx, &a, &b),
        (LineStatus::Categorized, LineStatus::New) => return clear_in_transit(conn, ctx, &b, &a),
        _ => {}
    }
    let mut _steps = Vec::new();
    for h in [&a, &b] {
        _steps.push(operate(conn, ctx, h.entity)?);
        require_new(conn, h)?;
        require_second_hand(conn, ctx, h)?;
    }
    if a.line.bank_account_id == b.line.bank_account_id {
        return Err(CoreError::Invalid(
            "a transfer moves money between two different accounts".into(),
        ));
    }
    if a.line.amount_cents + b.line.amount_cents != 0 || a.line.amount_cents == 0 {
        return Err(CoreError::Invalid(
            "a transfer is money out of one account and the same amount into the other".into(),
        ));
    }
    if days_between(&a.line.posted_on, &b.line.posted_on)? > TRANSFER_DAYS {
        return Err(CoreError::Invalid(format!(
            "the two sides of a transfer are at most {TRANSFER_DAYS} days apart"
        )));
    }
    let (out, inn) = if a.line.amount_cents < 0 {
        (a, b)
    } else {
        (b, a)
    };
    let amount = inn.line.amount_cents;
    let (out_unit, in_unit) = (unit_for(conn, &out, None)?, unit_for(conn, &inn, None)?);
    let name = |id: i64| bank::account(conn, id).map(|x| x.name);
    let memo = format!(
        "Transfer from {} to {}",
        name(out.line.bank_account_id)?,
        name(inn.line.bank_account_id)?
    );
    // The later of the two dates, so neither side posts before its money moved.
    let date = std::cmp::max(&out.line.posted_on, &inn.line.posted_on).clone();
    let journals = if out.entity == inn.entity {
        let j = ledger::post_subledger_journal(
            conn,
            ctx,
            &JournalInput {
                legal_entity_id: out.entity,
                entry_date: date,
                memo: memo.clone(),
                lines: vec![
                    bank_line_input(inn.ledger_account, in_unit, amount, 0, &memo),
                    bank_line_input(out.ledger_account, out_unit, 0, amount, &memo),
                ],
                submit: true,
            },
            "bank_transfer",
        )?;
        vec![j, j]
    } else {
        let due_from = account_code(conn, out.entity, crate::intercompany::DUE_FROM)?;
        let due_to = account_code(conn, inn.entity, crate::intercompany::DUE_TO)?;
        let half = |entity: i64, lines: Vec<LineInput>| JournalInput {
            legal_entity_id: entity,
            entry_date: date.clone(),
            memo: memo.clone(),
            lines,
            submit: true,
        };
        let jo = ledger::post_subledger_journal(
            conn,
            ctx,
            &half(
                out.entity,
                vec![
                    bank_line_input(due_from, out_unit, amount, 0, &memo),
                    bank_line_input(out.ledger_account, out_unit, 0, amount, &memo),
                ],
            ),
            "bank_transfer",
        )?;
        let ji = ledger::post_subledger_journal(
            conn,
            ctx,
            &half(
                inn.entity,
                vec![
                    bank_line_input(inn.ledger_account, in_unit, amount, 0, &memo),
                    bank_line_input(due_to, in_unit, 0, amount, &memo),
                ],
            ),
            "bank_transfer",
        )?;
        ledger::link_partners(conn, jo, ji)?;
        vec![jo, ji]
    };
    // Each line is filed against the account on the other side of its journal:
    // the other bank account within a company, Due from or Due to between them.
    let (out_other, in_other) = if out.entity == inn.entity {
        (inn.ledger_account, out.ledger_account)
    } else {
        (
            account_code(conn, out.entity, crate::intercompany::DUE_FROM)?,
            account_code(conn, inn.entity, crate::intercompany::DUE_TO)?,
        )
    };
    for (h, j, other) in [
        (&out, journals[0], out_other),
        (&inn, journals[1], in_other),
    ] {
        insert_match(
            conn,
            ctx,
            h.line.id,
            "category",
            other,
            None,
            amount,
            Some(j),
            None,
        )?;
        set_status(conn, h.line.id, LineStatus::Matched)?;
    }
    conn.execute(
        "INSERT INTO bank_transfer (out_line_id, in_line_id, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4)",
        (out.line.id, inn.line.id, &ctx.actor, ctx.now_ns as i64),
    )?;
    for h in [&out, &inn] {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("bank.transfer_matched")
                .node(h.entity)
                .record(&format!("bank_line:{}", h.line.id)),
        )?;
    }
    let mut journals = journals;
    journals.dedup();
    Ok(journals)
}

/// Files a new line to 1095 Transfers in transit, for a transfer whose other
/// side isn't in Business OS yet. When it arrives, file it to the same account
/// and the balance clears.
pub fn file_in_transit(conn: &Connection, ctx: &Ctx, line_id: i64) -> CoreResult<i64> {
    let entity = head(conn, line_id)?.entity;
    let transit = account_code(conn, entity, TRANSFERS_IN_TRANSIT)?;
    categorize(conn, ctx, line_id, transit, None, "Transfer in transit")
}

/// The other line of a matched transfer, if this line is one side.
fn transfer_partner(conn: &Connection, line_id: i64) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT CASE WHEN out_line_id = ?1 THEN in_line_id ELSE out_line_id END
             FROM bank_transfer WHERE out_line_id = ?1 OR in_line_id = ?1",
            [line_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Undoes both sides of a transfer: reverses its journals and puts both lines
/// back in the inbox.
fn undo_transfer(conn: &Connection, ctx: &Ctx, line_id: i64, other: i64) -> CoreResult<()> {
    let (a, b) = (head(conn, line_id)?, head(conn, other)?);
    let mut done = Vec::new();
    let mut _steps = Vec::new();
    for h in [&a, &b] {
        _steps.push(operate(conn, ctx, h.entity)?);
        crate::reconcile::require_unlocked(conn, h.line.bank_account_id, &h.line.posted_on)?;
    }
    for h in [&a, &b] {
        for m in matches_of(conn, h.line.id)? {
            if let Some(j) = m.journal_id.filter(|j| !done.contains(j)) {
                post_opposite(conn, ctx, h.entity, j, &h.line.posted_on, h.line.id)?;
                done.push(j);
            }
        }
        conn.execute(
            "DELETE FROM bank_match WHERE bank_line_id = ?1",
            [h.line.id],
        )?;
        set_status(conn, h.line.id, LineStatus::New)?;
    }
    conn.execute(
        "DELETE FROM bank_transfer WHERE out_line_id IN (?1, ?2)",
        (line_id, other),
    )?;
    for h in [&a, &b] {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("bank.transfer_undone")
                .node(h.entity)
                .record(&format!("bank_line:{}", h.line.id)),
        )?;
    }
    Ok(())
}

// ---- rules ----

fn check_rule(conn: &Connection, r: &Rule) -> CoreResult<String> {
    let text = r.contains.trim().to_lowercase();
    if text.chars().count() < 3 || text.chars().count() > 80 || text.chars().any(char::is_control) {
        return Err(CoreError::Invalid(
            "a rule's text is 3 to 80 characters".into(),
        ));
    }
    if let Some(a) = r.bank_account_id {
        if bank::account(conn, a)?.legal_entity_id != r.legal_entity_id {
            return Err(CoreError::NotFound(format!("bank account {a}")));
        }
    }
    let ok: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM account WHERE id = ?1 AND legal_entity_id = ?2 AND status = 'active')
            AND NOT EXISTS(SELECT 1 FROM bank_account WHERE ledger_account_id = ?1)",
        (r.account_id, r.legal_entity_id),
        |x| x.get(0),
    )?;
    if !ok {
        return Err(CoreError::Invalid(
            "a rule files lines to an active account of the company that isn't a bank account"
                .into(),
        ));
    }
    if let Some(u) = r.unit_id {
        ledger::require_unit_of(conn, r.legal_entity_id, u)?;
    }
    Ok(text)
}

/// Adds a rule or changes one. Changing it doesn't touch lines it already filed.
pub fn save_rule(conn: &Connection, ctx: &Ctx, r: &Rule) -> CoreResult<i64> {
    let _step = operate(conn, ctx, r.legal_entity_id)?;
    let text = check_rule(conn, r)?;
    // A rule the owner saves counts as approved; anyone else's waits for a
    // second person before it files lines from imported files (#211).
    let approved_by = crate::ops::has_owner_powers(conn, ctx)?.then(|| ctx.actor.clone());
    let id = match r.id {
        None => {
            conn.execute(
                "INSERT INTO bank_rule (legal_entity_id, bank_account_id, contains, direction,
                     account_id, unit_id, created_by, created_at_ns, changed_by, approved_by,
                     for_difference)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7, ?9, ?10)",
                rusqlite::params![
                    r.legal_entity_id,
                    r.bank_account_id,
                    text,
                    r.direction.key(),
                    r.account_id,
                    r.unit_id,
                    &ctx.actor,
                    ctx.now_ns as i64,
                    approved_by,
                    r.for_difference as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            let n = conn.execute(
                "UPDATE bank_rule SET bank_account_id = ?3, contains = ?4, direction = ?5,
                     account_id = ?6, unit_id = ?7, archived = ?8, changed_by = ?9,
                     approved_by = ?10, for_difference = ?11
                 WHERE id = ?1 AND legal_entity_id = ?2",
                rusqlite::params![
                    id,
                    r.legal_entity_id,
                    r.bank_account_id,
                    text,
                    r.direction.key(),
                    r.account_id,
                    r.unit_id,
                    r.archived as i64,
                    &ctx.actor,
                    approved_by,
                    r.for_difference as i64
                ],
            )?;
            if n == 0 {
                return Err(CoreError::NotFound(format!("rule {id}")));
            }
            id
        }
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.rule.save")
            .node(r.legal_entity_id)
            .record(&format!("bank_rule:{id}"))
            .after(format!("{}|{}|{}", text, r.direction.key(), r.account_id).as_bytes()),
    )?;
    Ok(id)
}

/// Approves a rule so it also files lines from imported files: `bank.operate`
/// and `ledger.post`, and not whoever last changed it (#211). Audited. Returns
/// the rule's company.
pub fn approve_rule(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<i64> {
    let (entity, changed_by): (i64, Option<String>) = conn
        .query_row(
            "SELECT legal_entity_id, changed_by FROM bank_rule WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("rule {id}")))?;
    let _step = operate(conn, ctx, entity)?;
    if changed_by.as_deref() == Some(ctx.actor.as_str())
        && !crate::self_approval::allow_own(
            conn,
            ctx,
            entity,
            crate::self_approval::What::BankRule,
            &format!("bank_rule:{id}"),
        )?
    {
        return Err(CoreError::Denied(
            "you changed this rule last, so someone else approves it".into(),
        ));
    }
    conn.execute(
        "UPDATE bank_rule SET approved_by = ?2 WHERE id = ?1",
        (id, &ctx.actor),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.rule.approve")
            .node(entity)
            .record(&format!("bank_rule:{id}")),
    )?;
    Ok(entity)
}

/// A company's rules (`bank.read`).
pub fn rules(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Rule>> {
    access::authorize(conn, ctx, cap::BANK_READ, entity)?;
    let mut stmt = conn.prepare_cached(
        "SELECT id, legal_entity_id, bank_account_id, contains, direction, account_id, unit_id,
                archived, lines_matched, approved_by IS NOT NULL, for_difference
         FROM bank_rule WHERE legal_entity_id = ?1 ORDER BY archived, contains",
    )?;
    let rows = stmt.query_map([entity], |r| {
        Ok(Rule {
            id: Some(r.get(0)?),
            legal_entity_id: r.get(1)?,
            bank_account_id: r.get(2)?,
            contains: r.get(3)?,
            direction: Direction::from_key(&r.get::<_, String>(4)?),
            account_id: r.get(5)?,
            unit_id: r.get(6)?,
            archived: r.get::<_, i64>(7)? != 0,
            lines_matched: r.get::<_, i64>(8)? as u64,
            approved: r.get(9)?,
            for_difference: r.get::<_, i64>(10)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Files the account's new lines that a rule fits: the account's own rules
/// first, then the longest text. System only (after an import or a feed read).
/// A line a rule can't post (a closed month) stays in the inbox.
pub fn apply_rules(conn: &Connection, ctx: &Ctx, bank_account_id: i64) -> CoreResult<u32> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("only the system applies rules".into()));
    }
    // Entries recorded in plain words first: their lines match them (#640).
    crate::record_money::auto_match(conn, ctx, bank_account_id)?;
    let a = bank::account(conn, bank_account_id)?;
    let mut rules: Vec<Rule> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, bank_account_id, contains, direction, account_id, unit_id,
                    approved_by IS NOT NULL
             FROM bank_rule WHERE legal_entity_id = ?1 AND archived = 0 AND for_difference = 0
               AND (bank_account_id IS NULL OR bank_account_id = ?2)",
        )?;
        let rows = stmt.query_map((a.legal_entity_id, bank_account_id), |r| {
            Ok(Rule {
                id: Some(r.get(0)?),
                legal_entity_id: a.legal_entity_id,
                bank_account_id: r.get(1)?,
                contains: r.get(2)?,
                direction: Direction::from_key(&r.get::<_, String>(3)?),
                account_id: r.get(4)?,
                unit_id: r.get(5)?,
                archived: false,
                lines_matched: 0,
                approved: r.get(6)?,
                for_difference: false,
            })
        })?;
        rows.collect::<Result<_, _>>()?
    };
    if rules.is_empty() {
        return Ok(0);
    }
    rules.sort_by_key(|r| {
        (
            r.bank_account_id.is_none(),
            std::cmp::Reverse(r.contains.len()),
        )
    });
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM bank_line WHERE bank_account_id = ?1 AND status = 'new' ORDER BY id",
        )?;
        let rows = stmt.query_map([bank_account_id], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut filed = 0;
    for id in ids {
        let h = head(conn, id)?;
        let text = h.line.description.to_lowercase();
        // Lines from an imported file only go through approved rules (#211).
        let from_file = h.imported_by.is_some();
        let Some(rule) = rules.iter().find(|r| {
            (r.approved || !from_file)
                && r.direction.fits(h.line.amount_cents)
                && text.contains(&r.contains)
        }) else {
            continue;
        };
        let Ok(unit) = unit_for(conn, &h, rule.unit_id) else {
            continue;
        };
        let j = line_journal(&h, rule.account_id, unit, &h.line.description);
        // A savepoint, so a line that can't post leaves nothing behind.
        conn.execute_batch("SAVEPOINT bank_rule_line")?;
        let posted = ledger::post_system_journal(conn, ctx, &j, "bank_rule").and_then(|jid| {
            insert_match(
                conn,
                ctx,
                id,
                "category",
                rule.account_id,
                None,
                h.line.amount_cents.abs(),
                Some(jid),
                rule.id,
            )?;
            set_status(conn, id, LineStatus::Categorized)?;
            conn.execute(
                "UPDATE bank_rule SET lines_matched = lines_matched + 1 WHERE id = ?1",
                [rule.id],
            )?;
            Ok(())
        });
        match posted {
            Ok(()) => {
                conn.execute_batch("RELEASE bank_rule_line")?;
                filed += 1;
            }
            Err(_) => conn.execute_batch("ROLLBACK TO bank_rule_line; RELEASE bank_rule_line")?,
        }
    }
    if filed > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("bank.rule.apply")
                .node(a.legal_entity_id)
                .record(&format!("bank_account:{bank_account_id}"))
                .after(format!("lines={filed}").as_bytes()),
        )?;
    }
    Ok(filed)
}

/// Applies rules to every bank account of a company (after a rule is saved).
pub fn apply_rules_for_company(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<u32> {
    let ids: Vec<i64> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM bank_account WHERE legal_entity_id = ?1 AND archived = 0",
        )?;
        let rows = stmt.query_map([entity], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut n = 0;
    for id in ids {
        n += apply_rules(conn, ctx, id)?;
    }
    Ok(n)
}

/// Applies rules to the account a file import fills (after each batch).
pub fn apply_rules_for_import(conn: &Connection, ctx: &Ctx, import_id: i64) -> CoreResult<u32> {
    let account: i64 = conn.query_row(
        "SELECT bank_account_id FROM bank_import WHERE id = ?1",
        [import_id],
        |r| r.get(0),
    )?;
    apply_rules(conn, ctx, account)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{AccountInput, AccountKind, ImportRow, Source, UnitFrom};
    use crate::bills::{BillInput, Kind, Line, Vendor};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER, NOW, STAFF};

    fn code(s: &Sample, c: &str) -> i64 {
        account_code(&s.conn, s.company_a, c).unwrap()
    }

    fn bank_account(s: &Sample) -> i64 {
        bank::save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating".into(),
                institution: "Sample Bank".into(),
                last4: "1234".into(),
                kind: AccountKind::Checking,
                ledger_account_id: code(s, "1000"),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap()
    }

    fn line(s: &Sample, acct: i64, date: &str, cents: i64, desc: &str) -> i64 {
        bank::insert_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            &ImportRow {
                posted_on: date.into(),
                amount_cents: cents,
                description: desc.into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        )
        .unwrap();
        s.conn.last_insert_rowid()
    }

    fn expense(s: &Sample) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense'
                 ORDER BY code LIMIT 1",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn posted_bill(s: &Sample, cents: i64, r: &str) -> i64 {
        let v = bills::save_vendor(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Vendor {
                id: None,
                legal_entity_id: s.company_a,
                name: format!("Vendor {r}"),
                email: None,
                terms_days: 30,
                archived: false,
            },
        )
        .unwrap();
        let b = bills::create(
            &s.conn,
            &ctx(ACCOUNTANT),
            &BillInput {
                legal_entity_id: s.company_a,
                vendor_id: v,
                kind: Kind::Bill,
                vendor_ref: Some(r.into()),
                bill_date: "2026-12-01".into(),
                due_date: None,
                unit_id: s.location_1,
                memo: None,
                file_id: None,
                lines: vec![Line {
                    account_id: expense(s),
                    amount_cents: cents,
                    memo: None,
                }],
            },
        )
        .unwrap();
        bills::submit(&s.conn, &ctx(ACCOUNTANT), b.id).unwrap();
        bills::approve(&s.conn, &ctx(MANAGER), b.id).unwrap();
        b.id
    }

    fn bank_balance(s: &Sample) -> i64 {
        s.conn
            .query_row(
                "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                 JOIN journal j ON j.id = l.journal_id
                 WHERE l.account_id = ?1 AND j.status = 'posted'",
                [code(s, "1000")],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_payment_line_matches_its_bill_and_splits_across_two() {
        let s = sample();
        let acct = bank_account(&s);
        let b1 = posted_bill(&s, 40_000, "A-1");
        let b2 = posted_bill(&s, 10_000, "A-2");
        let l1 = line(&s, acct, "2026-12-05", -40_000, "ACH Vendor A-1");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l1).unwrap();
        assert_eq!(d.suggestions[0].target, Target::Bill(b1));
        assert_eq!(d.open.len(), 2);
        // Staff and managers can't match.
        assert!(match_line(
            &s.conn,
            &ctx(MANAGER),
            l1,
            &[Part {
                target: Target::Bill(b1),
                amount_cents: 40_000
            }]
        )
        .is_err());
        // Parts must add up.
        assert!(match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l1,
            &[Part {
                target: Target::Bill(b1),
                amount_cents: 30_000
            }]
        )
        .is_err());
        match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l1,
            &[Part {
                target: Target::Bill(b1),
                amount_cents: 40_000,
            }],
        )
        .unwrap();
        assert_eq!(
            bills::get(&s.conn, &ctx(ACCOUNTANT), b1).unwrap().status,
            bills::Status::Paid
        );
        assert_eq!(bank_balance(&s), -40_000);
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l1).unwrap();
        assert_eq!(d.line.status, LineStatus::Matched);
        assert_eq!(d.matches[0].label, "Bill from Vendor A-1");
        // A matched line can't match again, and a bill payment isn't undone here.
        assert!(match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l1,
            &[Part {
                target: Target::Bill(b2),
                amount_cents: 40_000
            }]
        )
        .is_err());
        assert!(undo(&s.conn, &ctx(ACCOUNTANT), l1).is_err());

        // One line paying two bills, the second only in part.
        let b3 = posted_bill(&s, 25_000, "A-3");
        let l2 = line(&s, acct, "2026-12-06", -30_000, "Check 1001");
        match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l2,
            &[
                Part {
                    target: Target::Bill(b2),
                    amount_cents: 10_000,
                },
                Part {
                    target: Target::Bill(b3),
                    amount_cents: 20_000,
                },
            ],
        )
        .unwrap();
        let b3 = bills::get(&s.conn, &ctx(ACCOUNTANT), b3).unwrap();
        assert_eq!(b3.balance_cents(), 5_000);
        assert_eq!(matches_of(&s.conn, l2).unwrap().len(), 2);
    }

    #[test]
    fn categorize_exclude_undo_and_journal_links() {
        let s = sample();
        let acct = bank_account(&s);
        let l = line(&s, acct, "2026-12-07", -8_999, "Office supplies");
        assert!(
            categorize(&s.conn, &ctx(ACCOUNTANT), l, code(&s, "1000"), None, "").is_err(),
            "not the bank account itself"
        );
        categorize(&s.conn, &ctx(ACCOUNTANT), l, expense(&s), None, "").unwrap();
        assert_eq!(bank_balance(&s), -8_999);
        undo(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(bank_balance(&s), 0, "the category is reversed");
        assert_eq!(
            detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap().line.status,
            LineStatus::New
        );
        exclude(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert!(exclude(&s.conn, &ctx(STAFF), l).is_err());
        undo(&s.conn, &ctx(ACCOUNTANT), l).unwrap();

        // A payment already recorded on a bill shows as a journal to link.
        let b = posted_bill(&s, 8_999, "S-1");
        bills::record_payment(
            &s.conn,
            &ctx(ACCOUNTANT),
            b,
            "2026-12-06",
            8_999,
            code(&s, "1000"),
        )
        .unwrap();
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        let Target::Journal(j) = d.suggestions[0].target.clone() else {
            panic!("expected a journal suggestion, got {:?}", d.suggestions);
        };
        match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            &[Part {
                target: Target::Journal(j),
                amount_cents: 8_999,
            }],
        )
        .unwrap();
        // Linking posts nothing new.
        assert_eq!(bank_balance(&s), -8_999);
        let l2 = line(&s, acct, "2026-12-07", -8_999, "Office supplies again");
        assert!(
            match_line(
                &s.conn,
                &ctx(ACCOUNTANT),
                l2,
                &[Part {
                    target: Target::Journal(j),
                    amount_cents: 8_999
                }]
            )
            .is_err(),
            "a journal matches one line"
        );
    }

    #[test]
    fn a_rule_files_matching_lines_as_they_arrive() {
        let s = sample();
        let acct = bank_account(&s);
        let rule = Rule {
            id: None,
            legal_entity_id: s.company_a,
            bank_account_id: None,
            contains: "  COMCAST ".into(),
            direction: Direction::Out,
            account_id: expense(&s),
            unit_id: Some(s.location_2),
            archived: false,
            lines_matched: 0,
            approved: false,
            for_difference: false,
        };
        assert!(save_rule(&s.conn, &ctx(MANAGER), &rule).is_err());
        let id = save_rule(&s.conn, &ctx(ACCOUNTANT), &rule).unwrap();
        assert!(save_rule(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Rule {
                contains: "ab".into(),
                ..rule.clone()
            }
        )
        .is_err());
        assert!(save_rule(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Rule {
                account_id: code(&s, "1000"),
                ..rule.clone()
            }
        )
        .is_err());
        let hit = line(&s, acct, "2026-12-08", -12_000, "COMCAST CABLE 8774");
        let refund = line(&s, acct, "2026-12-08", 500, "Comcast refund");
        let other = line(&s, acct, "2026-12-08", -3_000, "Hardware store");
        assert!(
            apply_rules(&s.conn, &ctx(ACCOUNTANT), acct).is_err(),
            "system only"
        );
        assert_eq!(apply_rules(&s.conn, &Ctx::system(NOW), acct).unwrap(), 1);
        let d = detail(&s.conn, &ctx(ACCOUNTANT), hit).unwrap();
        assert_eq!(d.line.status, LineStatus::Categorized);
        assert_eq!(d.matches[0].rule_id, Some(id));
        assert_eq!(
            detail(&s.conn, &ctx(ACCOUNTANT), refund)
                .unwrap()
                .line
                .status,
            LineStatus::New,
            "money in doesn't fit an out rule"
        );
        assert_eq!(
            detail(&s.conn, &ctx(ACCOUNTANT), other)
                .unwrap()
                .line
                .status,
            LineStatus::New
        );
        let r = rules(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap();
        assert_eq!((r[0].contains.as_str(), r[0].lines_matched), ("comcast", 1));
        // The expense landed at the rule's location.
        let unit: i64 = s
            .conn
            .query_row(
                "SELECT l.unit_id FROM bank_match m JOIN journal_line l ON l.journal_id = m.journal_id
                 WHERE m.bank_line_id = ?1 AND l.account_id = ?2",
                (hit, expense(&s)),
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(unit, s.location_2);
        // Running again files nothing twice.
        assert_eq!(apply_rules(&s.conn, &Ctx::system(NOW), acct).unwrap(), 0);
    }

    #[test]
    fn a_card_deposit_matches_its_sales_day_once() {
        let s = sample();
        let acct = bank_account(&s);
        s.conn
            .execute(
                "INSERT INTO pos_day (unit_id, business_day, journal_id, entry_date,
                     expected_deposit_cents, posted_at_ns)
                 VALUES (?1, '2026-12-03', NULL, '2026-12-03', 13960, 0)",
                [s.location_2],
            )
            .unwrap();
        let l = line(&s, acct, "2026-12-05", 13_960, "SQUARE INC DEPOSIT");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        let target = Target::SalesDeposit {
            unit_id: s.location_2,
            day: "2026-12-03".into(),
        };
        assert_eq!(d.suggestions[0].target, target);
        match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            &[Part {
                target: target.clone(),
                amount_cents: 13_960,
            }],
        )
        .unwrap();
        let transit: i64 = s
            .conn
            .query_row(
                "SELECT coalesce(sum(l.credit_cents - l.debit_cents), 0) FROM journal_line l
                 WHERE l.account_id = ?1 AND l.unit_id = ?2",
                (code(&s, "1090"), s.location_2),
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            transit, 13_960,
            "out of deposits in transit at the sales location"
        );
        // The same day can't match a second line.
        let again = line(&s, acct, "2026-12-05", 13_960, "SQUARE INC DEPOSIT 2");
        assert!(detail(&s.conn, &ctx(ACCOUNTANT), again)
            .unwrap()
            .suggestions
            .is_empty());
        assert!(match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            again,
            &[Part {
                target,
                amount_cents: 13_960
            }]
        )
        .is_err());
        // Undo reverses the deposit and frees the day.
        undo(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(
            detail(&s.conn, &ctx(ACCOUNTANT), again)
                .unwrap()
                .suggestions
                .len(),
            1
        );
    }

    #[test]
    fn a_cash_bag_matches_its_deposit_and_can_be_undone() {
        use crate::cash;
        let s = sample();
        let acct = bank_account(&s);
        // 2026-05-11, 10 AM in Chicago.
        let at = |who: &str| Ctx {
            now_ns: 1_778_511_600 * 1_000_000_000,
            ..ctx(who)
        };
        let drawer = cash::save_drawer(
            &s.conn,
            &at(MANAGER),
            &cash::DrawerInput {
                id: None,
                unit_id: s.location_1,
                name: "Front desk".into(),
                float_cents: 20_000,
            },
        )
        .unwrap();
        let close = cash::close(
            &s.conn,
            &at(MANAGER),
            drawer,
            "2026-05-11",
            32_500,
            "Tips left in",
        )
        .unwrap();
        let bag = close.bag.unwrap();
        assert_eq!(bag.amount_cents, 12_500);
        let l = line(&s, acct, "2026-05-12", 12_500, "BRANCH DEPOSIT");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(d.suggestions[0].target, Target::CashBag(bag.id));
        let part = Part {
            target: Target::CashBag(bag.id),
            amount_cents: 12_500,
        };
        match_line(&s.conn, &ctx(ACCOUNTANT), l, std::slice::from_ref(&part)).unwrap();
        let transit = |s: &Sample| -> i64 {
            s.conn
                .query_row(
                    "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                     JOIN journal j ON j.id = l.journal_id
                     WHERE l.account_id = ?1 AND j.status = 'posted'",
                    [code(s, "1090")],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(transit(&s), 0, "the bag left deposits in transit");
        assert!(cash::remind_bags(&s.conn, u64::MAX / 2).unwrap() == 0);
        // A matched bag can't be reopened, or matched twice.
        assert!(cash::reopen(&s.conn, &at(crate::fixture::OWNER), close.id).is_err());
        let again = line(&s, acct, "2026-05-12", 12_500, "BRANCH DEPOSIT 2");
        assert!(match_line(&s.conn, &ctx(ACCOUNTANT), again, &[part]).is_err());
        undo(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(transit(&s), 12_500);
        assert_eq!(
            detail(&s.conn, &ctx(ACCOUNTANT), again)
                .unwrap()
                .suggestions[0]
                .target,
            Target::CashBag(bag.id)
        );
    }

    #[test]
    fn days_count_across_months() {
        assert_eq!(days_between("2026-12-01", "2026-11-24").unwrap(), 7);
        assert_eq!(days_between("2027-01-02", "2026-12-30").unwrap(), 3);
    }

    const OTHER: &str = "accountant-2-principal";

    fn second_accountant(s: &Sample) {
        crate::fixture::give(
            &s.conn,
            crate::fixture::OWNER,
            OTHER,
            crate::access::Role::Accountant,
            s.company_a,
            crate::access::Mode::Operate,
        );
    }

    /// Imports one file line as `who`; returns the line's id.
    fn imported(s: &Sample, who: &str, acct: i64, cents: i64, desc: &str) -> i64 {
        let c = ctx(who);
        let p = bank::start_import(&s.conn, &c, acct, "march.csv", &[cents as u8; 32], 1).unwrap();
        bank::import_batch(
            &s.conn,
            &c,
            p.import_id,
            0,
            &[ImportRow {
                posted_on: "2026-12-05".into(),
                amount_cents: cents,
                description: desc.into(),
                provider_id: None,
                occurrence: 1,
            }],
        )
        .unwrap();
        s.conn
            .query_row(
                "SELECT id FROM bank_line WHERE import_id = ?1",
                [p.import_id],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn whoever_imported_a_file_cannot_file_its_lines() {
        let s = sample();
        second_accountant(&s);
        let acct = bank_account(&s);
        let id = imported(&s, ACCOUNTANT, acct, -900_000, "TRANSFER OUT");
        assert!(matches!(
            categorize(&s.conn, &ctx(ACCOUNTANT), id, expense(&s), None, ""),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            match_line(
                &s.conn,
                &ctx(ACCOUNTANT),
                id,
                &[Part {
                    target: Target::Journal(1),
                    amount_cents: 900_000
                }]
            ),
            Err(CoreError::Denied(_))
        ));
        categorize(&s.conn, &ctx(OTHER), id, expense(&s), None, "").unwrap();
    }

    /// #435: with one accountant, the owner is the second person. Their
    /// organization grant reaches the company's bank inbox; the accountant
    /// still can't file what they imported, and the owner may file their own.
    #[test]
    fn with_one_accountant_the_owner_files_the_imported_lines() {
        let s = sample();
        let acct = bank_account(&s);
        let id = imported(&s, ACCOUNTANT, acct, -900_000, "TRANSFER OUT");
        assert!(matches!(
            categorize(&s.conn, &ctx(ACCOUNTANT), id, expense(&s), None, ""),
            Err(CoreError::Denied(_))
        ));
        let owner = ctx(crate::fixture::OWNER);
        categorize(&s.conn, &owner, id, expense(&s), None, "").unwrap();
        let own = imported(&s, crate::fixture::OWNER, acct, -4_500, "PARKING");
        categorize(&s.conn, &owner, own, expense(&s), None, "").unwrap();
        undo(&s.conn, &owner, own).unwrap();
        assert_eq!(ledger::imbalance_cents(&s.conn).unwrap(), 0);
        // Outside the bank inbox the owner still oversees the books.
        assert!(matches!(
            crate::access::authorize(&s.conn, &owner, cap::LEDGER_POST, s.company_a),
            Err(CoreError::Denied(_))
        ));
        // Staff and managers still can't work the inbox.
        let staff = imported(&s, ACCOUNTANT, acct, -1_200, "COFFEE");
        for who in [crate::fixture::STAFF, crate::fixture::MANAGER] {
            assert!(matches!(
                categorize(&s.conn, &ctx(who), staff, expense(&s), None, ""),
                Err(CoreError::Denied(_))
            ));
        }
    }

    #[test]
    fn rules_file_imported_lines_only_once_someone_else_approves_them() {
        let s = sample();
        second_accountant(&s);
        let acct = bank_account(&s);
        let rule = Rule {
            id: None,
            legal_entity_id: s.company_a,
            bank_account_id: None,
            contains: "comcast".into(),
            direction: Direction::Out,
            account_id: expense(&s),
            unit_id: None,
            archived: false,
            lines_matched: 0,
            for_difference: false,
            approved: true, // ignored
        };
        let rule_id = save_rule(&s.conn, &ctx(ACCOUNTANT), &rule).unwrap();
        assert!(!rules(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap()[0].approved);
        let id = imported(&s, OTHER, acct, -12_000, "COMCAST 123");
        let system = Ctx::system(NOW);
        assert_eq!(
            apply_rules(&s.conn, &system, acct).unwrap(),
            0,
            "not approved yet"
        );
        assert!(matches!(
            approve_rule(&s.conn, &ctx(ACCOUNTANT), rule_id),
            Err(CoreError::Denied(_))
        ));
        approve_rule(&s.conn, &ctx(OTHER), rule_id).unwrap();
        assert_eq!(apply_rules(&s.conn, &system, acct).unwrap(), 1);
        assert_eq!(
            head(&s.conn, id).unwrap().line.status,
            LineStatus::Categorized
        );
        // Changing the rule takes the approval away again.
        save_rule(
            &s.conn,
            &ctx(OTHER),
            &Rule {
                id: Some(rule_id),
                ..rule
            },
        )
        .unwrap();
        assert!(!rules(&s.conn, &ctx(OTHER), s.company_a).unwrap()[0].approved);
    }

    #[test]
    fn a_bank_account_maps_only_to_bank_accounts_and_changes_wait_a_day() {
        let s = sample();
        crate::email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let acct = bank_account(&s);
        let input = |ledger: i64| AccountInput {
            id: Some(acct),
            legal_entity_id: s.company_a,
            name: "Operating".into(),
            institution: "Sample Bank".into(),
            last4: "1234".into(),
            kind: AccountKind::Checking,
            ledger_account_id: ledger,
            first_unit: None,
        };
        // Accounts receivable is not a bank or card account.
        assert!(bank::save_account(&s.conn, &ctx(ACCOUNTANT), &input(code(&s, "1100"))).is_err());
        // A new chart account marked as a bank account can be used, after 24 hours.
        let new = ledger::create_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &ledger::AccountInput {
                legal_entity_id: s.company_a,
                code: "1020".into(),
                name: "Second checking".into(),
                account_type: ledger::AccountType::Asset,
                bank: true,
            },
        )
        .unwrap();
        bank::save_account(&s.conn, &ctx(ACCOUNTANT), &input(new)).unwrap();
        let a = bank::account(&s.conn, acct).unwrap();
        assert_eq!(a.ledger_account_id, code(&s, "1000"), "not yet");
        assert_eq!(
            a.pending_ledger,
            Some((new, NOW + bank::LEDGER_CHANGE_WAIT_NS))
        );
        let emailed: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM email_outbox WHERE to_addr = 'owner@example.com'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(emailed, 1);
        assert_eq!(bank::apply_due_ledger_changes(&s.conn, NOW + 1).unwrap(), 0);
        assert_eq!(
            bank::apply_due_ledger_changes(&s.conn, NOW + bank::LEDGER_CHANGE_WAIT_NS).unwrap(),
            1
        );
        let a = bank::account(&s.conn, acct).unwrap();
        assert_eq!((a.ledger_account_id, a.pending_ledger), (new, None));
        // A waiting change can be cancelled.
        bank::save_account(&s.conn, &ctx(ACCOUNTANT), &input(code(&s, "1000"))).unwrap();
        bank::cancel_ledger_change(&s.conn, &ctx(ACCOUNTANT), acct).unwrap();
        assert_eq!(bank::account(&s.conn, acct).unwrap().pending_ledger, None);
        // Only the owner marks an existing account.
        let ar = code(&s, "1100");
        assert!(ledger::set_bank_flag(&s.conn, &ctx(ACCOUNTANT), ar, true).is_err());
        assert!(
            ledger::set_bank_flag(&s.conn, &ctx(crate::fixture::OWNER), new, false).is_err(),
            "in use"
        );
    }

    // ---- transfers (#296) ----

    fn account_in(s: &Sample, entity: i64, ledger_code: &str, name: &str, unit: i64) -> i64 {
        bank::save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: entity,
                name: name.into(),
                institution: "Sample Bank".into(),
                last4: "9999".into(),
                kind: AccountKind::Checking,
                ledger_account_id: account_code(&s.conn, entity, ledger_code).unwrap(),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: unit,
                }),
            },
        )
        .unwrap()
    }

    fn net(s: &Sample, entity: i64, c: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                 JOIN journal j ON j.id = l.journal_id
                 WHERE l.account_id = ?1 AND j.status = 'posted'",
                [account_code(&s.conn, entity, c).unwrap()],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn status_of(s: &Sample, line: i64) -> LineStatus {
        head(&s.conn, line).unwrap().line.status
    }

    #[test]
    fn a_transfer_between_two_accounts_of_one_company_is_one_journal() {
        let s = sample();
        let op = bank_account(&s);
        let sav = account_in(&s, s.company_a, "1010", "Savings", s.location_1);
        let out = line(&s, sav, "2026-12-12", -200_000, "TRANSFER TO CHK");
        let inn = line(&s, op, "2026-12-13", 200_000, "TRANSFER FROM SAV");
        let far = line(&s, op, "2026-12-30", 200_000, "TRANSFER FROM SAV");
        let c = transfer_candidates(&s.conn, &ctx(ACCOUNTANT), out).unwrap();
        assert_eq!(
            c.iter().map(|x| x.line.id).collect::<Vec<_>>(),
            vec![inn],
            "6+ days away is left out"
        );
        let js = match_transfer(&s.conn, &ctx(ACCOUNTANT), inn, out).unwrap();
        assert_eq!(js.len(), 1);
        assert_eq!(net(&s, s.company_a, "1000"), 200_000);
        assert_eq!(net(&s, s.company_a, "1010"), -200_000);
        assert_eq!(
            (status_of(&s, out), status_of(&s, inn)),
            (LineStatus::Matched, LineStatus::Matched)
        );
        assert!(
            match_transfer(&s.conn, &ctx(ACCOUNTANT), out, far).is_err(),
            "already matched"
        );
        // Undo from either side puts both back.
        undo(&s.conn, &ctx(ACCOUNTANT), inn).unwrap();
        assert_eq!(
            (status_of(&s, out), status_of(&s, inn)),
            (LineStatus::New, LineStatus::New)
        );
        assert_eq!(net(&s, s.company_a, "1000"), 0);
        assert_eq!(ledger::imbalance_cents(&s.conn).unwrap(), 0);
    }

    #[test]
    fn a_transfer_between_companies_posts_due_from_and_due_to() {
        use crate::access::{Mode, Role};
        let s = sample();
        crate::fixture::give(
            &s.conn,
            crate::fixture::ADMIN,
            ACCOUNTANT,
            Role::Accountant,
            s.company_b,
            Mode::Operate,
        );
        let a = bank_account(&s);
        let b = account_in(&s, s.company_b, "1000", "B operating", s.location_3);
        let out = line(&s, a, "2026-12-10", -500_000, "ONLINE TRANSFER");
        let inn = line(&s, b, "2026-12-11", 500_000, "TRANSFER IN");
        let c = transfer_candidates(&s.conn, &ctx(ACCOUNTANT), inn).unwrap();
        assert_eq!(c[0].legal_entity_id, s.company_a);
        let js = match_transfer(&s.conn, &ctx(ACCOUNTANT), out, inn).unwrap();
        assert_eq!(js.len(), 2);
        assert_eq!(ledger::partner_of(&s.conn, js[0]).unwrap(), Some(js[1]));
        assert_eq!(net(&s, s.company_a, "1400"), 500_000);
        assert_eq!(net(&s, s.company_b, "2450"), -500_000);
        undo(&s.conn, &ctx(ACCOUNTANT), out).unwrap();
        assert_eq!(net(&s, s.company_a, "1400"), 0);
        assert_eq!(net(&s, s.company_b, "2450"), 0);
        assert_eq!(status_of(&s, inn), LineStatus::New);
    }

    #[test]
    fn a_transfer_needs_rights_in_both_companies_and_matching_amounts() {
        let s = sample();
        let a = bank_account(&s);
        let sav = account_in(&s, s.company_a, "1010", "Savings", s.location_1);
        let x = line(&s, a, "2026-12-10", -500_000, "OUT");
        let y = line(&s, sav, "2026-12-10", 400_000, "IN");
        assert!(match_transfer(&s.conn, &ctx(ACCOUNTANT), x, y).is_err());
        let z = line(&s, a, "2026-12-10", 500_000, "IN SAME ACCOUNT");
        assert!(match_transfer(&s.conn, &ctx(ACCOUNTANT), x, z).is_err());
        // Company B's account: the accountant has no rights there.
        let s2 = sample();
        let a2 = bank_account(&s2);
        crate::fixture::give(
            &s2.conn,
            crate::fixture::ADMIN,
            crate::fixture::CONTROLLER,
            crate::access::Role::Accountant,
            s2.company_b,
            crate::access::Mode::Operate,
        );
        let b2 = bank::save_account(
            &s2.conn,
            &ctx(crate::fixture::CONTROLLER),
            &AccountInput {
                id: None,
                legal_entity_id: s2.company_b,
                name: "B".into(),
                institution: "Bank".into(),
                last4: "1111".into(),
                kind: AccountKind::Checking,
                ledger_account_id: account_code(&s2.conn, s2.company_b, "1000").unwrap(),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s2.location_3,
                }),
            },
        )
        .unwrap();
        let o = line(&s2, a2, "2026-12-10", -1_000, "OUT");
        let i = bank::insert_line(
            &s2.conn,
            &ctx(crate::fixture::CONTROLLER),
            b2,
            &ImportRow {
                posted_on: "2026-12-10".into(),
                amount_cents: 1_000,
                description: "IN".into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        )
        .map(|_| s2.conn.last_insert_rowid())
        .unwrap();
        assert!(transfer_candidates(&s2.conn, &ctx(ACCOUNTANT), o)
            .unwrap()
            .is_empty());
        let e = match_transfer(&s2.conn, &ctx(ACCOUNTANT), o, i).unwrap_err();
        assert!(matches!(e, CoreError::Denied(_)), "{e:?}");
    }

    #[test]
    fn a_one_sided_transfer_waits_in_transit() {
        let s = sample();
        let a = bank_account(&s);
        let l = line(&s, a, "2026-12-13", -120_000, "TRANSFER TO CHK 5512");
        file_in_transit(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(net(&s, s.company_a, "1095"), 120_000);
        // The other side arrives 10 days later: it is suggested and clears 1095.
        let other = account_in(&s, s.company_a, "1010", "Payroll checking", s.location_1);
        let inn = line(&s, other, "2026-12-23", 120_000, "TRANSFER FROM OP");
        let c = transfer_candidates(&s.conn, &ctx(ACCOUNTANT), inn).unwrap();
        assert_eq!((c.len(), c[0].line.id, c[0].in_transit), (1, l, true));
        match_transfer(&s.conn, &ctx(ACCOUNTANT), inn, l).unwrap();
        assert_eq!(net(&s, s.company_a, "1095"), 0);
        assert_eq!(status_of(&s, inn), LineStatus::Categorized);
        // It isn't offered again, and undoing puts both lines back.
        let again = line(&s, other, "2026-12-24", 120_000, "TRANSFER FROM OP 2");
        assert!(transfer_candidates(&s.conn, &ctx(ACCOUNTANT), again)
            .unwrap()
            .is_empty());
        undo(&s.conn, &ctx(ACCOUNTANT), inn).unwrap();
        assert_eq!(
            (status_of(&s, l), status_of(&s, inn)),
            (LineStatus::New, LineStatus::New)
        );
        assert_eq!(net(&s, s.company_a, "1095"), 0);
    }

    fn pos_day(s: &Sample, unit: i64, day: &str, cents: i64) {
        s.conn
            .execute(
                "INSERT INTO pos_day (unit_id, business_day, journal_id, entry_date,
                     expected_deposit_cents, posted_at_ns)
                 VALUES (?1, ?2, NULL, ?2, ?3, 0)",
                rusqlite::params![unit, day, cents],
            )
            .unwrap();
    }

    fn net_at(s: &Sample, c: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                 JOIN journal j ON j.id = l.journal_id
                 WHERE l.account_id = ?1 AND j.status = 'posted'",
                [code(s, c)],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_card_deposit_short_by_a_square_fee_is_a_close_match_and_the_fee_is_booked() {
        let s = sample();
        let acct = bank_account(&s);
        pos_day(&s, s.location_2, "2026-12-03", 200_500);
        let l = line(&s, acct, "2026-12-05", 194_655, "SQUARE INC DEPOSIT");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert!(d.suggestions.is_empty(), "not exact");
        assert_eq!(d.close.len(), 1);
        let c = &d.close[0];
        assert_eq!(c.difference_cents, 5_845);
        assert_eq!(c.processor.as_deref(), Some("Square"));
        assert_eq!(
            c.account_id,
            Some(code(&s, "5200")),
            "card processing fees prefilled"
        );
        let before = bank_balance(&s);
        match_line_with(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            &c.parts,
            Some(&Difference {
                account_id: c.account_id.unwrap(),
                unit_id: None,
                cents: c.difference_cents,
            }),
        )
        .unwrap();
        assert_eq!(
            bank_balance(&s) - before,
            194_655,
            "the bank moves by the line"
        );
        assert_eq!(net_at(&s, "5200"), 5_845, "the fee is an expense");
        assert_eq!(net_at(&s, "1090"), -200_500, "the whole day leaves transit");
        // Undo reverses both.
        undo(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(bank_balance(&s), before);
        assert_eq!(net_at(&s, "5200"), 0);
    }

    #[test]
    fn a_difference_must_fit_the_close_range_and_the_line() {
        let s = sample();
        let acct = bank_account(&s);
        let bill = posted_bill(&s, 40_000, "R1");
        // $412 against a $400 bill: $12 is within 5% ($20).
        let l = line(&s, acct, "2026-12-05", -41_200, "WIRE OUT ACME");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(d.close[0].difference_cents, 1_200);
        assert_eq!(
            d.close[0].account_id,
            Some(code(&s, "6700")),
            "bank fees for a wire"
        );
        let part = Part {
            target: Target::Bill(bill),
            amount_cents: 40_000,
        };
        let wrong = Difference {
            account_id: code(&s, "6700"),
            unit_id: None,
            cents: 1_100,
        };
        assert!(match_line_with(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            std::slice::from_ref(&part),
            Some(&wrong)
        )
        .is_err());
        assert!(match_line(&s.conn, &ctx(ACCOUNTANT), l, std::slice::from_ref(&part)).is_err());
        match_line_with(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            &[part],
            Some(&Difference {
                cents: 1_200,
                ..wrong
            }),
        )
        .unwrap();
        assert_eq!(net_at(&s, "6700"), 1_200);
        // Out of range: $40 on $400 is over 5%.
        let far = posted_bill(&s, 40_000, "R2");
        let l2 = line(&s, acct, "2026-12-05", -44_000, "ACME");
        assert!(detail(&s.conn, &ctx(ACCOUNTANT), l2)
            .unwrap()
            .close
            .is_empty());
        assert!(match_line_with(
            &s.conn,
            &ctx(ACCOUNTANT),
            l2,
            &[Part {
                target: Target::Bill(far),
                amount_cents: 40_000
            }],
            Some(&Difference {
                account_id: code(&s, "6700"),
                unit_id: None,
                cents: 4_000
            }),
        )
        .is_err());
        assert_eq!(close_range(1_000_000), 10_000, "never more than $100");
    }

    #[test]
    fn neighbouring_card_days_at_one_place_add_up_to_one_deposit() {
        let s = sample();
        let acct = bank_account(&s);
        pos_day(&s, s.location_2, "2026-12-12", 100_000);
        pos_day(&s, s.location_2, "2026-12-13", 120_007);
        pos_day(&s, s.location_2, "2026-12-14", 121_200);
        // Another place's day is never combined.
        pos_day(&s, s.location_1, "2026-12-13", 1);
        let l = line(&s, acct, "2026-12-15", 341_207, "SQUARE INC DEPOSIT");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        let run = d
            .close
            .iter()
            .find(|c| c.parts.len() == 3)
            .expect("three days offered");
        assert_eq!(run.difference_cents, 0);
        match_line(&s.conn, &ctx(ACCOUNTANT), l, &run.parts).unwrap();
        assert_eq!(net_at(&s, "1090"), -341_207, "each day leaves transit once");
        let days: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM bank_match WHERE bank_line_id = ?1 AND kind = 'sales_deposit'",
                [l],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(days, 3);
        // The days are taken: a second deposit can't use them.
        let again = line(&s, acct, "2026-12-15", 341_207, "SQUARE INC DEPOSIT 2");
        assert!(detail(&s.conn, &ctx(ACCOUNTANT), again)
            .unwrap()
            .close
            .is_empty());
    }

    #[test]
    fn do_this_next_time_saves_a_difference_rule_that_waits_and_never_files_lines() {
        let s = sample();
        let acct = bank_account(&s);
        let rule = Rule {
            id: None,
            legal_entity_id: s.company_a,
            bank_account_id: None,
            contains: "acme pay".into(),
            direction: Direction::Any,
            account_id: expense(&s),
            unit_id: None,
            archived: false,
            lines_matched: 0,
            approved: false,
            for_difference: true,
        };
        let id = save_rule(&s.conn, &ctx(ACCOUNTANT), &rule).unwrap();
        let r = rules(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap();
        assert!(r[0].for_difference && !r[0].approved, "waits for approval");
        let l = line(&s, acct, "2026-12-08", -12_000, "ACME PAY 123");
        assert_eq!(
            apply_rules(&s.conn, &Ctx::system(NOW), acct).unwrap(),
            0,
            "never files"
        );
        let bill = posted_bill(&s, 11_800, "AP");
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(d.close[0].rule_id, None, "not used before approval");
        second_accountant(&s);
        approve_rule(&s.conn, &ctx(MANAGER), id).ok();
        s.conn
            .execute(
                "UPDATE bank_rule SET approved_by = 'someone' WHERE id = ?1",
                [id],
            )
            .unwrap();
        let d = detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(d.close[0].rule_id, Some(id));
        assert_eq!(d.close[0].account_id, Some(expense(&s)));
        let _ = bill;
    }
}
