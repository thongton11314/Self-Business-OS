//! Month-end close through the real canister: soft and hard close, posts into a
//! closed month denied, owner-only reopen with its 24-hour wait, opening
//! balances, and close records across an upgrade (#95). The sign-off freezes a
//! version for the CPA package (#98).
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use organization::books_api::*;
use organization::report_versions_api::*;
use pocket_ic::PocketIc;
use std::time::Duration;

struct Books {
    pic: PocketIc,
    id: Principal,
    controller: Principal,
    company: u64,
    location: u64,
    cash: u64,
    supplies: u64,
}

fn owner() -> Principal {
    user("owner")
}
fn accountant() -> Principal {
    user("accountant")
}
fn controller_role() -> Principal {
    user("finance-controller")
}

fn setup() -> Books {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    call_update::<ApiResult<u64>>(
        &pic,
        id,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner: owner(),
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let company = call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner(),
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
    let location = call_update::<ApiResult<u64>>(
        &pic,
        id,
        owner(),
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
    for (who, role, mode) in [
        (accountant(), RoleKey::Accountant, AccessMode::Operate),
        (
            controller_role(),
            RoleKey::FinanceController,
            AccessMode::Oversee,
        ),
    ] {
        call_update::<ApiResult<u64>>(
            &pic,
            id,
            owner(),
            "grant_access",
            (GrantRequest {
                custom_role_id: None,
                principal: who,
                role,
                node_id: company,
                mode,
                valid_from_ns: None,
                valid_to_ns: None,
            },),
        )
        .unwrap();
    }
    let accounts: Vec<AccountView> =
        call_query::<ApiResult<_>>(&pic, id, accountant(), "list_accounts", (company,)).unwrap();
    let code = |c: &str| accounts.iter().find(|a| a.code == c).unwrap().id;
    let (cash, supplies) = (code("1000"), code("6200"));
    Books {
        pic,
        id,
        controller,
        company,
        location,
        cash,
        supplies,
    }
}

impl Books {
    fn journal(&self, cents: u64) -> NewJournal {
        let line = |account_id, debit_cents, credit_cents| JournalLine {
            account_id,
            unit_id: self.location,
            debit_cents,
            credit_cents,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        };
        NewJournal {
            legal_entity_id: self.company,
            entry_date: "2026-11-15".into(),
            memo: "Supplies".into(),
            lines: vec![line(self.supplies, cents, 0), line(self.cash, 0, cents)],
            submit: true,
        }
    }

    fn create(&self, cents: u64) -> u64 {
        call_update::<ApiResult<u64>>(
            &self.pic,
            self.id,
            accountant(),
            "create_journal",
            (self.journal(cents),),
        )
        .unwrap()
    }

    fn approve(&self, who: Principal, journal: u64, seen_total: u64) -> ApiResult<Approval> {
        call_update(
            &self.pic,
            self.id,
            who,
            "approve_journal",
            (journal, seen_total, "ok".to_string()),
        )
    }

    fn status_of(&self, journal: u64) -> JournalStatus {
        call_query::<ApiResult<JournalView>>(
            &self.pic,
            self.id,
            accountant(),
            "get_journal",
            (journal,),
        )
        .unwrap()
        .status
    }

    fn balance(&self, account: u64) -> i128 {
        let rows: Vec<TrialBalanceRow> = call_query::<ApiResult<_>>(
            &self.pic,
            self.id,
            accountant(),
            "trial_balance",
            (self.company, None::<u64>, 202_601u32, 202_612u32),
        )
        .unwrap();
        let total: i128 = rows
            .iter()
            .map(|r| r.debit_cents as i128 - r.credit_cents as i128)
            .sum();
        assert_eq!(total, 0, "the books balance");
        rows.iter()
            .find(|r| r.account_id == account)
            .map_or(0, |r| r.debit_cents as i128 - r.credit_cents as i128)
    }
}

const NOV: u32 = 202_611;

impl Books {
    fn tick_checklist(&self) {
        let list: Vec<CloseCheckView> = call_query::<ApiResult<_>>(
            &self.pic,
            self.id,
            accountant(),
            "close_checklist",
            (self.company, NOV),
        )
        .unwrap();
        assert_eq!(list.len(), 3, "one location, three items");
        for c in list {
            call_update::<ApiResult<()>>(
                &self.pic,
                self.id,
                accountant(),
                "set_close_check",
                (SetCloseCheck {
                    legal_entity_id: self.company,
                    period: NOV,
                    unit_id: c.unit_id,
                    item: c.item,
                    state: Some(CloseCheckState::Done),
                    note: String::new(),
                },),
            )
            .unwrap();
        }
    }

    fn close(&self) {
        self.tick_checklist();
        call_update::<ApiResult<()>>(
            &self.pic,
            self.id,
            accountant(),
            "soft_close_period",
            (self.company, NOV),
        )
        .unwrap();
        call_update::<ApiResult<()>>(
            &self.pic,
            self.id,
            controller_role(),
            "hard_close_period",
            (self.company, NOV),
        )
        .unwrap();
    }

    fn status(&self) -> PeriodStatus {
        let list: Vec<PeriodView> = call_query::<ApiResult<_>>(
            &self.pic,
            self.id,
            accountant(),
            "list_periods",
            (self.company, 202_612u32),
        )
        .unwrap();
        list.into_iter().find(|p| p.period == NOV).unwrap().status
    }

    fn try_create(&self) -> ApiResult<u64> {
        call_update(
            &self.pic,
            self.id,
            accountant(),
            "create_journal",
            (self.journal(1_000),),
        )
    }
}

#[test]
fn a_closed_month_takes_no_posts_and_reopens_only_through_the_owner() {
    let b = setup();
    let j = b.create(1_000);
    call_update::<ApiResult<Approval>>(
        &b.pic,
        b.id,
        controller_role(),
        "approve_journal",
        (j, 1_000u64, String::new()),
    )
    .unwrap();
    b.close();
    assert_eq!(b.status(), PeriodStatus::HardClosed);
    assert!(matches!(b.try_create(), Err(ApiError::Denied(_))));

    // The accountant asks; it goes to the owner. The controller can't approve it.
    let req = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "request_period_reopen",
        (b.company, NOV, "a bill was missed".to_string()),
    )
    .unwrap();
    assert!(matches!(
        call_update::<ApiResult<()>>(
            &b.pic,
            b.id,
            controller_role(),
            "decide_period_reopen",
            (req, true)
        ),
        Err(ApiError::Denied(_))
    ));
    call_update::<ApiResult<()>>(&b.pic, b.id, owner(), "decide_period_reopen", (req, true))
        .unwrap();
    assert_eq!(b.status(), PeriodStatus::HardClosed, "waits 24 hours");

    // Records survive an upgrade, and the reopen takes effect a day later.
    upgrade(&b.pic, b.controller, b.id, built_wasm("organization"));
    assert_eq!(b.status(), PeriodStatus::HardClosed);
    b.pic.advance_time(Duration::from_secs(24 * 3600));
    b.pic.tick();
    assert_eq!(b.status(), PeriodStatus::Open);
    b.try_create().unwrap();
}

#[test]
fn the_sign_off_freezes_a_version_the_cpa_downloads_until_their_grant_ends() {
    let b = setup();
    let cpa = user("cpa");
    let now = b.pic.get_time().as_nanos_since_unix_epoch();
    call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        owner(),
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: cpa,
            role: RoleKey::Cpa,
            node_id: b.company,
            mode: AccessMode::Oversee,
            valid_from_ns: None,
            valid_to_ns: Some(now + 2 * 24 * 3600 * 1_000_000_000),
        },),
    )
    .unwrap();
    let j = b.create(1_000);
    b.approve(controller_role(), j, 1_000).unwrap();
    b.close();

    let list: Vec<ReportVersionSummary> =
        call_query::<ApiResult<_>>(&b.pic, b.id, cpa, "list_report_versions", (b.company,))
            .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].period, list[0].version_no), (NOV, 1));
    assert_eq!(list[0].signed_off_by, controller_role().to_text());
    let v: ReportVersionView =
        call_query::<ApiResult<_>>(&b.pic, b.id, cpa, "get_report_version", (list[0].id,)).unwrap();
    assert!(v
        .totals
        .iter()
        .any(|t| t.sheet == ReportSheet::Pnl && t.name == "expenses" && t.amount_cents == 1_000));
    for format in [PackageFormat::Pdf, PackageFormat::Xlsx] {
        let p: PackageChunk = call_update::<ApiResult<_>>(
            &b.pic,
            b.id,
            cpa,
            "cpa_package",
            (list[0].id, format, 0u32),
        )
        .unwrap();
        assert_eq!((p.chunks, p.bytes.len() as u64), (1, p.size));
    }

    // Two days on, the CPA's grant has ended: reads are denied, and update calls
    // (the package download) are dropped at ingress for someone with no grant.
    b.pic.advance_time(Duration::from_secs(3 * 24 * 3600));
    b.pic.tick();
    assert!(matches!(
        call_query::<ApiResult<Vec<ReportVersionSummary>>>(
            &b.pic,
            b.id,
            cpa,
            "list_report_versions",
            (b.company,)
        ),
        Err(ApiError::Denied(_))
    ));
    assert!(matches!(
        call_query::<ApiResult<ReportVersionView>>(
            &b.pic,
            b.id,
            cpa,
            "get_report_version",
            (list[0].id,)
        ),
        Err(ApiError::Denied(_))
    ));
}

