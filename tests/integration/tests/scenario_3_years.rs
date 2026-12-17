//! The real-world scenario with three years of sales behind it (#676), run on
//! demand: `cargo test -p integration-tests --test scenario_3_years -- --ignored`.
//! Based on the quarter test: four companies, eight
//! places and 29 people run September to November 2026 through the canister's public
//! methods, then the books, reports and access are checked against what the
//! scenario expects from its own data. See `docs/scenario.md`.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::scenario::driver::{read, PicDriver};
use integration_tests::scenario::{self, check, data, Outcome, OWNER, SCENARIO_VERSION};
use integration_tests::*;
use organization::api::*;
use organization::books_api::ReportScopeKey;
use organization::insights_api::InsightsView;
use organization::loyalty_api::LoyaltyView;
use organization::metrics_api::InvariantsView;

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

/// From January 2024, the salons', bakeries' and bars' sales files (with the
/// salons' and bakeries' regulars) run up to the quarter; then the quarter as usual.
#[test]
#[ignore = "about an hour; run on demand (docs/scenario.md)"]
fn three_years_of_sales_then_the_quarter() {
    let (pic, id, owner) = run();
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
    let started = std::time::Instant::now();
    let o: Outcome = scenario::load_with_history(&d, Some("2024-01-01"), scenario::LAST_DAY);
    let calls: u32 = d.calls.borrow().values().sum();
    let cycles = pic.cycle_balance(id);
    eprintln!(
        "scenario v{SCENARIO_VERSION} with 3 years: {:#?}\nupdate calls: {calls}, took {:?}, cycles left {cycles}",
        o.counts,
        started.elapsed()
    );
    assert!(o.counts["history sales"] > 300_000, "{:?}", o.counts);
    assert!(
        o.counts["history customer visits"] > 30_000,
        "{:?}",
        o.counts
    );

    let inv: InvariantsView =
        call_query::<ApiResult<InvariantsView>>(&pic, id, test_controller(), "invariants", ())
            .unwrap();
    assert!(inv.books_balance, "unbalanced: {:?}", inv.unbalanced);
    let people: Vec<&data::Person> = data::PEOPLE.iter().collect();
    let failed: Vec<_> = check::check(&d, &o, Some(own), &people)
        .into_iter()
        .filter(|c| !c.passed)
        .collect();
    assert!(failed.is_empty(), "failed checks: {failed:#?}");

    // Years behind the screens: Insights has 2024 and 2025 revenue, and loyalty
    // has a repeat rate (visits 91 to 180 days back) and a year-earlier one.
    let plano = o.places["plano"];
    let ins: InsightsView = read::<ApiResult<InsightsView>>(
        &d,
        OWNER,
        "insights",
        (ReportScopeKey::Unit(plano), 202_611u32),
    )
    .unwrap();
    for year in [2024, 2025] {
        assert!(
            ins.years
                .iter()
                .any(|y| y.year == year && y.revenue_cents > 0),
            "no {year} revenue: {:?}",
            ins.years
        );
    }
    let l: LoyaltyView = read::<ApiResult<LoyaltyView>>(
        &d,
        OWNER,
        "customer_loyalty",
        (ReportScopeKey::Unit(plano),),
    )
    .unwrap();
    assert!(
        l.repeat_base > 0 && l.repeat_returned > 0 && l.repeat_base_prior > 0,
        "{l:?}"
    );
    assert!(l.at_risk_total >= 1, "{l:?}");
}
