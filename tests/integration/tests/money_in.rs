//! Money coming in through the real canister: bank accounts and file import into
//! the bank inbox (#87), across an upgrade; cash drawers (#92); SimpleFIN and Plaid bank feeds (#88) with
//! the outcalls mocked; petty cash per location (#145).
#![cfg(not(target_arch = "wasm32"))]

use candid::{decode_one, encode_args, Principal};
use integration_tests::*;
use organization::api::*;
use pocket_ic::common::rest::{
    CanisterHttpReply, CanisterHttpRequest, CanisterHttpResponse, MockCanisterHttpResponse,
};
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
/// A second accountant: files lines someone else imported (#211).
fn accountant_2() -> Principal {
    user("accountant-2")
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
        (accountant_2(), RoleKey::Accountant, company),
        (manager(), RoleKey::LocationManager, location),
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

/// Runs rounds until outcalls are pending, and returns them.
fn pending(pic: &PocketIc) -> Vec<CanisterHttpRequest> {
    for _ in 0..10 {
        pic.tick();
        let reqs = pic.get_canister_http();
        if !reqs.is_empty() {
            return reqs;
        }
    }
    vec![]
}

fn reply(pic: &PocketIc, req: &CanisterHttpRequest, status: u16, body: &str) {
    pic.mock_canister_http_response(MockCanisterHttpResponse {
        subnet_id: req.subnet_id,
        request_id: req.request_id,
        response: CanisterHttpResponse::CanisterHttpReply(CanisterHttpReply {
            status,
            headers: vec![],
            body: body.as_bytes().to_vec(),
        }),
        additional_responses: vec![],
    });
}

const ACCOUNTS: &str = r#"{
  "errlist": [{"code": "con.auth", "msg": "Sample Bank needs you to sign in again", "conn_id": "C1"}],
  "accounts": [
    {"id": "ACT-1", "name": "Business checking", "conn_id": "C1", "currency": "USD",
     "balance": "1520.75", "balance-date": 1778400000, "org": {"name": "Sample Bank"},
     "transactions": [
       {"id": "TX-1", "posted": 1778227200, "amount": "-45.10", "description": "Supply store"},
       {"id": "TX-2", "posted": 1778313600, "amount": "1200.00", "description": "Square deposit"},
       {"id": "TX-3", "posted": 0, "amount": "-9.99", "description": "Pending coffee", "pending": true}
     ]}
  ]
}"#;

fn feeds(o: &Org, who: Principal) -> ApiResult<BankFeedsView> {
    call_query(&o.pic, o.id, who, "list_bank_feeds", (o.company,))
}