#[test]
fn opening_balances_that_do_not_balance_are_refused() {
    let b = setup();
    let line = |account_id, debit_cents, credit_cents| JournalLine {
        account_id,
        unit_id: b.location,
        debit_cents,
        credit_cents,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    };
    let enter = |lines| {
        call_update::<ApiResult<u64>>(
            &b.pic,
            b.id,
            accountant(),
            "enter_opening_balances",
            (NewOpeningBalances {
                legal_entity_id: b.company,
                as_of_date: "2026-10-31".into(),
                lines,
            },),
        )
    };
    assert!(matches!(
        enter(vec![line(b.cash, 5_000, 0), line(b.supplies, 0, 4_000)]),
        Err(ApiError::Invalid(_))
    ));
    let id = enter(vec![line(b.cash, 5_000, 0), line(b.supplies, 0, 5_000)]).unwrap();
    assert_eq!(b.status_of(id), JournalStatus::Submitted);
}

#[test]
fn the_general_ledger_pages_posted_lines_and_accounts_can_be_renamed() {
    let b = setup();
    for _ in 0..3 {
        let j = b.create(1_000);
        call_update::<ApiResult<Approval>>(
            &b.pic,
            b.id,
            controller_role(),
            "approve_journal",
            (j, 1_000u64, String::new()),
        )
        .unwrap();
    }
    let page = |before: Option<u64>| -> Vec<LedgerLineView> {
        call_query::<ApiResult<_>>(
            &b.pic,
            b.id,
            accountant(),
            "general_ledger",
            (LedgerQueryView {
                legal_entity_id: b.company,
                account_id: Some(b.cash),
                unit_id: None,
                from_period: NOV,
                to_period: NOV,
                before_line_id: before,
                limit: 2,
            },),
        )
        .unwrap()
    };
    let first = page(None);
    assert_eq!(first.len(), 2);
    assert_eq!(page(Some(first[1].line_id)).len(), 1);
    call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        accountant(),
        "rename_account",
        (b.cash, "Main checking".to_string()),
    )
    .unwrap();
    let accounts: Vec<AccountView> =
        call_query::<ApiResult<_>>(&b.pic, b.id, accountant(), "list_accounts", (b.company,))
            .unwrap();
    assert!(accounts.iter().any(|a| a.name == "Main checking"));
}

