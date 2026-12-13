//! Admin operations through the canister (#73): the read-only freeze, the
//! retention floor and session lengths.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::ops_api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn freeze_blocks_changes_keeps_reads_and_is_the_owners_alone() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let admin = user("admin");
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
            principal: admin,
            role: RoleKey::Admin,
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    // Admin grants start after 24 hours.
    pic.advance_time(std::time::Duration::from_secs(25 * 3600));
    pic.tick();

    // An admin can't freeze.
    let denied = update::<ApiResult<FreezeView>>(
        &pic,
        id,
        admin,
        "set_freeze",
        (true, Some("test".to_string())),
    )
    .unwrap_err();
    assert!(matches!(denied, ApiError::Denied(_)), "{denied:?}");

    let f = update::<ApiResult<FreezeView>>(
        &pic,
        id,
        owner,
        "set_freeze",
        (true, Some("lost laptop".to_string())),
    )
    .unwrap();
    assert!(f.frozen);

    // Changes are refused with a clear message, by anyone.
    let e = update::<ApiResult<()>>(
        &pic,
        id,
        admin,
        "set_session_length",
        (RoleKey::Staff, 4u32),
    )
    .unwrap_err();
    assert!(
        matches!(e, ApiError::Invalid(ref m) if m.contains("read-only")),
        "{e:?}"
    );
    // Reads still work, and everyone sees the freeze.
    let me = query::<ApiResult<Me>>(&pic, id, admin, "whoami", ()).unwrap();
    assert!(me.frozen);
    assert_eq!(me.frozen_reason.as_deref(), Some("lost laptop"));
    assert!(
        query::<ApiResult<Vec<SessionLengthView>>>(&pic, id, admin, "session_lengths", ()).is_ok()
    );

    // The controller can lift it too.
    let f = update::<ApiResult<FreezeView>>(
        &pic,
        id,
        controller,
        "freeze_by_controller",
        (false, None::<String>),
    )
    .unwrap();
    assert!(!f.frozen);
    update::<ApiResult<()>>(
        &pic,
        id,
        admin,
        "set_session_length",
        (RoleKey::Staff, 4u32),
    )
    .unwrap();
}

#[test]
fn retention_floor_and_session_lengths() {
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
    let e = update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_retention",
        (RecordTypeKey::Financial, 5u32),
    )
    .unwrap_err();
    assert!(
        matches!(e, ApiError::Invalid(ref m) if m.contains("7 years")),
        "{e:?}"
    );
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_retention",
        (RecordTypeKey::Financial, 10u32),
    )
    .unwrap();
    let r = query::<ApiResult<Vec<RetentionView>>>(&pic, id, owner, "retention", ()).unwrap();
    assert_eq!(
        r.iter()
            .find(|x| x.record_type == RecordTypeKey::Financial)
            .unwrap()
            .years,
        10
    );

    assert_eq!(
        query::<ApiResult<Me>>(&pic, id, owner, "whoami", ())
            .unwrap()
            .session_hours,
        1
    );
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_session_length",
        (RoleKey::Owner, 12u32),
    )
    .unwrap();
    assert_eq!(
        query::<ApiResult<Me>>(&pic, id, owner, "whoami", ())
            .unwrap()
            .session_hours,
        12
    );
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_session_length",
        (RoleKey::Owner, 25u32)
    )
    .is_err());

    let h = query::<ApiResult<HostingView>>(&pic, id, owner, "hosting_health", ()).unwrap();
    assert!(h.cycles > 0u32);
    assert!(h.database_bytes > 0);
}
