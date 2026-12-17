//! Ask Business OS with Anthropic's API mocked (#105): nothing is sent before a
//! spend limit, personal details stay in the canister, tools run with the
//! caller's access, and use is counted.
#![cfg(not(target_arch = "wasm32"))]

use candid::{decode_one, encode_one, Principal};
use integration_tests::{call_query as query, call_update as update, *};
use organization::api::*;
use organization::assistant_api::*;
use organization::people_api::{JobInputView, PersonInputView};
use pocket_ic::common::rest::{
    CanisterHttpReply, CanisterHttpRequest, CanisterHttpResponse, MockCanisterHttpResponse,
};
use pocket_ic::PocketIc;

const KEY: &str = "sk-ant-IntegrationTestKey_7Y2X";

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

#[test]
fn ask_waits_for_a_limit_redacts_and_answers_with_tools() {
    let (pic, id, owner) = setup();
    update::<ApiResult<IntegrationCard>>(
        &pic,
        id,
        owner,
        "connect_integration",
        (ConnectIntegration {
            service: "anthropic".into(),
            key: KEY.into(),
            sender: None,
        },),
    )
    .unwrap();

    // No spend limit yet: a plain message and no request.
    let paused: AskReply = update::<ApiResult<AskReply>>(
        &pic,
        id,
        owner,
        "ask",
        (AskRequest {
            question: "How is cash?".into(),
            follow_up: None,
            screen: None,
        },),
    )
    .unwrap();
    assert_eq!(paused.outcome, AskOutcome::Paused);
    assert!(paused.answer.contains("spend limit"));
    assert!(pending(&pic).is_empty());

    let mut overview: AssistantOverview =
        query::<ApiResult<AssistantOverview>>(&pic, id, owner, "assistant_overview", ()).unwrap();
    assert!(overview.connected && overview.can_set_cap);
    overview.settings.monthly_cap_cents = 2_000;
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_assistant_settings",
        (overview.settings,),
    )
    .unwrap();

    // The question leaves without the email; the key is only in a header.
    let msg = pic
        .submit_call(
            id,
            owner,
            "ask",
            encode_one(AskRequest {
                question: "How is cash? Send it to boss@example.com".into(),
                follow_up: None,
                // Asked from the side panel on Bank (#388): the screen goes with it.
                screen: Some("/bank?tab=inbox".into()),
            })
            .unwrap(),
        )
        .unwrap();
    let first = pending(&pic);
    assert_eq!(first.len(), 1);
    let r = &first[0];
    assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(header(r, "x-api-key"), Some(KEY));
    let body = String::from_utf8(r.body.clone()).unwrap();
    assert!(
        !body.contains("boss@example.com") && !body.contains(KEY),
        "{body}"
    );
    assert!(body.contains("[P1]"));
    assert!(
        body.contains("/bank?tab=inbox"),
        "the screen goes with the question: {body}"
    );
    reply(
        &pic,
        r,
        200,
        r#"{"stop_reason":"tool_use","content":[
            {"type":"thinking","thinking":"","signature":"sig-1"},
            {"type":"tool_use","id":"toolu_1","name":"home_summary","input":{}}],
            "usage":{"input_tokens":2000,"output_tokens":100}}"#,
    );

    // The tool ran as the owner; its result goes back after the thinking block.
    let second = pending(&pic);
    // While Ask waits, the asker sees the tools run so far, and nobody else does (#672).
    let steps: Vec<AskStep> =
        query::<ApiResult<Vec<AskStep>>>(&pic, id, owner, "ask_steps", ()).unwrap();
    assert_eq!(
        steps.iter().map(|s| s.tool.as_str()).collect::<Vec<_>>(),
        vec!["home_summary"]
    );
    assert!(
        query::<ApiResult<Vec<AskStep>>>(&pic, id, user("stranger"), "ask_steps", ())
            .map_or(true, |s| s.is_empty())
    );
    assert_eq!(second.len(), 1);
    let body = String::from_utf8(second[0].body.clone()).unwrap();
    assert!(body.contains("sig-1") && body.contains("\"tool_use_id\":\"toolu_1\""));
    assert!(body.contains("today"), "home summary was read: {body}");
    reply(
        &pic,
        &second[0],
        200,
        r#"{"stop_reason":"end_turn","content":[
            {"type":"text","text":"Cash is $0.00 across your companies. I can't send email; [P1] can be added on the Integrations page.\n<follow_ups>\nWhat is due this week?\nWhich place spends most?\n</follow_ups>"}],
            "usage":{"input_tokens":3000,"output_tokens":60}}"#,
    );
    let answer: ApiResult<AskReply> = decode_one(&pic.await_call(msg).unwrap()).unwrap();
    let answer = answer.unwrap();
    assert_eq!(answer.outcome, AskOutcome::Answered);
    assert!(answer.answer.starts_with("Cash is $0.00"));
    assert!(
        answer.answer.ends_with("Integrations page."),
        "{}",
        answer.answer
    );
    assert_eq!(
        answer.follow_ups,
        vec!["What is due this week?", "Which place spends most?"]
    );
    assert_eq!(answer.steps.len(), 1);
    assert_eq!(
        (answer.steps[0].tool.as_str(), answer.steps[0].failed),
        ("home_summary", false)
    );
    assert!(
        query::<ApiResult<Vec<AskStep>>>(&pic, id, owner, "ask_steps", ())
            .unwrap()
            .is_empty()
    );
    // One thumbs per question asked; counts only.
    update::<ApiResult<()>>(&pic, id, owner, "rate_ask_answer", (true,)).unwrap();
    assert!(update::<ApiResult<()>>(&pic, id, owner, "rate_ask_answer", (false,)).is_err());
    assert_eq!(
        answer.placeholders,
        vec![Placeholder {
            token: "[P1]".into(),
            value: "boss@example.com".into()
        }]
    );
    assert_eq!(
        answer.links,
        vec![AskLink {
            label: "Open Home".into(),
            path: "/".into()
        }]
    );

    // Use is counted: one question, two calls at list price.
    let o: AssistantOverview =
        query::<ApiResult<AssistantOverview>>(&pic, id, owner, "assistant_overview", ()).unwrap();
    assert_eq!(o.questions, 1);
    assert_eq!(o.spent_micros, 5_000 * 4 + 160 * 20);
    assert_eq!((o.thumbs_up, o.thumbs_down), (1, 0));

    // Anthropic refusing the key reads plainly.
    let msg = pic
        .submit_call(
            id,
            owner,
            "ask",
            encode_one(AskRequest {
                question: "Revenue this month?".into(),
                follow_up: None,
                screen: None,
            })
            .unwrap(),
        )
        .unwrap();
    let r = pending(&pic);
    reply(
        &pic,
        &r[0],
        401,
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
    );
    let failed: ApiResult<AskReply> = decode_one(&pic.await_call(msg).unwrap()).unwrap();
    let failed = failed.unwrap();
    assert_eq!(failed.outcome, AskOutcome::Failed);
    assert!(failed.answer.contains("refused the key"));

    // Strangers are refused at the door, before anything is sent.
    assert!(pic
        .submit_call(
            id,
            user("stranger"),
            "ask",
            encode_one(AskRequest {
                question: "Revenue?".into(),
                follow_up: None,
                screen: None,
            })
            .unwrap(),
        )
        .is_err());
    assert!(pending(&pic).is_empty());
}

