//! The ledger through the real canister: four-eyes approval, limits,
//! verified approval amounts, reversals and balances across an upgrade.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use pocket_ic::PocketIc;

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

    fn status(&self, journal: u64) -> JournalStatus {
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

#[derive(candid::CandidType, serde::Deserialize)]
struct Storage {
    audit_events: u64,
}
#[derive(candid::CandidType, serde::Deserialize)]
struct H {
    storage: Option<Storage>,
}

fn audit_events(b: &Books) -> u64 {
    let h: H = candid::decode_one(&health_raw(&b.pic, b.id)).unwrap();
    h.storage.unwrap().audit_events
}

#[test]
fn a_journal_posts_only_after_someone_else_approves_it() {
    let b = setup();
    let j = b.create(12_000);
    assert_eq!(b.status(j), JournalStatus::Submitted);
    let before = audit_events(&b);
    assert!(matches!(
        b.approve(accountant(), j, 12_000),
        Err(ApiError::Denied(_))
    ));
    assert_eq!(audit_events(&b), before + 1, "self-approval is audited");
    assert_eq!(b.balance(b.supplies), 0, "nothing posted yet");
    assert_eq!(
        b.approve(controller_role(), j, 12_000),
        Ok(Approval::Posted)
    );
    assert_eq!(b.status(j), JournalStatus::Posted);
    assert_eq!(b.balance(b.supplies), 12_000);
    assert_eq!(b.balance(b.cash), -12_000);
}

#[test]
fn an_approval_for_a_different_amount_is_refused() {
    let b = setup();
    let j = b.create(12_000);
    assert!(matches!(
        b.approve(controller_role(), j, 1_200),
        Err(ApiError::Invalid(_))
    ));
    assert_eq!(b.status(j), JournalStatus::Submitted);
}

#[test]
fn over_the_limit_goes_to_the_next_level() {
    let b = setup();
    // $30,000: over the controller's $25,000 limit.
    let j = b.create(3_000_000);
    assert_eq!(
        b.approve(controller_role(), j, 3_000_000),
        Ok(Approval::Escalated)
    );
    assert_eq!(b.balance(b.supplies), 0);
    assert_eq!(b.approve(owner(), j, 3_000_000), Ok(Approval::Posted));
    assert_eq!(b.balance(b.supplies), 3_000_000);
}

#[test]
fn corrections_are_reversals_and_the_books_survive_an_upgrade() {
    let b = setup();
    let j = b.create(5_000);
    b.approve(controller_role(), j, 5_000).unwrap();
    let r: u64 = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "reverse_journal",
        (j, "2026-11-20".to_string(), "Wrong account".to_string()),
    )
    .unwrap();
    // The reversal goes through approval like any journal.
    assert_eq!(b.balance(b.supplies), 5_000);
    let seen: JournalView =
        call_update::<ApiResult<_>>(&b.pic, b.id, controller_role(), "journal_for_review", (r,))
            .unwrap();
    assert_eq!(seen.reverses_journal_id, Some(j));
    b.approve(controller_role(), r, seen.total_cents).unwrap();
    assert_eq!(b.balance(b.supplies), 0);

    let kept = b.create(7_500);
    b.approve(controller_role(), kept, 7_500).unwrap();
    upgrade(&b.pic, b.controller, b.id, built_wasm("organization"));
    assert_eq!(b.balance(b.supplies), 7_500);
    assert_eq!(b.status(j), JournalStatus::Posted);
    let page: Vec<JournalView> = call_query::<ApiResult<_>>(
        &b.pic,
        b.id,
        accountant(),
        "list_journals",
        (b.company, Some(JournalStatus::Posted), None::<u64>, 2u32),
    )
    .unwrap();
    assert_eq!(page.iter().map(|v| v.id).collect::<Vec<_>>(), vec![kept, r]);
}

