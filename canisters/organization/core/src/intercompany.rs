//! Intercompany entries (#297; design doc "Books": "Release 2: intercompany
//! entries that post in both companies"). One entry is two journals, one in
//! each company, tied together: they are submitted, approved, sent back and
//! reversed as one (see `ledger::approve_journal_checked`, `reject_journal`
//! and `reverse_journal`).
//!
//! Each half balances in its own company, and the amounts the two halves move
//! through 1400 Due from related companies and 2450 Due to related companies
//! must offset exactly, so the combined report can eliminate them (#298).

use rusqlite::Connection;

use crate::audit;
use crate::ledger::{self, JournalInput, LineInput};
use crate::{CoreError, CoreResult, Ctx};

/// Due from related companies (asset).
pub const DUE_FROM: &str = "1400";
/// Due to related companies (liability).
pub const DUE_TO: &str = "2450";

/// One half of an intercompany entry: a company and its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Half {
    pub legal_entity_id: i64,
    pub lines: Vec<LineInput>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntercompanyInput {
    /// YYYY-MM-DD, the same in both companies.
    pub entry_date: String,
    pub memo: String,
    pub a: Half,
    pub b: Half,
}

/// Net debit a half puts through its company's Due from and Due to accounts.
fn net_due(conn: &Connection, half: &Half) -> CoreResult<i64> {
    let due_from = ledger::account_id_by_code(conn, half.legal_entity_id, DUE_FROM).ok();
    let due_to = ledger::account_id_by_code(conn, half.legal_entity_id, DUE_TO).ok();
    let mut net = 0i64;
    for l in &half.lines {
        if Some(l.account_id) == due_from || Some(l.account_id) == due_to {
            net = net
                .checked_add(l.debit_cents)
                .and_then(|n| n.checked_sub(l.credit_cents))
                .ok_or_else(|| CoreError::Invalid("amount too large".into()))?;
        }
    }
    Ok(net)
}

