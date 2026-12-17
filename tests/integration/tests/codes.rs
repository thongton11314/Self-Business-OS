//! Authenticator codes through the canister (#288): once a role requires codes,
//! a high-risk change needs a code confirmed in the last 15 minutes.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use std::time::Duration;

use integration_tests::{call_query as query, call_update as update};

fn code(pic: &pocket_ic::PocketIc, secret: &[u8]) -> String {
    let step = pic.get_time().as_nanos_since_unix_epoch() / 1_000_000_000 / 30;
    format!("{:06}", bos_core::mfa::hotp(secret, step))
}

#[test]
fn a_required_code_guards_high_risk_changes() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let root = update::<ApiResult<u64>>(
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
    let location = first_location(&pic, id, owner);
    let grant = |who: &str| GrantRequest {
        principal: user(who),
        role: RoleKey::Staff,
        node_id: location,
        mode: AccessMode::Operate,
        valid_from_ns: None,
        valid_to_ns: None,
        custom_role_id: None,
    };

    // Nothing required yet: changes go through without a code.
    update::<ApiResult<u64>>(&pic, id, owner, "grant_access", (grant("a"),)).unwrap();
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "set_code_requirement",
        (RoleKey::Owner, true),
    )
    .unwrap();
    let st: CodeStatusView =
        query::<ApiResult<CodeStatusView>>(&pic, id, owner, "my_code_status", ()).unwrap();
    assert!(st.required && !st.enrolled);
    match update::<ApiResult<u64>>(&pic, id, owner, "grant_access", (grant("b"),)) {
        Err(ApiError::Denied(m)) => assert!(m.starts_with("code-setup-required:"), "{m}"),
        other => panic!("{other:?}"),
    }

    // Set up the app; the first code covers the next 15 minutes.
    let secret = [5u8; 20];
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "finish_code_setup",
        (secret.to_vec(), code(&pic, &secret)),
    )
    .unwrap();
    update::<ApiResult<u64>>(&pic, id, owner, "grant_access", (grant("b"),)).unwrap();

    pic.advance_time(Duration::from_secs(16 * 60));
    pic.tick();
    match update::<ApiResult<u64>>(&pic, id, owner, "grant_access", (grant("c"),)) {
        Err(ApiError::Denied(m)) => assert!(m.starts_with("code-required:"), "{m}"),
        other => panic!("{other:?}"),
    }
    // A wrong code is counted, not an error; the right one covers 15 minutes again.
    assert!(
        !update::<ApiResult<bool>>(&pic, id, owner, "confirm_code", ("000000".to_string(),))
            .unwrap()
            || code(&pic, &secret) == "000000"
    );
    assert!(
        update::<ApiResult<bool>>(&pic, id, owner, "confirm_code", (code(&pic, &secret),)).unwrap()
    );
    update::<ApiResult<u64>>(&pic, id, owner, "grant_access", (grant("c"),)).unwrap();
}
