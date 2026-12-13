//! Customer consent log through the canister (#186): saving a customer logs each
//! consent given, a change on the card adds a dated row, staff can't read it, and
//! the log survives an upgrade.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn consent_changes_are_logged_with_date_and_source() {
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
    let staff = user("staff");
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            principal: staff,
            role: RoleKey::Staff,
            node_id: location,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: None,
        },),
    )
    .unwrap();
    // The matching key is set by a timer after install.
    for _ in 0..5 {
        pic.tick();
    }
    let customer = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_customer",
        (SaveCustomer {
            id: None,
            first_name: "Mai".into(),
            last_name: "Tran".into(),
            phone: Some("312 555 0101".into()),
            email: None,
            home_unit_id: location,
            consent_marketing: false,
            consent_reminders: true,
        },),
    )
    .unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_customer_consent",
        (SetConsentRequest {
            customer_id: customer,
            kind: ConsentKindKey::Marketing,
            given: true,
        },),
    )
    .unwrap();
    let history = |who| {
        query::<ApiResult<Vec<ConsentEventView>>>(
            &pic,
            id,
            who,
            "customer_consent_history",
            (customer,),
        )
    };
    let h = history(owner).unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!(h[0].kind, ConsentKindKey::Marketing);
    assert!(h
        .iter()
        .all(|e| e.given && e.source == ConsentSourceKey::Staff));
    assert!(h
        .iter()
        .all(|e| e.at_ns > 0 && e.recorded_by == owner.to_text()));
    assert!(matches!(history(staff), Err(ApiError::Denied(_))));

    upgrade(&pic, controller, id, built_wasm("organization"));
    assert_eq!(history(owner).unwrap(), h);
}
