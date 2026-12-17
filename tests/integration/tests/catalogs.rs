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

    // Staff can't be given for the whole organization (#673), only at a
    // location or office; a staff member there can't change catalogs.
    let staff = user("staff");
    let give_staff = |node_id: u64| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "grant_access",
            (GrantRequest {
                custom_role_id: None,
                principal: staff,
                role: RoleKey::Staff,
                node_id,
                mode: AccessMode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
            },),
        )
    };
    assert!(matches!(give_staff(root), Err(ApiError::Invalid(_))));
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
            name: "Location 1".into(),
            time_zone: "America/Chicago".into(),
            address: None,
        },),
    )
    .unwrap();
    give_staff(location).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(matches!(
        update::<ApiResult<u64>>(&pic, id, staff, "save_job_title", (title,)),
        Err(ApiError::Denied(_))
    ));
}
