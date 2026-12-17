//! Shared helpers for the PocketIC integration tests.
//!
//! The tests run the real canister Wasm in a local replica (PocketIC). Build the
//! Wasm first, then run them:
//!
//! ```sh
//! cargo build --workspace --exclude organization --exclude bos-core --exclude integration-tests --target wasm32-unknown-unknown --release --locked
//! scripts/build-organization.sh     # SQLite canister: wasm32-wasip1 plus wasi2ic
//! cargo test -p integration-tests --locked
//! ```
//!
//! Optional inputs, set by CI:
//! - `PREVIOUS_RELEASE_WASM_DIR`: Wasm from the last GitHub release, for the upgrade test.
//! - `CANDID_BASELINE_DIR`: folders of `.did` files to stay compatible with
//!   (for example `main/` and `release/`), for the Candid compatibility test.
#![cfg(not(target_arch = "wasm32"))]

pub mod scenario;

use std::path::{Path, PathBuf};

use candid::{decode_one, encode_args, CandidType, Principal};
use pocket_ic::{CanisterSettings, EnvironmentVariable, PocketIc, PocketIcBuilder};
use serde::Deserialize;

/// Backend canisters, as in `scripts/config.sh` BACKEND_CANISTERS.
pub const BACKEND_CANISTERS: [&str; 3] = ["directory", "organization", "files"];

/// Cycles given to each test canister (test-only, not real cycles).
const TEST_CYCLES: u128 = 2_000_000_000_000;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub canister: String,
    pub version: String,
    /// Wasm heap in use (#40), for the cycles monitor.
    pub heap_bytes: Option<u64>,
}

/// Repository root (two levels above this crate).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

/// Path of a canister's freshly built Wasm.
pub fn built_wasm_path(name: &str) -> PathBuf {
    // A relative CARGO_TARGET_DIR is relative to the workspace root, where the build runs.
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(|d| repo_root().join(d))
        .unwrap_or_else(|| repo_root().join("target"));
    if name == "organization" {
        // Built by scripts/build-organization.sh (SQLite needs wasm32-wasip1 and wasi2ic).
        return target.join("wasm32-wasip1/release/organization_ic.wasm");
    }
    target
        .join("wasm32-unknown-unknown/release")
        .join(format!("{name}.wasm"))
}

/// Reads the freshly built Wasm, with a clear message if it was not built.
pub fn built_wasm(name: &str) -> Vec<u8> {
    let path = built_wasm_path(name);
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read {} ({e}). Build the Wasm first: \
             cargo build --workspace --exclude organization --exclude bos-core --exclude integration-tests --target wasm32-unknown-unknown --release --locked \
             && scripts/build-organization.sh",
            path.display()
        )
    })
}

/// Path of a canister's committed Candid file.
pub fn committed_did(name: &str) -> PathBuf {
    repo_root().join(format!("canisters/{name}/{name}.did"))
}

/// Serializes starting replicas: the first start downloads the PocketIC server,
/// and a test thread starting at the same moment would find a half-written file.
static START: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The app's frontend canister in tests. icp-cli tells each canister this id
/// (`PUBLIC_CANISTER_ID:frontend`); email links must start with its address (#193).
pub const TEST_FRONTEND: &str = "7exqs-eyaaa-aaaay-aafrq-cai";
/// The app address email links use in tests.
pub const TEST_APP_ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";

/// The environment variable that names the frontend canister, as icp-cli sets it.
pub fn frontend_env() -> EnvironmentVariable {
    EnvironmentVariable {
        name: "PUBLIC_CANISTER_ID:frontend".into(),
        value: TEST_FRONTEND.into(),
    }
}

/// A fresh local replica with one application subnet.
pub fn new_pic() -> PocketIc {
    let _one_at_a_time = START.lock().unwrap_or_else(|e| e.into_inner());
    PocketIcBuilder::new().with_application_subnet().build()
}