/// #106: a receipt photo is read in one call into claim fields; nothing is saved.
#[test]
fn a_receipt_fills_claim_fields_without_saving() {
    let (pic, id, owner) = setup();
    update::<ApiResult<IntegrationCard>>(
        &pic,
        id,
        owner,
        "connect_integration",
        (ConnectIntegration {
            service: "anthropic".into(),
            key: KEY.into(),
            sender: None,
        },),
    )
    .unwrap();
    let mut overview: AssistantOverview =
        query::<ApiResult<AssistantOverview>>(&pic, id, owner, "assistant_overview", ()).unwrap();
    overview.settings.monthly_cap_cents = 2_000;
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_assistant_settings",
        (overview.settings,),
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
    let location = update::<ApiResult<u64>>(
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

    // Claims are for people in the team directory.
    update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_person",
        (PersonInputView {
            id: None,
            display_name: "Owner".into(),
            work_email: None,
            work_phone: None,
            principal: Some(owner.to_text()),
            personal: None,
            first_job: Some(JobInputView {
                id: None,
                person_id: 0,
                company_id: company,
                location_id: Some(location),
                job_title_id: None,
                manager_id: None,
                start_date: "2020-01-06".into(),
                end_date: None,
                pay_type: PayTypeKey::Salary,
                remote: None,
            }),
        },),
    )
    .unwrap();

    // Not an image or PDF: refused before anything is sent.
    let gif = update::<ApiResult<ReceiptDraft>>(
        &pic,
        id,
        owner,
        "draft_claim_from_receipt",
        (ReceiptRequest {
            location_id: location,
            mime: "image/gif".into(),
            bytes: vec![1, 2, 3],
        },),
    );
    assert!(gif.is_err());

    let msg = pic
        .submit_call(
            id,
            owner,
            "draft_claim_from_receipt",
            encode_one(ReceiptRequest {
                location_id: location,
                mime: "image/png".into(),
                bytes: b"png-bytes".to_vec(),
            })
            .unwrap(),
        )
        .unwrap();
    let reqs = pending(&pic);
    assert_eq!(reqs.len(), 1);
    let body = String::from_utf8(reqs[0].body.clone()).unwrap();
    assert!(
        body.contains(r#""media_type":"image/png""#) && body.contains("cG5nLWJ5dGVz"),
        "{body}"
    );
    assert!(body.contains("6100 Rent") && body.contains("json_schema") && !body.contains(KEY));
    reply(
        &pic,
        &reqs[0],
        200,
        r#"{"stop_reason":"end_turn","content":[
            {"type":"text","text":"{\"vendor\":\"Corner Supply\",\"amount_cents\":4210,\"spent_on\":\"2026-12-10\",\"category\":\"6200\",\"note\":\"Paper towels\",\"unreadable\":false}"}
        ],"usage":{"input_tokens":1500,"output_tokens":60}}"#,
    );
    let got: ApiResult<ReceiptDraft> = decode_one(&pic.await_call(msg).unwrap()).unwrap();
    let got = got.unwrap();
    assert_eq!(got.outcome, AskOutcome::Answered);
    assert_eq!(
        (
            got.vendor.as_str(),
            got.amount_cents,
            got.spent_on.as_deref()
        ),
        ("Corner Supply", Some(4210), Some("2026-12-10"))
    );
    assert!(got.account_id.is_some());

    // One question counted, at list price; no claim was stored.
    let after: AssistantOverview =
        query::<ApiResult<AssistantOverview>>(&pic, id, owner, "assistant_overview", ()).unwrap();
    assert_eq!(after.questions, 1);
    assert_eq!(after.spent_micros, 1500 * 4 + 60 * 20);
}

