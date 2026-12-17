//! Role-by-capability test matrix (issue #39, design doc "Roles").
//!
//! The expected table below is written by hand from the Roles table, not computed
//! from the code, so a change to a role or to how modes apply fails here until the
//! table is updated on purpose. Each role is granted in its usual mode and place;
//! every capability is checked at the organization, a company and a location.

use crate::access::{authorize, cap, Mode, Role};
use crate::fixture::{ctx, give, sample, OWNER};

/// role | target | allowed capabilities ("-" for none). A Global Admin's
/// operate grant covers what the owner's two grants cover together (0088).
const EXPECTED: &str = "
owner-operate | root | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.draft ledger.post ledger.approve period.close period.signoff period.reopen reports.read limits.manage self.service integrations.manage owner.alerts finance.plan bank.read bank.operate sales.read sales.connect people.read people.personal.read people.manage people.staffing time.read time.manage time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact customers.manage files.share sales.import cash.operate cash.review payroll.read payroll.approve budget.draft budget.approve scenario.plan
owner-operate | A    | org.read org.tax_id.read org.manage access.read access.grant limits.manage integrations.manage owner.alerts finance.plan bank.operate sales.connect people.read people.personal.read people.manage people.staffing time.read time.manage budget.draft
owner-operate | L1   | org.read org.tax_id.read org.manage access.read access.grant limits.manage integrations.manage owner.alerts finance.plan bank.operate sales.connect people.read people.personal.read people.manage people.staffing time.read time.manage budget.draft
owner-oversee | root | org.read org.tax_id.read access.read audit.read ledger.read ledger.approve period.signoff period.reopen reports.read bank.read sales.read people.read people.personal.read time.read time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact files.share cash.review payroll.read payroll.approve budget.approve scenario.plan
owner-oversee | A    | org.read org.tax_id.read access.read audit.read ledger.read ledger.approve period.signoff period.reopen reports.read bank.read sales.read people.read people.personal.read time.read time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact files.share cash.review payroll.read payroll.approve budget.approve scenario.plan
owner-oversee | L1   | org.read org.tax_id.read access.read audit.read ledger.read ledger.approve period.signoff period.reopen reports.read bank.read sales.read people.read people.personal.read time.read time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact files.share cash.review payroll.read payroll.approve budget.approve scenario.plan
admin      | root | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.draft ledger.post ledger.approve period.close period.signoff period.reopen reports.read limits.manage self.service integrations.manage owner.alerts finance.plan bank.read bank.operate sales.read sales.connect people.read people.personal.read people.manage people.staffing time.read time.manage time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact customers.manage files.share sales.import cash.operate cash.review payroll.read payroll.approve budget.draft budget.approve scenario.plan
admin      | A    | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.approve period.signoff period.reopen reports.read limits.manage integrations.manage owner.alerts finance.plan bank.read bank.operate sales.read sales.connect people.read people.personal.read people.manage people.staffing time.read time.manage time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact files.share cash.review payroll.read payroll.approve budget.draft budget.approve scenario.plan
admin      | L1   | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.approve period.signoff period.reopen reports.read limits.manage integrations.manage owner.alerts finance.plan bank.read bank.operate sales.read sales.connect people.read people.personal.read people.manage people.staffing time.read time.manage time.approve time.approve_overtime invoice.credit_approve claims.review bills.approve customers.read customers.contact files.share cash.review payroll.read payroll.approve budget.draft budget.approve scenario.plan
controller | root | -
controller | A    | org.read audit.read ledger.read ledger.approve period.signoff bank.read sales.read claims.review bills.approve cash.review scenario.plan
controller | L1   | org.read audit.read ledger.read ledger.approve period.signoff bank.read sales.read claims.review bills.approve cash.review scenario.plan
accountant | root | -
accountant | A    | org.read org.tax_id.read ledger.read ledger.draft ledger.post ledger.approve period.close bank.read bank.operate sales.read claims.review bills.approve files.share sales.import budget.draft
accountant | L1   | org.read org.tax_id.read budget.draft
hr         | root | -
hr         | A    | org.read access.read people.read people.personal.read people.manage people.staffing time.read payroll.read
hr         | L1   | org.read access.read people.read people.personal.read people.manage people.staffing time.read
manager    | root | -
manager    | A    | -
manager    | L1   | org.read access.read access.grant reports.read sales.read people.read people.staffing time.read time.manage time.approve claims.review bills.approve customers.read customers.contact customers.manage sales.import cash.operate budget.draft
staff      | root | -
staff      | A    | -
staff      | L1   | org.read self.service customers.read
cpa        | root | -
cpa        | A    | org.read org.tax_id.read audit.read ledger.read bank.read files.share
cpa        | L1   | org.read org.tax_id.read audit.read ledger.read bank.read files.share
";

