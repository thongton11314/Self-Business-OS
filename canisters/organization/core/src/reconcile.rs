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
    pub statement_end_cents: Option<i64>,
    pub statement_file_id: Option<i64>,
    pub prepared_by: Option<String>,
    pub signed_off_by: Option<String>,
}

impl Month {
    pub fn signed_off(&self) -> bool {
        self.signed_off_by.is_some()
    }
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
    Ok(Month {
        bank_account_id,
        period: p,
        book_end_cents: book,
        lines_to_review: to_review as u32,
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
    if m.book_end_cents != statement_end_cents {
        return Err(CoreError::Invalid(format!(
            "the books show {} at the end of {}, the statement {}: a difference of {}",
            crate::invoices::money(m.book_end_cents),
            period::label(p),
            crate::invoices::money(statement_end_cents),
            crate::invoices::money(statement_end_cents - m.book_end_cents)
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
    if m.lines_to_review > 0 || Some(m.book_end_cents) != m.statement_end_cents {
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
}
