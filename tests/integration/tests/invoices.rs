//! Business-client invoices through the real canister: send with a private link,
//! the client reads it without signing in, partial payment, a credit over $500
//! waiting for the owner, aging, and who may see invoices (#86). Vendor bills
//! (#84) use the same books.
#![cfg(not(target_arch = "wasm32"))]
#![allow(dead_code)]

use candid::Principal;
use integration_tests::*;
use organization::api::*;
use organization::invoices_api::*;
use pocket_ic::PocketIc;

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";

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

fn client(b: &Books) -> u64 {
    call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "save_client",
        (ClientView {
            id: 0,
            legal_entity_id: b.company,
            name: "Acme Studio".into(),
            email: String::new(),
            billing_method: BillingMethod::Fixed,
            hourly_rate_cents: 0,
            terms_days: 30,
            delivery: InvoiceDelivery::Link,
            unit_id: b.location,
            business_line_id: None,
            archived: false,
        },),
    )
    .unwrap()
}

fn invoice(b: &Books, who: Principal, id: u64) -> ApiResult<InvoiceView> {
    call_query(&b.pic, b.id, who, "get_invoice", (id,))
}

#[test]
fn send_share_pay_and_credit() {
    let b = setup();
    let client = client(&b);
    let draft = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "create_invoice",
        (InvoiceDraft {
            client_id: client,
            memo: "November".into(),
            lines: vec![InvoiceLineInput {
                description: "Design work".into(),
                quantity_milli: 2_000,
                unit_price_cents: 60_000,
                account_id: None,
            }],
        },),
    )
    .unwrap();
    let sent = call_update::<ApiResult<SentInvoice>>(
        &b.pic,
        b.id,
        accountant(),
        "send_invoice",
        (SendInvoiceRequest {
            invoice_id: draft,
            issue_date: "2026-11-01".into(),
            app_origin: ORIGIN.into(),
        },),
    )
    .unwrap();
    assert_eq!(sent.number, 1);
    assert!(!sent.emailed, "no email: link only");
    let code = sent.link.split('#').nth(1).unwrap().to_string();

    // The client opens the link without signing in.
    let public = call_update::<ApiResult<PublicInvoiceView>>(
        &b.pic,
        b.id,
        Principal::anonymous(),
        "open_shared_invoice",
        (code.clone(),),
    )
    .unwrap();
    assert_eq!(public.total_cents, 120_000);
    assert_eq!(public.company_name, "Company A");
    // A wrong code is dropped before it runs (#454).
    let wrong = "0".repeat(64);
    assert!(b
        .pic
        .update_call(
            b.id,
            Principal::anonymous(),
            "open_shared_invoice",
            candid::encode_args((wrong,)).unwrap(),
        )
        .is_err());

    // Partial payment, then a $700 credit that waits for the owner.
    call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "record_invoice_payment",
        (InvoicePaymentRequest {
            invoice_id: draft,
            paid_on: "2026-11-10".into(),
            amount_cents: 50_000,
            deposit_account_id: None,
        },),
    )
    .unwrap();
    let outcome = call_update::<ApiResult<CreditOutcome>>(
        &b.pic,
        b.id,
        accountant(),
        "credit_invoice",
        (InvoiceCreditRequest {
            invoice_id: draft,
            amount_cents: 70_000,
            reason: "Scope cut".into(),
            date: "2026-11-12".into(),
        },),
    )
    .unwrap();
    assert_eq!(outcome, CreditOutcome::WaitingOwner);
    let credit = invoice(&b, accountant(), draft).unwrap().credits[0].id;
    let decision = CreditDecision {
        credit_id: credit,
        approve: true,
        date: "2026-11-13".into(),
    };
    assert!(matches!(
        call_update::<ApiResult<()>>(
            &b.pic,
            b.id,
            controller_role(),
            "decide_invoice_credit",
            (decision.clone(),)
        ),
        Err(ApiError::Denied(_))
    ));
    call_update::<ApiResult<()>>(&b.pic, b.id, owner(), "decide_invoice_credit", (decision,))
        .unwrap();
    let paid = invoice(&b, accountant(), draft).unwrap();
    assert_eq!(paid.status, InvoiceStatus::Paid);
    assert_eq!(paid.balance_cents, 0);
    let public = call_update::<ApiResult<PublicInvoiceView>>(
        &b.pic,
        b.id,
        Principal::anonymous(),
        "open_shared_invoice",
        (code.clone(),),
    )
    .unwrap();
    assert!(public.paid);
    // Each open is recorded on the invoice (#212), and a revoked link reads like an unknown one.
    assert_eq!(
        invoice(&b, accountant(), draft)
            .unwrap()
            .link_views_ns
            .len(),
        2
    );
    call_update::<ApiResult<()>>(&b.pic, b.id, accountant(), "revoke_invoice_link", (draft,))
        .unwrap();
    // Now dropped before it runs: no live invoice has that code (#454).
    assert!(b
        .pic
        .update_call(
            b.id,
            Principal::anonymous(),
            "open_shared_invoice",
            candid::encode_args((code,)).unwrap(),
        )
        .is_err());
}

