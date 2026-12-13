use super::*;
use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, MANAGER, OWNER, STAFF};

/// 2026-05-11 15:00 UTC (10 AM in Chicago).
const T: u64 = 1_778_511_600 * 1_000_000_000;

fn at(who: &str) -> Ctx {
    Ctx {
        now_ns: T,
        ..ctx(who)
    }
}

fn account(s: &Sample, code: &str) -> i64 {
    s.conn
        .query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
            rusqlite::params![s.company_a, code],
            |r| r.get(0),
        )
        .unwrap()
}

fn bank(s: &Sample) -> i64 {
    s.conn
        .execute(
            "INSERT INTO bank_account (legal_entity_id, name, kind, ledger_account_id,
                 updated_by, updated_at_ns) VALUES (?1, 'Operating', 'checking', ?2, 'x', 0)",
            rusqlite::params![s.company_a, account(s, "1000")],
        )
        .unwrap();
    s.conn.last_insert_rowid()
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

fn audits(s: &Sample, action: &str) -> i64 {
    s.conn
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = ?1",
            [action],
            |r| r.get(0),
        )
        .unwrap()
}

/// A fund at location 1 topped up with $200.
fn funded(s: &Sample) -> i64 {
    let f = open_fund(&s.conn, &at(ACCOUNTANT), s.location_1, "Front desk tin").unwrap();
    top_up(
        &s.conn,
        &at(ACCOUNTANT),
        &TopUpInput {
            fund_id: f,
            amount_cents: 20_000,
            bank_account_id: bank(s),
        },
    )
    .unwrap();
    f
}

fn buy(s: &Sample, who: &str, fund: i64, cents: i64) -> CoreResult<i64> {
    purchase(
        &s.conn,
        &at(who),
        &PurchaseInput {
            fund_id: fund,
            amount_cents: cents,
            description: "Printer paper".into(),
            account_id: account(s, "6200"),
            receipt_file_id: receipt(s, who),
        },
    )
}

#[test]
fn top_up_posts_petty_cash_against_the_bank() {
    let s = sample();
    let f = funded(&s);
    assert_eq!(balance(&s, "1060"), 20_000);
    assert_eq!(balance(&s, "1000"), -20_000);
    let d = fund(&s.conn, &at(ACCOUNTANT), f).unwrap();
    assert_eq!(d.fund.balance_cents, 20_000);
    assert!(d.can_manage);
    assert_eq!(d.entries[0].kind, EntryKind::TopUp);
    assert_eq!(audits(&s, "petty_cash.top_up"), 1);
    // A manager can't top up or set up a fund.
    assert!(matches!(
        top_up(
            &s.conn,
            &at(MANAGER),
            &TopUpInput {
                fund_id: f,
                amount_cents: 100,
                bank_account_id: bank(&s),
            },
        ),
        Err(CoreError::Denied(_))
    ));
    assert!(matches!(
        open_fund(&s.conn, &at(MANAGER), s.location_2, "Tin"),
        Err(CoreError::Denied(_))
    ));
    // One fund per location.
    assert!(open_fund(&s.conn, &at(ACCOUNTANT), s.location_1, "Second").is_err());
}

