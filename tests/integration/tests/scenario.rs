//! The real-world scenario end to end (#430): three companies, six places and
//! 23 people run September to November 2026 through the canister's public
//! methods, then the books, reports and access are checked against what the
//! scenario expects from its own data. See `docs/scenario.md`.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;

use integration_tests::scenario::driver::{call, read, Driver, PicDriver};
use integration_tests::scenario::{self, data, Outcome, OWNER, SCENARIO_VERSION};
use integration_tests::*;
use organization::api::*;
use organization::books_api::*;
use organization::metrics_api::InvariantsView;

/// Balances (debit minus credit) by account code, September to November.
fn balances(d: &dyn Driver, company: u64) -> BTreeMap<String, i64> {
    let codes: BTreeMap<u64, String> = scenario::accounts(d, company)
        .into_iter()
        .map(|(code, id)| (id, code))
        .collect();
    let rows: ApiResult<Vec<TrialBalanceRow>> = read(
        d,
        "morgan-ellis",
        "trial_balance",
        (company, None::<u64>, 202_608u32, 202_611u32),
    );
    rows.expect("trial balance")
        .into_iter()
        .map(|r| {
            (
                codes[&r.account_id].clone(),
                r.debit_cents as i64 - r.credit_cents as i64,
            )
        })
        .collect()
}

fn run() -> (pocket_ic::PocketIc, candid::Principal, candid::Principal) {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("scenario-owner");
    // The organization already exists with its owner, as on staging, and has
    // the owner's own company, which the scenario must leave alone.
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Riverbend Holdings".into(),
            time_zone: data::TZ.into(),
        },),
    )
    .unwrap();
    (pic, id, owner)
}

#[test]
fn a_real_quarter_runs_end_to_end() {
    let (pic, id, owner) = run();
    // Start the clock just before the scenario's setup week.
    pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(scenario::at(
        "2026-08-23",
        9,
        0,
    )));
    let own = call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Owner's Own Studio LLC".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: data::TZ.into(),
        },),
    )
    .unwrap();

    let d = PicDriver::new(&pic, id, owner, TEST_APP_ORIGIN);
    let o: Outcome = scenario::load(&d);

    eprintln!("scenario v{SCENARIO_VERSION}: {:#?}", o.counts);
    let calls: u32 = d.calls.borrow().values().sum();
    eprintln!("update calls: {calls}");

    // The same seed makes the same quarter: these numbers change only when the
    // scenario does (bump SCENARIO_VERSION and docs/scenario.md with them).
    let pinned: BTreeMap<&str, u64> = [
        ("bank lines matched", 565),
        ("bills", 127),
        ("claims", 55),
        ("claims approved", 55),
        ("clock-ins", 130),
        ("companies", 3),
        ("invoices", 12),
        ("journals", 3),
        ("locations", 6),
        ("months closed", 9),
        ("people joined", 22),
        ("sales", 28_891),
        ("timesheets approved", 28),
    ]
    .into_iter()
    .collect();
    assert_eq!(
        o.counts, pinned,
        "scenario v{SCENARIO_VERSION} made different records"
    );

    // Structure: 3 companies, 6 locations, everyone hired.
    assert_eq!(o.companies.len(), 3);
    assert_eq!(o.places.len(), 6);
    assert_eq!(o.people.len(), data::PEOPLE.len());

    // Books balance and the canister's own invariants hold.
    let inv: InvariantsView =
        call_query::<ApiResult<InvariantsView>>(&pic, id, test_controller(), "invariants", ())
            .unwrap();
    assert!(inv.books_balance, "unbalanced: {:?}", inv.unbalanced);

    // Each company's balances match what the scenario did.
    for c in data::COMPANIES {
        let company = o.companies[c.key];
        let got = balances(&d, company);
        let total: i64 = got.values().sum();
        assert_eq!(total, 0, "{}: debits equal credits", c.name);
        for (code, want) in &o.expected[c.key].by_code {
            assert_eq!(
                got.get(*code).copied().unwrap_or(0),
                *want,
                "{}: account {code}",
                c.name
            );
        }
        // Revenue on the P&L equals sales plus invoices.
        let want_revenue = -o.expected[c.key].by_code.get("4000").copied().unwrap_or(0);
        let pl: ApiResult<StatementView> = read(
            &d,
            "morgan-ellis",
            "statement",
            (StatementRequest {
                scope: ReportScopeKey::Company(company),
                kind: StatementKind::ProfitAndLoss,
                basis: ReportBasis::Accrual,
                from_period: 202_609,
                to_period: 202_611,
            },),
        );
        let pl = pl.expect("P&L");
        let revenue: i64 = pl
            .lines
            .iter()
            .filter(|l| l.section == StatementSection::Revenue)
            .map(|l| l.amount_cents)
            .sum();
        assert_eq!(revenue, want_revenue, "{}: revenue on the P&L", c.name);
    }

    // The owner's own company is untouched.
    let own_tb: ApiResult<Vec<TrialBalanceRow>> = read(
        &d,
        OWNER,
        "trial_balance",
        (own, None::<u64>, 202_601u32, 202_612u32),
    );
    assert!(own_tb
        .unwrap()
        .iter()
        .all(|r| r.debit_cents == 0 && r.credit_cents == 0));

    // Scope: a location manager sees only their place; staff can't read books.
    let plano = o.places["plano"];
    let frisco = o.places["frisco"];
    let mine: ApiResult<StatementView> = read(
        &d,
        "tina-vo",
        "statement",
        (StatementRequest {
            scope: ReportScopeKey::Unit(plano),
            kind: StatementKind::ProfitAndLoss,
            basis: ReportBasis::Accrual,
            from_period: 202_609,
            to_period: 202_611,
        },),
    );
    assert!(mine.is_ok(), "manager reads their own place: {mine:?}");
    let other: ApiResult<StatementView> = read(
        &d,
        "tina-vo",
        "statement",
        (StatementRequest {
            scope: ReportScopeKey::Unit(frisco),
            kind: StatementKind::ProfitAndLoss,
            basis: ReportBasis::Accrual,
            from_period: 202_609,
            to_period: 202_611,
        },),
    );
    assert!(matches!(other, Err(ApiError::Denied(_))), "{other:?}");
    let staff: ApiResult<Vec<TrialBalanceRow>> = read(
        &d,
        "mai-nguyen",
        "trial_balance",
        (o.companies["lotus"], None::<u64>, 202_609u32, 202_611u32),
    );
    assert!(staff.is_err());
    let own_seen: ApiResult<Vec<TrialBalanceRow>> = read(
        &d,
        "priya-nair",
        "trial_balance",
        (own, None::<u64>, 202_601u32, 202_612u32),
    );
    assert!(
        own_seen.is_err(),
        "the scenario's accountant can't read the owner's own company"
    );

    // Home works for every role.
    for p in data::PEOPLE {
        let home: ApiResult<organization::home_api::HomeView> = call(&d, p.slug, "home", ());
        assert!(home.is_ok(), "{} opens Home: {home:?}", p.name);
    }
}