#[test]
fn aging_and_who_sees_invoices() {
    let b = setup();
    let client = client(&b);
    let draft = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "create_invoice",
        (InvoiceDraft {
            client_id: client,
            memo: String::new(),
            lines: vec![InvoiceLineInput {
                description: "Retainer".into(),
                quantity_milli: 1_000,
                unit_price_cents: 25_000,
                account_id: None,
            }],
        },),
    )
    .unwrap();
    call_update::<ApiResult<SentInvoice>>(
        &b.pic,
        b.id,
        accountant(),
        "send_invoice",
        (SendInvoiceRequest {
            invoice_id: draft,
            issue_date: "2026-09-01".into(),
            app_origin: ORIGIN.into(),
        },),
    )
    .unwrap();
    let rows = call_query::<ApiResult<Vec<AgingRowView>>>(
        &b.pic,
        b.id,
        controller_role(),
        "invoice_aging",
        (b.company, "2026-11-15".to_string()),
    )
    .unwrap();
    assert_eq!(rows[0].days_31_60_cents, 25_000);
    for who in [user("stranger"), Principal::anonymous()] {
        assert!(invoice(&b, who, draft).is_err());
    }
    assert!(call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        controller_role(),
        "create_invoice",
        (InvoiceDraft {
            client_id: client,
            memo: String::new(),
            lines: vec![],
        },),
    )
    .is_err());
}

/// Vendor bills (#84) share this file's books: the accountant enters a $3,000
/// bill, can't approve their own, the controller approves within $10,000 and
/// it posts; a partial payment leaves it owed and in the aging.
#[test]
fn vendor_bill_approval_payment_and_aging() {
    use organization::bills_api::*;
    let b = setup();
    let vendor = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "save_vendor",
        (VendorView {
            id: None,
            legal_entity_id: b.company,
            name: "Paper Co".into(),
            email: None,
            terms_days: 30,
            archived: false,
        },),
    )
    .unwrap();
    let input = |vref: &str| BillInputView {
        legal_entity_id: b.company,
        vendor_id: vendor,
        kind: BillKind::Bill,
        vendor_ref: Some(vref.into()),
        bill_date: "2026-11-02".into(),
        due_date: None,
        unit_id: b.location,
        memo: None,
        file_id: None,
        lines: vec![BillLineView {
            account_id: b.supplies,
            amount_cents: 300_000,
            memo: None,
        }],
    };
    let bill = call_update::<ApiResult<BillView>>(
        &b.pic,
        b.id,
        accountant(),
        "create_bill",
        (input("INV-1"),),
    )
    .unwrap();
    assert_eq!(bill.due_date, "2026-12-02");
    call_update::<ApiResult<()>>(&b.pic, b.id, accountant(), "submit_bill", (bill.id,)).unwrap();
    // Maker-checker: never your own.
    assert!(matches!(
        call_update::<ApiResult<u64>>(&b.pic, b.id, accountant(), "approve_bill", (bill.id,)),
        Err(ApiError::Denied(_))
    ));
    let waiting = call_update::<ApiResult<Vec<BillView>>>(
        &b.pic,
        b.id,
        controller_role(),
        "list_bills",
        (b.company, true),
    )
    .unwrap();
    assert_eq!(
        waiting.iter().map(|x| x.id).collect::<Vec<_>>(),
        vec![bill.id]
    );
    call_update::<ApiResult<u64>>(&b.pic, b.id, controller_role(), "approve_bill", (bill.id,))
        .unwrap();
    // The same vendor invoice number again warns.
    let again = call_update::<ApiResult<BillView>>(
        &b.pic,
        b.id,
        accountant(),
        "create_bill",
        (input("INV-1"),),
    )
    .unwrap();
    assert_eq!(again.duplicate_of, Some(bill.id));
    call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "record_bill_payment",
        (bill.id, "2026-11-20".to_string(), 100_000u64, b.cash),
    )
    .unwrap();
    let paid =
        call_query::<ApiResult<BillView>>(&b.pic, b.id, accountant(), "get_bill", (bill.id,))
            .unwrap();
    assert_eq!(
        (paid.paid_cents, paid.status),
        (100_000, BillStatus::Posted)
    );
    let aging = call_query::<ApiResult<Vec<BillAgingRow>>>(
        &b.pic,
        b.id,
        accountant(),
        "bill_aging",
        (b.company, "2026-12-10".to_string()),
    )
    .unwrap();
    assert_eq!(aging.len(), 1);
    assert_eq!(aging[0].days_1_30_cents, 200_000);
}

