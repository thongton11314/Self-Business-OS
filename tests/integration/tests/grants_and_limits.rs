//! Admin grants wait 24 hours, expired grants stop working, limits per company (#75).
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use std::time::Duration;

use integration_tests::{call_query as query, call_update as update};

fn grant(role: RoleKey, who: Principal, node: u64, to: Option<u64>) -> GrantRequest {
    GrantRequest {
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

    // An Admin grant is pending for 24 hours, and the owner can cancel it.
    let admin = user("admin");
    let g = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(RoleKey::Admin, admin, root, None),),
    )
    .unwrap();
    let pending: Vec<GrantView> =
        query::<ApiResult<Vec<GrantView>>>(&pic, id, owner, "list_pending_grants", (root,))
            .unwrap();
    assert_eq!(pending.iter().map(|p| p.id).collect::<Vec<_>>(), vec![g]);
    let me: Me = query::<ApiResult<Me>>(&pic, id, admin, "whoami", ()).unwrap();
    assert!(me.grants.is_empty(), "not in force yet");
    update::<ApiResult<()>>(&pic, id, owner, "revoke_access", (g,)).unwrap();
    assert!(
        query::<ApiResult<Vec<GrantView>>>(&pic, id, owner, "list_pending_grants", (root,))
            .unwrap()
            .is_empty()
    );

    // Another one, left alone, applies after a day.
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (grant(RoleKey::Admin, admin, root, None),),
    )
    .unwrap();
    pic.advance_time(Duration::from_secs(24 * 3600 + 1));
    pic.tick();
    let me: Me = query::<ApiResult<Me>>(&pic, id, admin, "whoami", ()).unwrap();
    assert_eq!(me.grants.len(), 1);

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
    let by_admin: ApiResult<()> = update(&pic, id, admin, "set_approval_limit", (change.clone(),));
    assert!(matches!(by_admin, Err(ApiError::Denied(_))), "{by_admin:?}");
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
