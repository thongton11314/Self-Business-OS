//! Money coming in through the real canister: bank accounts and file import into
//! the bank inbox (#87), across an upgrade.
#![cfg(not(target_arch = "wasm32"))]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use pocket_ic::PocketIc;

pub struct Org {
    pub pic: PocketIc,
    pub id: Principal,
    pub controller: Principal,
    pub company: u64,
    pub location: u64,
}

fn owner() -> Principal {
    user("owner")
}
fn accountant() -> Principal {
    user("accountant")
}
fn manager() -> Principal {
    user("location-manager")
}

fn setup() -> Org {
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
    for (who, role, node) in [
        (accountant(), RoleKey::Accountant, company),
        (manager(), RoleKey::LocationManager, location),
    ] {
        call_update::<ApiResult<u64>>(
            &pic,
            id,
            owner(),
            "grant_access",
            (GrantRequest {
                principal: who,
                role,
                node_id: node,
                mode: AccessMode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
            },),
        )
        .unwrap();
    }
    Org {
        pic,
        id,
        controller,
        company,
        location,
    }
}

fn ledger_code(o: &Org, code: &str) -> u64 {
    call_query::<ApiResult<Vec<AccountView>>>(
        &o.pic,
        o.id,
        accountant(),
        "list_accounts",
        (o.company,),
    )
    .unwrap()
    .into_iter()
    .find(|a| a.code == code)
    .unwrap()
    .id
}

fn add_bank_account(o: &Org) -> u64 {
    call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "save_bank_account",
        (SaveBankAccount {
            id: None,
            legal_entity_id: o.company,
            name: "Operating checking".into(),
            institution: "Sample Bank".into(),
            last4: "1234".into(),
            kind: BankAccountKind::Checking,
            ledger_account_id: ledger_code(o, "1000"),
            first_unit: Some(BankUnitFrom {
                effective_on: "2026-01-01".into(),
                unit_id: o.location,
            }),
        },),
    )
    .unwrap()
}

fn rows(n: usize) -> Vec<BankImportRow> {
    (0..n)
        .map(|i| BankImportRow {
            posted_on: format!("2026-{:02}-{:02}", 1 + i % 12, 1 + i % 28),
            amount_cents: if i % 3 == 0 {
                25_000
            } else {
                -(500 + i as i64)
            },
            description: format!("Line {i}"),
            provider_id: None,
            occurrence: 1,
        })
        .collect()
}

fn import(o: &Org, account: u64, digest: u8, all: &[BankImportRow]) -> BankImportProgress {
    let batches: Vec<&[BankImportRow]> = all.chunks(1_000).collect();
    let p = call_update::<ApiResult<BankImportProgress>>(
        &o.pic,
        o.id,
        accountant(),
        "start_bank_import",
        (StartBankImport {
            bank_account_id: account,
            file_name: "statement.csv".into(),
            file_digest: vec![digest; 32],
            total_batches: batches.len() as u32,
        },),
    )
    .unwrap();
    let mut last = p.clone();
    for (i, b) in batches.iter().enumerate() {
        if !p.done_batches.contains(&(i as u32)) {
            last = call_update::<ApiResult<BankImportProgress>>(
                &o.pic,
                o.id,
                accountant(),
                "import_bank_batch",
                (p.import_id, i as u32, b.to_vec()),
            )
            .unwrap();
        }
    }
    last
}

fn inbox(o: &Org) -> Vec<BankLineView> {
    call_query::<ApiResult<Vec<BankLineView>>>(
        &o.pic,
        o.id,
        accountant(),
        "list_bank_lines",
        (
            o.company,
            BankLineFilter {
                bank_account_id: None,
                status: None,
                before_id: None,
                limit: 500,
            },
        ),
    )
    .unwrap()
}

#[test]
fn a_bank_file_lands_once_in_batches_and_survives_an_upgrade() {
    let o = setup();
    let account = add_bank_account(&o);
    let all = rows(2_500);
    let first = import(&o, account, 1, &all);
    assert!(first.finished);
    assert_eq!((first.lines_new, first.lines_duplicate), (2_500, 0));
    // The same file again: nothing duplicates.
    let second = import(&o, account, 1, &all);
    assert_eq!((second.lines_new, second.lines_duplicate), (0, 2_500));

    // An interrupted import resumes after an upgrade.
    let more = rows(3_000);
    let p = call_update::<ApiResult<BankImportProgress>>(
        &o.pic,
        o.id,
        accountant(),
        "start_bank_import",
        (StartBankImport {
            bank_account_id: account,
            file_name: "longer.csv".into(),
            file_digest: vec![2; 32],
            total_batches: 3,
        },),
    )
    .unwrap();
    call_update::<ApiResult<BankImportProgress>>(
        &o.pic,
        o.id,
        accountant(),
        "import_bank_batch",
        (p.import_id, 0u32, more[..1_000].to_vec()),
    )
    .unwrap();
    upgrade(&o.pic, o.controller, o.id, built_wasm("organization"));
    let resumed = import(&o, account, 2, &more);
    assert_eq!(resumed.import_id, p.import_id);
    assert!(resumed.finished);
    assert_eq!(resumed.lines_new + resumed.lines_duplicate, 3_000);

    let accounts = call_query::<ApiResult<Vec<BankAccountView>>>(
        &o.pic,
        o.id,
        owner(),
        "list_bank_accounts",
        (o.company,),
    )
    .unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(
        accounts[0].new_lines, 3_000,
        "rows(3000) includes rows(2500)"
    );
    assert_eq!(inbox(&o).len(), 500, "pages stop at 500");
}

#[test]
fn a_location_manager_cannot_see_or_import_bank_lines() {
    let o = setup();
    let account = add_bank_account(&o);
    let r = call_query::<ApiResult<Vec<BankAccountView>>>(
        &o.pic,
        o.id,
        manager(),
        "list_bank_accounts",
        (o.company,),
    );
    assert!(matches!(r, Err(ApiError::Denied(_))));
    let r = call_update::<ApiResult<BankImportProgress>>(
        &o.pic,
        o.id,
        manager(),
        "start_bank_import",
        (StartBankImport {
            bank_account_id: account,
            file_name: "x.csv".into(),
            file_digest: vec![1; 32],
            total_batches: 1,
        },),
    );
    assert!(matches!(r, Err(ApiError::Denied(_))));
}
