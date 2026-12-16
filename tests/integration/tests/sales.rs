//! Square sales through the real canister (#90): connect the sandbox, pick a
//! location, read orders by timer with the outcalls mocked, post closed days,
//! and keep going across an upgrade.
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

const TOKEN: &str = "sq-sandbox-test-token-7Q2X";

const SEARCH: &str = r#"{
      "orders": [
        {"id": "ORD-1", "location_id": "SQ-L1", "state": "COMPLETED",
         "created_at": "2026-05-01T22:00:00Z", "closed_at": "2026-05-01T22:05:00Z",
         "updated_at": "2026-05-01T22:05:00Z", "customer_id": "CUST-1",
         "total_money": {"amount": 11800, "currency": "USD"},
         "total_tax_money": {"amount": 800}, "total_tip_money": {"amount": 1000},
         "line_items": [
           {"name": "Haircut", "catalog_object_id": "ITEM-CUT", "total_money": {"amount": 6480}, "total_tax_money": {"amount": 480}},
           {"name": "Color", "catalog_object_id": "ITEM-COLOR", "total_money": {"amount": 4320}, "total_tax_money": {"amount": 320}}
         ],
         "tenders": [{"id": "T1", "type": "CARD", "amount_money": {"amount": 11800}, "processing_fee_money": {"amount": 330}}]},
        {"id": "ORD-2", "location_id": "SQ-L1", "state": "COMPLETED",
         "closed_at": "2026-05-02T02:30:00Z", "updated_at": "2026-05-02T02:30:00Z",
         "total_money": {"amount": 5400}, "total_tax_money": {"amount": 400}, "total_tip_money": {"amount": 0},
         "line_items": [{"name": "Trim", "total_money": {"amount": 5400}, "total_tax_money": {"amount": 400}}],
         "tenders": [{"id": "T2", "type": "CASH", "amount_money": {"amount": 5400}}]},
        {"id": "ORD-3", "location_id": "SQ-L1", "state": "COMPLETED",
         "closed_at": "2026-05-01T18:00:00Z", "updated_at": "2026-05-03T15:00:00Z",
         "total_money": {"amount": 2160}, "total_tax_money": {"amount": 160}, "total_tip_money": {"amount": 0},
         "line_items": [{"name": "Shampoo", "catalog_object_id": "ITEM-SHAMPOO", "total_money": {"amount": 2160}, "total_tax_money": {"amount": 160}}],
         "tenders": [{"id": "T3", "type": "CARD", "amount_money": {"amount": 2160}, "processing_fee_money": {"amount": 70}}],
         "refunds": [{"id": "R1", "tender_id": "T3", "amount_money": {"amount": 2160}, "status": "COMPLETED", "created_at": "2026-05-03T15:00:00Z"},
                     {"id": "R2", "tender_id": "T3", "amount_money": {"amount": 99}, "status": "REJECTED", "created_at": "2026-05-03T15:00:00Z"}]},
        {"id": "ORD-4", "location_id": "SQ-L1", "state": "OPEN", "updated_at": "2026-05-03T16:00:00Z"}
      ],
      "cursor": "PAGE-2"
    }"#;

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

fn header<'a>(req: &'a CanisterHttpRequest, name: &str) -> Option<&'a str> {
    req.headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn day(o: &Org, who: Principal, d: &str) -> ApiResult<Vec<SalesDayView>> {
    call_query(&o.pic, o.id, who, "list_sales_days", (d, None::<u64>))
}

fn square_card(o: &Org) -> IntegrationCard {
    call_query::<ApiResult<IntegrationsView>>(&o.pic, o.id, owner(), "list_integrations", ())
        .unwrap()
        .cards
        .into_iter()
        .find(|c| c.service == "square-sandbox")
        .unwrap()
}

