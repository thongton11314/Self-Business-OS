//! Cycle-cost guards (#155). Catch background burn and expensive upgrades before
//! they reach staging or production. PocketIC charges like a 13-node application
//! subnet; the numbers in `docs/hosting-incidents.md` come from here.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::{call_update as update, *};
use organization::api::*;
use pocket_ic::PocketIc;
use std::time::Duration;

/// Most an idle canister may burn in 50 one-second rounds. Idle storage costs
/// about 1M here; a timer that re-arms every round costs hundreds of millions
/// (the email timer bug, #151: ~990M).
const IDLE_BURN_LIMIT: u128 = 50_000_000;
/// Most one upgrade of a backend canister may cost. The organization canister
/// measured ~14B on 2026-12-13 (6.2 MB Wasm, SQLite, migrations check).
const UPGRADE_LIMIT: u128 = 30_000_000_000;

fn burn(pic: &PocketIc, id: Principal, rounds: usize) -> u128 {
    let before = pic.cycle_balance(id);
    for _ in 0..rounds {
        pic.advance_time(Duration::from_secs(1));
        pic.tick();
    }
    before.saturating_sub(pic.cycle_balance(id))
}

#[test]
fn backend_canisters_burn_nothing_while_idle() {
    let pic = new_pic();
    let controller = test_controller();
    let ids: Vec<(&str, Principal)> = BACKEND_CANISTERS
        .iter()
        .map(|&name| (name, install(&pic, controller, built_wasm(name))))
        .collect();

    // Put the organization canister in the state staging is in: an owner, and an
    // email queued with email not connected.
    let (_, org) = ids.iter().find(|(n, _)| *n == "organization").unwrap();
    let owner = user("owner");
    update::<ApiResult<u64>>(
        &pic,
        *org,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .expect("bootstrap");
    update::<ApiResult<u64>>(
        &pic,
        *org,
        owner,
        "send_email_confirmation",
        ("owner@example.com", TEST_APP_ORIGIN),
    )
    .unwrap();

    // Let startup work and anything just kicked finish first.
    for &(_, id) in &ids {
        burn(&pic, id, 10);
    }
    for &(name, id) in &ids {
        let spent = burn(&pic, id, 50);
        assert!(
            spent <= IDLE_BURN_LIMIT,
            "{name} burned {spent} cycles in 50 idle rounds (limit {IDLE_BURN_LIMIT}): a timer or job keeps running with nothing to do"
        );
    }
}

#[test]
fn upgrades_stay_under_their_cycle_budget() {
    let pic = new_pic();
    let controller = test_controller();
    for name in BACKEND_CANISTERS {
        let id = install(&pic, controller, built_wasm(name));
        burn(&pic, id, 5);
        let before = pic.cycle_balance(id);
        upgrade(&pic, controller, id, built_wasm(name));
        let spent = before.saturating_sub(pic.cycle_balance(id));
        println!("{name}: upgrade cost {spent} cycles");
        assert!(
            spent <= UPGRADE_LIMIT,
            "upgrading {name} cost {spent} cycles (limit {UPGRADE_LIMIT}); see docs/hosting-incidents.md"
        );
    }
}
