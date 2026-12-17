//! Monthly bank reconciliation (#89; design doc "Bank review" step 4, module 9).
//!
//! An accountant (`bank.operate`) reconciles a bank account for a month against
//! the bank statement: every line dated in the month is matched, filed or
//! excluded, and the books' balance of the account's ledger account at the end
//! of the month equals the statement's ending balance. The statement itself (a
//! PDF or photo from the files module) is attached. A second person with
//! `period.signoff` (the finance controller or the owner) signs it off, never the
//! preparer. From then on the month's lines are locked: nothing in it can be
//! matched, undone or added.

use crate::access::{self, cap};
use crate::{audit, bank, files, ledger, period, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Month {
    pub bank_account_id: i64,
    /// YYYYMM.
    pub period: u32,
    /// The books' balance of the bank's ledger account at the month's end.
    pub book_end_cents: i64,
    /// Lines dated in the month still to review.
    pub lines_to_review: u32,
    /// Book entries not on the statement yet: neither cleared by a bank line
    /// nor ticked (#641). The books' cleared balance is `book_end_cents` less this.
    pub outstanding_cents: i64,
    pub statement_end_cents: Option<i64>,
    pub statement_file_id: Option<i64>,
    pub prepared_by: Option<String>,
    pub signed_off_by: Option<String>,
}

impl Month {
    pub fn signed_off(&self) -> bool {
        self.signed_off_by.is_some()
    }
    /// The books for cleared items only: what the statement should say.
    pub fn cleared_cents(&self) -> i64 {
        self.book_end_cents - self.outstanding_cents
    }
}

/// Days before a month an entry not yet on a statement is still listed.
const OUTSTANDING_DAYS: i64 = 120;
const MAX_ITEMS: i64 = 500;
/// A statement line within 10% (at most $1,000) of an entry not on the
/// statement is shown as "one amount differs" rather than "not in the books".
const REASON_MAX_CENTS: i64 = 100_000;

/// A book entry on the bank account, for the tick list (#641, board 125).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub journal_id: i64,
    pub date: String,
    pub label: String,
    /// Moves the bank account by this much (positive: money in).
    pub amount_cents: i64,
    /// A bank line dated by the month's end is matched to it: it ticks itself.
    pub by_line: bool,
    /// Someone ticked it as on the statement.
    pub ticked: bool,
    /// A paper check from the register.
    pub check_number: Option<i64>,
}

impl Item {
    pub fn cleared(&self) -> bool {
        self.by_line || self.ticked
    }
}

/// Why the difference isn't $0.00, found from the bank lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A line on the statement (the feed or the imported file) isn't in the books yet.
    NotInBooks {
        line_id: i64,
        date: String,
        description: String,
        amount_cents: i64,
    },
    /// A statement line and a book entry are close but not equal.
    AmountDiffers {
        line_id: i64,
        journal_id: i64,
        date: String,
        line_cents: i64,
        book_cents: i64,
    },
}

/// An entry in a signed-off month posted after its sign-off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub journal_id: i64,
    pub date: String,
    pub label: String,
    pub amount_cents: i64,
    pub who: String,
    pub at_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workbench {
    pub month: Month,
    pub items: Vec<Item>,
    pub reasons: Vec<Reason>,
    /// The month before, when it was signed off.
    pub previous: Option<u32>,
    pub changes: Vec<Change>,
}

fn prev_period(p: u32) -> u32 {
    if p % 100 == 1 {
        (p / 100 - 1) * 100 + 12
    } else {
        p - 1
    }
}

