//! Paper checks (#302; design doc "Bank": "Release 2: check register for paper
//! checks"; mockup board 30). A register per bank account: recording a check
//! posts its payment on the check's date, as a bill payment or straight to an
//! account and location. When the bank line that clears it arrives, the inbox
//! suggests the check and matching links the line to the check's journal
//! without posting again. Voiding posts the reversal and reopens the bill.

use rusqlite::{Connection, OptionalExtension};

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, bank, bills, invoices, CoreError, CoreResult, Ctx};

/// An outstanding check older than this is stale (*choice*: 180 days, the
/// common bank rule for business checks).
pub const STALE_DAYS: i64 = 180;

/// What a check pays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pays {
    Bill(i64),
    Account { account_id: i64, unit_id: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckInput {
    pub bank_account_id: i64,
    pub number: i64,
    /// YYYY-MM-DD.
    pub issued_on: String,
    /// Empty for a bill: the vendor's name is used.
    pub payee: String,
    pub amount_cents: i64,
    pub memo: String,
    pub pays: Pays,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Outstanding,
    Cleared,
    Voided,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub id: i64,
    pub bank_account_id: i64,
    pub number: i64,
    pub issued_on: String,
    pub payee: String,
    pub amount_cents: i64,
    pub memo: String,
    pub pays: Pays,
    pub journal_id: i64,
    pub status: CheckStatus,
    /// The bank line that cleared it.
    pub cleared_by_line: Option<i64>,
    pub voided_on: Option<String>,
    /// Outstanding for more than 180 days on `today`.
    pub stale: bool,
}

fn operate(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, entity)?;
    Ok(())
}

fn clean(text: &str, max: usize, what: &str) -> CoreResult<String> {
    let t = text.trim();
    if t.chars().count() > max || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} is up to {max} characters"
        )));
    }
    Ok(t.to_string())
}

/// Records a check and posts its payment. Needs bank filing and posting rights
/// at the company. Returns the check's id.
pub fn record(conn: &Connection, ctx: &Ctx, c: &CheckInput) -> CoreResult<i64> {
    let acct = bank::account(conn, c.bank_account_id)?;
    operate(conn, ctx, acct.legal_entity_id)?;
    if acct.archived {
        return Err(CoreError::Invalid("this bank account is archived".into()));
    }
    if c.number <= 0 || c.number > 99_999_999 {
        return Err(CoreError::Invalid("a check number is 1 to 99999999".into()));
    }
    if c.amount_cents <= 0 {
        return Err(CoreError::Invalid("a check is for more than $0".into()));
    }
    invoices::add_days(&c.issued_on, 0)?;
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM bank_check WHERE bank_account_id = ?1 AND number = ?2)",
        (c.bank_account_id, c.number),
        |r| r.get(0),
    )?;
    if taken {
        return Err(CoreError::Invalid(format!(
            "check {} is already in this account's register",
            c.number
        )));
    }
    let memo = clean(&c.memo, 200, "a memo")?;
    let mut payee = clean(&c.payee, 120, "a payee")?;
    let (journal, bill, account, unit) = match &c.pays {
        Pays::Bill(id) => {
            let b = bills::get(conn, ctx, *id)?;
            if b.legal_entity_id != acct.legal_entity_id {
                return Err(CoreError::NotFound(format!("bill {id}")));
            }
            if payee.is_empty() {
                payee = b.vendor_name.clone();
            }
            let j = bills::record_payment(
                conn,
                ctx,
                *id,
                &c.issued_on,
                c.amount_cents,
                acct.ledger_account_id,
            )?;
            (j, Some(*id), None, None)
        }
        Pays::Account {
            account_id,
            unit_id,
        } => {
            if payee.is_empty() {
                return Err(CoreError::Invalid("who is the check to?".into()));
            }
            let ok: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM account WHERE id = ?1 AND legal_entity_id = ?2
                     AND status = 'active')
                 AND NOT EXISTS(SELECT 1 FROM bank_account WHERE ledger_account_id = ?1)",
                (account_id, acct.legal_entity_id),
                |r| r.get(0),
            )?;
            if !ok {
                return Err(CoreError::Invalid(
                    "pick an active account of this company that isn't a bank account".into(),
                ));
            }
            ledger::require_unit_of(conn, acct.legal_entity_id, *unit_id)?;
            let line = |a: i64, debit: bool| LineInput {
                account_id: a,
                unit_id: *unit_id,
                debit_cents: if debit { c.amount_cents } else { 0 },
                credit_cents: if debit { 0 } else { c.amount_cents },
                memo: payee.clone(),
                business_line_id: None,
                program_id: None,
            };
            let j = ledger::post_subledger_journal(
                conn,
                ctx,
                &JournalInput {
                    legal_entity_id: acct.legal_entity_id,
                    entry_date: c.issued_on.clone(),
                    memo: format!("Check {} to {payee}", c.number),
                    lines: vec![line(*account_id, true), line(acct.ledger_account_id, false)],
                    submit: true,
                },
                "check",
            )?;
            (j, None, Some(*account_id), Some(*unit_id))
        }
    };
    conn.execute(
        "INSERT INTO bank_check (bank_account_id, number, issued_on, payee, amount_cents, memo,
             bill_id, account_id, unit_id, journal_id, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        rusqlite::params![
            c.bank_account_id,
            c.number,
            &c.issued_on,
            &payee,
            c.amount_cents,
            &memo,
            bill,
            account,
            unit,
            journal,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.check_recorded")
            .node(acct.legal_entity_id)
            .record(&format!("bank_check:{id}")),
    )?;
    Ok(id)
}