#[test]
fn simplefin_lines_arrive_by_timer_once_after_the_wait() {
    let o = setup();
    o.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_778_425_200_000_000_000,
    ));
    let account = add_bank_account(&o);
    // The setup token (base64 of the claim URL) is claimed at once, by one node.
    let token = "aHR0cHM6Ly9icmlkZ2Uuc2ltcGxlZmluLm9yZy9zaW1wbGVmaW4vY2xhaW0vVEVTVC1UT0tFTg";
    let msg = o
        .pic
        .submit_call(
            o.id,
            owner(),
            "connect_integration",
            encode_args((ConnectIntegration {
                service: "simplefin".into(),
                key: token.into(),
                sender: None,
            },))
            .unwrap(),
        )
        .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0].url,
        "https://bridge.simplefin.org/simplefin/claim/TEST-TOKEN"
    );
    reply(
        &o.pic,
        &reqs[0],
        200,
        "https://user:pa55word@bridge.simplefin.org/simplefin",
    );
    let card: ApiResult<IntegrationCard> = decode_one(&o.pic.await_call(msg).unwrap()).unwrap();
    let card = card.unwrap();
    assert!(card.connected);
    assert_eq!(
        card.key_last4.as_deref(),
        Some("efin"),
        "the access address replaced the token"
    );
    assert!(
        card.starts_at_ns.is_some(),
        "bank connections wait 24 hours"
    );

    // After the wait, the owner's list of feed accounts asks SimpleFIN once (one
    // node) and keeps the list; no company sees an account until it's given one.
    o.pic
        .advance_time(std::time::Duration::from_secs(24 * 3600 + 60));
    for _ in 0..3 {
        o.pic.tick();
    }
    assert!(pending(&o.pic).is_empty(), "nothing is linked yet: no read");
    let msg = o
        .pic
        .submit_call(
            o.id,
            owner(),
            "list_feed_accounts",
            encode_args(()).unwrap(),
        )
        .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0].url.contains("balances-only=1"));
    reply(&o.pic, &reqs[0], 200, ACCOUNTS);
    let listed: ApiResult<Vec<FeedAccountCompanyView>> =
        decode_one(&o.pic.await_call(msg).unwrap()).unwrap();
    let listed = listed.unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed.iter().all(|a| a.legal_entity_id.is_none()));
    let link = LinkBankFeed {
        bank_account_id: account,
        provider_account_id: "ACT-1".into(),
        provider_name: "Sample Bank Business checking".into(),
        provider: None,
    };
    assert!(
        call_update::<ApiResult<()>>(
            &o.pic,
            o.id,
            accountant(),
            "link_bank_feed",
            (link.clone(),)
        )
        .is_err(),
        "not given to the company yet"
    );
    let give = AssignFeedAccount {
        provider: "simplefin".into(),
        provider_account_id: "ACT-1".into(),
        legal_entity_id: Some(o.company),
    };
    assert!(call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        accountant(),
        "assign_feed_account",
        (give.clone(),)
    )
    .is_err());
    call_update::<ApiResult<()>>(&o.pic, o.id, owner(), "assign_feed_account", (give,)).unwrap();
    // The accountant's picker answers from the kept list: no call to SimpleFIN.
    let picker: ApiResult<Vec<FeedAccountView>> = call_update(
        &o.pic,
        o.id,
        accountant(),
        "list_simplefin_accounts",
        (o.company,),
    );
    let picker = picker.unwrap();
    assert_eq!(picker.len(), 1);
    assert_eq!(picker[0].id, "ACT-1");
    assert!(pending(&o.pic).is_empty());

    // Linking needs bank.operate; a manager can't see feeds.
    let link = LinkBankFeed {
        bank_account_id: account,
        provider_account_id: "ACT-1".into(),
        provider_name: "Sample Bank Business checking".into(),
        provider: None,
    };
    assert!(call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        manager(),
        "link_bank_feed",
        (link.clone(),)
    )
    .is_err());
    assert!(feeds(&o, manager()).is_err());
    call_update::<ApiResult<()>>(&o.pic, o.id, accountant(), "link_bank_feed", (link,)).unwrap();

    // Linking reads soon: every linked account in one replicated call.
    for _ in 0..3 {
        o.pic.tick();
    }
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert!(reqs[0]
        .url
        .starts_with("https://bridge.simplefin.org/simplefin/accounts?start-date="));
    assert!(!reqs[0].url.contains("pa55word"));
    let auth = reqs[0]
        .headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case("authorization"))
        .map(|h| h.value.clone());
    assert_eq!(auth.as_deref(), Some("Basic dXNlcjpwYTU1d29yZA=="));
    reply(&o.pic, &reqs[0], 200, ACCOUNTS);
    for _ in 0..5 {
        o.pic.tick();
    }
    let lines = inbox(&o);
    assert_eq!(lines.len(), 2, "pending lines are left out");
    assert!(lines.iter().all(|l| l.source == BankLineSource::SimpleFin));
    let view = feeds(&o, accountant()).unwrap();
    assert_eq!(view.feeds[0].lines_added, 2);
    assert_eq!(
        view.notes,
        vec!["Sample Bank needs you to sign in again".to_string()]
    );
    assert!(view.last_read_ns.is_some());

    // The next read overlaps the last one; nothing lands twice.
    o.pic
        .advance_time(std::time::Duration::from_secs(8 * 3600 + 60));
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    reply(&o.pic, &reqs[0], 200, ACCOUNTS);
    for _ in 0..5 {
        o.pic.tick();
    }
    assert_eq!(inbox(&o).len(), 2);
}

const PLAID_KEY: &str = "0123456789abcdef01234567:abcdef0123456789abcdef0123456";

