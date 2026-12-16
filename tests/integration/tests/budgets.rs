//! Budgets by month through the real canister (#311): a location manager drafts
//! and sends a budget, the owner sees it in Tasks and approves it, and the
//! approved version is locked.
#![cfg(not(target_arch = "wasm32"))]

use integration_tests::*;
use organization::api::*;
use organization::budgets_api::*;
use organization::scenarios_api::*;
use organization::tasks_api::*;

use integration_tests::{call_query as query, call_update as update};

#[test]
fn a_manager_drafts_and_the_owner_approves() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let owner = user("owner");
    let manager = user("manager");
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
    let unit = |name: &str| {
        update::<ApiResult<u64>>(
            &pic,
            id,
            owner,
            "create_unit",
            (NewUnit {
                legal_entity_id: company,
                kind: NodeKindKey::Location,
                name: name.into(),
                time_zone: "America/Chicago".into(),
                address: None,
            },),
        )
        .unwrap()
    };
    let (westside, eastside) = (unit("Westside"), unit("Eastside"));
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: manager,
            role: RoleKey::LocationManager,
            node_id: westside,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    let accounts: Vec<AccountView> =
        query::<ApiResult<_>>(&pic, id, owner, "list_accounts", (company,)).unwrap();
    let sales = accounts.iter().find(|a| a.code == "4000").unwrap().id;

    // The manager drafts their own location, not another.
    assert!(matches!(
        update::<ApiResult<u64>>(&pic, id, manager, "start_budget", (eastside, 2027u32)),
        Err(ApiError::Denied(_))
    ));
    let b =
        update::<ApiResult<u64>>(&pic, id, manager, "start_budget", (westside, 2027u32)).unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        manager,
        "save_budget_lines",
        (
            b,
            vec![BudgetCellInput {
                account_id: sales,
                period: 202701,
                amount_cents: 3_800_000,
            }],
        ),
    )
    .unwrap();
    update::<ApiResult<()>>(&pic, id, manager, "submit_budget", (b,)).unwrap();

    // The owner finds it in Tasks and approves it.
    // Tasks is a free query (decision 0078), so approving from it must name
    // the card as the owner saw it.
    let tasks: Vec<TaskView> = query::<ApiResult<_>>(&pic, id, owner, "task_inbox", ()).unwrap();
    let card = tasks
        .iter()
        .find(|t| t.kind == TaskKindKey::Budget)
        .unwrap_or_else(|| panic!("{tasks:?}"));
    assert!(matches!(
        update::<ApiResult<()>>(
            &pic,
            id,
            owner,
            "decide_task",
            (
                card.key.clone(),
                true,
                String::new(),
                Some("a different budget".to_string())
            ),
        ),
        Err(ApiError::Invalid(_))
    ));
    assert!(matches!(
        update::<ApiResult<()>>(&pic, id, manager, "decide_budget", (b, true, String::new())),
        Err(ApiError::Denied(_))
    ));
    update::<ApiResult<()>>(&pic, id, owner, "decide_budget", (b, true, String::new())).unwrap();

    let view: BudgetView = query::<ApiResult<_>>(&pic, id, manager, "budget", (b,)).unwrap();
    assert_eq!(view.version.status, BudgetStatus::Approved);
    assert!(!view.can_edit);
    assert!(update::<ApiResult<()>>(
        &pic,
        id,
        manager,
        "save_budget_lines",
        (b, Vec::<BudgetCellInput>::new()),
    )
    .is_err());
    let co: Vec<BudgetUnitTotalsView> =
        query::<ApiResult<_>>(&pic, id, owner, "company_budget", (company, 2027u32)).unwrap();
    let w = co.iter().find(|u| u.unit_id == westside).unwrap();
    assert_eq!((w.version, w.money_in[0]), (Some(1), 3_800_000));
    let list: BudgetVersionsView =
        query::<ApiResult<_>>(&pic, id, manager, "budget_versions", (westside, 2027u32)).unwrap();
    assert!(list.can_draft && list.versions.len() == 1);

    // Budget vs actual: no actuals yet, so nothing is over; the owner sets thresholds.
    let cmp: BudgetComparisonView = query::<ApiResult<_>>(
        &pic,
        id,
        manager,
        "budget_vs_actual",
        (company, Some(westside), 202701u32, 202701u32),
    )
    .unwrap();
    assert_eq!(cmp.units.len(), 1);
    assert!(cmp.units[0].has_budget && cmp.categories.iter().all(|c| !c.over));
    let s = BudgetAlertSettings {
        over_pct: 15,
        amber_pts: 5,
        red_pts: 10,
    };
    assert!(update::<ApiResult<()>>(&pic, id, manager, "set_budget_alert_settings", (s,)).is_err());
    update::<ApiResult<()>>(&pic, id, owner, "set_budget_alert_settings", (s,)).unwrap();

    // The cash forecast: 13 weeks with the approved budget filling them.
    let f: CashForecastView =
        query::<ApiResult<_>>(&pic, id, owner, "cash_forecast", (Some(company),)).unwrap();
    assert_eq!(f.weeks.len(), 13);
    assert!(query::<ApiResult<CashForecastView>>(
        &pic,
        id,
        user("nobody"),
        "cash_forecast",
        (None::<u64>,)
    )
    .is_err());

    // What-if: run and save a scenario for the company; the manager can't plan.
    let levers = vec![LeverView::ChangePrices {
        change_bp: 500,
        start_month: 1,
    }];
    let o: ScenarioOutcomeView =
        query::<ApiResult<_>>(&pic, id, owner, "run_scenario", (company, levers.clone())).unwrap();
    assert_eq!(o.cash.len(), 36);
    let sid = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_scenario",
        (
            None::<u64>,
            company,
            "Prices up".to_string(),
            levers.clone(),
        ),
    )
    .unwrap();
    let saved: Vec<SavedScenarioView> =
        query::<ApiResult<_>>(&pic, id, owner, "scenarios", (company,)).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, sid);
    assert!(query::<ApiResult<ScenarioOutcomeView>>(
        &pic,
        id,
        manager,
        "run_scenario",
        (company, levers)
    )
    .is_err());
}
