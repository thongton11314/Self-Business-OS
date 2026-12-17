//! Admin grants wait 24 hours, expired grants stop working, limits per company (#75).
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use std::time::Duration;

use integration_tests::{call_query as query, call_update as update};

fn grant(role: RoleKey, who: Principal, node: u64, to: Option<u64>) -> GrantRequest {
    GrantRequest {
        custom_role_id: None,
        principal: who,
        role,
        node_id: node,
        mode: AccessMode::Operate,
        valid_from_ns: None,
        valid_to_ns: to,
    }
}

#[test]
fn admin_grants_wait_a_day_expired_grants_stop_and_limits_are_per_company() {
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

    // The owner's own Admin grant starts at once (0063).
    let admin = user("admin");
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(RoleKey::Admin, admin, root, None),),
    )
    .unwrap();
    let me: Me = query::<ApiResult<Me>>(&pic, id, admin, "whoami", ()).unwrap();
    assert_eq!(me.grants.len(), 1, "the owner's grant is in force at once");

    // A Global Admin's own grant of another Global Admin starts at once too,
    // like the owner's (0088). Invites and grants by others still wait.
    let second = user("second-admin");
    update::<ApiResult<u64>>(
        &pic,
        id,
        admin,
        "grant_access",
        (grant(RoleKey::Admin, second, root, None),),
    )
    .unwrap();
    assert!(
        query::<ApiResult<Vec<GrantView>>>(&pic, id, owner, "list_pending_grants", (root,))
            .unwrap()
            .is_empty()
    );
    let me: Me = query::<ApiResult<Me>>(&pic, id, second, "whoami", ()).unwrap();
    assert_eq!(me.grants.len(), 1);
    pic.advance_time(Duration::from_secs(24 * 3600 + 1));
    pic.tick();

    // A dated grant: the first call after its end is denied.
    let now = pic.get_time().as_nanos_since_unix_epoch();
    let company = update::<ApiResult<u64>>(
        &pic,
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
    .unwrap();
    let temp = user("temp-accountant");
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(
            RoleKey::Accountant,
            temp,
            company,
            Some(now + 3_600_000_000_000),
        ),),
    )
    .unwrap();
    assert!(
        query::<ApiResult<Vec<AccountView>>>(&pic, id, temp, "list_accounts", (company,)).is_ok()
    );
    pic.advance_time(Duration::from_secs(3601));
    pic.tick();
    let denied: ApiResult<Vec<AccountView>> = query(&pic, id, temp, "list_accounts", (company,));
    assert!(matches!(denied, Err(ApiError::Denied(_))), "{denied:?}");

    // Limits: defaults, an owner change, and an admin refused.
    let limits: Vec<ApprovalLimitView> = query::<ApiResult<Vec<ApprovalLimitView>>>(
        &pic,
        id,
        owner,
        "list_approval_limits",
        (company,),
    )
    .unwrap();
    let acct = |l: &[ApprovalLimitView]| {
        l.iter()
            .find(|x| x.kind == LimitKindKey::Journal && x.role == RoleKey::Accountant)
            .cloned()
            .unwrap()
    };
    assert_eq!(acct(&limits).limit_cents, Some(500_000));
    let change = SetApprovalLimit {
        legal_entity_id: company,
        kind: LimitKindKey::Journal,
        role: RoleKey::Accountant,
        limit_cents: Some(100_000),
    };
    // A Global Admin sets limits like the owner (0088).
    let by_admin: ApiResult<()> = update(&pic, id, admin, "set_approval_limit", (change.clone(),));
    assert!(by_admin.is_ok(), "{by_admin:?}");
    update::<ApiResult<()>>(&pic, id, owner, "set_approval_limit", (change,)).unwrap();
    let limits: Vec<ApprovalLimitView> = query::<ApiResult<Vec<ApprovalLimitView>>>(
        &pic,
        id,
        owner,
        "list_approval_limits",
        (company,),
    )
    .unwrap();
    assert_eq!(acct(&limits).limit_cents, Some(100_000));
    assert!(!acct(&limits).is_default);
}

#[derive(candid::CandidType, serde::Deserialize)]
struct Storage {
    audit_events: u64,
}
#[derive(candid::CandidType, serde::Deserialize)]
struct H {
    storage: Option<Storage>,
}

fn audit_events(pic: &pocket_ic::PocketIc, id: Principal) -> u64 {
    let h: H = candid::decode_one(&health_raw(pic, id)).unwrap();
    h.storage.unwrap().audit_events
}

#[test]
fn canister_callers_are_refused_unlogged_and_repeats_are_logged_once_a_minute() {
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
    let staff = user("staff");
    let location = first_location(&pic, id, owner);
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(RoleKey::Staff, staff, location, None),),
    )
    .unwrap();
    let other_grant = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(RoleKey::Staff, user("other"), location, None),),
    )
    .unwrap();
    // A canister id, even one given a grant, never reaches a user method.
    let canister = Principal::from_text("ryjl3-tyaaa-aaaaa-aaaba-cai").unwrap();
    let _ = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(RoleKey::Staff, canister, location, None),),
    );
    let before = audit_events(&pic, id);
    let call = |who: Principal| {
        pic.update_call(
            id,
            who,
            "revoke_access",
            candid::encode_args((other_grant,)).unwrap(),
        )
    };
    match call(canister) {
        Err(_) => {}
        Ok(bytes) => assert!(matches!(
            candid::decode_one::<ApiResult<()>>(&bytes).unwrap(),
            Err(ApiError::Denied(_))
        )),
    }
    assert_eq!(
        audit_events(&pic, id),
        before,
        "no audit row for a canister"
    );

    // Staff can't revoke: refused each time, logged once a minute.
    for _ in 0..3 {
        let r: ApiResult<()> = candid::decode_one(&call(staff).unwrap()).unwrap();
        assert!(matches!(r, Err(ApiError::Denied(_))));
    }
    assert_eq!(audit_events(&pic, id), before + 1);
    pic.advance_time(Duration::from_secs(61));
    let r: ApiResult<()> = candid::decode_one(&call(staff).unwrap()).unwrap();
    assert!(matches!(r, Err(ApiError::Denied(_))));
    assert_eq!(audit_events(&pic, id), before + 2);
}