const PLAID_ACCOUNTS: &str = r#"{"accounts": [
  {"account_id": "PLAID-CHK", "name": "Plaid Checking", "mask": "0000",
   "balances": {"current": 110.0, "iso_currency_code": "USD"}}],
  "item": {"item_id": "ITEM-1"}, "request_id": "r1"}"#;

fn plaid_page(cursor: &str, more: bool, request_id: &str) -> String {
    let added = if more {
        r#"{"transaction_id": "tx-1", "account_id": "PLAID-CHK", "amount": -500.25,
            "date": "2026-05-04", "pending": false, "name": "DEPOSIT SQUARE INC", "iso_currency_code": "USD"},
           {"transaction_id": "tx-p", "account_id": "PLAID-CHK", "amount": 9.99,
            "date": "2026-05-09", "pending": true, "name": "COFFEE", "iso_currency_code": "USD"}"#
    } else {
        r#"{"transaction_id": "tx-2", "account_id": "PLAID-CHK", "amount": 42.1,
            "date": "2026-05-05", "pending": false, "name": "OFFICE DEPOT 123", "iso_currency_code": "USD"}"#
    };
    format!(
        r#"{{"accounts": [], "added": [{added}], "modified": [], "removed": [],
            "next_cursor": "{cursor}", "has_more": {more}, "request_id": "{request_id}"}}"#
    )
}

fn body_of(req: &CanisterHttpRequest) -> String {
    String::from_utf8(req.body.clone()).unwrap()
}