/// Creates a canister controlled by `controller` and installs `wasm` into it.
pub fn install(pic: &PocketIc, controller: Principal, wasm: Vec<u8>) -> Principal {
    install_with_env(pic, controller, wasm, Vec::new())
}

/// [`install`] with more environment variables beside the frontend's id.
pub fn install_with_env(
    pic: &PocketIc,
    controller: Principal,
    wasm: Vec<u8>,
    more: Vec<EnvironmentVariable>,
) -> Principal {
    let settings = CanisterSettings {
        environment_variables: Some([vec![frontend_env()], more].concat()),
        ..CanisterSettings::default()
    };
    let id = pic.create_canister_with_settings(Some(controller), Some(settings));
    pic.add_cycles(id, TEST_CYCLES);
    pic.install_canister(id, wasm, encode_args(()).unwrap(), Some(controller));
    relax_call_limits(pic, controller, id);
    id
}

/// Limits a test can't reach: tests run many calls at one frozen time, so the
/// organization canister's per-person limits (#453) are raised. Other canisters
/// don't have the method; the reject is ignored. `call_limits.rs` tests the
/// real limits.
pub fn relax_call_limits(pic: &PocketIc, controller: Principal, id: Principal) {
    #[derive(CandidType)]
    struct CallLimits {
        per_minute: u32,
        per_day: u32,
    }
    let _ = pic.update_call(
        id,
        controller,
        "set_call_limits",
        encode_args((CallLimits {
            per_minute: u32::MAX / 4,
            per_day: u32::MAX / 4,
        },))
        .unwrap(),
    );
}

/// Upgrades `id` to `wasm`, keeping stable memory.
pub fn upgrade(pic: &PocketIc, controller: Principal, id: Principal, wasm: Vec<u8>) {
    // ICP rate-limits install_code per canister and refills the allowance each round.
    // Real deploys are minutes apart; here, run a few rounds so back-to-back upgrades
    // of the SQLite canister (a heavier install) are not refused.
    pic.advance_time(std::time::Duration::from_secs(600));
    for _ in 0..50 {
        pic.tick();
    }
    pic.upgrade_canister(id, wasm, encode_args(()).unwrap(), Some(controller))
        .unwrap_or_else(|e| panic!("upgrade of {id} failed: {e:?}"));
    relax_call_limits(pic, controller, id);
}

/// Calls the `health` query.
pub fn health(pic: &PocketIc, id: Principal) -> Health {
    let bytes = pic
        .query_call(
            id,
            Principal::anonymous(),
            "health",
            encode_args(()).unwrap(),
        )
        .unwrap_or_else(|e| panic!("health query on {id} failed: {e:?}"));
    decode_one(&bytes).expect("decode Health")
}

/// Calls `health` and returns the raw Candid reply, for canister-specific fields.
pub fn health_raw(pic: &PocketIc, id: Principal) -> Vec<u8> {
    pic.query_call(
        id,
        Principal::anonymous(),
        "health",
        encode_args(()).unwrap(),
    )
    .unwrap_or_else(|e| panic!("health query on {id} failed: {e:?}"))
}

/// A stable, made-up controller principal for tests.
pub fn test_controller() -> Principal {
    Principal::self_authenticating(b"business-os-integration-test-controller")
}

/// A stable test identity (self-authenticating, so not anonymous).
pub fn user(name: &str) -> Principal {
    Principal::self_authenticating(format!("business-os-test-user-{name}").as_bytes())
}

/// Calls an update method and decodes its single reply; panics on a reject.
pub fn call_update<R: serde::de::DeserializeOwned + CandidType>(
    pic: &PocketIc,
    id: Principal,
    caller: Principal,
    method: &str,
    args: impl candid::utils::ArgumentEncoder,
) -> R {
    let bytes = pic
        .update_call(id, caller, method, encode_args(args).unwrap())
        .unwrap_or_else(|e| panic!("{method} rejected: {e:?}"));
    decode_one(&bytes).unwrap_or_else(|e| panic!("decode {method}: {e}"))
}

