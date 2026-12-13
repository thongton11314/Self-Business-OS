//! Business setup catalogs through the canister (#74 part 2).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn owner_keeps_catalogs_and_staff_cant_change_them() {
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

    let title = JobTitleView {
        id: None,
        name: "Specialist".into(),
        pay_type: PayTypeKey::Hourly,
        pay_min_cents: Some(2_200),
        pay_max_cents: Some(3_200),
        billable: true,
        bill_rate_cents: Some(7_000),
        cost_rate_cents: Some(3_000),
        default_role: RoleKey::Staff,
        archived: false,
    };
    let t = update::<ApiResult<u64>>(&pic, id, owner, "save_job_title", (title.clone(),)).unwrap();
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_business_line",
        (BusinessLineView {
            id: None,
            name: "Classes".into(),
            started_on: Some("2026-02-01".into()),
            manager: None,
            planned: false,
            target_margin_bp: Some(2_500),
            growth_bp: None,
            plan_margin_bp: None,
            archived: false,
        },),
    )
    .unwrap();
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_program",
        (ProgramView {
            id: None,
            name: "Visit rewards".into(),
            kind: ProgramKindKey::Loyalty,
            starts_on: None,
            ends_on: None,
            budget_cents: None,
            applies_to: "Every 6th visit $20 off".into(),
            owner_name: None,
            archived: false,
        },),
    )
    .unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "archive_catalog_item",
        (CatalogKey::JobTitle, t, true),
    )
    .unwrap();
    let all = query::<ApiResult<CatalogsView>>(&pic, id, owner, "list_catalogs", ()).unwrap();
    assert!(all.job_titles[0].archived, "archived, still listed");
    assert_eq!(all.business_lines.len(), 1);
    assert_eq!(all.programs[0].kind, ProgramKindKey::Loyalty);

    // A staff member at the organization can't change catalogs.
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
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(matches!(
        update::<ApiResult<u64>>(&pic, id, staff, "save_job_title", (title,)),
        Err(ApiError::Denied(_))
    ));
}