fn load(conn: &Connection, id: i64, today: &str) -> CoreResult<Check> {
    let stale_before = invoices::add_days(today, -STALE_DAYS)?;
    conn.query_row(
        "SELECT c.id, c.bank_account_id, c.number, c.issued_on, c.payee, c.amount_cents, c.memo,
                c.bill_id, c.account_id, c.unit_id, c.journal_id, c.voided_on,
                (SELECT m.bank_line_id FROM bank_match m
                 WHERE m.kind = 'journal' AND m.ref_id = c.journal_id)
         FROM bank_check c WHERE c.id = ?1",
        [id],
        |r| {
            let bill: Option<i64> = r.get(7)?;
            let pays = match bill {
                Some(b) => Pays::Bill(b),
                None => Pays::Account {
                    account_id: r.get(8)?,
                    unit_id: r.get(9)?,
                },
            };
            let voided_on: Option<String> = r.get(11)?;
            let cleared_by_line: Option<i64> = r.get(12)?;
            let issued_on: String = r.get(3)?;
            let status = if voided_on.is_some() {
                CheckStatus::Voided
            } else if cleared_by_line.is_some() {
                CheckStatus::Cleared
            } else {
                CheckStatus::Outstanding
            };
            Ok(Check {
                id: r.get(0)?,
                bank_account_id: r.get(1)?,
                number: r.get(2)?,
                stale: status == CheckStatus::Outstanding && issued_on < stale_before,
                issued_on,
                payee: r.get(4)?,
                amount_cents: r.get(5)?,
                memo: r.get(6)?,
                pays,
                journal_id: r.get(10)?,
                status,
                cleared_by_line,
                voided_on,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("check {id}")))
}

/// A bank account's checks, newest number first (up to 500). `today` decides
/// which are stale.
pub fn list(
    conn: &Connection,
    ctx: &Ctx,
    bank_account_id: i64,
    today: &str,
) -> CoreResult<Vec<Check>> {
    let acct = bank::account(conn, bank_account_id)?;
    access::authorize(conn, ctx, cap::BANK_READ, acct.legal_entity_id)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM bank_check WHERE bank_account_id = ?1 ORDER BY number DESC LIMIT 500",
        )?
        .query_map([bank_account_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    ids.into_iter().map(|id| load(conn, id, today)).collect()
}

/// The organization's local date, for the stale flag.
pub fn today(conn: &Connection, ctx: &Ctx) -> CoreResult<String> {
    let tz: Option<String> = conn
        .query_row(
            "SELECT time_zone FROM node WHERE kind = 'organization'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(crate::localtime::local_date(
        ctx.now_ns,
        tz.as_deref().unwrap_or("UTC"),
    ))
}

/// Voids an outstanding check: posts the reversal of its payment on `void_on`
/// and, for a bill, reopens what it paid. A cleared check can't be voided:
/// undo its bank match first.
pub fn void(conn: &Connection, ctx: &Ctx, id: i64, void_on: &str) -> CoreResult<i64> {
    let c = load(conn, id, void_on)?;
    let acct = bank::account(conn, c.bank_account_id)?;
    operate(conn, ctx, acct.legal_entity_id)?;
    match c.status {
        CheckStatus::Voided => {
            return Err(CoreError::Invalid("this check is already voided".into()))
        }
        CheckStatus::Cleared => {
            return Err(CoreError::Invalid(
                "the bank already cleared this check; undo the bank line's match first".into(),
            ))
        }
        CheckStatus::Outstanding => {}
    }
    if void_on < c.issued_on.as_str() {
        return Err(CoreError::Invalid(
            "a check is voided on or after its date".into(),
        ));
    }
    if let Pays::Bill(b) = c.pays {
        let claim: Option<i64> =
            conn.query_row("SELECT claim_id FROM bill WHERE id = ?1", [b], |r| r.get(0))?;
        if claim.is_some() {
            return Err(CoreError::Invalid(
                "this check repaid an expense claim; correct it from the claim".into(),
            ));
        }
    }
    let lines: Vec<LineInput> = conn
        .prepare_cached(
            "SELECT account_id, unit_id, debit_cents, credit_cents, memo
             FROM journal_line WHERE journal_id = ?1 ORDER BY id",
        )?
        .query_map([c.journal_id], |r| {
            Ok(LineInput {
                account_id: r.get(0)?,
                unit_id: r.get(1)?,
                debit_cents: r.get(3)?,
                credit_cents: r.get(2)?,
                memo: r.get(4)?,
                business_line_id: None,
                program_id: None,
            })
        })?
        .collect::<Result<_, _>>()?;
    let j = ledger::post_subledger_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: acct.legal_entity_id,
            entry_date: void_on.to_string(),
            memo: format!("Void check {} to {}", c.number, c.payee),
            lines,
            submit: true,
        },
        "check",
    )?;
    if let Pays::Bill(b) = c.pays {
        conn.execute(
            "DELETE FROM bill_payment WHERE journal_id = ?1",
            [c.journal_id],
        )?;
        conn.execute(
            "UPDATE bill SET paid_cents = paid_cents - ?1,
                 status = CASE WHEN status = 'paid' THEN 'posted' ELSE status END,
                 updated_at_ns = ?2
             WHERE id = ?3",
            rusqlite::params![c.amount_cents, ctx.now_ns as i64, b],
        )?;
    }
    conn.execute(
        "UPDATE bank_check SET voided_on = ?2, void_journal_id = ?3 WHERE id = ?1",
        rusqlite::params![id, void_on, j],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("bank.check_voided")
            .node(acct.legal_entity_id)
            .record(&format!("bank_check:{id}")),
    )?;
    Ok(j)
}

