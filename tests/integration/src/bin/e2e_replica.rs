//! Local replica for the browser tests (#51).
//!
//! Starts PocketIC in live mode with an HTTP gateway, installs the organization
//! canister built from this checkout, makes the test identity its owner, prints
//! one JSON line (`{"gateway": ..., "organization": ...}`) and keeps running
//! until it is killed. `frontend/e2e/replica.mjs` starts it for Playwright.
//!
//! Usage: e2e_replica <owner principal> [port]
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::{built_wasm, call_update, install, new_pic, test_controller};
use organization::api::{ApiResult, BootstrapRequest};

fn main() {
    let mut args = std::env::args().skip(1);
    let owner = Principal::from_text(
        args.next()
            .expect("usage: e2e_replica <owner principal> [port]"),
    )
    .expect("owner principal");
    let port = args.next().map(|p| p.parse::<u16>().expect("port"));

    let mut pic = new_pic();
    let controller = test_controller();
    let organization = install(&pic, controller, built_wasm("organization"));
    call_update::<ApiResult<u64>>(
        &pic,
        organization,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .expect("bootstrap the test owner");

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
