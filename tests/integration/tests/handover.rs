//! Handing over ownership through the canister (#326): both steps need a code,
//! and the hourly timer moves the Owner role once the 72-hour wait ends.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::handover_api::*;
use std::time::Duration;

fn code(pic: &pocket_ic::PocketIc, secret: &[u8]) -> String {
    let step = pic.get_time().as_nanos_since_unix_epoch() / 1_000_000_000 / 30;
    format!("{:06}", bos_core::mfa::hotp(secret, step))
}

#[test]
fn ownership_moves_after_the_wait_with_codes_on_both_sides() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let minh = user("minh");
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
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            principal: minh,
            role: RoleKey::Staff,
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: None,
        },),
    )
    .unwrap();

    // No authenticator yet: refused with the setup prefix the app reacts to.
    match update::<ApiResult<HandoverView>>(
        &pic,
        id,
        owner,
        "start_ownership_handover",
        (minh, HandoverKeepAs::Admin),
    ) {
        Err(ApiError::Denied(m)) => assert!(m.starts_with("code-setup-required:"), "{m}"),
        other => panic!("{other:?}"),
    }
    let s1 = [5u8; 20];
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "finish_code_setup",
        (s1.to_vec(), code(&pic, &s1)),
    )
    .unwrap();
    let cands =
        query::<ApiResult<Vec<HandoverCandidate>>>(&pic, id, owner, "handover_candidates", ())
            .unwrap();
    assert_eq!(
        cands.iter().map(|c| c.principal).collect::<Vec<_>>(),
        vec![minh]
    );
    let h = update::<ApiResult<HandoverView>>(
        &pic,
        id,
        owner,
        "start_ownership_handover",
        (minh, HandoverKeepAs::Admin),
    )
    .unwrap();
    assert_eq!(h.status, HandoverStatus::Offered);

    let s2 = [6u8; 20];
    update::<ApiResult<()>>(
        &pic,
        id,
        minh,
        "finish_code_setup",
        (s2.to_vec(), code(&pic, &s2)),
    )
    .unwrap();
    let h = update::<ApiResult<HandoverView>>(&pic, id, minh, "accept_ownership_handover", (h.id,))
        .unwrap();
    assert_eq!(h.status, HandoverStatus::Accepted);

    // The hourly timer moves the role once 72 hours have passed.
    for _ in 0..74 {
        pic.advance_time(Duration::from_secs(60 * 60));
        pic.tick();
    }
    let seen =
        query::<ApiResult<Option<HandoverView>>>(&pic, id, minh, "ownership_handover", ()).unwrap();
    assert_eq!(seen.map(|h| h.status), Some(HandoverStatus::Done));
    let me = query::<ApiResult<Me>>(&pic, id, minh, "whoami", ()).unwrap();
    assert!(me.grants.iter().any(|g| g.role == RoleKey::Owner));
    let old = query::<ApiResult<Me>>(&pic, id, owner, "whoami", ()).unwrap();
    assert!(
        old.grants.iter().all(|g| g.role == RoleKey::Admin),
        "the old owner stays as Admin"
    );
}
