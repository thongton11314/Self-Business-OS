//! Organization structure and the central guard, through the real canister.
#![cfg(not(target_arch = "wasm32"))]

use candid::{decode_one, encode_args, CandidType, Principal};
use integration_tests::*;
use organization::api::*;
use pocket_ic::PocketIc;
use serde::de::DeserializeOwned;

fn user(name: &str) -> Principal {
    Principal::self_authenticating(format!("business-os-test-user-{name}").as_bytes())
}

fn update<R: DeserializeOwned + CandidType>(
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

fn query<R: DeserializeOwned + CandidType>(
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

#[derive(CandidType, serde::Deserialize)]
struct Storage {
    audit_events: u64,
}
#[derive(CandidType, serde::Deserialize)]
struct H {
    storage: Option<Storage>,
}

fn audit_events(pic: &PocketIc, id: Principal) -> u64 {
    let h: H = decode_one(&health_raw(pic, id)).unwrap();
    h.storage.unwrap().audit_events
}

struct Org {
    pic: PocketIc,
    id: Principal,
    controller: Principal,
    company: u64,
    l1: u64,
    l2: u64,
}

fn setup() -> Org {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let root: ApiResult<u64> = update(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    );
    root.expect("bootstrap");
    let company: u64 = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company A".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: Some("12-3456789".into()),
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let unit = |name: &str| -> u64 {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "create_unit",
            (NewUnit {
                legal_entity_id: company,
                kind: NodeKindKey::Location,
                name: name.into(),
                time_zone: "America/Chicago".into(),
            },),
        )
        .unwrap()
    };
    let (l1, l2) = (unit("Location 1"), unit("Location 2"));
    for (who, role, node, mode) in [
        ("manager", RoleKey::LocationManager, l1, AccessMode::Operate),
        (
            "controller",
            RoleKey::FinanceController,
            company,
            AccessMode::Oversee,
        ),
    ] {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "grant_access",
            (GrantRequest {
                principal: user(who),
                role,
                node_id: node,
                mode,
                valid_from_ns: None,
                valid_to_ns: None,
            },),
        )
        .unwrap();
    }
    update::<ApiResult<u64>>(
        &pic,
        id,
        user("manager"),
        "grant_access",
        (GrantRequest {
            principal: user("staff"),
            role: RoleKey::Staff,
            node_id: l1,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    Org {
        pic,
        id,
        controller,
        company,
        l1,
        l2,
    }
}

#[test]
fn bootstrap_is_controller_only_and_once() {
    let o = setup();
    let req = || BootstrapRequest {
        owner: user("intruder"),
        organization_name: "Other".into(),
        time_zone: "America/Chicago".into(),
    };
    // A non-controller is dropped by inspect_message (no grant) or denied.
    let r = o.pic.update_call(
        o.id,
        user("intruder"),
        "bootstrap_owner",
        encode_args((req(),)).unwrap(),
    );
    assert!(
        r.is_err()
            || matches!(
                decode_one::<ApiResult<u64>>(&r.unwrap()).unwrap(),
                Err(ApiError::Denied(_))
            )
    );
    let again: ApiResult<u64> = update(&o.pic, o.id, o.controller, "bootstrap_owner", (req(),));
    assert!(matches!(again, Err(ApiError::Invalid(_))));
}

#[test]
fn staff_cannot_reach_another_location_and_denied_changes_are_audited() {
    let o = setup();
    let staff = user("staff");
    let nodes: ApiResult<Vec<NodeView>> = query(&o.pic, o.id, staff, "list_nodes", ());
    let ids: Vec<u64> = nodes.unwrap().into_iter().map(|n| n.id).collect();
    assert_eq!(ids, vec![o.l1]);
    let grants: ApiResult<Vec<GrantView>> = query(&o.pic, o.id, staff, "list_grants", (o.l2,));
    assert!(matches!(grants, Err(ApiError::Denied(_))));

    let before = audit_events(&o.pic, o.id);
    let r: ApiResult<()> = update(&o.pic, o.id, staff, "archive_node", (o.l2,));
    assert!(matches!(r, Err(ApiError::Denied(_))));
    assert_eq!(audit_events(&o.pic, o.id), before + 1, "denial recorded");
}

#[test]
fn oversee_reads_below_but_cannot_change() {
    let o = setup();
    let controller = user("controller");
    let nodes: ApiResult<Vec<NodeView>> = query(&o.pic, o.id, controller, "list_nodes", ());
    let ids: Vec<u64> = nodes.unwrap().into_iter().map(|n| n.id).collect();
    assert!(ids.contains(&o.company) && ids.contains(&o.l1) && ids.contains(&o.l2));
    let r: ApiResult<()> = update(&o.pic, o.id, controller, "archive_node", (o.l1,));
    assert!(matches!(r, Err(ApiError::Denied(_))));
}

#[test]
fn anonymous_and_strangers_are_dropped() {
    let o = setup();
    // inspect_message drops update calls from callers with no grant.
    for who in [Principal::anonymous(), user("stranger")] {
        let r = o
            .pic
            .update_call(o.id, who, "archive_node", encode_args((o.l1,)).unwrap());
        assert!(r.is_err(), "{who} should be dropped before execution");
    }
    let r: ApiResult<Me> = query(&o.pic, o.id, Principal::anonymous(), "whoami", ());
    assert!(matches!(r, Err(ApiError::Denied(_))));
    let me: ApiResult<Me> = query(&o.pic, o.id, user("stranger"), "whoami", ());
    assert!(me.unwrap().grants.is_empty());
}

#[test]
fn structure_and_grants_survive_an_upgrade() {
    let o = setup();
    let owner = user("owner");
    let before: Vec<NodeView> =
        query::<ApiResult<_>>(&o.pic, o.id, owner, "list_nodes", ()).unwrap();
    let staff_before: Me =
        query::<ApiResult<_>>(&o.pic, o.id, user("staff"), "whoami", ()).unwrap();
    upgrade(&o.pic, o.controller, o.id, built_wasm("organization"));
    let after: Vec<NodeView> =
        query::<ApiResult<_>>(&o.pic, o.id, owner, "list_nodes", ()).unwrap();
    let staff_after: Me = query::<ApiResult<_>>(&o.pic, o.id, user("staff"), "whoami", ()).unwrap();
    assert_eq!(before, after);
    assert_eq!(staff_before, staff_after);
    assert_eq!(staff_after.grants.len(), 1);
}
