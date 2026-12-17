//! Record money in plain words (#640, decision 0084, boards 123 and 124):
//! money out, money in and moves between accounts entered as who, how much,
//! from where and what for. This writes the journal underneath, which posts or
//! waits for a second person like any journal (decision 0083). The screen, the
//! endpoint and Ask's draft use this one function (decision 0037).
//!
//! When the bank line for the entry arrives, `auto_match` (run by the system
//! after an import or a feed read) links it, so nothing is counted twice.

use rusqlite::{params, Connection, OptionalExtension};

use crate::access::{self, cap};
use crate::audit;
use crate::error::{CoreError, CoreResult};
use crate::ledger::{self, ApprovalOutcome, JournalInput, LineInput};
use crate::Ctx;

/// The journal source of entries made here; bank lines match these by themselves.
pub const SOURCE: &str = "record_money";
/// Days around an entry's date its bank line may arrive.
const MATCH_DAYS: i64 = 7;
/// "My own pocket": the company pays the person back.
const REIMBURSEMENTS_PAYABLE: &str = "2010";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    MoneyOut,
    MoneyIn,
    /// From one of the company's bank or card accounts to another.
    Move,
}

/// Where the money came from (money out) or went (money in).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Bank(i64),
    /// A petty cash fund: recorded as a petty cash purchase (money out only).
    PettyCash(i64),
    /// The person's own pocket: owed back to them (money out only).
    Pocket,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub legal_entity_id: i64,
    pub kind: Kind,
    /// YYYY-MM-DD.
    pub date: String,
    pub amount_cents: i64,
    /// Who was paid, or who paid.
    pub payee: String,
    pub via: Via,
    /// The category (money in or out), from the chart's own accounts.
    pub account_id: Option<i64>,
    /// For a move: the bank account the money went to.
    pub to_bank_account_id: Option<i64>,
    pub unit_id: i64,
    pub note: String,
    pub receipt_file_id: Option<i64>,
}

/// One line of "What it records".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub account_id: i64,
    pub label: String,
    /// Positive is a debit.
    pub cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub journal_id: Option<i64>,
    pub petty_cash_entry_id: Option<i64>,
    /// Posted now; false: waits for a second person.
    pub posted: bool,
}

fn label_of(conn: &Connection, account: i64) -> CoreResult<String> {
    Ok(conn.query_row(
        "SELECT code || ' ' || name FROM account WHERE id = ?1",
        [account],
        |r| r.get(0),
    )?)
}

fn bank_ledger(conn: &Connection, entity: i64, bank_account_id: i64) -> CoreResult<i64> {
    conn.query_row(
        "SELECT ledger_account_id FROM bank_account
         WHERE id = ?1 AND legal_entity_id = ?2 AND archived = 0",
        (bank_account_id, entity),
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::Invalid("pick an active bank or card account of this company".into()))
}

fn category(conn: &Connection, entity: i64, account: Option<i64>) -> CoreResult<i64> {
    let Some(id) = account else {
        return Err(CoreError::Invalid("pick what it was for".into()));
    };
    let ok: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM account WHERE id = ?1 AND legal_entity_id = ?2 AND status = 'active'
               AND NOT EXISTS (SELECT 1 FROM bank_account b WHERE b.ledger_account_id = account.id)",
            (id, entity),
            |r| r.get(0),
        )
        .optional()?;
    ok.map(|_| id).ok_or_else(|| {
        CoreError::Invalid("that category is archived or isn't this company's".into())
    })
}

fn check(input: &Input) -> CoreResult<()> {
    if input.amount_cents <= 0 {
        return Err(CoreError::Invalid("the amount is more than $0".into()));
    }
    let payee = input.payee.trim();
    if payee.chars().count() > 120 || payee.chars().any(char::is_control) {
        return Err(CoreError::Invalid("who is up to 120 characters".into()));
    }
    if input.note.chars().count() > 200 || input.note.chars().any(char::is_control) {
        return Err(CoreError::Invalid("a note is up to 200 characters".into()));
    }
    crate::invoices::add_days(&input.date, 0)?;
    Ok(())
}

fn memo(input: &Input) -> String {
    let what = match input.kind {
        Kind::MoneyOut => "Paid",
        Kind::MoneyIn => "Received from",
        Kind::Move => "Moved",
    };
    let mut m = format!("{what} {}", input.payee.trim()).trim().to_string();
    if !input.note.trim().is_empty() {
        m = format!("{m}: {}", input.note.trim());
    }
    m
}

