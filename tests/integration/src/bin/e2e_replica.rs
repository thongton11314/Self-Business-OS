//! Local replica for the browser tests (#51).
//!
//! Starts PocketIC in live mode with an HTTP gateway, installs the organization
//! canister built from this checkout, makes the test identity its owner, prints
//! one JSON line (`{"gateway": ..., "organization": ...}`) and keeps running
//! until it is killed. `frontend/e2e/replica.mjs` starts it for Playwright.
//!
//! Usage: e2e_replica <owner principal> [port] [--scenario] [--until=YYYY-MM-DD]
//!
//! `--scenario` loads the real-world scenario (#430, #555, `docs/scenario.md`)
//! first, so the app opens on three months of activity across four companies,
//! with the test identity as their owner. Loading takes several minutes.
//! `--until=` carries the shops' daily activity (sales, drawers, shifts and
//! clock-ins, claims, bills) on past November to that day, so Today and
//! this-week screens have numbers when the replica opens on the real date.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::scenario::{self, driver::PicDriver};
use integration_tests::{
    built_wasm, call_update, install_with_env, new_pic, test_controller, TEST_APP_ORIGIN,
};
use organization::api::{ApiResult, BootstrapRequest};
use pocket_ic::EnvironmentVariable;

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let with_scenario = all.iter().any(|a| a == "--scenario");
    let until = all
        .iter()
        .find_map(|a| a.strip_prefix("--until=").map(str::to_string));
    let mut args = all
        .into_iter()
        .filter(|a| a != "--scenario" && !a.starts_with("--until="));
    let owner = Principal::from_text(
        args.next()
            .expect("usage: e2e_replica <owner principal> [port]"),
    )
    .expect("owner principal");
    let port = args.next().map(|p| p.parse::<u16>().expect("port"));

    let mut pic = new_pic();
    if with_scenario {
        // The scenario's clock starts the week before its setup.
        pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(scenario::at(
            "2026-08-23",
            9,
            0,
        )));
    }
    let controller = test_controller();
    // The browser tests run the app at localhost:4173 (frontend/e2e/replica.mjs);
    // Face ID for clock-in (#444) works only at addresses the canister knows.
    let organization = install_with_env(
        &pic,
        controller,
        built_wasm("organization"),
        vec![EnvironmentVariable {
            name: "BOS_TEST_ORIGIN".into(),
            value: "http://localhost:4173".into(),
        }],
    );
    call_update::<ApiResult<u64>>(
        &pic,
        organization,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: if with_scenario {
                "Riverbend Holdings"
            } else {
                "Sample Org"
            }
            .into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .expect("bootstrap the test owner");
    if with_scenario {
        let d = PicDriver::new(&pic, organization, owner, TEST_APP_ORIGIN);
        let o = match &until {
            Some(day) => scenario::load_until(&d, day),
            None => scenario::load(&d),
        };
        eprintln!(
            "scenario v{} loaded: {:?}",
            scenario::SCENARIO_VERSION,
            o.counts
        );
    }

    let gateway = pic.make_live(port);
    println!(
        "E2E_REPLICA {{\"gateway\":\"{}\",\"organization\":\"{}\"}}",
        gateway.as_str().trim_end_matches('/'),
        organization.to_text()
    );
    loop {
        std::thread::park();
    }
}