/// Outstanding checks on a bank account for exactly `amount` (positive), dated
/// on or before `on`: (journal, number, payee, issued_on). For the bank inbox.
pub(crate) fn outstanding_for(
    conn: &Connection,
    bank_account_id: i64,
    amount: i64,
    on: &str,
) -> CoreResult<Vec<(i64, i64, String, String)>> {
    Ok(conn
        .prepare_cached(
            "SELECT c.journal_id, c.number, c.payee, c.issued_on FROM bank_check c
             WHERE c.bank_account_id = ?1 AND c.amount_cents = ?2 AND c.issued_on <= ?3
               AND c.voided_on IS NULL
               AND NOT EXISTS (SELECT 1 FROM bank_match m
                               WHERE m.kind = 'journal' AND m.ref_id = c.journal_id)
             ORDER BY c.issued_on DESC LIMIT 20",
        )?
        .query_map(rusqlite::params![bank_account_id, amount, on], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?)
}

/// True when this journal is a voided check's: the bank can't clear it.
pub(crate) fn is_voided_check(conn: &Connection, journal: i64) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM bank_check WHERE journal_id = ?1 AND voided_on IS NOT NULL)",
        [journal],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{AccountInput, AccountKind, ImportRow, LineStatus, Source, UnitFrom};
    use crate::bills::{BillInput, Kind, Line, Vendor};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER};
    use crate::matching::{self, Part, Target};

    fn code(s: &Sample, c: &str) -> i64 {
        ledger::account_id_by_code(&s.conn, s.company_a, c).unwrap()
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
                last4: "4410".into(),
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

    fn posted_bill(s: &Sample, cents: i64) -> i64 {
        let v = bills::save_vendor(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Vendor {
                id: None,
                legal_entity_id: s.company_a,
                name: "Ana Ruiz Plumbing".into(),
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
                vendor_ref: Some("A-219".into()),
                bill_date: "2026-12-01".into(),
                due_date: None,
                unit_id: s.location_1,
                memo: None,
                file_id: None,
                lines: vec![Line {
                    account_id: code(s, "6210"),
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

    fn check(acct: i64, number: i64, cents: i64, pays: Pays) -> CheckInput {
        CheckInput {
            bank_account_id: acct,
            number,
            issued_on: "2026-12-12".into(),
            payee: String::new(),
            amount_cents: cents,
            memo: String::new(),
            pays,
        }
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

    fn bank_net(s: &Sample) -> i64 {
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
    fn a_check_pays_the_bill_and_the_bank_line_clears_it_without_posting_again() {
        let s = sample();
        let acct = bank_account(&s);
        let bill = posted_bill(&s, 35_000);
        let id = record(
            &s.conn,
            &ctx(ACCOUNTANT),
            &check(acct, 1042, 35_000, Pays::Bill(bill)),
        )
        .unwrap();
        assert_eq!(
            bills::get(&s.conn, &ctx(ACCOUNTANT), bill).unwrap().status,
            bills::Status::Paid
        );
        let c = &list(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12-14").unwrap()[0];
        assert_eq!(
            (c.id, c.status, c.payee.as_str()),
            (id, CheckStatus::Outstanding, "Ana Ruiz Plumbing")
        );
        assert_eq!(bank_net(&s), -35_000);

        let l = line(&s, acct, "2026-12-20", -35_000, "CHECK 1042");
        let d = matching::detail(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(d.suggestions[0].label, "Check 1042 to Ana Ruiz Plumbing");
        matching::match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            &[Part {
                target: d.suggestions[0].target.clone(),
                amount_cents: 35_000,
            }],
        )
        .unwrap();
        assert_eq!(bank_net(&s), -35_000, "no second posting");
        let c = &list(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12-21").unwrap()[0];
        assert_eq!(
            (c.status, c.cleared_by_line),
            (CheckStatus::Cleared, Some(l))
        );
        assert!(
            void(&s.conn, &ctx(ACCOUNTANT), id, "2026-12-21").is_err(),
            "cleared checks don't void"
        );
        // Undoing the match puts the check back to outstanding.
        matching::undo(&s.conn, &ctx(ACCOUNTANT), l).unwrap();
        assert_eq!(
            list(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12-21").unwrap()[0].status,
            CheckStatus::Outstanding
        );
    }

    #[test]
    fn a_voided_check_reverses_its_payment_and_cannot_clear() {
        let s = sample();
        let acct = bank_account(&s);
        let bill = posted_bill(&s, 35_000);
        let id = record(
            &s.conn,
            &ctx(ACCOUNTANT),
            &check(acct, 1042, 35_000, Pays::Bill(bill)),
        )
        .unwrap();
        let journal = list(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12-14").unwrap()[0].journal_id;
        void(&s.conn, &ctx(ACCOUNTANT), id, "2026-12-14").unwrap();
        assert_eq!(bank_net(&s), 0);
        let b = bills::get(&s.conn, &ctx(ACCOUNTANT), bill).unwrap();
        assert_eq!(
            (b.status, b.balance_cents()),
            (bills::Status::Posted, 35_000)
        );
        let l = line(&s, acct, "2026-12-20", -35_000, "CHECK 1042");
        let sugg = matching::detail(&s.conn, &ctx(ACCOUNTANT), l)
            .unwrap()
            .suggestions;
        assert!(
            sugg.iter().all(|x| !x.label.starts_with("Check ")),
            "voided checks aren't suggested"
        );
        assert!(matching::match_line(
            &s.conn,
            &ctx(ACCOUNTANT),
            l,
            &[Part {
                target: Target::Journal(journal),
                amount_cents: 35_000
            }]
        )
        .is_err());
        assert_eq!(
            bank::list_lines(&s.conn, &ctx(ACCOUNTANT), s.company_a, &Default::default()).unwrap()
                [0]
            .status,
            LineStatus::New
        );
    }

    #[test]
    fn numbers_cannot_repeat_on_one_account_and_old_checks_go_stale() {
        let s = sample();
        let acct = bank_account(&s);
        let to_account = || Pays::Account {
            account_id: code(&s, "6400"),
            unit_id: s.location_1,
        };
        let mut c = check(acct, 1039, 18_000, to_account());
        c.payee = "Evergreen Florist".into();
        c.issued_on = "2026-06-02".into();
        record(&s.conn, &ctx(ACCOUNTANT), &c).unwrap();
        let e = record(&s.conn, &ctx(ACCOUNTANT), &c).unwrap_err();
        assert!(e.to_string().contains("already"), "{e}");
        let got = &list(&s.conn, &ctx(ACCOUNTANT), acct, "2026-12-14").unwrap()[0];
        assert!(got.stale);
        assert!(!list(&s.conn, &ctx(ACCOUNTANT), acct, "2026-07-01").unwrap()[0].stale);
        // A check to an account needs a payee, and can't go to the bank account itself.
        let mut bad = check(acct, 1050, 100, to_account());
        assert!(record(&s.conn, &ctx(ACCOUNTANT), &bad).is_err());
        bad.payee = "X".into();
        bad.pays = Pays::Account {
            account_id: code(&s, "1000"),
            unit_id: s.location_1,
        };
        assert!(record(&s.conn, &ctx(ACCOUNTANT), &bad).is_err());
    }

    #[test]
    fn only_the_books_team_records_checks() {
        let s = sample();
        let acct = bank_account(&s);
        let mut c = check(
            acct,
            7,
            100,
            Pays::Account {
                account_id: code(&s, "6400"),
                unit_id: s.location_1,
            },
        );
        c.payee = "X".into();
        let e = record(&s.conn, &ctx(MANAGER), &c).unwrap_err();
        assert!(matches!(e, CoreError::Denied(_)), "{e:?}");
    }
}
