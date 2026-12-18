//! The staging run of the scenario (#431), rehearsed on a local replica that
//! behaves like the network: the clock never jumps, calls take a couple of
//! seconds, and only the app's real 24-hour waits pass between the stages.
//! The organization is already in use, as staging is, and nobody signs as the
//! owner except for the one Admin grant the owner makes in the app.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::scenario::driver::{read, PicDriver};
use integration_tests::scenario::{self, check, data, load_live, load_live_only, Stage, OWNER};
use integration_tests::*;
use organization::api::*;
use organization::metrics_api::InvariantsView;

/// Waits out the app's 24-hour delay, as the days between the staging stages do.
fn a_day_later(pic: &pocket_ic::PocketIc) {
    pic.advance_time(std::time::Duration::from_secs(25 * 3600));
    for _ in 0..5 {
        pic.tick();
    }
}

#[test]
fn the_staging_run_works_without_moving_the_clock() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    // Staging keeps the real per-person call limits (#453), so this run does too.
    call_update::<ApiResult<organization::call_limits::CallLimits>>(
        &pic,
        id,
        controller,
        "set_call_limits",
        (organization::call_limits::CallLimits::default(),),
    )
    .unwrap();
    let owner = user("scenario-owner");
    // Today on staging: after the quarter the scenario dates its records in.
    pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(scenario::at(
        "2026-12-15",
        9,
        0,
    )));
    pic.tick();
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
    // Staging already has the owner's own job titles; one shares a scenario name.
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_job_title",
        (JobTitleView {
            id: None,
            // Same name in another case, as on staging (names are unique ignoring case).
            name: data::TITLES[0].0.to_uppercase(),
            pay_type: PayTypeKey::Hourly,
            pay_min_cents: None,
            pay_max_cents: None,
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: RoleKey::Staff,
            archived: false,
        },),
    )
    .unwrap();
    let d = PicDriver::new(&pic, id, owner, TEST_APP_ORIGIN).like_the_network();

    // The owner grants the runner Admin in the app; it starts a day later.
    let nodes: ApiResult<Vec<NodeView>> = read(&d, OWNER, "list_nodes", ());
    let root = nodes
        .unwrap()
        .into_iter()
        .find(|n| n.parent_id.is_none())
        .unwrap()
        .id;
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: integration_tests::scenario::driver::Driver::principal(&d, data::RUNNER),
            role: RoleKey::Admin,
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    a_day_later(&pic);

    let setup = load_live(&d, Stage::Setup);
    eprintln!("setup: {:#?}", setup.counts);
    assert_eq!(setup.counts["people joined"], 29);
    // A setup run again (after a stop on staging) adds nothing twice.
    let again = load_live(&d, Stage::Setup);
    assert_eq!(again.counts["people joined"], 29);
    assert_eq!(again.companies, setup.companies);
    assert_eq!(again.places, setup.places);
    // The runner is a Global Admin, so since 0088 the access it gives starts
    // at once, like the owner's: no same-day wait to check here any more (#571).
    a_day_later(&pic);

    // Staging already holds an earlier version's quarter for the first three
    // companies (#555): load those first, as that version did ...
    let old = load_live_only(&d, Stage::Quarter, Some(&["lotus", "crumb", "bluebonnet"]));
    eprintln!("earlier quarter: {:#?}", old.counts);
    let failed: Vec<_> = check::check(&d, &old, Some(own), &scenario::live_people())
        .into_iter()
        .filter(|c| !c.passed)
        .collect();
    assert!(failed.is_empty(), "failed checks: {failed:#?}");

    // ... then the quarter stage again loads only the company that is new.
    let o = load_live(&d, Stage::Quarter);
    eprintln!("quarter: {:#?}", o.counts);
    assert_eq!(o.only, Some(vec!["taproom"]));
    // The loans are entered with the bar's draft system (#676).
    assert_eq!(o.counts.get("loans"), Some(&2), "{:?}", o.counts);
    let failed: Vec<_> = check::check(&d, &o, Some(own), &scenario::live_people())
        .into_iter()
        .filter(|c| !c.passed)
        .collect();
    assert!(failed.is_empty(), "failed checks: {failed:#?}");

    // A third run finds nothing left to load and doubles nothing.
    // The catch-up (#571) filled the earlier companies on the first run and the
    // bar on the second.
    for what in [
        "shifts from the sheet",
        "sales days this month",
        "wage journals",
        "customers",
        "petty cash funds",
        "budgets submitted",
        "time off asked",
        // #676: the owner's part by the runner, and loans.
        "budgets decided",
        "what-ifs saved",
        "directives sent",
        "announcements sent",
        "training programs published",
        "home targets",
    ] {
        assert!(
            old.counts.get(what).is_some_and(|n| *n > 0),
            "{what}: {:?}",
            old.counts
        );
    }
    assert!(old.counts["invoices"] > 0 && old.counts["reviews opened"] > 0);
    for what in [
        "shifts from the sheet",
        "sales days this month",
        "wage journals",
        "budgets submitted",
    ] {
        assert!(
            o.counts.get(what).is_some_and(|n| *n > 0),
            "taproom {what}: {:?}",
            o.counts
        );
    }

    // A third run finds everything there and adds nothing.
    let again = load_live(&d, Stage::Quarter);
    assert_eq!(again.only, Some(vec![]));
    assert_eq!(again.counts.get("bills"), None);
    for what in [
        "shifts from the sheet",
        "wage journals",
        "customers",
        "petty cash funds",
        "budgets submitted",
        "time off asked",
        "reviews opened",
        "items handed out",
        "documents signed",
        "bank months signed off",
        "sales",
        "sales days this month",
        "hires asked",
        "license types",
        "repeating bills",
        "last days recorded",
        "budgets decided",
        "what-ifs saved",
        "directives sent",
        "announcements sent",
        "training programs published",
        "home targets",
        "loans",
        "pay periods posted",
        "open shifts posted",
        "availability set",
    ] {
        assert_eq!(
            again.counts.get(what),
            None,
            "{what} again: {:?}",
            again.counts
        );
    }

    // The history stage (#676), here only its last few days: the shops' files
    // load once, and a second run finds every day in and adds nothing.
    let history = scenario::history_live(&d, "2026-07-29");
    assert!(
        history.counts.get("history sales").is_some_and(|n| *n > 0),
        "{:?}",
        history.counts
    );
    let again = scenario::history_live(&d, "2026-07-29");
    assert_eq!(
        again.counts.get("history sales"),
        Some(&0),
        "{:?}",
        again.counts
    );

    let inv: InvariantsView =
        call_query::<ApiResult<InvariantsView>>(&pic, id, controller, "invariants", ()).unwrap();
    assert!(inv.books_balance, "unbalanced: {:?}", inv.unbalanced);
}