#[test]
fn plaid_banks_connect_through_link_and_an_interrupted_sync_resumes() {
    let o = setup();
    o.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_778_425_200_000_000_000,
    ));
    let account = add_bank_account(&o);
    call_update::<ApiResult<IntegrationCard>>(
        &o.pic,
        o.id,
        owner(),
        "connect_integration",
        (ConnectIntegration {
            service: "plaid-sandbox".into(),
            key: PLAID_KEY.into(),
            sender: None,
        },),
    )
    .unwrap();
    // Only integration managers get a link token; it is one call from one node.
    assert!(
        call_update::<ApiResult<String>>(&o.pic, o.id, accountant(), "plaid_link_token", ())
            .is_err()
    );
    let msg = o
        .pic
        .submit_call(o.id, owner(), "plaid_link_token", encode_args(()).unwrap())
        .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].url, "https://sandbox.plaid.com/link/token/create");
    assert!(body_of(&reqs[0]).contains("\"products\":[\"transactions\"]"));
    reply(
        &o.pic,
        &reqs[0],
        200,
        r#"{"link_token": "link-sandbox-1", "request_id": "q"}"#,
    );
    let token: ApiResult<String> = decode_one(&o.pic.await_call(msg).unwrap()).unwrap();
    assert_eq!(token.unwrap(), "link-sandbox-1");

    // Plaid Link's public token is traded for the access token, then the accounts are read.
    let msg = o
        .pic
        .submit_call(
            o.id,
            owner(),
            "connect_plaid_bank",
            encode_args((
                "public-sandbox-1".to_string(),
                "First Platypus Bank".to_string(),
            ))
            .unwrap(),
        )
        .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(
        reqs[0].url,
        "https://sandbox.plaid.com/item/public_token/exchange"
    );
    reply(
        &o.pic,
        &reqs[0],
        200,
        r#"{"access_token": "access-sandbox-1", "item_id": "ITEM-1", "request_id": "q"}"#,
    );
    let reqs = pending(&o.pic);
    assert_eq!(reqs[0].url, "https://sandbox.plaid.com/accounts/get");
    reply(&o.pic, &reqs[0], 200, PLAID_ACCOUNTS);
    let bank: ApiResult<PlaidBankView> = decode_one(&o.pic.await_call(msg).unwrap()).unwrap();
    let bank = bank.unwrap();
    assert_eq!(bank.institution, "First Platypus Bank");
    assert_eq!(bank.accounts[0].name, "Plaid Checking ending 0000");
    let listed: Vec<PlaidBankView> =
        call_query::<ApiResult<_>>(&o.pic, o.id, owner(), "list_plaid_banks", ()).unwrap();
    assert!(
        !format!("{listed:?}").contains("access-sandbox-1"),
        "the token is never shown"
    );

    // The owner gives the Plaid account to the company (#195); until then no
    // accountant sees it.
    let picker: Vec<FeedAccountView> = call_query::<ApiResult<_>>(
        &o.pic,
        o.id,
        accountant(),
        "list_plaid_accounts",
        (o.company,),
    )
    .unwrap();
    assert!(picker.is_empty());
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        owner(),
        "assign_feed_account",
        (AssignFeedAccount {
            provider: "plaid".into(),
            provider_account_id: "PLAID-CHK".into(),
            legal_entity_id: Some(o.company),
        },),
    )
    .unwrap();

    // An accountant picks the Plaid account for the bank account; that reads at once.
    let picker: Vec<FeedAccountView> = call_query::<ApiResult<_>>(
        &o.pic,
        o.id,
        accountant(),
        "list_plaid_accounts",
        (o.company,),
    )
    .unwrap();
    assert_eq!(picker.len(), 1);
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        accountant(),
        "link_bank_feed",
        (LinkBankFeed {
            bank_account_id: account,
            provider_account_id: "PLAID-CHK".into(),
            provider_name: "First Platypus Bank Plaid Checking".into(),
            provider: Some("plaid".into()),
        },),
    )
    .unwrap();
    // Page 1 arrives (replicated, from the start), page 2 fails: nothing of the run is kept.
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].url, "https://sandbox.plaid.com/transactions/sync");
    assert!(!body_of(&reqs[0]).contains("cursor"));
    reply(&o.pic, &reqs[0], 200, &plaid_page("CURSOR-1", true, "a1"));
    let reqs = pending(&o.pic);
    assert!(body_of(&reqs[0]).contains("\"cursor\":\"CURSOR-1\""));
    reply(
        &o.pic,
        &reqs[0],
        500,
        r#"{"error_code": "INTERNAL_SERVER_ERROR", "error_message": "try again later", "request_id": "x"}"#,
    );
    for _ in 0..5 {
        o.pic.tick();
    }
    assert!(inbox(&o).is_empty());
    let view = feeds(&o, accountant()).unwrap();
    assert!(
        view.notes[0].contains("INTERNAL_SERVER_ERROR"),
        "{:?}",
        view.notes
    );

    // The next timer run starts again from the stored (empty) cursor; nothing lands twice.
    o.pic
        .advance_time(std::time::Duration::from_secs(8 * 3600 + 60));
    let reqs = pending(&o.pic);
    assert!(!body_of(&reqs[0]).contains("cursor"));
    reply(&o.pic, &reqs[0], 200, &plaid_page("CURSOR-1", true, "b1"));
    let reqs = pending(&o.pic);
    reply(&o.pic, &reqs[0], 200, &plaid_page("CURSOR-2", false, "b2"));
    for _ in 0..5 {
        o.pic.tick();
    }
    let lines = inbox(&o);
    assert_eq!(lines.len(), 2, "pending lines are left out");
    assert!(lines.iter().all(|l| l.source == BankLineSource::Plaid));
    assert!(feeds(&o, accountant()).unwrap().notes.is_empty());

    // Removing the bank tells Plaid and stops the feed; the lines stay.
    let msg = o
        .pic
        .submit_call(
            o.id,
            owner(),
            "remove_plaid_bank",
            encode_args(("ITEM-1".to_string(),)).unwrap(),
        )
        .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(reqs[0].url, "https://sandbox.plaid.com/item/remove");
    reply(&o.pic, &reqs[0], 200, r#"{"request_id": "z"}"#);
    let done: ApiResult<()> = decode_one(&o.pic.await_call(msg).unwrap()).unwrap();
    done.unwrap();
    assert!(feeds(&o, accountant()).unwrap().feeds.is_empty());
    assert_eq!(inbox(&o).len(), 2);
}