#[test]
fn square_sales_are_read_by_timer_post_once_and_survive_an_upgrade() {
    let o = setup();
    // May 10, 2026: the fixture's days (May 1 to 3) have closed.
    o.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_778_425_200_000_000_000,
    ));
    call_update::<ApiResult<IntegrationCard>>(
        &o.pic,
        o.id,
        owner(),
        "connect_integration",
        (ConnectIntegration {
            service: "square-sandbox".into(),
            key: TOKEN.into(),
            sender: None,
        },),
    )
    .unwrap();
    // Connected, but no location reads from Square yet: no calls.
    assert!(pending(&o.pic).is_empty());

    // The picker lists the token's locations through one call.
    let msg = o
        .pic
        .submit_call(
            o.id,
            owner(),
            "list_square_locations",
            encode_args(()).unwrap(),
        )
        .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0].url,
        "https://connect.squareupsandbox.com/v2/locations"
    );
    assert_eq!(
        header(&reqs[0], "authorization"),
        Some(format!("Bearer {TOKEN}").as_str())
    );
    reply(
        &o.pic,
        &reqs[0],
        200,
        r#"{"locations":[{"id":"SQ-L1","name":"Main St","status":"ACTIVE"},{"id":"SQ-OLD","name":"Closed","status":"INACTIVE"}]}"#,
    );
    let found: ApiResult<Vec<SquareLocationView>> =
        decode_one(&o.pic.await_call(msg).unwrap()).unwrap();
    assert_eq!(
        found.unwrap(),
        vec![SquareLocationView {
            id: "SQ-L1".into(),
            name: "Main St".into()
        }]
    );

    // A location manager can't pick the point of sale.
    assert!(matches!(
        call_update::<ApiResult<()>>(
            &o.pic,
            o.id,
            manager(),
            "save_pos_connection",
            (SavePosConnection {
                unit_id: o.location,
                provider: PosProvider::Square,
                square_location_id: Some("SQ-L1".into()),
                default_business_line_id: None,
            },),
        ),
        Err(ApiError::Denied(_))
    ));

    // Picking it starts a read: two pages, then the closed days post.
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        owner(),
        "save_pos_connection",
        (SavePosConnection {
            unit_id: o.location,
            provider: PosProvider::Square,
            square_location_id: Some("SQ-L1".into()),
            default_business_line_id: None,
        },),
    )
    .unwrap();
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0].url,
        "https://connect.squareupsandbox.com/v2/orders/search"
    );
    assert!(String::from_utf8(reqs[0].body.clone())
        .unwrap()
        .contains("SQ-L1"));
    reply(&o.pic, &reqs[0], 200, SEARCH);
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1, "Square said there is a second page");
    assert!(String::from_utf8(reqs[0].body.clone())
        .unwrap()
        .contains("PAGE-2"));
    reply(&o.pic, &reqs[0], 200, r#"{"orders":[]}"#);
    // Then the customer seen on the sales (#93); Square no longer has them.
    let reqs = pending(&o.pic);
    assert!(reqs[0].url.ends_with("/v2/customers/bulk-retrieve"));
    reply(&o.pic, &reqs[0], 200, r#"{"responses":{}}"#);
    assert!(pending(&o.pic).is_empty());

    let may1 = day(&o, accountant(), "2026-05-01").unwrap();
    assert_eq!(may1.len(), 1);
    assert_eq!(may1[0].sales_cents, 17_000);
    assert_eq!(may1[0].expected_deposit_cents, 13_960 - 400);
    assert!(may1[0].journal_id.is_some(), "the day closed and posted");
    assert_eq!(
        day(&o, manager(), "2026-05-01").unwrap()[0].sales_cents,
        17_000,
        "location managers see their location's sales"
    );
    assert_eq!(square_card(&o).status, Some(IntegrationStatus::Ok));

    // After an upgrade the timer keeps reading from where it was.
    upgrade(&o.pic, o.controller, o.id, built_wasm("organization"));
    assert_eq!(
        day(&o, owner(), "2026-05-01").unwrap()[0].sales_cents,
        17_000
    );
    // The week and month view adds days up through the same guard (decision 0069).
    let week: ApiResult<Vec<SalesDayView>> = call_query(
        &o.pic,
        o.id,
        owner(),
        "list_sales_range",
        ("2026-04-27", "2026-05-03", None::<u64>),
    );
    assert_eq!(week.unwrap()[0].sales_cents, 17_000);
    let too_long: ApiResult<Vec<SalesDayView>> = call_query(
        &o.pic,
        o.id,
        owner(),
        "list_sales_range",
        ("2026-01-01", "2026-05-03", None::<u64>),
    );
    assert!(too_long.is_err());
    o.pic
        .advance_time(std::time::Duration::from_secs(15 * 60 + 1));
    let reqs = pending(&o.pic);
    assert_eq!(reqs.len(), 1);
    assert!(String::from_utf8(reqs[0].body.clone())
        .unwrap()
        .contains("2026-05-03T15:00:00Z"));
    // Square refuses the token: the card says so plainly, nothing changes.
    reply(
        &o.pic,
        &reqs[0],
        401,
        r#"{"errors":[{"code":"UNAUTHORIZED","detail":"bad"}]}"#,
    );
    assert!(pending(&o.pic).is_empty());
    let card = square_card(&o);
    assert_eq!(card.status, Some(IntegrationStatus::Error));
    assert!(card
        .status_detail
        .unwrap_or_default()
        .contains("Square did not accept the token"));
    let view: PosConnectionsView =
        call_query::<ApiResult<_>>(&o.pic, o.id, owner(), "list_pos_connections", ()).unwrap();
    assert!(view.square_error.is_some());
    assert_eq!(
        view.connections[0].last_posted_day.as_deref(),
        Some("2026-05-03")
    );
}

fn staff() -> Principal {
    user("staff")
}

/// Connects the sandbox and the location, and answers the first read (two
/// pages of orders). Returns the next outcalls, if any.
fn connect_and_read(o: &Org) -> Vec<CanisterHttpRequest> {
    o.pic.set_time(pocket_ic::Time::from_nanos_since_unix_epoch(
        1_778_425_200_000_000_000,
    ));
    call_update::<ApiResult<IntegrationCard>>(
        &o.pic,
        o.id,
        owner(),
        "connect_integration",
        (ConnectIntegration {
            service: "square-sandbox".into(),
            key: TOKEN.into(),
            sender: None,
        },),
    )
    .unwrap();
    call_update::<ApiResult<()>>(
        &o.pic,
        o.id,
        owner(),
        "save_pos_connection",
        (SavePosConnection {
            unit_id: o.location,
            provider: PosProvider::Square,
            square_location_id: Some("SQ-L1".into()),
            default_business_line_id: None,
        },),
    )
    .unwrap();
    let reqs = pending(&o.pic);
    reply(&o.pic, &reqs[0], 200, SEARCH);
    let reqs = pending(&o.pic);
    reply(&o.pic, &reqs[0], 200, r#"{"orders":[]}"#);
    pending(&o.pic)
}

#[test]
fn square_customers_are_matched_and_contact_views_are_for_managers() {
    let o = setup();
    call_update::<ApiResult<u64>>(
        &o.pic,
        o.id,
        manager(),
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: staff(),
            role: RoleKey::Staff,
            node_id: o.location,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    )
    .unwrap();
    // After the orders, one call fetches the customer seen on them.
    let reqs = connect_and_read(&o);
    assert_eq!(reqs.len(), 1);
    assert_eq!(
        reqs[0].url,
        "https://connect.squareupsandbox.com/v2/customers/bulk-retrieve"
    );
    assert!(String::from_utf8(reqs[0].body.clone())
        .unwrap()
        .contains("CUST-1"));
    reply(
        &o.pic,
        &reqs[0],
        200,
        r#"{"responses":{"CUST-1":{"customer":{"id":"CUST-1","given_name":"Anna","family_name":"Nguyen","email_address":"anna@example.com","phone_number":"+1 312 555 0101"}}}}"#,
    );
    assert!(pending(&o.pic).is_empty());

    // Staff see first name, last initial and visits only.
    let list: Vec<CustomerSummaryView> = call_query::<ApiResult<_>>(
        &o.pic,
        o.id,
        staff(),
        "list_customers",
        (CustomerFilter {
            limit: 50,
            ..Default::default()
        },),
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (
            list[0].first_name.as_str(),
            list[0].last_initial.as_str(),
            list[0].visits
        ),
        ("Anna", "N", 1)
    );
    let id = list[0].id;
    assert!(matches!(
        call_update::<ApiResult<CustomerContactView>>(
            &o.pic,
            o.id,
            staff(),
            "open_customer_contact",
            (id,)
        ),
        Err(ApiError::Denied(_))
    ));
    // The manager opens the contact details; the lookup by phone finds her.
    let c: CustomerContactView =
        call_update::<ApiResult<_>>(&o.pic, o.id, manager(), "open_customer_contact", (id,))
            .unwrap();
    assert_eq!(c.email.as_deref(), Some("anna@example.com"));
    assert_eq!(c.phone.as_deref(), Some("13125550101"));
    let found: Vec<CustomerSummaryView> = call_update::<ApiResult<_>>(
        &o.pic,
        o.id,
        manager(),
        "find_customers_by_contact",
        ("(312) 555-0101",),
    )
    .unwrap();
    assert_eq!(found.len(), 1);

    // Delete on request keeps the visit, and survives an upgrade.
    call_update::<ApiResult<()>>(&o.pic, o.id, manager(), "erase_customer", (id,)).unwrap();
    upgrade(&o.pic, o.controller, o.id, built_wasm("organization"));
    let v: CustomerView =
        call_query::<ApiResult<_>>(&o.pic, o.id, manager(), "get_customer", (id,)).unwrap();
    assert!(v.summary.erased);
    assert_eq!(v.visits.len(), 1);
}
