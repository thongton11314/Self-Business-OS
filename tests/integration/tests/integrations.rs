//! Integrations page and email through Resend, with the outcalls mocked (#70).
#![cfg(not(target_arch = "wasm32"))]

use candid::{decode_one, encode_args, encode_one, Principal};
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use pocket_ic::common::rest::{
    CanisterHttpReply, CanisterHttpRequest, CanisterHttpResponse, MockCanisterHttpResponse,
};
use pocket_ic::PocketIc;

const KEY: &str = "re_IntegrationTestKey_9Q7Z";

fn setup() -> (PocketIc, Principal, Principal) {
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
    .expect("bootstrap");
    (pic, id, owner)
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

fn header<'a>(req: &'a CanisterHttpRequest, name: &str) -> Option<&'a str> {
    req.headers
        .iter()
        .find(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn page(pic: &PocketIc, id: Principal, who: Principal) -> ApiResult<IntegrationsView> {
    query(pic, id, who, "list_integrations", ())
}

#[test]
fn email_connects_sends_by_timer_and_tests_plainly() {
    let (pic, id, owner) = setup();

    // Someone without the capability is denied the page.
    assert!(matches!(
        page(&pic, id, user("stranger")),
        Err(ApiError::Denied(_))
    ));

    // Owner alerts go only to a confirmed email (#369).
    assert!(matches!(
        update::<ApiResult<()>>(
            &pic,
            id,
            owner,
            "set_owner_alert_address",
            ("owner@example.com",),
        ),
        Err(ApiError::Invalid(_))
    ));
    // A confirmation link queues an email; nothing goes out before email is connected.
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "send_email_confirmation",
        ("owner@example.com", TEST_APP_ORIGIN),
    )
    .unwrap();
    assert!(pending(&pic).is_empty());
    assert_eq!(page(&pic, id, owner).unwrap().emails_queued, 1);

    // Connecting stores the key, shows only its last 4, and kicks the queue.
    let card: IntegrationCard = update::<ApiResult<IntegrationCard>>(
        &pic,
        id,
        owner,
        "connect_integration",
        (ConnectIntegration {
            service: "resend".into(),
            key: KEY.into(),
            sender: Some("Business OS <hello@example.com>".into()),
        },),
    )
    .unwrap();
    assert_eq!(card.key_last4.as_deref(), Some("9Q7Z"));
    assert_eq!(card.status, Some(IntegrationStatus::Untested));

    // The timer sends the queued confirmation link.
    let mut sent = 0;
    let mut link = None;
    loop {
        let reqs = pending(&pic);
        if reqs.is_empty() {
            break;
        }
        for r in reqs {
            assert_eq!(r.url, "https://api.resend.com/emails");
            assert_eq!(
                header(&r, "authorization"),
                Some(format!("Bearer {KEY}").as_str())
            );
            assert!(header(&r, "idempotency-key").is_some_and(|k| k.contains("-email-")));
            let body = String::from_utf8(r.body.clone()).unwrap();
            assert!(body.contains("owner@example.com"));
            if let Some(at) = body.find("/confirm-email#") {
                link = Some(body[at + 15..at + 15 + 64].to_string());
            }
            reply(&pic, &r, 200, &format!(r#"{{"id":"re_{sent}"}}"#));
            sent += 1;
        }
    }
    assert_eq!(sent, 1);
    // Opening the link confirms the address; then alerts can go there.
    update::<ApiResult<String>>(&pic, id, owner, "confirm_email", (link.unwrap(),)).unwrap();
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_owner_alert_address",
        ("owner@example.com",),
    )
    .unwrap();
    assert_eq!(
        deliver_emails(&pic).len(),
        1,
        "the new alert address is told"
    );
    let view = page(&pic, id, owner).unwrap();
    assert_eq!((view.emails_queued, view.emails_failed), (0, 0));
    assert_eq!(view.cards[0].status, Some(IntegrationStatus::Ok));

    // Test connection with a key Resend refuses: the card shows a plain error.
    let msg = pic
        .submit_call(id, owner, "test_integration", encode_one("resend").unwrap())
        .unwrap();
    let reqs = pending(&pic);
    assert_eq!(reqs.len(), 1);
    assert!(String::from_utf8(reqs[0].body.clone())
        .unwrap()
        .contains("delivered@resend.dev"));
    reply(
        &pic,
        &reqs[0],
        401,
        r#"{"statusCode":401,"name":"validation_error","message":"API key is invalid"}"#,
    );
    let card: ApiResult<IntegrationCard> = decode_one(&pic.await_call(msg).unwrap()).unwrap();
    let card = card.unwrap();
    assert_eq!(card.status, Some(IntegrationStatus::Error));
    assert!(card
        .status_detail
        .unwrap()
        .contains("did not accept the key"));

    // The key never comes back from any read.
    let raw = pic
        .query_call(id, owner, "list_integrations", encode_args(()).unwrap())
        .unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(!text.contains("IntegrationTestKey"));
    assert!(!String::from_utf8_lossy(&health_raw(&pic, id)).contains("IntegrationTestKey"));

    // The connection survives an upgrade.
    upgrade(&pic, test_controller(), id, built_wasm("organization"));
    let view = page(&pic, id, owner).unwrap();
    assert!(view.cards[0].connected);
    assert_eq!(
        view.owner_alert_address.as_deref(),
        Some("owner@example.com")
    );

    // Disconnecting removes it.
    update::<ApiResult<()>>(&pic, id, owner, "disconnect_integration", ("resend",)).unwrap();
    assert!(!page(&pic, id, owner).unwrap().cards[0].connected);
}

#[test]
fn a_queued_email_without_a_connection_does_not_spin_the_timer() {
    // #151: with email not connected, the mailer re-armed itself every round for
    // the same due email, burning cycles nonstop on staging.
    let (pic, id, owner) = setup();
    let burn = |rounds: usize| {
        let before = pic.cycle_balance(id);
        for _ in 0..rounds {
            pic.advance_time(std::time::Duration::from_secs(1));
            pic.tick();
        }
        before - pic.cycle_balance(id)
    };
    let idle = burn(50);

    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "send_email_confirmation",
        ("owner@example.com", TEST_APP_ORIGIN),
    )
    .unwrap();
    assert_eq!(page(&pic, id, owner).unwrap().emails_queued, 1);
    burn(5); // the run the new email kicks
    let queued = burn(50);

    assert!(
        pending(&pic).is_empty(),
        "nothing is sent while disconnected"
    );
    assert!(
        queued <= idle * 2 + 50_000_000,
        "the mailer keeps running with nothing to do: {queued} cycles in 50 rounds vs {idle} idle"
    );
}