/// Book entries on the bank's ledger account up to the month's end that a
/// statement could show: this month's, and older ones not yet cleared.
/// Opening balances are the starting statement, so they are left out.
fn items(
    conn: &Connection,
    bank_account_id: i64,
    ledger_account: i64,
    p: u32,
) -> CoreResult<Vec<Item>> {
    let (first, last) = bounds(p);
    let since = crate::invoices::add_days(&first, -OUTSTANDING_DAYS)?;
    let mut stmt = conn.prepare_cached(
        "SELECT j.id, j.entry_date, j.memo, sum(l.debit_cents - l.credit_cents),
                EXISTS (SELECT 1 FROM bank_match m JOIN bank_line b ON b.id = m.bank_line_id
                        WHERE (m.journal_id = j.id OR (m.kind = 'journal' AND m.ref_id = j.id))
                          AND b.bank_account_id = ?2 AND b.posted_on <= ?4),
                EXISTS (SELECT 1 FROM bank_reconcile_tick t
                        WHERE t.bank_account_id = ?2 AND t.journal_id = j.id AND t.period <= ?5),
                (SELECT c.number FROM bank_check c WHERE c.journal_id = j.id)
         FROM journal_line l JOIN journal j ON j.id = l.journal_id
         WHERE l.account_id = ?1 AND j.status = 'posted' AND j.source != 'opening'
           AND j.entry_date BETWEEN ?3 AND ?4
           -- Money in the account before its bank history starts (an owner's
           -- opening contribution, say) cleared before any statement here.
           AND j.entry_date >= coalesce((SELECT min(b.posted_on) FROM bank_line b
                                         WHERE b.bank_account_id = ?2), '')
         GROUP BY j.id HAVING sum(l.debit_cents - l.credit_cents) != 0
         ORDER BY j.entry_date, j.id LIMIT ?6",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![ledger_account, bank_account_id, since, last, p, MAX_ITEMS],
        |r| {
            Ok(Item {
                journal_id: r.get(0)?,
                date: r.get(1)?,
                label: r.get(2)?,
                amount_cents: r.get(3)?,
                by_line: r.get(4)?,
                ticked: r.get(5)?,
                check_number: r.get(6)?,
            })
        },
    )?;
    let all: Vec<Item> = rows.collect::<Result<_, _>>()?;
    // Older entries already cleared belong to earlier months.
    Ok(all
        .into_iter()
        .filter(|i| i.date >= first || !i.cleared())
        .collect())
}