#[test]
fn statements_come_from_balances_and_a_manager_sees_only_their_location() {
    let b = setup();
    let j = b.create(2_500);
    call_update::<ApiResult<Approval>>(
        &b.pic,
        b.id,
        controller_role(),
        "approve_journal",
        (j, 2_500u64, String::new()),
    )
    .unwrap();
    let pnl = |who: Principal, scope: ReportScopeKey| -> ApiResult<StatementView> {
        call_query(
            &b.pic,
            b.id,
            who,
            "statement",
            (StatementRequest {
                scope,
                kind: StatementKind::ProfitAndLoss,
                basis: ReportBasis::Accrual,
                from_period: NOV,
                to_period: NOV,
            },),
        )
    };
    let st = pnl(accountant(), ReportScopeKey::Company(b.company)).unwrap();
    let net = st.totals.iter().find(|t| t.name == "net_income").unwrap();
    assert_eq!(net.amount_cents, -2_500, "supplies expense");
    assert_eq!(st.lines[0].drill[0].account_id, b.supplies);

    let manager = user("manager");
    call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        owner(),
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: manager,
            role: RoleKey::LocationManager,
            node_id: b.location,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    let scopes: Vec<ReportScopeView> =
        call_query::<ApiResult<_>>(&b.pic, b.id, manager, "report_scopes", ()).unwrap();
    assert_eq!(scopes.len(), 1);
    assert_eq!(scopes[0].scope, ReportScopeKey::Unit(b.location));
    assert!(pnl(manager, ReportScopeKey::Unit(b.location)).is_ok());
    assert!(matches!(
        pnl(manager, ReportScopeKey::Company(b.company)),
        Err(ApiError::Denied(_))
    ));
}
