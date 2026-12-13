//! Loans and past years through the canister: owner only, nothing posts to the books (#74 part 3).
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use std::time::Duration;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn owner_keeps_loans_and_past_years_and_an_admin_is_denied() {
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
            address: None,
        },),
    )
    .unwrap();

    let loan = LoanView {
        id: None,
        name: "Equipment loan".into(),
        lender: "Frost Bank".into(),
        balance_cents: 8_420_000,
        credit_limit_cents: None,
        variable_rate: false,
        ends_on: Some("2030-03-01".into()),
        pays_for: "Downtown location".into(),
        archived: false,
        terms: vec![LoanTermsView {
            effective_on: "2026-01-01".into(),
            rate_bp: 750,
            payment_cents: Some(241_000),
        }],
    };
    let l = update::<ApiResult<u64>>(&pic, id, owner, "save_loan", (loan.clone(),)).unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_loan_terms",
        (
            l,
            LoanTermsView {
                effective_on: "2026-06-01".into(),
                rate_bp: 700,
                payment_cents: Some(238_000),
            },
        ),
    )
    .unwrap();
    let loans = query::<ApiResult<Vec<LoanView>>>(&pic, id, owner, "list_loans", ()).unwrap();
    assert_eq!(loans[0].terms.len(), 2);

    let summary = update::<ApiResult<PastYearsSummary>>(
        &pic,
        id,
        owner,
        "replace_past_years",
        (vec![PastMonthRow {
            period: 202001,
            node_id: location,
            revenue_cents: 10_000_000,
            labor_cents: 4_000_000,
            rent_cents: 1_000_000,
            other_costs_cents: 2_000_000,
            customers: Some(400),
            staff: Some(6),
        }],),
    )
    .unwrap();
    assert_eq!(summary.months, 1);
    assert_eq!(summary.years[0].profit_cents, 3_000_000);
    // Nothing posted to the books.
    let journals = query::<ApiResult<Vec<JournalView>>>(
        &pic,
        id,
        owner,
        "list_journals",
        (company, None::<JournalStatus>, None::<u64>, 50u32),
    )
    .unwrap();
    assert!(journals.is_empty());

    // An admin, once their grant applies, is still denied: loans are owner only.
    let admin = user("admin");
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
    pic.advance_time(Duration::from_secs(24 * 3600 + 1));
    pic.tick();
    assert!(matches!(
        query::<ApiResult<Vec<LoanView>>>(&pic, id, admin, "list_loans", ()),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        update::<ApiResult<u64>>(&pic, id, admin, "save_loan", (loan,)),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        query::<ApiResult<PastYearsSummary>>(&pic, id, admin, "past_years_summary", ()),
        Err(ApiError::Denied(_))
    ));
}
