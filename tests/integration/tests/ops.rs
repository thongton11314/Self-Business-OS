//! Admin operations through the canister (#73): the read-only freeze, the
//! retention floor and session lengths; metrics and post-deploy invariants (#42).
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
            custom_role_id: None,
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

    // A Global Admin holds the owner's powers and can freeze too (0088).
    let f = update::<ApiResult<FreezeView>>(
        &pic,
        id,
        admin,
        "set_freeze",
        (true, Some("test".to_string())),
    )
    .unwrap();
    assert!(f.frozen);
    update::<ApiResult<FreezeView>>(&pic, id, admin, "set_freeze", (false, None::<String>))
        .unwrap();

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

#[test]
fn an_encrypted_export_downloads_in_chunks() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let stranger = user("stranger");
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
    // No key yet: refused.
    assert!(update::<ApiResult<ExportStarted>>(&pic, id, owner, "start_export", ()).is_err());
    // A throwaway test key: nothing real is ever encrypted to it.
    let key = "age1ss5avwxdhe3rajl6xdx4kvut4fs26st8hs7v9vwhr8r0jwfs03uqgqgfh7";
    update::<ApiResult<()>>(&pic, id, owner, "set_export_key", (key.to_string(),)).unwrap();
    // Someone with no grant is dropped before the call runs.
    assert!(pic
        .update_call(
            id,
            stranger,
            "start_export",
            candid::encode_args(()).unwrap()
        )
        .is_err());

    let started = update::<ApiResult<ExportStarted>>(&pic, id, owner, "start_export", ()).unwrap();
    assert!(started
        .header
        .starts_with(b"age-encryption.org/v1\n-> X25519 "));
    let mut file = started.header.clone();
    for i in 0..started.run.chunks {
        file.extend(
            query::<ApiResult<Vec<u8>>>(&pic, id, owner, "export_chunk", (started.run.id, i))
                .unwrap(),
        );
    }
    assert_eq!(file.len() as u64, started.run.file_bytes);
    assert!(query::<ApiResult<Vec<u8>>>(
        &pic,
        id,
        stranger,
        "export_chunk",
        (started.run.id, 0u32)
    )
    .is_err());
    if let Some(out) = std::env::var_os("BOS_EXPORT_OUT") {
        std::fs::write(out, &file).unwrap();
    }
    update::<ApiResult<()>>(&pic, id, owner, "finish_export", (started.run.id,)).unwrap();
    assert!(
        query::<ApiResult<Vec<u8>>>(&pic, id, owner, "export_chunk", (started.run.id, 0u32))
            .is_err()
    );
    let b = query::<ApiResult<BackupsView>>(&pic, id, owner, "backups", ()).unwrap();
    assert_eq!(b.recipient.as_deref(), Some(key));
    assert!(!b.runs[0].open);
}

#[test]
fn metrics_and_invariants_are_for_the_owner_and_controllers() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let stranger = user("stranger");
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
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_session_length",
        (RoleKey::Staff, 4u32),
    )
    .unwrap();

    let m = query::<ApiResult<MetricsView>>(&pic, id, owner, "metrics", ()).unwrap();
    assert!(m.invariants.books_balance);
    assert!(m
        .invariants
        .tables
        .iter()
        .any(|t| t.table == "node" && t.rows >= 1));
    assert!(m.audit_events > 0);
    let calls = m
        .methods
        .iter()
        .find(|s| s.method == "set_session_length")
        .expect("update calls are counted");
    assert_eq!((calls.calls, calls.errors), (1, 0));
    assert!(calls.instructions_max > 0);
    assert!(m.heap_bytes > 0 && m.database_bytes > 0);

    // A controller reads both; a signed-in stranger reads neither.
    assert!(query::<ApiResult<MetricsView>>(&pic, id, controller, "metrics", ()).is_ok());
    let inv = query::<ApiResult<InvariantsView>>(&pic, id, controller, "invariants", ()).unwrap();
    assert!(inv.books_balance && inv.unbalanced.is_empty());
    assert!(matches!(
        query::<ApiResult<MetricsView>>(&pic, id, stranger, "metrics", ()),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        query::<ApiResult<InvariantsView>>(&pic, id, owner, "invariants", ()),
        Err(ApiError::Denied(_))
    ));

    // The counters start again after an upgrade; the invariants don't change.
    upgrade(&pic, controller, id, built_wasm("organization"));
    let after = query::<ApiResult<MetricsView>>(&pic, id, owner, "metrics", ()).unwrap();
    assert!(after
        .methods
        .iter()
        .all(|s| s.method != "set_session_length"));
    for before in &m.invariants.tables {
        let now = after
            .invariants
            .tables
            .iter()
            .find(|t| t.table == before.table)
            .unwrap();
        assert!(now.rows >= before.rows, "{} lost rows", before.table);
    }
}