#[test]
fn every_role_against_every_capability() {
    let s = sample();
    // Fresh principals so only the grant under test applies.
    // The owner is checked once per mode, so neither mode hides the other.
    let roles: [(&str, Role, &str, Mode); 9] = [
        ("owner-operate", Role::Owner, "root", Mode::Operate),
        ("owner-oversee", Role::Owner, "root", Mode::Oversee),
        ("admin", Role::Admin, "root", Mode::Operate),
        ("controller", Role::FinanceController, "A", Mode::Oversee),
        ("accountant", Role::Accountant, "A", Mode::Operate),
        ("hr", Role::HrManager, "A", Mode::Operate),
        ("manager", Role::LocationManager, "L1", Mode::Operate),
        ("staff", Role::Staff, "L1", Mode::Operate),
        ("cpa", Role::Cpa, "A", Mode::Oversee),
    ];
    let node = |t: &str| match t {
        "root" => s.root,
        "A" => s.company_a,
        "L1" => s.location_1,
        _ => panic!("unknown target {t}"),
    };
    for (name, role, at, mode) in roles {
        give(
            &s.conn,
            OWNER,
            &format!("matrix-{name}"),
            role,
            node(at),
            mode,
        );
    }
    let mut checked = 0;
    for line in EXPECTED.lines().filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        let (who, target, allowed) = (cols[0], cols[1], cols[2]);
        let principal = format!("matrix-{who}");
        for c in cap::ALL {
            let expect = allowed.split_whitespace().any(|k| k == c.key);
            let got = authorize(&s.conn, &ctx(&principal), *c, node(target)).is_ok();
            assert_eq!(got, expect, "{who} at {target}: {}", c.key);
            checked += 1;
        }
    }
    assert_eq!(checked, 9 * 3 * cap::ALL.len());
}

/// Oversee on a region (#315): a finance controller there gets their read and
/// review rights at the region's locations and nothing at the companies, at
/// locations outside it, or anything that operates.
const REGION_EXPECTED: &str = "
R  | org.read audit.read ledger.read ledger.approve period.signoff bank.read sales.read claims.review bills.approve cash.review scenario.plan
L1 | org.read audit.read ledger.read ledger.approve period.signoff bank.read sales.read claims.review bills.approve cash.review scenario.plan
A  | -
L2 | -
";

#[test]
fn oversee_on_a_region_against_every_capability() {
    let s = sample();
    let o = ctx(OWNER);
    let r =
        crate::groups::create(&s.conn, &o, crate::org::NodeKind::Region, "North", None).unwrap();
    crate::groups::set_member(&s.conn, &o, s.location_1, Some(r)).unwrap();
    give(
        &s.conn,
        OWNER,
        "matrix-region",
        Role::FinanceController,
        r,
        Mode::Oversee,
    );
    let node = |t: &str| match t {
        "R" => r,
        "A" => s.company_a,
        "L1" => s.location_1,
        "L2" => s.location_2,
        _ => panic!("unknown target {t}"),
    };
    let mut checked = 0;
    for line in REGION_EXPECTED.lines().filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        for c in cap::ALL {
            let expect = cols[1].split_whitespace().any(|k| k == c.key);
            let got = authorize(&s.conn, &ctx("matrix-region"), *c, node(cols[0])).is_ok();
            assert_eq!(got, expect, "region oversee at {}: {}", cols[0], c.key);
            checked += 1;
        }
    }
    assert_eq!(checked, 4 * cap::ALL.len());
}

