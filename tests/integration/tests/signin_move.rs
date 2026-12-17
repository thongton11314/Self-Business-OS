//! Moving a lost sign-in to a new device through the canister (#376): the owner
//! makes a link with a fresh code, a brand-new sign-in opens it, and the access
//! moves there while the old sign-in loses it. A sign-in that doesn't prove the
//! person's email waits for the owner to let it in (decision 0099).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::handover_api::*;

fn code(pic: &pocket_ic::PocketIc, secret: &[u8]) -> String {
    let step = pic.get_time().as_nanos_since_unix_epoch() / 1_000_000_000 / 30;
    format!("{:06}", bos_core::mfa::hotp(secret, step))
}

#[test]
fn a_new_sign_in_takes_over_a_lost_ones_access() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let sam_old = user("sam-old-phone");
    let sam_new = user("sam-new-phone");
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
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            principal: sam_old,
            role: RoleKey::Staff,
            node_id: first_location(&pic, id, owner),
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: None,
        },),
    )
    .unwrap();

    // The owner needs an authenticator code.
    match update::<ApiResult<SignInMoveStarted>>(
        &pic,
        id,
        owner,
        "start_sign_in_move",
        (sam_old, TEST_APP_ORIGIN),
    ) {
        Err(ApiError::Denied(m)) => assert!(m.starts_with("code-setup-required:"), "{m}"),
        other => panic!("{other:?}"),
    }
    let secret = [8u8; 20];
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "finish_code_setup",
        (secret.to_vec(), code(&pic, &secret)),
    )
    .unwrap();
    // Nobody else can start one.
    assert!(matches!(
        update::<ApiResult<SignInMoveStarted>>(
            &pic,
            id,
            sam_old,
            "start_sign_in_move",
            (sam_old, TEST_APP_ORIGIN),
        ),
        Err(ApiError::Denied(_))
    ));
    let started = update::<ApiResult<SignInMoveStarted>>(
        &pic,
        id,
        owner,
        "start_sign_in_move",
        (sam_old, TEST_APP_ORIGIN),
    )
    .unwrap();
    let link_code = started.link.rsplit('#').next().unwrap().to_string();
    assert_eq!(link_code.len(), 64);

    // The new sign-in has no access, yet its call gets through while a move is
    // open. It signed in with no provider email here, so it waits (0099).
    let held = update::<ApiResult<SignInMoved>>(
        &pic,
        id,
        sam_new,
        "redeem_sign_in_move",
        (link_code.clone(),),
    )
    .unwrap();
    assert!(held.held);
    assert!(query::<ApiResult<Me>>(&pic, id, sam_new, "whoami", ())
        .map(|m| m.grants.is_empty())
        .unwrap_or(true));
    let waiting =
        query::<ApiResult<Vec<HeldSignInMove>>>(&pic, id, owner, "held_sign_in_moves", ()).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].to, sam_new);
    // The owner, whose code is still fresh, lets it in.
    let moved =
        update::<ApiResult<SignInMoved>>(&pic, id, owner, "let_in_sign_in_move", (waiting[0].id,))
            .unwrap();
    assert!(!moved.held);
    assert_eq!((moved.grants, moved.waiting), (1, 0));
    let me = query::<ApiResult<Me>>(&pic, id, sam_new, "whoami", ()).unwrap();
    assert!(me.grants.iter().any(|g| g.role == RoleKey::Staff));
    // The old sign-in has nothing left, and the link is used up.
    assert!(query::<ApiResult<Me>>(&pic, id, sam_old, "whoami", ())
        .map(|m| m.grants.is_empty())
        .unwrap_or(true));
    // With no move open, the cost filter turns callers away before any work.
    let again = pic.update_call(
        id,
        user("someone"),
        "redeem_sign_in_move",
        candid::encode_one(link_code).unwrap(),
    );
    assert!(again.is_err(), "{again:?}");
}