/// Ask drafts a what-if scenario (#332): the tool runs as the asker, the draft
/// comes back with its projection and is not saved; a follow-up carries the
/// draft back; only the person's own Save stores it.
#[test]
fn ask_drafts_a_what_if_and_only_save_stores_it() {
    use organization::scenarios_api::{FundingView, LeverView, SavedScenarioView};
    let (pic, id, owner) = setup();
    update::<ApiResult<IntegrationCard>>(
        &pic,
        id,
        owner,
        "connect_integration",
        (ConnectIntegration {
            service: "anthropic".into(),
            key: KEY.into(),
            sender: None,
        },),
    )
    .unwrap();
    let mut overview: AssistantOverview =
        query::<ApiResult<AssistantOverview>>(&pic, id, owner, "assistant_overview", ()).unwrap();
    overview.settings.monthly_cap_cents = 2_000;
    update::<ApiResult<()>>(
        &pic,
        id,
        owner,
        "set_assistant_settings",
        (overview.settings,),
    )
    .unwrap();
    let org: u64 = 1;

    let ask = |question: &str, follow_up: Option<ScenarioDraftView>, term: u32| {
        let msg = pic
            .submit_call(
                id,
                owner,
                "ask",
                encode_one(AskRequest {
                    question: question.into(),
                    follow_up,
                    screen: None,
                })
                .unwrap(),
            )
            .unwrap();
        let first = pending(&pic);
        assert_eq!(first.len(), 1);
        let sent = String::from_utf8(first[0].body.clone()).unwrap();
        let tool = format!(
            r#"{{"stop_reason":"tool_use","content":[
            {{"type":"tool_use","id":"toolu_s","name":"draft_scenario","input":{{"scope_id":{org},"name":"Third spa","levers":[{{"kind":"open_location","name":"Third spa","count":null,"change_bp":null,"upfront_cents":30000000,"monthly_revenue_cents":6000000,"monthly_cost_cents":4500000,"cost_cents":null,"start_month":4,"ramp_months":6,"months":null,"loan_cents":15000000,"rate_bp":800,"term_months":{term}}}]}}}}],
            "usage":{{"input_tokens":2000,"output_tokens":100}}}}"#
        );
        reply(&pic, &first[0], 200, &tool);
        let second = pending(&pic);
        assert_eq!(second.len(), 1);
        let back = String::from_utf8(second[0].body.clone()).unwrap();
        assert!(back.contains("\\\"saved\\\":false"), "{back}");
        reply(
            &pic,
            &second[0],
            200,
            r#"{"stop_reason":"end_turn","content":[{"type":"text","text":"Here is the draft."}],
            "usage":{"input_tokens":3000,"output_tokens":60}}"#,
        );
        let r: ApiResult<AskReply> = decode_one(&pic.await_call(msg).unwrap()).unwrap();
        (sent, r.unwrap())
    };

    let (_, first) = ask(
        "Open a third spa next spring, half loan at 8% over 5 years",
        None,
        60,
    );
    assert_eq!(first.outcome, AskOutcome::Answered);
    assert_eq!(first.scenarios.len(), 1);
    let d = first.scenarios[0].clone();
    assert_eq!(d.draft.scope_id, org);
    let LeverView::OpenLocation { funding, .. } = &d.draft.levers[0] else {
        panic!("expected an open location lever")
    };
    assert_eq!(
        funding,
        &FundingView {
            loan_cents: 15_000_000,
            rate_bp: 800,
            term_months: 60
        }
    );
    assert_eq!(d.outcome.cash.len(), 36);
    assert!(first.links.iter().any(|l| l.path == "/plans?tab=whatif"));
    let saved: Vec<SavedScenarioView> =
        query::<ApiResult<Vec<SavedScenarioView>>>(&pic, id, owner, "scenarios", (org,)).unwrap();
    assert!(saved.is_empty(), "drafting saves nothing");

    // "Make it 7 years": the draft so far goes with the question.
    let (sent, again) = ask("make it 7 years", Some(d.draft.clone()), 84);
    assert!(
        sent.contains("term_months") && sent.contains("make it 7 years"),
        "{sent}"
    );
    assert!(again.scenarios[0].outcome.interest_cents > d.outcome.interest_cents);

    // Save is the person's own call, checked like the What-if screen.
    let new_id = update::<ApiResult<u64>>(
        &pic,
        id,
        owner,
        "save_scenario",
        (
            None::<u64>,
            org,
            again.scenarios[0].draft.name.clone(),
            again.scenarios[0].draft.levers.clone(),
        ),
    )
    .unwrap();
    let saved: Vec<SavedScenarioView> =
        query::<ApiResult<Vec<SavedScenarioView>>>(&pic, id, owner, "scenarios", (org,)).unwrap();
    assert_eq!(saved.len(), 1);
    assert!(new_id > 0);
}