/// Every guarded operation, called by someone with no grant at the target, is
/// denied by the core itself. This fails if an operation loses its guard call,
/// whatever the canister wrapper does (issue #39).
#[test]
fn every_guarded_operation_denies_an_outsider() {
    use crate::access::{self, GrantInput};
    use crate::fixture::{CPA, STAFF, STRANGER};
    use crate::org::{self, Basis, EntityInput, EntityType, NodeKind, NodeUpdate, UnitInput};
    use crate::{ledger, CoreError};

    let s = sample();
    let staff_grant = access::list_grants(&s.conn, &ctx(OWNER), s.location_1)
        .unwrap()
        .into_iter()
        .find(|g| g.principal == STAFF)
        .unwrap()
        .id;
    // Company B: nobody below has a grant there.
    let acct_b = |code: &str| {
        ledger::list_accounts(&s.conn, &ctx(OWNER), s.company_b)
            .unwrap()
            .into_iter()
            .find(|a| a.code == code)
            .unwrap()
            .id
    };
    let line = |account_id, debit_cents, credit_cents| ledger::LineInput {
        account_id,
        unit_id: s.location_3,
        debit_cents,
        credit_cents,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    };
    let journal_b = ledger::JournalInput {
        legal_entity_id: s.company_b,
        entry_date: "2026-11-15".into(),
        memo: "B".into(),
        lines: vec![line(acct_b("6200"), 100, 0), line(acct_b("1000"), 0, 100)],
        submit: true,
    };
    give(
        &s.conn,
        OWNER,
        "accountant-b",
        Role::Accountant,
        s.company_b,
        Mode::Operate,
    );
    let submitted_b = ledger::create_journal(&s.conn, &ctx("accountant-b"), &journal_b).unwrap();
    let draft_b = ledger::create_journal(
        &s.conn,
        &ctx("accountant-b"),
        &ledger::JournalInput {
            submit: false,
            ..journal_b.clone()
        },
    )
    .unwrap();
    let posted_b = ledger::create_journal(&s.conn, &ctx("accountant-b"), &journal_b).unwrap();
    ledger::approve_journal(&s.conn, &ctx(OWNER), posted_b, "ok").unwrap();
    let cash_b = acct_b("1000");
    // A stranger has no grant anywhere; staff at Location 1 reaching Location 2;
    // a CPA (oversee) trying to change things.
    for who in [STRANGER, STAFF, CPA] {
        let c = ctx(who);
        let target = s.location_2;
        let checks: Vec<(&str, Result<(), CoreError>)> = vec![
            (
                "create_legal_entity",
                org::create_legal_entity(
                    &s.conn,
                    &c,
                    &EntityInput {
                        name: "X".into(),
                        entity_type: EntityType::Company,
                        tax_id: None,
                        fiscal_year_start_month: 1,
                        basis: Basis::Accrual,
                        time_zone: "America/Chicago".into(),
                    },
                )
                .map(|_| ()),
            ),
            (
                "create_unit",
                org::create_unit(
                    &s.conn,
                    &c,
                    &UnitInput {
                        legal_entity_id: s.company_a,
                        kind: NodeKind::Location,
                        name: "X".into(),
                        time_zone: "America/Chicago".into(),
                        address: None,
                    },
                )
                .map(|_| ()),
            ),
            (
                "update_node",
                org::update_node(
                    &s.conn,
                    &c,
                    target,
                    &NodeUpdate {
                        name: Some("Renamed".into()),
                        time_zone: None,
                        tax_id: None,
                        fiscal_year_start_month: None,
                        basis: None,
                        address: None,
                    },
                ),
            ),
            ("archive_node", org::set_archived(&s.conn, &c, target, true)),
            (
                "grant_access",
                access::grant(
                    &s.conn,
                    &c,
                    &GrantInput {
                        custom_role_id: None,
                        principal: "someone-new".into(),
                        role: Role::Staff,
                        node_id: target,
                        mode: Mode::Operate,
                        valid_from_ns: None,
                        valid_to_ns: None,
                    },
                )
                .map(|_| ()),
            ),
            ("revoke_access", access::revoke(&s.conn, &c, staff_grant)),
            (
                "list_grants",
                access::list_grants(&s.conn, &c, target).map(|_| ()),
            ),
            (
                "list_pending_grants",
                access::list_pending_grants(&s.conn, &c, target).map(|_| ()),
            ),
            (
                "list_approval_limits",
                crate::limits::list(&s.conn, &c, s.company_b).map(|_| ()),
            ),
            (
                "set_approval_limit",
                crate::limits::set(
                    &s.conn,
                    &c,
                    s.company_b,
                    crate::limits::LimitKind::Journal,
                    Role::Accountant,
                    Some(1),
                ),
            ),
            (
                "list_catalogs",
                crate::catalogs::list(&s.conn, &c).map(|_| ()),
            ),
            (
                "archive_catalog_item",
                crate::catalogs::set_archived(
                    &s.conn,
                    &c,
                    crate::catalogs::Catalog::Program,
                    1,
                    true,
                ),
            ),
            ("list_loans", crate::loans::list(&s.conn, &c).map(|_| ())),
            (
                "archive_loan",
                crate::loans::set_archived(&s.conn, &c, 1, true),
            ),
            (
                "past_years_summary",
                crate::past_years::summary(&s.conn, &c).map(|_| ()),
            ),
            (
                "replace_past_years",
                crate::past_years::replace(&s.conn, &c, &[]).map(|_| ()),
            ),
            (
                "setup_progress",
                crate::setup::progress(&s.conn, &c).map(|_| ()),
            ),
            (
                "change_setup_step",
                crate::setup::change(
                    &s.conn,
                    &c,
                    crate::setup::Step::Banks,
                    crate::setup::StepChange::Skip,
                ),
            ),
            (
                "list_accounts",
                ledger::list_accounts(&s.conn, &c, s.company_b).map(|_| ()),
            ),
            (
                "create_account",
                ledger::create_account(
                    &s.conn,
                    &c,
                    &ledger::AccountInput {
                        legal_entity_id: s.company_b,
                        code: "9999".into(),
                        name: "X".into(),
                        account_type: ledger::AccountType::Expense,
                        bank: false,
                    },
                )
                .map(|_| ()),
            ),
            (
                "archive_account",
                ledger::set_account_archived(&s.conn, &c, cash_b, true),
            ),
            (
                "restore_account",
                ledger::set_account_archived(&s.conn, &c, cash_b, false),
            ),
            (
                "submit_journal",
                ledger::submit_journal(&s.conn, &c, draft_b),
            ),
            (
                "reverse_journal",
                ledger::reverse_journal(&s.conn, &c, posted_b, "2026-11-20", "x").map(|_| ()),
            ),
            (
                "create_journal",
                ledger::create_journal(&s.conn, &c, &journal_b).map(|_| ()),
            ),
            (
                "approve_journal",
                ledger::approve_journal(&s.conn, &c, submitted_b, "ok").map(|_| ()),
            ),
            (
                "reject_journal",
                ledger::reject_journal(&s.conn, &c, submitted_b, "no"),
            ),
            (
                "get_journal",
                ledger::get_journal(&s.conn, &c, submitted_b).map(|_| ()),
            ),
            (
                "list_journals",
                ledger::list_journals(&s.conn, &c, s.company_b, None, None, 10).map(|_| ()),
            ),
            (
                "trial_balance",
                ledger::trial_balance(&s.conn, &c, s.company_b, None, 202_601, 202_612).map(|_| ()),
            ),
            (
                "list_integrations",
                crate::integrations::list(&s.conn, &c).map(|_| ()),
            ),
            (
                "connect_integration",
                crate::integrations::connect(
                    &s.conn,
                    &c,
                    "resend",
                    "re_abcdefgh",
                    Some("a@example.com"),
                )
                .map(|_| ()),
            ),
            (
                "test_integration",
                crate::integrations::begin_test(&s.conn, &c, "resend").map(|_| ()),
            ),
            (
                "disconnect_integration",
                crate::integrations::disconnect(&s.conn, &c, "resend"),
            ),
            (
                "create_invite",
                crate::invitations::create(
                    &s.conn,
                    &c,
                    &crate::invitations::InviteInput {
                        email: None,
                        role: crate::access::Role::Staff,
                        node_id: s.location_3,
                        mode: crate::access::Mode::Operate,
                        grant_valid_to_ns: None,
                        needs_approval: false,
                        app_origin: "https://a.icp0.io".into(),
                        language: Default::default(),
                    },
                    [0; 32],
                )
                .map(|_| ()),
            ),
            (
                "list_invites",
                crate::invitations::list(&s.conn, &c, s.location_3).map(|_| ()),
            ),
            (
                "set_owner_alert_address",
                crate::integrations::set_owner_alert_address(&s.conn, &c, "x@example.com"),
            ),
        ];
        for (op, r) in checks {
            assert!(
                matches!(r, Err(CoreError::Denied(_))),
                "{op} by {who} at Location 2: {r:?}"
            );
        }
    }
}