/// The reconcile screen for a month (`bank.read`): the tick list, the reasons
/// it's off, and what changed in the month before since its sign-off.
pub fn workbench(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    month: &str,
) -> CoreResult<Workbench> {
    let a = bank::account(conn, bank_account_id)?;
    access::authorize(conn, ctx, cap::BANK_READ, a.legal_entity_id)?;
    let p = parse_month(month)?;
    let m = compute(conn, bank_account_id, p)?;
    let list = items(conn, bank_account_id, a.ledger_account_id, p)?;
    let (first, last) = bounds(p);
    let new_lines: Vec<(i64, String, String, i64)> = conn
        .prepare_cached(
            "SELECT id, posted_on, description, amount_cents FROM bank_line
             WHERE bank_account_id = ?1 AND status = 'new' AND posted_on BETWEEN ?2 AND ?3
             ORDER BY posted_on, id LIMIT 50",
        )?
        .query_map((bank_account_id, &first, &last), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut reasons = Vec::new();
    for (line_id, date, description, cents) in new_lines {
        let close = list.iter().find(|i| {
            !i.cleared()
                && i.amount_cents != cents
                && i.amount_cents.signum() == cents.signum()
                && (i.amount_cents - cents).abs()
                    <= (i.amount_cents.abs() / 10).min(REASON_MAX_CENTS)
        });
        reasons.push(match close {
            Some(i) => Reason::AmountDiffers {
                line_id,
                journal_id: i.journal_id,
                date,
                line_cents: cents,
                book_cents: i.amount_cents,
            },
            None => Reason::NotInBooks {
                line_id,
                date,
                description,
                amount_cents: cents,
            },
        });
    }
    let prev = prev_period(p);
    let signed: Option<i64> = conn
        .query_row(
            "SELECT signed_off_at_ns FROM bank_reconciliation
             WHERE bank_account_id = ?1 AND period = ?2 AND signed_off_at_ns IS NOT NULL",
            (bank_account_id, prev),
            |r| r.get(0),
        )
        .optional()?;
    let mut changes = Vec::new();
    if let Some(at) = signed {
        let (pf, pl) = bounds(prev);
        let rows: Vec<(i64, String, String, i64, String, i64)> = conn
            .prepare_cached(
                "SELECT j.id, j.entry_date, j.memo, sum(l.debit_cents - l.credit_cents),
                        j.created_by, j.posted_at_ns
                 FROM journal_line l JOIN journal j ON j.id = l.journal_id
                 WHERE l.account_id = ?1 AND j.status = 'posted'
                   AND j.entry_date BETWEEN ?2 AND ?3 AND j.posted_at_ns > ?4
                 GROUP BY j.id ORDER BY j.posted_at_ns LIMIT 50",
            )?
            .query_map(rusqlite::params![a.ledger_account_id, pf, pl, at], |r| {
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
        for (journal_id, date, label, amount_cents, by, at_ns) in rows {
            changes.push(Change {
                journal_id,
                date,
                label,
                amount_cents,
                who: crate::handover::name_of(conn, &by)?,
                at_ns: at_ns as u64,
            });
        }
    }
    Ok(Workbench {
        month: m,
        items: list,
        reasons,
        previous: signed.map(|_| prev),
        changes,
    })
}

/// Ticks a book entry as on the month's statement, or unticks it
/// (`bank.operate`). Refused once the month is signed off. Audited.
pub fn tick(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    month: &str,
    journal_id: i64,
    on: bool,
) -> CoreResult<Workbench> {
    let a = bank::account(conn, bank_account_id)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, a.legal_entity_id)?;
    let p = parse_month(month)?;
    if compute(conn, bank_account_id, p)?.signed_off() {
        return Err(CoreError::Invalid(format!(
            "{} is already signed off",
            period::label(p)
        )));
    }
    let known = items(conn, bank_account_id, a.ledger_account_id, p)?
        .into_iter()
        .find(|i| i.journal_id == journal_id)
        .ok_or_else(|| CoreError::NotFound(format!("entry {journal_id} on this account")))?;
    if known.by_line {
        return Err(CoreError::Invalid(
            "that entry is matched to a bank line; it ticks itself".into(),
        ));
    }
    if on {
        conn.execute(
            "INSERT OR IGNORE INTO bank_reconcile_tick (bank_account_id, period, journal_id, ticked_by, ticked_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![bank_account_id, p, journal_id, &ctx.actor, ctx.now_ns as i64],
        )?;
    } else {
        conn.execute(
            "DELETE FROM bank_reconcile_tick WHERE bank_account_id = ?1 AND period = ?2 AND journal_id = ?3",
            rusqlite::params![bank_account_id, p, journal_id],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if on {
            "bank.reconcile.tick"
        } else {
            "bank.reconcile.untick"
        })
        .node(a.legal_entity_id)
        .record(&format!("bank_account:{bank_account_id}:{p}"))
        .after(format!("journal={journal_id}").as_bytes()),
    )?;
    workbench(conn, ctx, bank_account_id, month)
}

fn bounds(p: u32) -> (String, String) {
    let (y, m) = (p / 100, p % 100);
    (format!("{y:04}-{m:02}-01"), format!("{y:04}-{m:02}-31"))
}

fn parse_month(month: &str) -> CoreResult<u32> {
    ledger::period_of(&format!("{month}-01"))
        .map_err(|_| CoreError::Invalid(format!("months are YYYY-MM, got {month}")))
}

/// True when the line's month is signed off for its bank account.
pub fn locked(conn: &Connection, bank_account_id: i64, date: &str) -> CoreResult<bool> {
    let p = ledger::period_of(date)?;
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM bank_reconciliation
                       WHERE bank_account_id = ?1 AND period = ?2 AND signed_off_by IS NOT NULL)",
        (bank_account_id, p),
        |r| r.get(0),
    )?)
}

/// Refuses a change to a line in a signed-off month.
pub fn require_unlocked(conn: &Connection, bank_account_id: i64, date: &str) -> CoreResult<()> {
    if locked(conn, bank_account_id, date)? {
        return Err(CoreError::Invalid(format!(
            "{} is reconciled for this account; its lines can't change",
            period::label(ledger::period_of(date)?)
        )));
    }
    Ok(())
}

