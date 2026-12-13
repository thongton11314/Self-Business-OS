use super::*;
use crate::bank::{self, AccountInput, AccountKind, UnitFrom};
use crate::feeds;
use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, ADMIN, NOW, OWNER};
use crate::simplefin::fixtures::ACCOUNTS;

fn bank_account(s: &Sample, entity: i64, unit: i64) -> i64 {
    let cash: i64 = s
        .conn
        .query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '1000'",
            [entity],
            |r| r.get(0),
        )
        .unwrap();
    bank::save_account(
        &s.conn,
        &ctx(ACCOUNTANT),
        &AccountInput {
            id: None,
            legal_entity_id: entity,
            name: "Operating".into(),
            institution: "Sample Bank".into(),
            last4: "1234".into(),
            kind: AccountKind::Checking,
            ledger_account_id: cash,
            first_unit: Some(UnitFrom {
                effective_on: "2026-01-01".into(),
                unit_id: unit,
            }),
        },
    )
    .unwrap()
}

fn seen(s: &Sample) {
    let (a, _) = simplefin::parse_accounts(200, ACCOUNTS.as_bytes()).unwrap();
    remember_simplefin(&s.conn, NOW, &a).unwrap();
}

fn ids(v: &[simplefin::Account]) -> Vec<&str> {
    v.iter().map(|a| a.id.as_str()).collect()
}

#[test]
fn each_company_sees_and_links_only_its_own_feed_accounts() {
    let s = sample();
    seen(&s);
    let a_acct = bank_account(&s, s.company_a, s.location_1);
    // Unassigned: not in any company's picker; the owner and admins see them
    // on their list.
    assert!(simplefin_picker(&s.conn, &ctx(ACCOUNTANT), s.company_a)
        .unwrap()
        .is_empty());
    assert!(all(&s.conn, &ctx(OWNER))
        .unwrap()
        .iter()
        .all(|a| a.legal_entity_id.is_none()));
    // An accountant can't link an unassigned account.
    assert!(matches!(
        feeds::link(
            &s.conn,
            &ctx(ACCOUNTANT),
            a_acct,
            feeds::Provider::SimpleFin,
            "ACT-1",
            ""
        ),
        Err(CoreError::Denied(_))
    ));
    // Only the owner and admins assign.
    assert!(assign(
        &s.conn,
        &ctx(ACCOUNTANT),
        feeds::Provider::SimpleFin,
        "ACT-1",
        Some(s.company_a)
    )
    .is_err());
    assign(
        &s.conn,
        &ctx(OWNER),
        feeds::Provider::SimpleFin,
        "ACT-1",
        Some(s.company_a),
    )
    .unwrap();
    assign(
        &s.conn,
        &ctx(ADMIN),
        feeds::Provider::SimpleFin,
        "ACT-2",
        Some(s.company_b),
    )
    .unwrap();
    // A's accountant sees A's account, not B's.
    assert_eq!(
        ids(&simplefin_picker(&s.conn, &ctx(ACCOUNTANT), s.company_a).unwrap()),
        vec!["ACT-1"]
    );
    // B's account can't be linked to A's bank account, even by the owner.
    {
        let who = ACCOUNTANT;
        assert!(matches!(
            feeds::link(
                &s.conn,
                &ctx(who),
                a_acct,
                feeds::Provider::SimpleFin,
                "ACT-2",
                ""
            ),
            Err(CoreError::Denied(_))
        ));
    }
    feeds::link(
        &s.conn,
        &ctx(ACCOUNTANT),
        a_acct,
        feeds::Provider::SimpleFin,
        "ACT-1",
        "",
    )
    .unwrap();
    // A linked account can't move to another company until it's unlinked.
    assert!(assign(
        &s.conn,
        &ctx(OWNER),
        feeds::Provider::SimpleFin,
        "ACT-1",
        Some(s.company_b)
    )
    .is_err());
    assert!(assign(
        &s.conn,
        &ctx(OWNER),
        feeds::Provider::SimpleFin,
        "ACT-1",
        None
    )
    .is_err());
    feeds::unlink(&s.conn, &ctx(ACCOUNTANT), a_acct).unwrap();
    assign(
        &s.conn,
        &ctx(OWNER),
        feeds::Provider::SimpleFin,
        "ACT-1",
        None,
    )
    .unwrap();
    // Not a company; an unknown account.
    assert!(assign(
        &s.conn,
        &ctx(OWNER),
        feeds::Provider::SimpleFin,
        "ACT-1",
        Some(s.location_1)
    )
    .is_err());
    assert!(assign(
        &s.conn,
        &ctx(OWNER),
        feeds::Provider::SimpleFin,
        "NOPE",
        Some(s.company_a)
    )
    .is_err());
    // Assignments are audited.
    let n: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'bank.feed.assign'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 3);
    // The admin list shows every account with its company.
    let all = all(&s.conn, &ctx(OWNER)).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(
        all.iter()
            .find(|a| a.id == "ACT-2")
            .unwrap()
            .legal_entity_id,
        Some(s.company_b)
    );
    assert!(super::all(&s.conn, &ctx(ACCOUNTANT)).is_err());
}

#[test]
fn simplefin_requests_stop_at_the_daily_budget_and_resume_tomorrow() {
    let s = sample();
    let day = 86_400 * 1_000_000_000u64;
    let t = 20_000 * day + 3600 * 1_000_000_000;
    for _ in 0..3 {
        spend_simplefin(&s.conn, t, REPLICATED_REQUESTS).unwrap();
    }
    // 21 used: three single requests fit, a fourth read doesn't.
    assert!(spend_simplefin(&s.conn, t, REPLICATED_REQUESTS).is_err());
    for _ in 0..3 {
        spend_simplefin(&s.conn, t, 1).unwrap();
    }
    let err = spend_simplefin(&s.conn, t, 1).unwrap_err();
    assert!(err.to_string().contains("tomorrow"));
    // The next UTC day starts fresh.
    spend_simplefin(&s.conn, t + day, REPLICATED_REQUESTS).unwrap();
}

#[test]
fn the_picker_cache_goes_stale_after_twelve_hours() {
    let s = sample();
    assert!(simplefin_cache_stale(&s.conn, NOW).unwrap());
    seen(&s);
    assert!(!simplefin_cache_stale(&s.conn, NOW + CACHE_NS).unwrap());
    assert!(simplefin_cache_stale(&s.conn, NOW + CACHE_NS + 1).unwrap());
}