/// Company B with a location, and the accountant and controller there too.
fn second_company(b: &Books) -> (u64, u64) {
    let company = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        owner(),
        "create_legal_entity",
        (NewLegalEntity {
            name: "Company B".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    let location = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        owner(),
        "create_unit",
        (NewUnit {
            legal_entity_id: company,
            kind: NodeKindKey::Location,
            name: "Location 3".into(),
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
            &b.pic,
            b.id,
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
    (company, location)
}

#[test]
fn an_entry_between_companies_posts_in_both_with_one_approval() {
    let b = setup();
    let (company_b, location_b) = second_company(&b);
    let code = |entity: u64, c: &str| {
        let accounts: Vec<AccountView> =
            call_query::<ApiResult<_>>(&b.pic, b.id, accountant(), "list_accounts", (entity,))
                .unwrap();
        accounts.iter().find(|a| a.code == c).unwrap().id
    };
    let line = |account_id, unit_id, debit_cents, credit_cents| JournalLine {
        account_id,
        unit_id,
        debit_cents,
        credit_cents,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    };
    let due_from = code(b.company, "1400");
    let entry = NewIntercompany {
        entry_date: "2026-11-15".into(),
        memo: "B share of supplies".into(),
        a: IntercompanyHalf {
            legal_entity_id: b.company,
            lines: vec![
                line(due_from, b.location, 7_500, 0),
                line(b.supplies, b.location, 0, 7_500),
            ],
        },
        b: IntercompanyHalf {
            legal_entity_id: company_b,
            lines: vec![
                line(code(company_b, "6200"), location_b, 7_500, 0),
                line(code(company_b, "2450"), location_b, 0, 7_500),
            ],
        },
    };
    let ids: IntercompanyIds =
        call_update::<ApiResult<_>>(&b.pic, b.id, accountant(), "create_intercompany", (entry,))
            .unwrap();
    let view = |j: u64| {
        call_query::<ApiResult<JournalView>>(&b.pic, b.id, accountant(), "get_journal", (j,))
            .unwrap()
    };
    assert_eq!(view(ids.a).partner_journal_id, Some(ids.b));
    assert_eq!(
        b.approve(controller_role(), ids.b, 7_500),
        Ok(Approval::Posted)
    );
    assert_eq!(b.status(ids.a), JournalStatus::Posted);
    assert_eq!(view(ids.b).status, JournalStatus::Posted);
    assert_eq!(b.balance(due_from), 7_500);
}

/// Safe retries (#456): the same journal sent again with the same request key
/// returns the first id and saves nothing new; without a key, or once saved
/// and sent on purpose with a new key, it is a new journal. Old clients that
/// send no key work as before (every other test here).
#[test]
fn a_retry_with_the_same_request_key_saves_once() {
    let b = setup();
    let key = Some("5e1b9a7c-2f4d-4c8e-9a1b-3c5d7e9f1a2b".to_string());
    let send = |cents: u64, key: &Option<String>| {
        call_update::<ApiResult<u64>>(
            &b.pic,
            b.id,
            accountant(),
            "create_journal",
            (b.journal(cents), key.clone()),
        )
        .unwrap()
    };
    let first = send(4_200, &key);
    assert_eq!(send(4_200, &key), first, "the retry gets the first reply");
    let other_key = Some("0a9b8c7d-6e5f-4a3b-2c1d-0e9f8a7b6c5d".to_string());
    assert_ne!(send(4_200, &other_key), first, "a new key is a new save");
    // The same key with a different request is a new save too.
    assert_ne!(send(4_300, &key), first);
    // Someone else's key never replays this person's reply.
    let by_owner = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        owner(),
        "create_journal",
        (b.journal(4_200), key.clone()),
    );
    assert!(!matches!(by_owner, Ok(id) if id == first));
    // A malformed key is refused.
    let bad = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "create_journal",
        (b.journal(4_200), Some("short".to_string())),
    );
    assert!(matches!(bad, Err(ApiError::Invalid(_))), "{bad:?}");
}