#[test]
fn rules_file_imported_lines_and_lines_are_matched_or_undone() {
    let o = setup();
    let account = add_bank_account(&o);
    let internet = call_query::<ApiResult<Vec<AccountView>>>(
        &o.pic,
        o.id,
        accountant(),
        "list_accounts",
        (o.company,),
    )
    .unwrap()
    .into_iter()
    .find(|a| a.account_type == AccountTypeKey::Expense)
    .unwrap()
    .id;
    let rule = BankRuleView {
        id: None,
        legal_entity_id: o.company,
        bank_account_id: None,
        contains: "Comcast".into(),
        direction: BankRuleDirection::Out,
        account_id: internet,
        unit_id: None,
        archived: false,
        lines_matched: 0,
        approved: None,
        for_difference: None,
    };
    // Location managers can't set rules; accountants can.
    assert!(call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        manager(),
        "save_bank_rule",
        (rule.clone(),)
    )
    .is_err());
    let rule_id =
        call_update::<ApiResult<u64>>(&o.pic, o.id, accountant(), "save_bank_rule", (rule,))
            .unwrap();
    // It files lines from imported files once someone else approves it (#211).
    assert!(call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        accountant(),
        "approve_bank_rule",
        (rule_id,)
    )
    .is_err());
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        accountant_2(),
        "approve_bank_rule",
        (rule_id,),
    )
    .unwrap();

    let file = vec![
        BankImportRow {
            posted_on: "2026-05-04".into(),
            amount_cents: -12_000,
            description: "COMCAST CABLE".into(),
            provider_id: None,
            occurrence: 1,
        },
        BankImportRow {
            posted_on: "2026-05-04".into(),
            amount_cents: -4_510,
            description: "Supply store".into(),
            provider_id: None,
            occurrence: 1,
        },
    ];
    import(&o, account, 9, &file);
    let lines = inbox(&o);
    let comcast = lines
        .iter()
        .find(|l| l.description == "COMCAST CABLE")
        .unwrap();
    assert_eq!(
        comcast.status,
        BankLineStatus::Categorized,
        "filed by the rule on arrival"
    );
    let detail: BankLineDetailView = call_query::<ApiResult<BankLineDetailView>>(
        &o.pic,
        o.id,
        accountant(),
        "bank_line_detail",
        (comcast.id,),
    )
    .unwrap();
    assert!(detail.matches[0].rule_id.is_some());

    // The other line is filed by hand, undone, then excluded.
    let supply = lines
        .iter()
        .find(|l| l.description == "Supply store")
        .unwrap()
        .id;
    // The accountant imported the file, so someone else files its lines (#211).
    assert!(call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "categorize_bank_line",
        (supply, internet, None::<u64>, "Paper"),
    )
    .is_err());
    call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant_2(),
        "categorize_bank_line",
        (supply, internet, None::<u64>, "Paper"),
    )
    .unwrap();
    assert!(
        call_update::<ApiResult<()>>(&o.pic, o.id, manager(), "undo_bank_line", (supply,)).is_err()
    );
    call_update::<ApiResult<()>>(&o.pic, o.id, accountant(), "undo_bank_line", (supply,)).unwrap();
    call_update::<ApiResult<()>>(&o.pic, o.id, accountant(), "exclude_bank_line", (supply,))
        .unwrap();
    let after = inbox(&o);
    assert_eq!(
        after.iter().find(|l| l.id == supply).unwrap().status,
        BankLineStatus::Excluded
    );
    let rules = call_query::<ApiResult<Vec<BankRuleView>>>(
        &o.pic,
        o.id,
        accountant(),
        "list_bank_rules",
        (o.company,),
    )
    .unwrap();
    assert_eq!(
        (rules[0].contains.as_str(), rules[0].lines_matched),
        ("comcast", 1)
    );
}