fn compute(conn: &Connection, bank_account_id: i64, p: u32) -> CoreResult<Month> {
    let a = bank::account(conn, bank_account_id)?;
    let (first, last) = bounds(p);
    let book: i64 = conn.query_row(
        "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0)
         FROM journal_line l JOIN journal j ON j.id = l.journal_id
         WHERE l.account_id = ?1 AND j.status = 'posted' AND j.entry_date <= ?2",
        (a.ledger_account_id, &last),
        |r| r.get(0),
    )?;
    let to_review: i64 = conn.query_row(
        "SELECT count(*) FROM bank_line WHERE bank_account_id = ?1 AND status = 'new'
           AND posted_on BETWEEN ?2 AND ?3",
        (bank_account_id, &first, &last),
        |r| r.get(0),
    )?;
    let saved: Option<(i64, Option<i64>, String, Option<String>)> = conn
        .query_row(
            "SELECT statement_end_cents, statement_file_id, prepared_by, signed_off_by
             FROM bank_reconciliation WHERE bank_account_id = ?1 AND period = ?2",
            (bank_account_id, p),
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let outstanding = items(conn, bank_account_id, a.ledger_account_id, p)?
        .iter()
        .filter(|i| !i.cleared())
        .map(|i| i.amount_cents)
        .sum();
    Ok(Month {
        bank_account_id,
        period: p,
        book_end_cents: book,
        lines_to_review: to_review as u32,
        outstanding_cents: outstanding,
        statement_end_cents: saved.as_ref().map(|s| s.0),
        statement_file_id: saved.as_ref().and_then(|s| s.1),
        prepared_by: saved.as_ref().map(|s| s.2.clone()),
        signed_off_by: saved.and_then(|s| s.3),
    })
}

/// A month's state (`bank.read`), whether or not it was prepared.
pub fn month(conn: &Connection, ctx: &Ctx, bank_account_id: i64, month: &str) -> CoreResult<Month> {
    let a = bank::account(conn, bank_account_id)?;
    access::authorize(conn, ctx, cap::BANK_READ, a.legal_entity_id)?;
    compute(conn, bank_account_id, parse_month(month)?)
}

/// Prepares (or re-prepares) a month: every line in it reviewed and the books
/// at the statement's ending balance. The statement file is one the preparer can
/// read. Refused once signed off.
pub fn prepare(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    month: &str,
    statement_end_cents: i64,
    statement_file_id: Option<i64>,
) -> CoreResult<Month> {
    let a = bank::account(conn, bank_account_id)?;
    access::authorize(conn, ctx, cap::BANK_OPERATE, a.legal_entity_id)?;
    let p = parse_month(month)?;
    let m = compute(conn, bank_account_id, p)?;
    if m.signed_off() {
        return Err(CoreError::Invalid(format!(
            "{} is already signed off",
            period::label(p)
        )));
    }
    if m.lines_to_review > 0 {
        return Err(CoreError::Invalid(format!(
            "{} line{} in {} still to review",
            m.lines_to_review,
            if m.lines_to_review == 1 { "" } else { "s" },
            period::label(p)
        )));
    }
    if m.cleared_cents() != statement_end_cents {
        return Err(CoreError::Invalid(format!(
            "the books show {} cleared at the end of {}, the statement {}: a difference of {}",
            crate::invoices::money(m.cleared_cents()),
            period::label(p),
            crate::invoices::money(statement_end_cents),
            crate::invoices::money(statement_end_cents - m.cleared_cents())
        )));
    }
    if let Some(f) = statement_file_id {
        let rec = files::get(conn, f)?;
        if !files::may_read(conn, ctx, &rec)? {
            return Err(CoreError::NotFound(format!("file {f}")));
        }
    }
    conn.execute(
        "INSERT INTO bank_reconciliation (bank_account_id, period, statement_end_cents,
             statement_file_id, prepared_by, prepared_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (bank_account_id, period) DO UPDATE SET statement_end_cents = ?3,
             statement_file_id = ?4, prepared_by = ?5, prepared_at_ns = ?6",
        rusqlite::params![
            bank_account_id,
            p,
            statement_end_cents,
            statement_file_id,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.reconcile.prepare")
            .node(a.legal_entity_id)
            .record(&format!("bank_account:{bank_account_id}:{p}"))
            .after(statement_end_cents.to_string().as_bytes()),
    )?;
    compute(conn, bank_account_id, p)
}

/// Signs off a prepared month (`period.signoff`, not the preparer). Checks again
/// that nothing changed since it was prepared.
pub fn sign_off(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    month: &str,
) -> CoreResult<Month> {
    let a = bank::account(conn, bank_account_id)?;
    access::authorize(conn, ctx, cap::PERIOD_SIGNOFF, a.legal_entity_id)?;
    let p = parse_month(month)?;
    let m = compute(conn, bank_account_id, p)?;
    let Some(prepared_by) = &m.prepared_by else {
        return Err(CoreError::Invalid(format!(
            "{} isn't prepared yet",
            period::label(p)
        )));
    };
    if m.signed_off() {
        return Ok(m);
    }
    if *prepared_by == ctx.actor
        && !crate::self_approval::allow_own(
            conn,
            ctx,
            a.legal_entity_id,
            crate::self_approval::What::Reconciliation,
            &format!("bank_account:{bank_account_id}:{p}"),
        )?
    {
        return Err(CoreError::Denied(
            "someone other than the preparer signs off a reconciliation".into(),
        ));
    }
    if m.lines_to_review > 0 || Some(m.cleared_cents()) != m.statement_end_cents {
        return Err(CoreError::Invalid(
            "the month changed since it was prepared; prepare it again".into(),
        ));
    }
    conn.execute(
        "UPDATE bank_reconciliation SET signed_off_by = ?3, signed_off_at_ns = ?4
         WHERE bank_account_id = ?1 AND period = ?2",
        rusqlite::params![bank_account_id, p, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.reconcile.signoff")
            .node(a.legal_entity_id)
            .record(&format!("bank_account:{bank_account_id}:{p}")),
    )?;
    compute(conn, bank_account_id, p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{AccountInput, AccountKind, ImportRow, Source, UnitFrom};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, CONTROLLER, MANAGER};
    use crate::matching;

    fn setup(s: &Sample) -> (i64, i64) {
        let cash: i64 = s
            .conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '1000'",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        let acct = bank::save_account(
            &s.conn,
            &ctx(ACCOUNTANT),
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating".into(),
                institution: "Sample Bank".into(),
                last4: "1234".into(),
                kind: AccountKind::Checking,
                ledger_account_id: cash,
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap();
        bank::insert_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            &ImportRow {
                posted_on: "2026-11-20".into(),
                amount_cents: -5_000,
                description: "Supplies".into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        )
        .unwrap();
        (acct, s.conn.last_insert_rowid())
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

    #[test]
    fn a_reconciled_month_is_signed_off_by_someone_else_and_then_locked() {
        let s = sample();
        let (acct, line) = setup(&s);
        // A line still to review blocks it.
        let err = prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).unwrap_err();
        assert!(err.to_string().contains("1 line in"), "{err}");
        matching::categorize(&s.conn, &ctx(ACCOUNTANT), line, expense(&s), None, "").unwrap();
        // A statement that doesn't agree shows the difference.
        let err = prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -4_000, None).unwrap_err();
        assert!(err.to_string().contains("difference of $10.00"), "{err}");
        assert!(prepare(&s.conn, &ctx(MANAGER), acct, "2026-11", -5_000, None).is_err());
        let m = prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).unwrap();
        assert_eq!(m.prepared_by.as_deref(), Some(ACCOUNTANT));
        assert!(!locked(&s.conn, acct, "2026-11-20").unwrap());
        // Maker-checker: the preparer can't sign off; the controller can.
        assert!(matches!(
            sign_off(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11"),
            Err(CoreError::Denied(_))
        ));
        assert!(sign_off(&s.conn, &ctx(MANAGER), acct, "2026-11").is_err());
        let m = sign_off(&s.conn, &ctx(CONTROLLER), acct, "2026-11").unwrap();
        assert!(m.signed_off());
        // A line in the reconciled month can't change, and no line joins it.
        let err = matching::undo(&s.conn, &ctx(ACCOUNTANT), line).unwrap_err();
        assert!(err.to_string().contains("reconciled"), "{err}");
        let added = bank::insert_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            &ImportRow {
                posted_on: "2026-11-25".into(),
                amount_cents: -1_000,
                description: "Late line".into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        );
        assert!(added.is_err());
        assert!(prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).is_err());
        // December is still open.
        assert_eq!(
            month(&s.conn, &ctx(CONTROLLER), acct, "2026-12")
                .unwrap()
                .lines_to_review,
            0
        );
    }

    /// A hand journal moving the bank account (a check written, a cash bag).
    fn hand(s: &Sample, date: &str, cents: i64, memo: &str) -> i64 {
        let cash = matching::account_code(&s.conn, s.company_a, "1000").unwrap();
        let l = |acct: i64, d: i64, c: i64| ledger::LineInput {
            account_id: acct,
            unit_id: s.location_1,
            debit_cents: d,
            credit_cents: c,
            memo: memo.into(),
            business_line_id: None,
            program_id: None,
        };
        let (bank_d, bank_c) = if cents > 0 { (cents, 0) } else { (0, -cents) };
        ledger::post_subledger_journal(
            &s.conn,
            &ctx(ACCOUNTANT),
            &ledger::JournalInput {
                legal_entity_id: s.company_a,
                entry_date: date.into(),
                memo: memo.into(),
                lines: vec![l(cash, bank_d, bank_c), l(expense(s), bank_c, bank_d)],
                submit: true,
            },
            "manual",
        )
        .unwrap()
    }

    #[test]
    fn ticking_counts_the_difference_down_and_sign_off_needs_zero() {
        let s = sample();
        let (acct, line) = setup(&s);
        matching::categorize(&s.conn, &ctx(ACCOUNTANT), line, expense(&s), None, "").unwrap();
        let check = hand(&s, "2026-11-30", -38_000, "Check 1191 Sparkle Cleaning");
        let w = workbench(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11").unwrap();
        assert_eq!(w.items.len(), 2);
        assert!(
            w.items.iter().any(|i| i.by_line),
            "the categorized line ticks itself"
        );
        let c = w.items.iter().find(|i| i.journal_id == check).unwrap();
        assert!(!c.cleared());
        assert_eq!(w.month.outstanding_cents, -38_000);
        assert_eq!(
            w.month.cleared_cents(),
            -5_000,
            "the statement shows only the line"
        );
        // The statement agrees without the check: prepare works with it left out.
        prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).unwrap();
        // Ticking it says the statement has it too; the difference moves.
        let w = tick(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", check, true).unwrap();
        assert_eq!(w.month.cleared_cents(), -43_000);
        assert!(prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).is_err());
        assert!(
            tick(&s.conn, &ctx(MANAGER), acct, "2026-11", check, false).is_err(),
            "operators only"
        );
        tick(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", check, false).unwrap();
        prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).unwrap();
        sign_off(&s.conn, &ctx(CONTROLLER), acct, "2026-11").unwrap();
        assert!(
            tick(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", check, true).is_err(),
            "signed off"
        );
        // The check is still outstanding in December, and clears when ticked there.
        let d = workbench(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12").unwrap();
        assert!(d
            .items
            .iter()
            .any(|i| i.journal_id == check && !i.cleared()));
        let d = tick(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12", check, true).unwrap();
        assert_eq!(d.month.outstanding_cents, 0);
    }

    #[test]
    fn money_from_before_the_bank_history_counts_as_cleared() {
        let s = sample();
        let (acct, line) = setup(&s);
        matching::categorize(&s.conn, &ctx(ACCOUNTANT), line, expense(&s), None, "").unwrap();
        // The owner's opening money, before the first bank line (Nov 20).
        hand(&s, "2026-10-31", 2_000_000, "Owner contribution");
        let w = workbench(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11").unwrap();
        assert_eq!(w.month.outstanding_cents, 0);
        assert_eq!(w.month.cleared_cents(), w.month.book_end_cents);
        prepare(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            "2026-11",
            w.month.book_end_cents,
            None,
        )
        .unwrap();
    }

    #[test]
    fn reasons_show_a_line_not_in_the_books_and_an_amount_that_differs() {
        let s = sample();
        let (acct, _line) = setup(&s);
        hand(&s, "2026-11-21", 281_840, "Deposit Nov 21");
        bank::insert_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            acct,
            &ImportRow {
                posted_on: "2026-11-21".into(),
                amount_cents: 301_840,
                description: "DEPOSIT".into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        )
        .unwrap();
        let w = workbench(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11").unwrap();
        assert!(w.reasons.iter().any(|r| matches!(
            r,
            Reason::NotInBooks {
                amount_cents: -5_000,
                ..
            }
        )));
        assert!(w.reasons.iter().any(|r| matches!(
            r,
            Reason::AmountDiffers {
                line_cents: 301_840,
                book_cents: 281_840,
                ..
            }
        )));
    }

    #[test]
    fn an_entry_posted_into_a_signed_month_shows_in_the_next_month_with_who_and_when() {
        let s = sample();
        let (acct, line) = setup(&s);
        matching::categorize(&s.conn, &ctx(ACCOUNTANT), line, expense(&s), None, "").unwrap();
        prepare(&s.conn, &ctx(ACCOUNTANT), acct, "2026-11", -5_000, None).unwrap();
        sign_off(&s.conn, &ctx(CONTROLLER), acct, "2026-11").unwrap();
        let w = workbench(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12").unwrap();
        assert_eq!(w.previous, Some(202611));
        assert!(w.changes.is_empty(), "nothing in November changed");
        let late = hand(&s, "2026-11-15", -2_000, "Late fee");
        s.conn
            .execute(
                "UPDATE journal SET posted_at_ns = posted_at_ns + 10 WHERE id = ?1",
                [late],
            )
            .unwrap();
        let w = workbench(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12").unwrap();
        assert_eq!(w.changes.len(), 1);
        assert_eq!(w.changes[0].journal_id, late);
        assert!(!w.changes[0].who.is_empty());
    }
}