/// The owner's nightly script (decision 0029 #3, #227): a controller exports
/// the same encrypted file without an app grant, even while the app is frozen;
/// nobody else can use these methods.
#[test]
fn a_controller_exports_for_the_nightly_backup() {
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
    let e =
        update::<ApiResult<ExportStarted>>(&pic, id, controller, "start_export_by_controller", ())
            .unwrap_err();
    assert!(
        matches!(e, ApiError::Invalid(ref m) if m.contains("export key")),
        "{e:?}"
    );
    let key = "age1ss5avwxdhe3rajl6xdx4kvut4fs26st8hs7v9vwhr8r0jwfs03uqgqgfh7";
    update::<ApiResult<()>>(&pic, id, owner, "set_export_key", (key.to_string(),)).unwrap();
    // The owner signs in to the app, but isn't a controller: dropped.
    assert!(pic
        .update_call(
            id,
            owner,
            "start_export_by_controller",
            candid::encode_args(()).unwrap()
        )
        .is_err());
    update::<ApiResult<FreezeView>>(
        &pic,
        id,
        controller,
        "freeze_by_controller",
        (true, Some("weekly backup".to_string())),
    )
    .unwrap();

    let started =
        update::<ApiResult<ExportStarted>>(&pic, id, controller, "start_export_by_controller", ())
            .unwrap();
    assert!(started
        .header
        .starts_with(b"age-encryption.org/v1\n-> X25519 "));
    let mut file = started.header.clone();
    for i in 0..started.run.chunks {
        file.extend(
            query::<ApiResult<Vec<u8>>>(
                &pic,
                id,
                controller,
                "export_chunk_by_controller",
                (started.run.id, i),
            )
            .unwrap(),
        );
    }
    assert_eq!(file.len() as u64, started.run.file_bytes);
    let denied = query::<ApiResult<Vec<u8>>>(
        &pic,
        id,
        owner,
        "export_chunk_by_controller",
        (started.run.id, 0u32),
    )
    .unwrap_err();
    assert!(matches!(denied, ApiError::Denied(_)), "{denied:?}");
    update::<ApiResult<()>>(
        &pic,
        id,
        controller,
        "finish_export_by_controller",
        (started.run.id,),
    )
    .unwrap();
    let b = query::<ApiResult<BackupsView>>(&pic, id, owner, "backups", ()).unwrap();
    assert!(!b.runs[0].open);
    assert_eq!(b.runs[0].id, started.run.id);
}

#[test]
fn automatic_top_up_is_off_owner_only_and_needs_a_code_to_change() {
    use organization::topup_api::*;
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
    let v = query::<ApiResult<TopUpView>>(&pic, id, owner, "cycle_topup", ()).unwrap();
    assert!(!v.settings.enabled);
    assert_eq!(v.account, id);
    assert!(v.history.is_empty());
    // No authenticator yet: turning it on is refused and says how to fix it.
    let e = update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "save_cycle_topup",
        (TopUpSettings {
            enabled: true,
            threshold_days: 60,
            amount_e8s: 50_000_000,
            monthly_limit_e8s: 100_000_000,
        },),
    )
    .unwrap_err();
    assert!(format!("{e:?}").contains("code-setup-required"), "{e:?}");
    // Someone else can't even read it.
    assert!(query::<ApiResult<TopUpView>>(&pic, id, user("stranger"), "cycle_topup", ()).is_err());
    // An hour of timers with top-up off makes no calls and records nothing.
    pic.advance_time(std::time::Duration::from_secs(3_601));
    pic.tick();
    let v = query::<ApiResult<TopUpView>>(&pic, id, owner, "cycle_topup", ()).unwrap();
    assert!(v.history.is_empty());
}
