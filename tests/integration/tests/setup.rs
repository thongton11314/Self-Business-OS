//! Guided setup checklist and location addresses through the canister (#74).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;

use integration_tests::{call_query as query, call_update as update};

fn status(steps: &[SetupStepView], step: SetupStepKey) -> SetupStatus {
    steps.iter().find(|s| s.step == step).unwrap().status
}

#[test]
fn checklist_follows_the_data_and_skips_and_staff_cant_see_it() {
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

    let steps =
        query::<ApiResult<Vec<SetupStepView>>>(&pic, id, owner, "setup_progress", ()).unwrap();
    assert_eq!(steps.len(), 8);
    assert!(steps.iter().all(|s| s.status == SetupStatus::NotStarted));

    // Adding a company and a location with an address finishes the first two steps.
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
    let location = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Downtown".into(),
            time_zone: "America/Chicago".into(),
            address: Some("12 Pike St, Seattle, WA 98101".into()),
        },),
    )
    .unwrap();
    let nodes = query::<ApiResult<Vec<NodeView>>>(&pic, id, owner, "list_nodes", ()).unwrap();
    let loc = nodes.iter().find(|n| n.id == location).unwrap();
    assert_eq!(
        loc.address.as_deref(),
        Some("12 Pike St, Seattle, WA 98101")
    );

    // Skip banks; accept the suggested limits.
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "change_setup_step",
        (SetupStepKey::Banks, SetupChange::Skip),
    )
    .unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "change_setup_step",
        (SetupStepKey::Limits, SetupChange::MarkDone),
    )
    .unwrap();
    let steps =
        query::<ApiResult<Vec<SetupStepView>>>(&pic, id, owner, "setup_progress", ()).unwrap();
    assert_eq!(status(&steps, SetupStepKey::Entities), SetupStatus::Done);
    assert_eq!(status(&steps, SetupStepKey::Locations), SetupStatus::Done);
    assert_eq!(status(&steps, SetupStepKey::Banks), SetupStatus::Skipped);
    assert_eq!(status(&steps, SetupStepKey::Limits), SetupStatus::Done);
    assert_eq!(status(&steps, SetupStepKey::Team), SetupStatus::NotStarted);

    // The first company can't be skipped.
    let err = update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "change_setup_step",
        (SetupStepKey::Entities, SetupChange::Skip),
    )
    .unwrap_err();
    assert!(matches!(err, ApiError::Invalid(_)));

    // Staff at a location can't read or change setup.
    let staff = user("staff");
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: staff,
            role: RoleKey::Staff,
            node_id: location,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    assert!(matches!(
        query::<ApiResult<Vec<SetupStepView>>>(&pic, id, staff, "setup_progress", ()),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        update::<ApiResult<()>>(
            &pic,
            id,
            staff,
            "change_setup_step",
            (SetupStepKey::Team, SetupChange::Skip),
        ),
        Err(ApiError::Denied(_))
    ));
    // The staff grant finished the team step.
    let steps =
        query::<ApiResult<Vec<SetupStepView>>>(&pic, id, owner, "setup_progress", ()).unwrap();
    assert_eq!(status(&steps, SetupStepKey::Team), SetupStatus::Done);
}