#[test]
fn a_cash_drawer_closes_blind_and_its_bag_is_matched_in_the_bank() {
    let o = setup();
    // 2026-05-11, 10 AM in Chicago.
    o.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_778_511_600_000_000_000,
    ));
    let drawer_input = CashDrawerInput {
        id: None,
        unit_id: o.location,
        name: "Front desk".into(),
        float_cents: 20_000,
    };
    // Accountants don't run drawers; the location manager does.
    assert!(call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "save_cash_drawer",
        (drawer_input.clone(),)
    )
    .is_err());
    let drawer =
        call_update::<ApiResult<u64>>(&o.pic, o.id, manager(), "save_cash_drawer", (drawer_input,))
            .unwrap();
    let day = call_query::<ApiResult<CashDayView>>(
        &o.pic,
        o.id,
        manager(),
        "cash_drawer_day",
        (drawer, None::<String>),
    )
    .unwrap();
    assert_eq!(day.day, "2026-05-11");
    assert!(day.can_close && day.close.is_none());
    // $15 short with no sales: a note is required and the owner gets a task.
    assert!(call_update::<ApiResult<CashCloseView>>(
        &o.pic,
        o.id,
        manager(),
        "close_cash_drawer",
        (drawer, "2026-05-11", 18_500i64, "")
    )
    .is_err());
    let close = call_update::<ApiResult<CashCloseView>>(
        &o.pic,
        o.id,
        manager(),
        "close_cash_drawer",
        (drawer, "2026-05-11", 18_500i64, "Change given twice"),
    )
    .unwrap();
    assert_eq!(close.status, CashCloseStatus::Review);
    assert_eq!(close.difference_cents, -1_500);
    assert!(close.bag.is_none(), "nothing over the float to bag");
    let tasks = call_query::<ApiResult<Vec<organization::tasks_api::TaskView>>>(
        &o.pic,
        o.id,
        owner(),
        "task_inbox",
        (),
    )
    .unwrap();
    assert!(tasks
        .iter()
        .any(|t| t.record.as_deref() == Some(&format!("cash_close:{}", close.id))));
    call_update::<ApiResult<()>>(&o.pic, o.id, owner(), "reopen_cash_close", (close.id,)).unwrap();

    // Recounted: $325, so $125 goes to the bank and is matched there.
    let close = call_update::<ApiResult<CashCloseView>>(
        &o.pic,
        o.id,
        manager(),
        "close_cash_drawer",
        (drawer, "2026-05-11", 32_500i64, "Found the bills"),
    )
    .unwrap();
    let bag = close.bag.unwrap();
    assert_eq!(bag.amount_cents, 12_500);
    let account = add_bank_account(&o);
    import(
        &o,
        account,
        4,
        &[BankImportRow {
            posted_on: "2026-05-12".into(),
            amount_cents: 12_500,
            description: "BRANCH DEPOSIT".into(),
            provider_id: None,
            occurrence: 1,
        }],
    );
    let line = inbox(&o)[0].id;
    let detail = call_query::<ApiResult<BankLineDetailView>>(
        &o.pic,
        o.id,
        accountant(),
        "bank_line_detail",
        (line,),
    )
    .unwrap();
    assert_eq!(
        detail.suggestions[0].target,
        BankMatchTarget::CashBag(bag.id)
    );
    // Someone other than the importer matches it (#211).
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        accountant_2(),
        "match_bank_line",
        (
            line,
            vec![BankMatchPart {
                target: BankMatchTarget::CashBag(bag.id),
                amount_cents: 12_500,
            }],
        ),
    )
    .unwrap();
    let day = call_query::<ApiResult<CashDayView>>(
        &o.pic,
        o.id,
        manager(),
        "cash_drawer_day",
        (drawer, Some("2026-05-11".to_string())),
    )
    .unwrap();
    assert!(day.close.unwrap().bag.unwrap().deposited);
    // The drawer, its close and its bag survive an upgrade.
    upgrade(&o.pic, o.controller, o.id, built_wasm("organization"));
    let day = call_query::<ApiResult<CashDayView>>(
        &o.pic,
        o.id,
        manager(),
        "cash_drawer_day",
        (drawer, Some("2026-05-11".to_string())),
    )
    .unwrap();
    assert_eq!(day.close.unwrap().counted_cents, 32_500);
}