/// Creates both halves, submitted for approval together. Needs `ledger.draft`
/// in both companies. Returns the two journal ids (a, b).
pub fn create(conn: &Connection, ctx: &Ctx, input: &IntercompanyInput) -> CoreResult<(i64, i64)> {
    if input.a.legal_entity_id == input.b.legal_entity_id {
        return Err(CoreError::Invalid(
            "pick two different companies; within one company use a normal entry".into(),
        ));
    }
    let journal = |h: &Half| JournalInput {
        legal_entity_id: h.legal_entity_id,
        entry_date: input.entry_date.clone(),
        memo: input.memo.clone(),
        lines: h.lines.clone(),
        submit: true,
    };
    // Creating checks access, the company, the lines and the month.
    let a = ledger::create_journal_with_source(conn, ctx, &journal(&input.a), "intercompany")?;
    let b = ledger::create_journal_with_source(conn, ctx, &journal(&input.b), "intercompany")?;
    let (na, nb) = (net_due(conn, &input.a)?, net_due(conn, &input.b)?);
    if na == 0 || nb == 0 {
        return Err(CoreError::Invalid(format!(
            "each company needs a line on {DUE_FROM} Due from or {DUE_TO} Due to related companies"
        )));
    }
    if na + nb != 0 {
        return Err(CoreError::Invalid(
            "what one company is owed must equal what the other owes".into(),
        ));
    }
    ledger::link_partners(conn, a, b)?;
    for (id, entity) in [(a, input.a.legal_entity_id), (b, input.b.legal_entity_id)] {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("ledger.intercompany")
                .node(entity)
                .record(&format!("journal:{id}")),
        )?;
    }
    Ok((a, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::fixture::*;
    use crate::ledger::{ApprovalOutcome, Status};

    fn acct(s: &Sample, entity: i64, code: &str) -> i64 {
        ledger::account_id_by_code(&s.conn, entity, code).unwrap()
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

    /// Accountant drafts and controller approves in both companies.
    fn both(s: &Sample) {
        give(
            &s.conn,
            ADMIN,
            ACCOUNTANT,
            Role::Accountant,
            s.company_b,
            Mode::Operate,
        );
        give(
            &s.conn,
            ADMIN,
            CONTROLLER,
            Role::FinanceController,
            s.company_b,
            Mode::Oversee,
        );
    }

    /// Company A paid $1,800 of software that belongs to Company B.
    fn shared_cost(s: &Sample, cents: i64) -> IntercompanyInput {
        IntercompanyInput {
            entry_date: "2026-11-15".into(),
            memo: "B share of software".into(),
            a: Half {
                legal_entity_id: s.company_a,
                lines: vec![
                    line(acct(s, s.company_a, DUE_FROM), s.location_1, cents, 0),
                    line(acct(s, s.company_a, "6510"), s.location_1, 0, cents),
                ],
            },
            b: Half {
                legal_entity_id: s.company_b,
                lines: vec![
                    line(acct(s, s.company_b, "6510"), s.location_3, cents, 0),
                    line(acct(s, s.company_b, DUE_TO), s.location_3, 0, cents),
                ],
            },
        }
    }

    fn status(s: &Sample, id: i64) -> Status {
        ledger::get_journal(&s.conn, &ctx(OWNER), id)
            .unwrap()
            .status
    }

    fn balance(s: &Sample, entity: i64, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT COALESCE(SUM(debit_cents - credit_cents), 0) FROM balance
                 WHERE legal_entity_id = ?1 AND account_id = ?2",
                (entity, acct(s, entity, code)),
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn new_companies_get_the_intercompany_accounts() {
        let s = sample();
        for code in ["1095", DUE_FROM, DUE_TO] {
            acct(&s, s.company_a, code);
            acct(&s, s.company_b, code);
        }
    }

    #[test]
    fn one_approval_posts_both_halves() {
        let s = sample();
        both(&s);
        let (a, b) = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 180_000)).unwrap();
        let ja = ledger::get_journal(&s.conn, &ctx(ACCOUNTANT), a).unwrap();
        assert_eq!(ja.partner_journal_id, Some(b));
        assert_eq!(status(&s, b), Status::Submitted);
        let out = ledger::approve_journal(&s.conn, &ctx(CONTROLLER), b, "ok").unwrap();
        assert_eq!(out, ApprovalOutcome::Posted);
        assert_eq!(
            (status(&s, a), status(&s, b)),
            (Status::Posted, Status::Posted)
        );
        assert_eq!(balance(&s, s.company_a, DUE_FROM), 180_000);
        assert_eq!(balance(&s, s.company_b, DUE_TO), -180_000);
        assert_eq!(ledger::imbalance_cents(&s.conn).unwrap(), 0);
    }

    #[test]
    fn approver_needs_rights_in_both_companies() {
        let s = sample();
        give(
            &s.conn,
            ADMIN,
            ACCOUNTANT,
            Role::Accountant,
            s.company_b,
            Mode::Operate,
        );
        let (a, b) = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap();
        // The controller approves in Company A only.
        let e = ledger::approve_journal(&s.conn, &ctx(CONTROLLER), a, "").unwrap_err();
        assert!(matches!(e, CoreError::Denied(_)), "{e:?}");
        assert_eq!(status(&s, b), Status::Submitted);
    }

    #[test]
    fn drafting_needs_rights_in_both_companies() {
        let s = sample();
        let e = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap_err();
        assert!(matches!(e, CoreError::Denied(_)), "{e:?}");
    }

    #[test]
    fn maker_cannot_approve_either_half() {
        let s = sample();
        both(&s);
        let (a, b) = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap();
        for id in [a, b] {
            assert!(ledger::approve_journal(&s.conn, &ctx(ACCOUNTANT), id, "").is_err());
        }
    }

    #[test]
    fn amounts_must_offset_and_use_the_due_accounts() {
        let s = sample();
        both(&s);
        let mut x = shared_cost(&s, 10_000);
        x.b.lines[0].debit_cents = 9_000;
        x.b.lines[1].credit_cents = 9_000;
        let e = create(&s.conn, &ctx(ACCOUNTANT), &x).unwrap_err();
        assert!(e.to_string().contains("must equal"), "{e}");

        let mut y = shared_cost(&s, 10_000);
        y.b.lines[1].account_id = acct(&s, s.company_b, "1000");
        let e = create(&s.conn, &ctx(ACCOUNTANT), &y).unwrap_err();
        assert!(e.to_string().contains("Due to related"), "{e}");

        let mut z = shared_cost(&s, 10_000);
        z.b = z.a.clone();
        assert!(create(&s.conn, &ctx(ACCOUNTANT), &z).is_err());
    }

    #[test]
    fn sending_back_one_half_sends_back_both() {
        let s = sample();
        both(&s);
        let (a, b) = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap();
        ledger::reject_journal(&s.conn, &ctx(CONTROLLER), a, "wrong month").unwrap();
        assert_eq!(
            (status(&s, a), status(&s, b)),
            (Status::Rejected, Status::Rejected)
        );
    }

    #[test]
    fn reversing_one_half_reverses_both() {
        let s = sample();
        both(&s);
        let (a, b) = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap();
        ledger::approve_journal(&s.conn, &ctx(CONTROLLER), a, "").unwrap();
        let ra = ledger::reverse_journal(&s.conn, &ctx(ACCOUNTANT), a, "2026-11-20", "").unwrap();
        let rb = ledger::get_journal(&s.conn, &ctx(ACCOUNTANT), ra)
            .unwrap()
            .partner_journal_id
            .expect("the other half is reversed too");
        ledger::approve_journal(&s.conn, &ctx(CONTROLLER), rb, "").unwrap();
        assert_eq!(
            (status(&s, ra), status(&s, rb)),
            (Status::Posted, Status::Posted)
        );
        assert_eq!(balance(&s, s.company_a, DUE_FROM), 0);
        assert_eq!(balance(&s, s.company_b, DUE_TO), 0);
        let jb = ledger::get_journal(&s.conn, &ctx(ACCOUNTANT), b).unwrap();
        assert_eq!(jb.reversed_by_journal_id, Some(rb));
    }

    #[test]
    fn a_closed_month_in_either_company_blocks_the_entry() {
        use crate::period::{self, CheckInput, CheckState};
        let s = sample();
        both(&s);
        let nov = 202611;
        for c in period::checklist(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov).unwrap() {
            let done = CheckInput {
                unit_id: c.unit_id,
                item: c.item,
                state: Some(CheckState::Done),
                note: String::new(),
            };
            period::set_check(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov, &done).unwrap();
        }
        period::soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov).unwrap();
        // Soft closed: the accountant's intercompany entry still goes in.
        create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap();
        let s = sample();
        both(&s);
        let (a, _) = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap();
        for c in period::checklist(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov).unwrap() {
            let done = CheckInput {
                unit_id: c.unit_id,
                item: c.item,
                state: Some(CheckState::Done),
                note: String::new(),
            };
            period::set_check(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov, &done).unwrap();
        }
        // Company B can't close while its half waits; send both back first.
        assert!(period::soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov).is_err());
        ledger::reject_journal(&s.conn, &ctx(CONTROLLER), a, "").unwrap();
        period::soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_b, nov).unwrap();
        period::hard_close(&s.conn, &ctx(CONTROLLER), s.company_b, nov).unwrap();
        let e = create(&s.conn, &ctx(ACCOUNTANT), &shared_cost(&s, 10_000)).unwrap_err();
        assert!(matches!(e, CoreError::Denied(_)), "{e:?}");
    }
}
