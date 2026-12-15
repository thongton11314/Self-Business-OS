//! The real-world scenario end to end (#430): three companies, six places and
//! 23 people run September to November 2026 through the canister's public
//! methods, then the books, reports and access are checked against what the
//! scenario expects from its own data. See `docs/scenario.md`.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;

use integration_tests::scenario::driver::{read, PicDriver};
use integration_tests::scenario::{self, check, data, Outcome, OWNER, SCENARIO_VERSION};
use integration_tests::*;
use organization::api::*;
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

    // Books, reports and access match what the scenario did.
    let people: Vec<&data::Person> = data::PEOPLE.iter().collect();
    let failed: Vec<_> = check::check(&d, &o, Some(own), &people)
        .into_iter()
        .filter(|c| !c.passed)
        .collect();
    assert!(failed.is_empty(), "failed checks: {failed:#?}");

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
}
