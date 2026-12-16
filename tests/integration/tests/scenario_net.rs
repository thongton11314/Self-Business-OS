//! The staging runner's own path (#431): icp-cli signing each person's calls
//! over HTTP, against a local replica in live mode. Needs icp-cli, so it runs
//! by hand before a staging run:
//! `ICP_BIN=$(which icp) cargo test -p integration-tests --test scenario_net -- --ignored`
#![cfg(not(target_arch = "wasm32"))]

use std::time::Duration;

use integration_tests::scenario::driver::Driver;
use integration_tests::scenario::net::{NetConfig, NetDriver};
use integration_tests::scenario::{data, load_live, Stage};
use integration_tests::*;
use organization::api::*;

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
#[ignore = "needs icp-cli (ICP_BIN); run by hand before a staging run"]
fn the_runner_signs_calls_through_icp_cli() {
    let icp = std::env::var("ICP_BIN").expect("ICP_BIN");
    let mut pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("scenario-owner");
    // Signed calls expire a few minutes after the signer's clock, so the
    // replica starts two days back and its 24-hour waits end near real time.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        (now - Duration::from_secs(51 * 3600)).as_nanos() as u64,
    ));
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
    // The replica's clock starts two days back: signed calls expire a few
    // minutes after the signer's clock, and live mode jumps to real time, so the
    // Admin grant's 24 hours pass before the gateway opens.
    let port = free_port();
    let url = format!("http://127.0.0.1:{port}/");
    let d = NetDriver::new(NetConfig {
        icp: icp.into(),
        canister: id,
        network: vec!["-n".into(), url, "-k".into(), "fetch".into()],
        origin: TEST_APP_ORIGIN.into(),
        secret: "local rehearsal only".into(),
        settle: Duration::from_secs(20),
    });
    let runner = d.principal(data::RUNNER);
    let nodes: Vec<NodeView> =
        call_query::<ApiResult<Vec<NodeView>>>(&pic, id, owner, "list_nodes", ()).unwrap();
    let root = nodes.iter().find(|n| n.parent_id.is_none()).unwrap().id;
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: runner,
            role: RoleKey::Admin,
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    pic.advance_time(Duration::from_secs(25 * 3600));
    pic.tick();
    pic.make_live(Some(port));

    // The setup stage, every call signed by its person through icp-cli. The
    // quarter's logic is rehearsed in `scenario_live.rs`; a second 24-hour wait
    // can't be waited out here, since live mode runs on real time.
    let setup = load_live(&d, Stage::Setup);
    assert_eq!(setup.counts["people joined"], 29);
    let calls: u32 = d.calls.borrow().values().sum();
    eprintln!("setup over icp-cli: {calls} update calls");
    pic.stop_live();
}