#[test]
fn petty_cash_is_topped_up_and_counted_by_the_accountant_only() {
    let o = setup();
    // 2026-05-11, 10 AM in Chicago.
    o.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_778_511_600_000_000_000,
    ));
    let bank = add_bank_account(&o);
    // Managers record purchases but don't set funds up.
    assert!(call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        manager(),
        "open_petty_cash",
        (o.location, "Tin")
    )
    .is_err());
    let fund = call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "open_petty_cash",
        (o.location, "Front desk tin"),
    )
    .unwrap();
    let top_up = PettyCashTopUpInput {
        fund_id: fund,
        amount_cents: 20_000,
        bank_account_id: bank,
    };
    assert!(call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        manager(),
        "top_up_petty_cash",
        (top_up.clone(),)
    )
    .is_err());
    call_update::<ApiResult<u64>>(&o.pic, o.id, accountant(), "top_up_petty_cash", (top_up,))
        .unwrap();
    // $3 short.
    call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "count_petty_cash",
        (fund, 19_700i64),
    )
    .unwrap();
    let seen = call_query::<ApiResult<PettyCashDetailView>>(
        &o.pic,
        o.id,
        manager(),
        "petty_cash_fund",
        (fund,),
    )
    .unwrap();
    assert_eq!(seen.fund.balance_cents, 19_700);
    assert_eq!(seen.entries.len(), 2);
    assert_eq!(seen.entries[0].kind, PettyCashEntryKind::Count);
    assert_eq!(seen.entries[0].amount_cents, -300);
    assert!(seen.can_purchase && !seen.can_manage);
    assert_eq!(seen.purchase_limit_cents, Some(50_000));
    let funds = call_query::<ApiResult<Vec<PettyCashFundView>>>(
        &o.pic,
        o.id,
        manager(),
        "list_petty_cash",
        (None::<u64>,),
    )
    .unwrap();
    assert_eq!(funds.len(), 1);
}

#[test]
fn a_transfer_between_two_accounts_matches_both_lines_and_undoes_both() {
    let o = setup();
    let checking = add_bank_account(&o);
    let savings = call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "save_bank_account",
        (SaveBankAccount {
            id: None,
            legal_entity_id: o.company,
            name: "Savings".into(),
            institution: "Sample Bank".into(),
            last4: "0920".into(),
            kind: BankAccountKind::Savings,
            ledger_account_id: ledger_code(&o, "1010"),
            first_unit: Some(BankUnitFrom {
                effective_on: "2026-01-01".into(),
                unit_id: o.location,
            }),
        },),
    )
    .unwrap();
    let row = |date: &str, cents: i64, d: &str| BankImportRow {
        posted_on: date.into(),
        amount_cents: cents,
        description: d.into(),
        provider_id: None,
        occurrence: 1,
    };
    import(
        &o,
        savings,
        7,
        &[row("2026-12-12", -200_000, "TRANSFER TO CHK")],
    );
    import(
        &o,
        checking,
        8,
        &[row("2026-12-13", 200_000, "TRANSFER FROM SAV")],
    );
    let lines = inbox(&o);
    let out = lines.iter().find(|l| l.amount_cents < 0).unwrap().id;
    let inn = lines.iter().find(|l| l.amount_cents > 0).unwrap().id;
    let c: Vec<TransferCandidateView> = call_query::<ApiResult<_>>(
        &o.pic,
        o.id,
        accountant_2(),
        "bank_transfer_candidates",
        (out,),
    )
    .unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].line.id, inn);
    // Whoever imported the files can't file them alone.
    assert!(call_update::<ApiResult<Vec<u64>>>(
        &o.pic,
        o.id,
        accountant(),
        "match_bank_transfer",
        (out, inn)
    )
    .is_err());
    let journals = call_update::<ApiResult<Vec<u64>>>(
        &o.pic,
        o.id,
        accountant_2(),
        "match_bank_transfer",
        (out, inn),
    )
    .unwrap();
    assert_eq!(journals.len(), 1);
    assert!(inbox(&o)
        .iter()
        .all(|l| l.status == BankLineStatus::Matched));
    call_update::<ApiResult<()>>(&o.pic, o.id, accountant_2(), "undo_bank_line", (inn,)).unwrap();
    assert!(inbox(&o).iter().all(|l| l.status == BankLineStatus::New));
}

