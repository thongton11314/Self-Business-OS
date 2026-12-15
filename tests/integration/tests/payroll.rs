//! Pay periods through the canister (#259): the owner sets a schedule and
//! approves a finished period, exports it and marks it submitted (#260),
//! imports and posts the provider's register (#261), staff can't read or
//! export payroll, and periods survive an upgrade.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::payroll_api::*;
use organization::people_api::*;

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
    // Time off (#275) can't change once the period is approved, and staff can't add it.
    let off = AddTimeOffRequest {
        company_id: company,
        start: start.clone(),
        person_id: 1,
        kind: TimeOffKind::Vacation,
        minutes: 480,
        note: String::new(),
    };
    for who in [owner, staff] {
        assert!(update::<ApiResult<u64>>(&pic, id, who, "add_time_off", (off.clone(),)).is_err());
    }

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

    // The register (#261): a salaried person with no time is booked to their
    // job's location. Staff can't import; the owner imports and posts.
    let person = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_person",
        (PersonInputView {
            id: None,
            display_name: "Cy".into(),
            work_email: None,
            work_phone: None,
            principal: None,
            personal: None,
            first_job: Some(JobInputView {
                id: None,
                person_id: 0,
                company_id: company,
                location_id: Some(_location),
                job_title_id: None,
                manager_id: None,
                start_date: "2020-01-01".into(),
                end_date: None,
                pay_type: PayTypeKey::Salary,
                remote: None,
            }),
        },),
    )
    .unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_payroll_provider_id",
        (SetPayrollProviderIdRequest {
            company_id: company,
            person_id: person,
            provider_id: Some("G-3".into()),
        },),
    )
    .unwrap();
    // Cash or split pay (#278): HR or the owner sets it, staff can't; it waits a day.
    let set = SetPayMethodRequest {
        company_id: company,
        person_id: person,
        method: PayMethod::Split,
        cash_cents: 20_000,
    };
    assert!(update::<ApiResult<u64>>(&pic, id, staff, "set_pay_method", (set.clone(),)).is_err());
    update::<ApiResult<u64>>(&pic, id, owner, "set_pay_method", (set,)).unwrap();
    let methods =
        query::<ApiResult<Vec<PersonPayMethodView>>>(&pic, id, owner, "pay_methods", (company,))
            .unwrap();
    let cy = methods.iter().find(|m| m.person_id == person).unwrap();
    assert_eq!(
        (cy.method, cy.pending.as_ref().map(|p| p.method)),
        (PayMethod::Deposit, Some(PayMethod::Split))
    );
    assert!(
        query::<ApiResult<Vec<CashReceiptView>>>(&pic, id, staff, "my_cash_receipts", ())
            .unwrap()
            .is_empty()
    );
    let import = ImportPayrollRegisterRequest {
        company_id: company,
        start: start.clone(),
        file_name: "register.csv".into(),
        file_sha256: "ab".repeat(32),
        rows: vec![PayrollRegisterRow {
            provider_id: "G-3".into(),
            gross_cents: 400_000,
            cash_tips_cents: 0,
            paycheck_tips_cents: 0,
            reimbursement_cents: 0,
            employee_taxes_cents: 60_000,
            deductions_cents: 10_000,
            employer_taxes_cents: 31_000,
            net_cents: 330_000,
            cash_pay_cents: 20_000,
            minutes: None,
            period_start: Some(start.clone()),
            period_end: None,
        }],
    };
    assert!(update::<ApiResult<PayrollImportView>>(
        &pic,
        id,
        staff,
        "import_payroll_register",
        (import.clone(),)
    )
    .is_err());
    let v = update::<ApiResult<PayrollImportView>>(
        &pic,
        id,
        owner,
        "import_payroll_register",
        (import,),
    )
    .unwrap();
    assert_eq!(v.status, PayrollImportStatus::Draft);
    assert!(matches!(
        v.differences.as_slice(),
        [PayrollDifference::NoApprovedTime { .. }]
    ));
    let journal = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "post_payroll_register",
        (PostPayrollRegisterRequest {
            company_id: company,
            start: start.clone(),
            pay_date: v.period_end.clone(),
        },),
    )
    .unwrap();

    // Cy has no sign-in, so the owner records the paper signature for the cash part.
    let receipts = query::<ApiResult<Vec<CashReceiptView>>>(
        &pic,
        id,
        owner,
        "cash_receipts",
        (company, start.clone()),
    )
    .unwrap();
    assert_eq!(receipts.len(), 1);
    let r = &receipts[0];
    assert_eq!(
        (r.amount_cents, r.status),
        (20_000, CashReceiptStatus::Pending)
    );
    assert!(
        update::<ApiResult<()>>(&pic, id, staff, "sign_cash_receipt_on_paper", (r.id,)).is_err()
    );
    update::<ApiResult<()>>(&pic, id, owner, "sign_cash_receipt_on_paper", (r.id,)).unwrap();

    upgrade(&pic, controller, id, built_wasm("organization"));
    let v = query::<ApiResult<Option<PayrollImportView>>>(
        &pic,
        id,
        owner,
        "payroll_register_import",
        (company, start.clone()),
    )
    .unwrap()
    .expect("the posted import");
    assert_eq!(
        (v.status, v.journal_id),
        (PayrollImportStatus::Posted, Some(journal))
    );
    assert_eq!(v.totals.gross_cents, 400_000);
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
    assert!(dash.time_off.is_empty());
}
