//! Calls anyone can make cost almost nothing (#454): sign-in starts need no
//! randomness call after the first and keep no list; invoice-link calls with a
//! code that opens nothing, and queries called as updates, are dropped before
//! they run; `health` as an update is for controllers only (#463).
#![cfg(not(target_arch = "wasm32"))]

use candid::{encode_args, Principal};
use integration_tests::*;
use organization::api::*;

use integration_tests::call_update as update;

#[test]
fn open_calls_are_cheap_and_unknown_codes_are_dropped() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();

    // Sign-in starts: each a different nonce, none of them stored.
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..20 {
        let n = update::<ApiResult<Vec<u8>>>(
            &pic,
            id,
            Principal::anonymous(),
            "_internet_identity_sign_in_start",
            (),
        )
        .unwrap();
        assert_eq!(n.len(), 32);
        assert!(seen.insert(n));
    }

    // A made-up invoice code never reaches the canister's update.
    let bogus = "ab".repeat(32);
    let r = pic.update_call(
        id,
        Principal::anonymous(),
        "open_shared_invoice",
        encode_args((bogus,)).unwrap(),
    );
    assert!(r.is_err(), "dropped by inspect_message: {r:?}");
    let junk = pic.update_call(
        id,
        Principal::anonymous(),
        "open_shared_invoice",
        encode_args((7u64,)).unwrap(),
    );
    assert!(junk.is_err());

    // A query called as an update is dropped for people, allowed for controllers.
    assert!(pic
        .update_call(id, owner, "whoami", encode_args(()).unwrap())
        .is_err());
    assert!(pic
        .update_call(id, owner, "whoami", encode_args(()).unwrap())
        .is_err());
    assert!(pic
        .query_call(id, owner, "whoami", encode_args(()).unwrap())
        .is_ok());
    // `invariants` is a controller query; the scripts may call it as an update.
    assert!(pic
        .update_call(id, controller, "invariants", encode_args(()).unwrap())
        .is_ok());
    // health as a paid update: controllers only (#463); the query stays open.
    assert!(pic
        .update_call(
            id,
            Principal::anonymous(),
            "health",
            encode_args(()).unwrap()
        )
        .is_err());
    assert!(pic
        .update_call(id, controller, "health", encode_args(()).unwrap())
        .is_ok());
    assert!(pic
        .query_call(
            id,
            Principal::anonymous(),
            "health",
            encode_args(()).unwrap()
        )
        .is_ok());
}