#[test]
fn a_manager_records_a_purchase_with_a_receipt() {
    let s = sample();
    let f = funded(&s);
    let id = buy(&s, MANAGER, f, 4_000).unwrap();
    assert_eq!(balance(&s, "1060"), 16_000);
    assert_eq!(balance(&s, "6200"), 4_000);
    let unit: i64 = s
        .conn
        .query_row(
            "SELECT l.unit_id FROM journal_line l JOIN petty_cash_entry e
               ON e.journal_id = l.journal_id WHERE e.id = ?1 LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(unit, s.location_1);
    let d = fund(&s.conn, &at(MANAGER), f).unwrap();
    assert_eq!(d.fund.balance_cents, 16_000);
    assert_eq!(d.entries[0].amount_cents, -4_000);
    assert!(d.can_purchase && !d.can_manage);
    assert_eq!(d.purchase_limit_cents, Some(50_000));
    assert_eq!(audits(&s, "petty_cash.purchase"), 1);
}

#[test]
fn a_purchase_over_the_limit_is_refused_with_the_limit_named() {
    let s = sample();
    let f = funded(&s);
    crate::limits::set(
        &s.conn,
        &ctx(OWNER),
        s.company_a,
        crate::limits::LimitKind::Expense,
        crate::access::Role::LocationManager,
        Some(3_000),
    )
    .unwrap();
    match buy(&s, MANAGER, f, 4_000) {
        Err(CoreError::Invalid(m)) => assert!(m.contains("$30.00"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(balance(&s, "1060"), 20_000);
}

#[test]
fn the_fund_never_goes_negative_and_staff_cannot_buy() {
    let s = sample();
    let f = funded(&s);
    match buy(&s, ACCOUNTANT, f, 20_001) {
        Err(CoreError::Invalid(m)) => assert!(m.contains("top it up"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert!(matches!(buy(&s, STAFF, f, 100), Err(CoreError::Denied(_))));
    // Someone else's receipt is refused.
    let other = receipt(&s, OWNER);
    assert!(matches!(
        purchase(
            &s.conn,
            &at(MANAGER),
            &PurchaseInput {
                fund_id: f,
                amount_cents: 100,
                description: "x".into(),
                account_id: account(&s, "6200"),
                receipt_file_id: other,
            },
        ),
        Err(CoreError::Denied(_))
    ));
}

#[test]
fn a_count_posts_the_difference_to_over_and_short() {
    let s = sample();
    let f = funded(&s);
    buy(&s, MANAGER, f, 4_000).unwrap();
    // $160 expected, $155 counted: $5 short.
    count(&s.conn, &at(ACCOUNTANT), f, 15_500).unwrap();
    assert_eq!(balance(&s, "6950"), 500);
    assert_eq!(balance(&s, "1060"), 15_500);
    let d = fund(&s.conn, &at(ACCOUNTANT), f).unwrap();
    assert_eq!(d.fund.balance_cents, 15_500);
    assert_eq!(d.entries[0].description, "Counted, $5.00 short");
    // A matching count posts nothing but is kept and audited.
    count(&s.conn, &at(ACCOUNTANT), f, 15_500).unwrap();
    assert_eq!(
        fund(&s.conn, &at(ACCOUNTANT), f).unwrap().entries[0].journal_id,
        None
    );
    assert_eq!(audits(&s, "petty_cash.count"), 2);
    // Over: $2 more than expected.
    count(&s.conn, &at(ACCOUNTANT), f, 15_700).unwrap();
    assert_eq!(balance(&s, "6950"), 300);
    assert!(matches!(
        count(&s.conn, &at(MANAGER), f, 0),
        Err(CoreError::Denied(_))
    ));
}

#[test]
fn an_archived_location_takes_no_entries() {
    let s = sample();
    let f = funded(&s);
    s.conn
        .execute(
            "UPDATE node SET status = 'archived' WHERE id = ?1",
            [s.location_1],
        )
        .unwrap();
    match buy(&s, ACCOUNTANT, f, 100) {
        Err(CoreError::Invalid(m)) => assert!(m.contains("archived"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn funds_lists_only_what_the_caller_may_see() {
    let s = sample();
    funded(&s);
    assert_eq!(funds(&s.conn, &at(MANAGER), None).unwrap().len(), 1);
    assert_eq!(funds(&s.conn, &at(STAFF), None).unwrap().len(), 0);
    assert!(funds(&s.conn, &at(STAFF), Some(s.location_1)).is_err());
}

#[test]
fn a_count_far_off_waits_for_someone_elses_review() {
    let s = sample();
    let f = funded(&s);
    // $200 expected, $0 counted: posts nothing until reviewed (#199).
    let id = count(&s.conn, &at(ACCOUNTANT), f, 0).unwrap();
    assert_eq!(balance(&s, "6950"), 0);
    let d = fund(&s.conn, &at(ACCOUNTANT), f).unwrap();
    assert_eq!(d.fund.balance_cents, 20_000);
    assert_eq!(d.entries[0].pending_cents, Some(-20_000));
    let owner_tasks: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM task WHERE assignee = ?1 AND record = ?2",
            (OWNER, format!("petty_cash_entry:{id}")),
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owner_tasks, 1);
    // Not by whoever counted, nor by a manager; the owner accepts it.
    assert!(review_count(&s.conn, &at(ACCOUNTANT), id).is_err());
    assert!(review_count(&s.conn, &at(MANAGER), id).is_err());
    review_count(&s.conn, &at(OWNER), id).unwrap();
    assert_eq!(balance(&s, "6950"), 20_000);
    assert_eq!(
        fund(&s.conn, &at(ACCOUNTANT), f)
            .unwrap()
            .fund
            .balance_cents,
        0
    );
    assert!(review_count(&s.conn, &at(OWNER), id).is_err(), "once");
}

#[test]
fn a_receipt_backs_one_expense_only() {
    let s = sample();
    let f = funded(&s);
    let r = receipt(&s, MANAGER);
    let with = |file| {
        purchase(
            &s.conn,
            &at(MANAGER),
            &PurchaseInput {
                fund_id: f,
                amount_cents: 1_000,
                description: "Paper".into(),
                account_id: account(&s, "6200"),
                receipt_file_id: file,
            },
        )
    };
    with(r).unwrap();
    assert!(matches!(with(r), Err(CoreError::Invalid(_))), "#199");
}
