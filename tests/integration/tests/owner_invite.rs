//! The owner's first sign-in: a controller's one-time invite, through the real canister (#69).
#![cfg(not(target_arch = "wasm32"))]

use candid::{encode_args, Principal};
use integration_tests::*;
use organization::api::*;

use integration_tests::{call_query as query, call_update as update};

fn redeem(pic: &pocket_ic::PocketIc, id: Principal, who: Principal, code: &str) -> ApiResult<u64> {
    update(
        pic,
        id,
        who,
        "redeem_owner_invite",
        (RedeemInvite {
            code: code.into(),
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
}

#[test]
fn the_owners_first_sign_in_redeems_the_invite_once() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let stranger = user("stranger");

    // Only a controller can create the invite (dropped by the cost filter, or denied).
    if let Ok(bytes) = pic.update_call(
        id,
        stranger,
        "create_owner_invite",
        encode_args(()).unwrap(),
    ) {
        let r: ApiResult<OwnerInvite> = candid::decode_one(&bytes).unwrap();
        assert!(matches!(r, Err(ApiError::Denied(_))), "{r:?}");
    }

    let invite: OwnerInvite =
        update::<ApiResult<OwnerInvite>>(&pic, id, controller, "create_owner_invite", ())
            .expect("invite");
    assert_eq!(invite.code.len(), 64);
    assert!(invite.code.chars().all(|c| c.is_ascii_hexdigit()));
    assert_ne!(invite.code, "0".repeat(64), "real randomness");

    // Nobody has access yet.
    let me: ApiResult<Me> = query(&pic, id, owner, "whoami", ());
    assert!(me.unwrap().grants.is_empty());

    // The anonymous principal can't redeem.
    let anon = pic.update_call(
        id,
        Principal::anonymous(),
        "redeem_owner_invite",
        encode_args((RedeemInvite {
            code: invite.code.clone(),
            organization_name: "x".into(),
            time_zone: "America/Chicago".into(),
        },))
        .unwrap(),
    );
    match anon {
        Err(_) => {}
        Ok(bytes) => {
            let r: ApiResult<u64> = candid::decode_one(&bytes).unwrap();
            assert!(matches!(r, Err(ApiError::Denied(_))), "{r:?}");
        }
    }

    // A wrong code is refused; the right one makes the caller the owner.
    assert!(matches!(
        redeem(&pic, id, owner, &"ab".repeat(32)),
        Err(ApiError::Invalid(_))
    ));
    let root = redeem(&pic, id, owner, &invite.code).expect("redeem");
    let me: Me = query::<ApiResult<Me>>(&pic, id, owner, "whoami", ()).unwrap();
    assert_eq!(me.principal, owner);
    assert_eq!(me.grants.len(), 2, "owner, oversee and operate");
    assert!(me
        .grants
        .iter()
        .all(|g| g.role == RoleKey::Owner && g.node_id == root));

    // Used up: nobody else can redeem it, and no new invite once an owner exists.
    let again = pic.update_call(
        id,
        stranger,
        "redeem_owner_invite",
        encode_args((RedeemInvite {
            code: invite.code.clone(),
            organization_name: "x".into(),
            time_zone: "America/Chicago".into(),
        },))
        .unwrap(),
    );
    if let Ok(bytes) = again {
        let r: ApiResult<u64> = candid::decode_one(&bytes).unwrap();
        assert!(r.is_err(), "{r:?}");
    }
    let late: ApiResult<OwnerInvite> = update(&pic, id, controller, "create_owner_invite", ());
    assert!(matches!(late, Err(ApiError::Invalid(_))), "{late:?}");

    // A principal with no grant is denied the organization's data.
    let nodes: ApiResult<Vec<NodeView>> = query(&pic, id, stranger, "list_nodes", ());
    assert!(matches!(nodes, Err(ApiError::Denied(_))), "{nodes:?}");
    let nodes: Vec<NodeView> =
        query::<ApiResult<Vec<NodeView>>>(&pic, id, owner, "list_nodes", ()).unwrap();
    assert_eq!(nodes[0].name, "Sample Org");
}

#[test]
fn time_zones_are_listed_for_the_welcome_screen() {
    let pic = new_pic();
    let id = install(&pic, test_controller(), built_wasm("organization"));
    let zones: Vec<String> = query(&pic, id, Principal::anonymous(), "time_zones", ());
    assert!(zones.contains(&"America/Chicago".to_string()));
}