#[test]
fn a_repeating_bill_is_entered_by_the_timer_and_waits_for_approval() {
    use organization::bills_api::*;
    let b = setup();
    let vendor = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "save_vendor",
        (VendorView {
            id: None,
            legal_entity_id: b.company,
            name: "Lakeview Properties".into(),
            email: None,
            terms_days: 10,
            archived: false,
        },),
    )
    .unwrap();
    // Started long ago: the timer enters only the latest missed date.
    let repeat = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "save_bill_repeat",
        (NewBillRepeat {
            legal_entity_id: b.company,
            vendor_id: vendor,
            unit_id: b.location,
            memo: Some("Rent".into()),
            lines: vec![BillLineView {
                account_id: b.supplies,
                amount_cents: 640_000,
                memo: None,
            }],
            every: RepeatEvery::Month,
            start_on: "2020-01-01".into(),
            ends: RepeatEnds::Never,
        },),
    )
    .unwrap();
    for _ in 0..3 {
        b.pic.advance_time(std::time::Duration::from_secs(3_601));
        b.pic.tick();
    }
    let bills = call_update::<ApiResult<Vec<BillView>>>(
        &b.pic,
        b.id,
        accountant(),
        "list_bills",
        (b.company, false),
    )
    .unwrap();
    assert_eq!(bills.len(), 1, "one bill, no backfill");
    assert_eq!(bills[0].status, BillStatus::Submitted);
    assert!(bills[0].bill_date.ends_with("-01"));
    let list = call_query::<ApiResult<Vec<BillRepeatView>>>(
        &b.pic,
        b.id,
        accountant(),
        "list_bill_repeats",
        (b.company,),
    )
    .unwrap();
    assert_eq!((list[0].made, list[0].last_bill_id), (1, Some(bills[0].id)));
    // A stopped schedule can't be resumed.
    call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        accountant(),
        "set_bill_repeat_state",
        (repeat, RepeatAction::Stop),
    )
    .unwrap();
    assert!(call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        accountant(),
        "set_bill_repeat_state",
        (repeat, RepeatAction::Resume),
    )
    .is_err());
}

#[test]
fn a_retainer_draft_is_prepared_on_its_day_and_never_sent() {
    let b = setup();
    let id = client(&b);
    // A fixed-fee client has no retainer.
    let input = RetainerInput {
        amount_cents: 200_000,
        description: "Monthly bookkeeping retainer".into(),
        day: 1,
    };
    assert!(call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        accountant(),
        "set_client_retainer",
        (id, input.clone())
    )
    .is_err());
    let mut c = call_query::<ApiResult<Vec<ClientView>>>(
        &b.pic,
        b.id,
        accountant(),
        "list_clients",
        (b.company,),
    )
    .unwrap()
    .remove(0);
    c.billing_method = BillingMethod::Retainer;
    call_update::<ApiResult<u64>>(&b.pic, b.id, accountant(), "save_client", (c,)).unwrap();
    // Noon in Chicago on 2027-01-01.
    b.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_798_826_400_000_000_000,
    ));
    b.pic.tick();
    call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        accountant(),
        "set_client_retainer",
        (id, input),
    )
    .unwrap();
    for _ in 0..3 {
        b.pic.advance_time(std::time::Duration::from_secs(3_601));
        b.pic.tick();
    }
    let r = call_query::<ApiResult<Option<RetainerView>>>(
        &b.pic,
        b.id,
        accountant(),
        "client_retainer",
        (id,),
    )
    .unwrap()
    .unwrap();
    assert_eq!(r.drafts.len(), 1);
    assert_eq!(
        (
            r.drafts[0].month.as_str(),
            r.drafts[0].status,
            r.drafts[0].total_cents
        ),
        ("2027-01", InvoiceStatus::Draft, 200_000)
    );
    assert_eq!(r.next_on.as_deref(), Some("2027-02-01"));
}

#[test]
fn client_job_sites_show_on_the_map_only_for_people_who_see_the_client() {
    use organization::map_api::*;
    let b = setup();
    let id = client(&b);
    let site = call_update::<ApiResult<u64>>(
        &b.pic,
        b.id,
        accountant(),
        "save_client_site",
        (JobSiteInput {
            id: 0,
            client_id: id,
            name: "Main office".into(),
            address: "1 Sample St".into(),
            next_visit_on: None,
            next_visit_note: String::new(),
        },),
    )
    .unwrap();
    call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        accountant(),
        "set_client_site_pin",
        (site, 47_610_000i64, -122_330_000i64, false),
    )
    .unwrap();
    let map =
        call_query::<ApiResult<MapView>>(&b.pic, b.id, accountant(), "locations_map", ()).unwrap();
    assert_eq!(map.sites.len(), 1);
    assert_eq!(map.sites[0].client_name, "Acme Studio");
    assert_eq!(map.sites[0].lat_e6, Some(47_610_000));
    // Someone with no grant sees no sites; oversight sees them but can't change them.
    let stranger = user("stranger");
    assert!(call_query::<ApiResult<Vec<JobSiteView>>>(
        &b.pic,
        b.id,
        stranger,
        "client_sites",
        (id,)
    )
    .is_err());
    assert!(call_update::<ApiResult<()>>(
        &b.pic,
        b.id,
        controller_role(),
        "archive_client_site",
        (site,)
    )
    .is_err());
    call_update::<ApiResult<()>>(&b.pic, b.id, accountant(), "archive_client_site", (site,))
        .unwrap();
    let left = call_query::<ApiResult<Vec<JobSiteView>>>(
        &b.pic,
        b.id,
        accountant(),
        "client_sites",
        (id,),
    )
    .unwrap();
    assert!(left.is_empty());
}