/// The two sides the form writes: (debit account, credit account).
fn sides(conn: &Connection, input: &Input) -> CoreResult<(i64, i64)> {
    let e = input.legal_entity_id;
    Ok(match (input.kind, input.via) {
        (Kind::MoneyOut, Via::Bank(b)) => (
            category(conn, e, input.account_id)?,
            bank_ledger(conn, e, b)?,
        ),
        (Kind::MoneyOut, Via::Pocket) => (
            category(conn, e, input.account_id)?,
            crate::matching::account_code(conn, e, REIMBURSEMENTS_PAYABLE)?,
        ),
        (Kind::MoneyIn, Via::Bank(b)) => (
            bank_ledger(conn, e, b)?,
            category(conn, e, input.account_id)?,
        ),
        (Kind::Move, Via::Bank(from)) => {
            let to = input
                .to_bank_account_id
                .ok_or_else(|| CoreError::Invalid("pick the account the money went to".into()))?;
            if to == from {
                return Err(CoreError::Invalid(
                    "move between two different accounts".into(),
                ));
            }
            (bank_ledger(conn, e, to)?, bank_ledger(conn, e, from)?)
        }
        (Kind::MoneyOut, Via::PettyCash(_)) => {
            return Err(CoreError::Invalid(
                "petty cash is recorded as a petty cash purchase".into(),
            ))
        }
        _ => {
            return Err(CoreError::Invalid(
                "money in and moves come from a bank or card account".into(),
            ))
        }
    })
}

fn journal(conn: &Connection, input: &Input) -> CoreResult<JournalInput> {
    let (debit, credit) = sides(conn, input)?;
    let line = |account_id: i64, debit: bool| LineInput {
        account_id,
        unit_id: input.unit_id,
        debit_cents: if debit { input.amount_cents } else { 0 },
        credit_cents: if debit { 0 } else { input.amount_cents },
        memo: memo(input),
        business_line_id: None,
        program_id: None,
    };
    Ok(JournalInput {
        legal_entity_id: input.legal_entity_id,
        entry_date: input.date.clone(),
        memo: memo(input),
        lines: vec![line(debit, true), line(credit, false)],
        submit: true,
    })
}

/// "What it records": the journal lines the form would write, without saving.
pub fn preview(conn: &Connection, ctx: &Ctx, input: &Input) -> CoreResult<Vec<Shown>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, input.legal_entity_id)?;
    check(input)?;
    if let Via::PettyCash(_) = input.via {
        let acct = category(conn, input.legal_entity_id, input.account_id)?;
        let cash = crate::matching::account_code(conn, input.legal_entity_id, "1060")?;
        return Ok(vec![
            Shown {
                account_id: acct,
                label: label_of(conn, acct)?,
                cents: input.amount_cents,
            },
            Shown {
                account_id: cash,
                label: label_of(conn, cash)?,
                cents: -input.amount_cents,
            },
        ]);
    }
    let (debit, credit) = sides(conn, input)?;
    Ok(vec![
        Shown {
            account_id: debit,
            label: label_of(conn, debit)?,
            cents: input.amount_cents,
        },
        Shown {
            account_id: credit,
            label: label_of(conn, credit)?,
            cents: -input.amount_cents,
        },
    ])
}

/// Saves the entry: one balanced journal, submitted; the company's sole
/// bookkeeper approves it at once (marked self-approved, decision 0083),
/// otherwise it waits for a second person. The receipt is attached.
pub fn record(conn: &Connection, ctx: &Ctx, input: &Input) -> CoreResult<Recorded> {
    check(input)?;
    if let Via::PettyCash(fund) = input.via {
        if input.kind != Kind::MoneyOut {
            return Err(CoreError::Invalid("petty cash records money out".into()));
        }
        let receipt = input
            .receipt_file_id
            .ok_or_else(|| CoreError::Invalid("a petty cash purchase needs its receipt".into()))?;
        let id = crate::petty_cash::purchase(
            conn,
            ctx,
            &crate::petty_cash::PurchaseInput {
                fund_id: fund,
                amount_cents: input.amount_cents,
                description: memo(input),
                account_id: category(conn, input.legal_entity_id, input.account_id)?,
                receipt_file_id: receipt,
            },
        )?;
        return Ok(Recorded {
            journal_id: None,
            petty_cash_entry_id: Some(id),
            posted: true,
        });
    }
    let j = journal(conn, input)?;
    let id = ledger::create_journal_with_source(conn, ctx, &j, SOURCE)?;
    if let Some(file) = input.receipt_file_id {
        crate::shares::attach(conn, ctx, file, crate::shares::RecordKind::Journal, id)?;
    }
    let posted = if crate::self_approval::is_sole_bookkeeper(conn, ctx, input.legal_entity_id)? {
        ledger::approve_journal(conn, ctx, id, "")? == ApprovalOutcome::Posted
    } else {
        false
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("books.record_money")
            .node(input.legal_entity_id)
            .record(&format!("journal:{id}"))
            .after(format!("{:?} {}", input.kind, input.amount_cents).as_bytes()),
    )?;
    Ok(Recorded {
        journal_id: Some(id),
        petty_cash_entry_id: None,
        posted,
    })
}