#[test]
fn a_check_clears_from_the_bank_line_and_a_voided_one_reverses() {
    let o = setup();
    let checking = add_bank_account(&o);
    let record = |number: u64, cents: u64| {
        call_update::<ApiResult<u64>>(
            &o.pic,
            o.id,
            accountant(),
            "record_bank_check",
            (NewBankCheck {
                bank_account_id: checking,
                number,
                issued_on: "2026-12-08".into(),
                payee: "Cascade Linen".into(),
                amount_cents: cents,
                memo: String::new(),
                pays: CheckPays::Account {
                    account_id: ledger_code(&o, "6400"),
                    unit_id: o.location,
                },
            },),
        )
    };
    let first = record(1047, 21_250).unwrap();
    let second = record(1048, 9_500).unwrap();
    assert!(record(1047, 100).is_err(), "numbers don't repeat");
    // A manager without bank rights can't void one.
    assert!(call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        manager(),
        "void_bank_check",
        (second, "2026-12-14".to_string()),
    )
    .is_err());

    import(
        &o,
        checking,
        9,
        &[BankImportRow {
            posted_on: "2026-12-11".into(),
            amount_cents: -21_250,
            description: "CHECK 1047".into(),
            provider_id: None,
            occurrence: 1,
        }],
    );
    let line = inbox(&o)[0].id;
    let detail = call_query::<ApiResult<BankLineDetailView>>(
        &o.pic,
        o.id,
        accountant_2(),
        "bank_line_detail",
        (line,),
    )
    .unwrap();
    assert_eq!(detail.suggestions[0].label, "Check 1047 to Cascade Linen");
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        accountant_2(),
        "match_bank_line",
        (
            line,
            vec![BankMatchPart {
                target: detail.suggestions[0].target.clone(),
                amount_cents: 21_250,
            }],
        ),
    )
    .unwrap();
    call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "void_bank_check",
        (second, "2026-12-14".to_string()),
    )
    .unwrap();
    let list = call_query::<ApiResult<Vec<BankCheckView>>>(
        &o.pic,
        o.id,
        accountant(),
        "list_bank_checks",
        (checking,),
    )
    .unwrap();
    let status = |id: u64| list.iter().find(|c| c.id == id).unwrap().status;
    assert_eq!(status(first), BankCheckStatus::Cleared);
    assert_eq!(status(second), BankCheckStatus::Voided);
}

/// The UTC date `days_ago` days before the replica's time.
fn date_before(o: &Org, days_ago: i64) -> String {
    let z = (o.pic.get_time().as_nanos_since_unix_epoch() / 86_400_000_000_000) as i64 - days_ago
        + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[test]
fn lines_filed_alike_three_times_suggest_a_rule() {
    let o = setup();
    let checking = add_bank_account(&o);
    let rows: Vec<BankImportRow> = [40, 20, 5]
        .iter()
        .enumerate()
        .map(|(i, ago)| BankImportRow {
            posted_on: date_before(&o, *ago),
            amount_cents: -8_999,
            description: format!("COMCAST CABLE 8774 {i}"),
            provider_id: None,
            occurrence: 1,
        })
        .collect();
    import(&o, checking, 11, &rows);
    let internet = ledger_code(&o, "6400");
    for l in inbox(&o) {
        call_update::<ApiResult<u64>>(
            &o.pic,
            o.id,
            accountant_2(),
            "categorize_bank_line",
            (l.id, internet, None::<u64>, ""),
        )
        .unwrap();
    }
    let s = call_query::<ApiResult<Vec<BankRuleSuggestionView>>>(
        &o.pic,
        o.id,
        accountant(),
        "bank_rule_suggestions",
        (o.company,),
    )
    .unwrap();
    assert_eq!(s.len(), 1);
    assert_eq!((s[0].contains.as_str(), s[0].lines), ("comcast cable", 3));
    let rule = call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        accountant(),
        "accept_bank_rule_suggestion",
        (s[0].clone(),),
    )
    .unwrap();
    let rules = call_query::<ApiResult<Vec<BankRuleView>>>(
        &o.pic,
        o.id,
        accountant(),
        "list_bank_rules",
        (o.company,),
    )
    .unwrap();
    let r = rules.iter().find(|r| r.id == Some(rule)).unwrap();
    assert_eq!(r.approved, Some(false), "waits for a second person");
}
