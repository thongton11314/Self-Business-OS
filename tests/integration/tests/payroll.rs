//! Pay periods through the canister (#259): the owner sets a schedule and
//! approves a finished period, exports it and marks it submitted (#260),
//! staff can't read or export payroll, and periods survive an upgrade.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::payroll_api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn owner_sets_a_schedule_and_approves_a_period() {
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
    let _location = update::<ApiResult<u64>>(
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
            node_id: _location,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
            custom_role_id: None,
        },),
    )
    .unwrap();
    // No schedule yet: the owner sets one.
    let o =
        query::<ApiResult<PayrollOverviewView>>(&pic, id, owner, "payroll_overview", (company,))
            .unwrap();
    assert!(o.schedule.is_none() && o.periods.is_empty());
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_pay_schedule",
        (SetPayScheduleRequest {
            company_id: company,
            schedule: PaySchedule {
                kind: PayScheduleKind::Monthly,
                anchor_date: None,
            },
        },),
    )
    .unwrap();
    let o =
        query::<ApiResult<PayrollOverviewView>>(&pic, id, owner, "payroll_overview", (company,))
            .unwrap();
    let start = o.next_start.expect("a period to review");
    assert!(start.ends_with("-01"));
    let dash = query::<ApiResult<PayrollDashboardView>>(
        &pic,
        id,
        owner,
        "payroll_dashboard",
        (company, start.clone()),
    )
    .unwrap();
    assert!(dash.ended && dash.status.is_none() && dash.lines.is_empty());

    // Staff can't see payroll or approve it.
    assert!(query::<ApiResult<PayrollDashboardView>>(
        &pic,
        id,
        staff,
        "payroll_dashboard",
        (company, start.clone()),
    )
    .is_err());
    let req = ApprovePayPeriodRequest {
        company_id: company,
        start: start.clone(),
        leave_out: vec![],
    };
    assert!(
        update::<ApiResult<u64>>(&pic, id, staff, "approve_pay_period", (req.clone(),)).is_err()
    );
    let period =
        update::<ApiResult<u64>>(&pic, id, owner, "approve_pay_period", (req.clone(),)).unwrap();
    // Twice is refused.
    assert!(update::<ApiResult<u64>>(&pic, id, owner, "approve_pay_period", (req,)).is_err());

    // An empty period exports a header-only file; staff can't export.
    let req = PayrollExportRequest {
        company_id: company,
        start: start.clone(),
        layout: PayrollLayout::Gusto,
    };
    assert!(update::<ApiResult<PayrollFileView>>(
        &pic,
        id,
        staff,
        "export_pay_period",
        (req.clone(),)
    )
    .is_err());
    let file =
        update::<ApiResult<PayrollFileView>>(&pic, id, owner, "export_pay_period", (req,)).unwrap();
    assert_eq!(file.rows, 0);
    assert!(file
        .content
        .starts_with("Last_name,First_name,Gusto_employee_id"));
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "mark_pay_period_submitted",
        (company, start.clone()),
    )
    .unwrap();

    upgrade(&pic, controller, id, built_wasm("organization"));
    let o =
        query::<ApiResult<PayrollOverviewView>>(&pic, id, owner, "payroll_overview", (company,))
            .unwrap();
    assert_eq!(o.periods.len(), 1);
    assert_eq!(o.periods[0].id, period);
    assert_eq!(o.periods[0].status, PayPeriodStatus::Exported);
    let dash = query::<ApiResult<PayrollDashboardView>>(
        &pic,
        id,
        owner,
        "payroll_dashboard",
        (company, start),
    )
    .unwrap();
    assert_eq!(dash.status, Some(PayPeriodStatus::Exported));
}