/// Links each new line on a bank account to the one posted Record money entry
/// that moved that account by its amount within 7 days, when there is exactly
/// one. System only (after an import or a feed read). Returns how many.
pub fn auto_match(conn: &Connection, ctx: &Ctx, bank_account_id: i64) -> CoreResult<u32> {
    if ctx.actor != audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied(
            "only the system matches by itself".into(),
        ));
    }
    let lines: Vec<(i64, String, i64, i64, i64)> = conn
        .prepare_cached(
            "SELECT l.id, l.posted_on, l.amount_cents, a.ledger_account_id, a.legal_entity_id
             FROM bank_line l JOIN bank_account a ON a.id = l.bank_account_id
             WHERE l.bank_account_id = ?1 AND l.status = 'new'",
        )?
        .query_map([bank_account_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut matched = 0;
    for (line, on, cents, ledger_account, entity) in lines {
        let from = crate::invoices::add_days(&on, -MATCH_DAYS)?;
        let to = crate::invoices::add_days(&on, MATCH_DAYS)?;
        let found: Vec<i64> = conn
            .prepare_cached(
                "SELECT j.id FROM journal j JOIN journal_line l ON l.journal_id = j.id
                 WHERE j.legal_entity_id = ?1 AND j.status = 'posted' AND j.source = ?2
                   AND l.account_id = ?3 AND j.entry_date BETWEEN ?4 AND ?5
                   AND NOT EXISTS (SELECT 1 FROM bank_match m WHERE m.kind = 'journal' AND m.ref_id = j.id)
                 GROUP BY j.id HAVING sum(l.debit_cents - l.credit_cents) = ?6 LIMIT 2",
            )?
            .query_map(
                params![entity, SOURCE, ledger_account, from, to, cents],
                |r| r.get(0),
            )?
            .collect::<Result<_, _>>()?;
        let [journal] = found[..] else {
            continue;
        };
        conn.execute(
            "INSERT INTO bank_match (bank_line_id, kind, ref_id, ref_day, amount_cents, journal_id,
                 rule_id, created_by, created_at_ns)
             VALUES (?1, 'journal', ?2, NULL, ?3, NULL, NULL, ?4, ?5)",
            params![line, journal, cents.abs(), &ctx.actor, ctx.now_ns as i64],
        )?;
        conn.execute(
            "UPDATE bank_line SET status = 'matched' WHERE id = ?1",
            [line],
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("bank.match")
                .node(entity)
                .record(&format!("bank_line:{line}"))
                .after(format!("journal={journal} by=record_money").as_bytes()),
        )?;
        matched += 1;
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{AccountInput, AccountKind, ImportRow, Source, UnitFrom};
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, CPA, NOW, OWNER};
    use crate::matching::account_code;

    fn bank(s: &Sample, by: &str, entity: i64, unit: i64, last4: &str) -> i64 {
        crate::bank::save_account(
            &s.conn,
            &ctx(by),
            &AccountInput {
                id: None,
                legal_entity_id: entity,
                name: format!("Account {last4}"),
                institution: "Sample Bank".into(),
                last4: last4.into(),
                kind: AccountKind::Checking,
                ledger_account_id: account_code(
                    &s.conn,
                    entity,
                    if last4 == "2222" { "1010" } else { "1000" },
                )
                .unwrap(),
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: unit,
                }),
            },
        )
        .unwrap()
    }

    fn supplies(s: &Sample, entity: i64) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense'
                 ORDER BY code LIMIT 1",
                [entity],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn out(s: &Sample, entity: i64, unit: i64, via: Via) -> Input {
        Input {
            legal_entity_id: entity,
            kind: Kind::MoneyOut,
            date: "2026-12-15".into(),
            amount_cents: 21_248,
            payee: "Sally Beauty Supply".into(),
            via,
            account_id: Some(supplies(s, entity)),
            to_bank_account_id: None,
            unit_id: unit,
            note: "Gel polish restock".into(),
            receipt_file_id: None,
        }
    }

    fn status(s: &Sample, j: i64) -> String {
        s.conn
            .query_row("SELECT status FROM journal WHERE id = ?1", [j], |r| {
                r.get(0)
            })
            .unwrap()
    }

    #[test]
    fn money_out_writes_one_balanced_journal_that_waits_for_a_second_person() {
        let s = sample();
        let b = bank(&s, ACCOUNTANT, s.company_a, s.location_1, "4421");
        let input = out(&s, s.company_a, s.location_1, Via::Bank(b));
        let shown = preview(&s.conn, &ctx(ACCOUNTANT), &input).unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].cents + shown[1].cents, 0, "balanced");
        assert_eq!(shown[0].account_id, supplies(&s, s.company_a));
        let r = record(&s.conn, &ctx(ACCOUNTANT), &input).unwrap();
        assert!(!r.posted, "Company A has several bookkeepers");
        assert_eq!(status(&s, r.journal_id.unwrap()), "submitted");
        assert!(record(&s.conn, &ctx(CPA), &input).is_err(), "read-only");
    }

    #[test]
    fn a_solo_owner_records_and_it_posts_marked_self_approved() {
        let s = sample();
        let b = bank(&s, OWNER, s.company_b, s.location_3, "1111");
        let r = record(
            &s.conn,
            &ctx(OWNER),
            &out(&s, s.company_b, s.location_3, Via::Bank(b)),
        )
        .unwrap();
        assert!(r.posted);
        assert_eq!(status(&s, r.journal_id.unwrap()), "posted");
        let marked: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM books_self_approval WHERE record = ?1",
                [format!("journal:{}", r.journal_id.unwrap())],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(marked, 1);
    }

    #[test]
    fn my_own_pocket_is_owed_back_and_a_move_goes_between_two_accounts() {
        let s = sample();
        let shown = preview(
            &s.conn,
            &ctx(ACCOUNTANT),
            &out(&s, s.company_a, s.location_1, Via::Pocket),
        )
        .unwrap();
        assert_eq!(
            shown[1].account_id,
            account_code(&s.conn, s.company_a, "2010").unwrap()
        );
        let a = bank(&s, ACCOUNTANT, s.company_a, s.location_1, "4421");
        let mut mv = out(&s, s.company_a, s.location_1, Via::Bank(a));
        mv.kind = Kind::Move;
        mv.account_id = None;
        assert!(
            preview(&s.conn, &ctx(ACCOUNTANT), &mv).is_err(),
            "needs where it went"
        );
        mv.to_bank_account_id = Some(a);
        assert!(
            preview(&s.conn, &ctx(ACCOUNTANT), &mv).is_err(),
            "two different accounts"
        );
        let mut bad = out(&s, s.company_a, s.location_1, Via::Pocket);
        bad.kind = Kind::MoneyIn;
        assert!(preview(&s.conn, &ctx(ACCOUNTANT), &bad).is_err());
        bad = out(&s, s.company_a, s.location_1, Via::Bank(a));
        bad.account_id = Some(account_code(&s.conn, s.company_a, "1000").unwrap());
        assert!(
            preview(&s.conn, &ctx(ACCOUNTANT), &bad).is_err(),
            "not a bank account as the category"
        );
    }

    #[test]
    fn the_bank_line_that_arrives_later_matches_the_entry_by_itself() {
        let s = sample();
        let b = bank(&s, OWNER, s.company_b, s.location_3, "1111");
        let r = record(
            &s.conn,
            &ctx(OWNER),
            &out(&s, s.company_b, s.location_3, Via::Bank(b)),
        )
        .unwrap();
        crate::bank::insert_line(
            &s.conn,
            &ctx(OWNER),
            b,
            &ImportRow {
                posted_on: "2026-12-17".into(),
                amount_cents: -21_248,
                description: "SALLY BEAUTY #123".into(),
                provider_id: None,
                occurrence: 1,
            },
            Source::File,
            None,
        )
        .unwrap();
        let line = s.conn.last_insert_rowid();
        assert!(auto_match(&s.conn, &ctx(OWNER), b).is_err(), "system only");
        assert_eq!(
            crate::matching::apply_rules(&s.conn, &Ctx::system(NOW), b).unwrap(),
            0
        );
        let (st, j): (String, i64) = s
            .conn
            .query_row(
                "SELECT l.status, m.ref_id FROM bank_line l JOIN bank_match m ON m.bank_line_id = l.id
                 WHERE l.id = ?1",
                [line],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((st.as_str(), j), ("matched", r.journal_id.unwrap()));
        // Nothing is counted twice: the bank moved once.
        let bank_net: i64 = s
            .conn
            .query_row(
                "SELECT sum(l.debit_cents - l.credit_cents) FROM journal_line l JOIN journal j ON j.id = l.journal_id
                 WHERE l.account_id = ?1 AND j.status = 'posted'",
                [account_code(&s.conn, s.company_b, "1000").unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bank_net, -21_248);
    }
}