/// Calls a query method and decodes its single reply; panics on a reject.
pub fn call_query<R: serde::de::DeserializeOwned + CandidType>(
    pic: &PocketIc,
    id: Principal,
    caller: Principal,
    method: &str,
    args: impl candid::utils::ArgumentEncoder,
) -> R {
    let bytes = pic
        .query_call(id, caller, method, encode_args(args).unwrap())
        .unwrap_or_else(|e| panic!("{method} rejected: {e:?}"));
    decode_one(&bytes).unwrap_or_else(|e| panic!("decode {method}: {e}"))
}

/// Connects email (Resend, outcalls mocked) so links can be read from the
/// emails the canister sends.
pub fn connect_test_email(pic: &PocketIc, id: Principal, owner: Principal) {
    use organization::api::{ApiResult, ConnectIntegration, IntegrationCard};
    call_update::<ApiResult<IntegrationCard>>(
        pic,
        id,
        owner,
        "connect_integration",
        (ConnectIntegration {
            service: "resend".into(),
            key: "re_IntegrationTestKey_9Q7Z".into(),
            sender: Some("Business OS <hello@example.com>".into()),
        },),
    )
    .expect("connect email");
}

/// Answers every pending email outcall with success and returns the bodies.
pub fn deliver_emails(pic: &PocketIc) -> Vec<String> {
    use pocket_ic::common::rest::{
        CanisterHttpReply, CanisterHttpResponse, MockCanisterHttpResponse,
    };
    let mut bodies = Vec::new();
    let mut quiet = 0;
    for _ in 0..30 {
        pic.tick();
        let reqs = pic.get_canister_http();
        if reqs.is_empty() {
            // Let the replies land before stopping.
            quiet += 1;
            if !bodies.is_empty() && quiet >= 5 {
                break;
            }
            continue;
        }
        quiet = 0;
        for r in reqs {
            bodies.push(String::from_utf8_lossy(&r.body).into_owned());
            pic.mock_canister_http_response(MockCanisterHttpResponse {
                subnet_id: r.subnet_id,
                request_id: r.request_id,
                response: CanisterHttpResponse::CanisterHttpReply(CanisterHttpReply {
                    status: 200,
                    headers: vec![],
                    body: br#"{"id":"re_test"}"#.to_vec(),
                }),
                additional_responses: vec![],
            });
        }
    }
    bodies
}

/// Confirms `address` for `who` the way a person does (#369): asks for a link,
/// reads the code from the email that went out, and opens it signed in as
/// `who`. Email must be connected ([`connect_test_email`]).
pub fn confirm_email_by_link(pic: &PocketIc, id: Principal, who: Principal, address: &str) {
    use organization::api::ApiResult;
    let _: u64 = call_update::<ApiResult<u64>>(
        pic,
        id,
        who,
        "send_email_confirmation",
        (address, TEST_APP_ORIGIN),
    )
    .expect("send_email_confirmation");
    let marker = "/confirm-email#";
    let code = deliver_emails(pic)
        .iter()
        .rev()
        .find_map(|b| {
            b.find(marker)
                .map(|at| b[at + marker.len()..at + marker.len() + 64].to_string())
        })
        .expect("a confirmation email went out");
    let confirmed: String =
        call_update::<ApiResult<String>>(pic, id, who, "confirm_email", (code,)).expect("confirm");
    assert!(confirmed.eq_ignore_ascii_case(address));
}

/// Adds Company A with Location 1 and returns the location: Staff are given
/// at a location or office, never for the whole business (#673).
pub fn first_location(pic: &PocketIc, id: Principal, owner: Principal) -> u64 {
    use organization::api::{
        ApiResult, BasisKey, EntityTypeKey, NewLegalEntity, NewUnit, NodeKindKey,
    };
    let company = call_update::<ApiResult<u64>>(
        pic,
        id,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company A".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    call_update::<ApiResult<u64>>(
        pic,
        id,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Location 1".into(),
            time_zone: "America/Chicago".into(),
            address: None,
        },),
    )
    .unwrap_or_else(|e| panic!("{e:?}"))
}
