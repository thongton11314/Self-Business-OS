//! How often one person can act (#453): past the minute limit a call is
//! refused with a readable message; well past it, calls are dropped before they
//! run; a minute later the person can act again. Controllers aren't counted.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::call_limits::{CallLimits, TOO_FAST};
use pocket_ic::PocketIc;

use integration_tests::call_update as update;

/// `home`, an update that only reads (a query called as an update keeps no
/// state, so it would never count).
fn home(
    pic: &PocketIc,
    id: candid::Principal,
    who: candid::Principal,
) -> Result<ApiResult<candid::Reserved>, String> {
    pic.update_call(id, who, "home", candid::encode_args(()).unwrap())
        .map(|b| candid::decode_one(&b).expect("decode"))
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn a_person_past_the_limit_is_refused_then_dropped_then_let_back() {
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
    let set = update::<ApiResult<CallLimits>>(
        &pic,
        id,
        controller,
        "set_call_limits",
        (CallLimits {
            per_minute: 3,
            per_day: 1_000,
        },),
    );
    assert!(set.is_ok(), "{set:?}");

    // Only controllers set the limits.
    let denied = update::<ApiResult<CallLimits>>(
        &pic,
        id,
        controller,
        "set_call_limits",
        (CallLimits {
            per_minute: 0,
            per_day: 1,
        },),
    );
    assert!(denied.is_err());
    assert!(pic
        .update_call(
            id,
            owner,
            "set_call_limits",
            candid::encode_args((CallLimits {
                per_minute: 1_000,
                per_day: 1_000,
            },))
            .unwrap()
        )
        .is_err());

    for _ in 0..3 {
        assert!(matches!(home(&pic, id, owner), Ok(Ok(_))));
    }
    // The fourth in the minute gets the readable message.
    match home(&pic, id, owner) {
        Ok(Err(ApiError::Invalid(m))) => assert_eq!(m, TOO_FAST),
        other => panic!("{other:?}"),
    }
    // Keep going and the calls are dropped before they run.
    for _ in 0..2 {
        let _ = home(&pic, id, owner);
    }
    assert!(home(&pic, id, owner).is_err(), "dropped by inspect_message");
    // Reads as queries are never limited.
    let q = pic.query_call(id, owner, "whoami", candid::encode_args(()).unwrap());
    assert!(q.is_ok());
    // A minute later they can act again.
    pic.advance_time(std::time::Duration::from_secs(61));
    pic.tick();
    assert!(matches!(home(&pic, id, owner), Ok(Ok(_))));
}
