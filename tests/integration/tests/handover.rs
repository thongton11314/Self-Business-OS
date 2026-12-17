//! Handing over ownership through the canister (#326): both steps need a code
//! and both people a confirmed email (#369), and the hourly timer moves the
//! Owner role once the 72-hour wait ends. Nobody is granted Owner directly.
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
            node_id: first_location(&pic, id, owner),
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
    // Both people need a confirmed email (decision 0042).
    match update::<ApiResult<HandoverView>>(
        &pic,
        id,
        owner,
        "start_ownership_handover",
        (minh, HandoverKeepAs::Admin),
    ) {
        Err(ApiError::Invalid(m)) => assert!(m.starts_with("confirmed email required"), "{m}"),
        other => panic!("{other:?}"),
    }
    connect_test_email(&pic, id, owner);
    confirm_email_by_link(&pic, id, owner, "owner@example.com");
    let cands =
        query::<ApiResult<Vec<HandoverCandidate>>>(&pic, id, owner, "handover_candidates", ())
            .unwrap();
    assert_eq!(
        cands
            .iter()
            .map(|c| (c.principal, c.email_confirmed))
            .collect::<Vec<_>>(),
        vec![(minh, false)]
    );
    // Someone else can't open minh's link: the code is checked against the
    // person signed in.
    confirm_email_by_link(&pic, id, minh, "minh@example.com");
    let mine = query::<ApiResult<MyEmailView>>(&pic, id, minh, "my_email_status", ()).unwrap();
    assert_eq!(mine.confirmed.as_deref(), Some("minh@example.com"));
    // Nobody is granted Owner directly.
    assert!(matches!(
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "grant_access",
            (GrantRequest {
                principal: minh,
                role: RoleKey::Owner,
                node_id: root,
                mode: AccessMode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
                custom_role_id: None,
            },),
        ),
        Err(ApiError::Invalid(_))
    ));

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

/// Several owners (decision 0050): a co-owner joins 24 hours after accepting,
/// both stay owners, and an owner removes the other after 24 hours; the owner
/// being removed can't cancel it, and the last owner can't leave.
#[test]
fn a_co_owner_joins_and_is_removed_after_24_hours() {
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
            node_id: first_location(&pic, id, owner),
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: None,
        },),
    )
    .unwrap();
    let (s1, s2) = ([5u8; 20], [6u8; 20]);
    for (who, s) in [(owner, &s1), (minh, &s2)] {
        update::<ApiResult<()>>(
            &pic,
            id,
            who,
            "finish_code_setup",
            (s.to_vec(), code(&pic, s)),
        )
        .unwrap();
    }
    connect_test_email(&pic, id, owner);
    confirm_email_by_link(&pic, id, owner, "owner@example.com");
    confirm_email_by_link(&pic, id, minh, "minh@example.com");

    // Alone, the owner can't step down.
    assert!(matches!(
        update::<ApiResult<OwnerRemovalView>>(
            &pic,
            id,
            owner,
            "start_owner_removal",
            (owner, HandoverKeepAs::Admin),
        ),
        Err(ApiError::Invalid(_))
    ));

    let h =
        update::<ApiResult<HandoverView>>(&pic, id, owner, "offer_co_ownership", (minh,)).unwrap();
    assert_eq!(h.co_owner, Some(true));
    let h = update::<ApiResult<HandoverView>>(&pic, id, minh, "accept_ownership_handover", (h.id,))
        .unwrap();
    assert_eq!(h.status, HandoverStatus::Accepted);
    for _ in 0..26 {
        pic.advance_time(Duration::from_secs(60 * 60));
        pic.tick();
    }
    let o = query::<ApiResult<OwnersView>>(&pic, id, owner, "owners_overview", ()).unwrap();
    let mut owners: Vec<_> = o.owners.iter().map(|m| m.principal).collect();
    owners.sort();
    let mut want = vec![owner, minh];
    want.sort();
    assert_eq!(owners, want, "both are owners");
    let me = query::<ApiResult<Me>>(&pic, id, minh, "whoami", ()).unwrap();
    assert!(
        me.grants.iter().all(|g| g.role == RoleKey::Owner),
        "one role per person"
    );

    // The owner removes the co-owner; the co-owner can't cancel.
    update::<ApiResult<bool>>(&pic, id, owner, "confirm_code", (code(&pic, &s1),)).unwrap();
    let r = update::<ApiResult<OwnerRemovalView>>(
        &pic,
        id,
        owner,
        "start_owner_removal",
        (minh, HandoverKeepAs::Leave),
    )
    .unwrap();
    assert!(matches!(
        update::<ApiResult<OwnerRemovalView>>(&pic, id, minh, "cancel_owner_removal", (r.id,)),
        Err(ApiError::Denied(_))
    ));
    for _ in 0..26 {
        pic.advance_time(Duration::from_secs(60 * 60));
        pic.tick();
    }
    let o = query::<ApiResult<OwnersView>>(&pic, id, owner, "owners_overview", ()).unwrap();
    assert_eq!(
        o.owners.iter().map(|m| m.principal).collect::<Vec<_>>(),
        vec![owner]
    );
    assert!(o.waiting.is_empty());
}
