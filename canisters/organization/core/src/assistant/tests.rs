use super::*;
use crate::fixture::{sample, Sample, ADMIN, MANAGER, OWNER, STAFF};

/// 2026-12-13, noon in Chicago.
fn now() -> u64 {
    let day = localtime::day_number("2026-12-13").unwrap() as u64;
    day * 86_400_000_000_000 + 18 * 3_600_000_000_000
}

fn at(actor: &str) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns: now(),
    }
}

const KEY: &str = "sk-ant-test-0000000000";

fn connected() -> Sample {
    let s = sample();
    integrations::connect(&s.conn, &at(OWNER), SERVICE, KEY, None).unwrap();
    s
}

fn with_cap(s: &Sample, cents: i64) {
    let mut st = settings(&s.conn).unwrap();
    st.monthly_cap_cents = cents;
    set_settings(&s.conn, &at(OWNER), &st).unwrap();
}

fn paused(b: Begin) -> String {
    match b {
        Begin::Paused(m) => m,
        Begin::Ready { .. } => panic!("expected paused"),
    }
}

#[test]
fn prices_are_list_prices_in_micros() {
    let m = |i, o| Usage {
        input_tokens: i,
        output_tokens: o,
        ..Default::default()
    };
    assert_eq!(cost_micros("claude-opus-5-5", &m(1_000_000, 0)), 4_000_000);
    assert_eq!(cost_micros("claude-opus-5-5", &m(0, 1_000_000)), 20_000_000);
    assert_eq!(
        cost_micros("claude-haiku-5-5", &m(1_000_000, 1_000_000)),
        600_000
    );
    let cached = Usage {
        cache_read_tokens: 1_000_000,
        cache_write_tokens: 1_000_000,
        ..Default::default()
    };
    assert_eq!(cost_micros("claude-opus-5-5", &cached), 200_000 + 5_000_000);
    assert_eq!(cost_micros("claude-opus-5-5", &m(1, 0)), 4, "rounded up");
}

#[test]
fn personal_details_are_replaced_and_numbers_kept() {
    let mut r = Redactor::with_names(vec!["anna smith".into(), "ben".into()]);
    let q = "Did Anna Smith (anna.smith@example.com, (312) 555-0101 or +1 312 555 0101) \
             or 312.555.0102 get paid? SSN 123-45-6789, card 4111 1111 1111 1111, account 000123456789. \
             Ask ben, not Benjamin. Revenue $12,500.00 in 202612 on 2026-12-13, 1500 sold, 3.5% up.";
    let out = r.text(q);
    for secret in [
        "Anna Smith",
        "anna.smith@example.com",
        "555-0101",
        "123-45-6789",
        "4111 1111 1111 1111",
        "000123456789",
        "312.555.0102",
    ] {
        assert!(!out.contains(secret), "{secret} leaked: {out}");
    }
    assert!(!out.contains("ben,"), "{out}");
    for kept in [
        "Benjamin",
        "$12,500.00",
        "202612",
        "2026-12-13",
        "1500 sold",
        "3.5%",
    ] {
        assert!(out.contains(kept), "{kept} lost: {out}");
    }
    assert!(out.starts_with("Did [P"), "{out}");
    let n = r.map.len();
    let anna = r.token("Anna Smith");
    assert_eq!(r.text("anna smith again"), format!("{anna} again"));
    assert_eq!(r.map.len(), n, "same value, same placeholder");
    assert!(r.map.iter().any(|(_, v)| v == "anna.smith@example.com"));
}

#[test]
fn names_come_from_people_and_customers() {
    let s = sample();
    s.conn
        .execute(
            "INSERT INTO person (display_name, legal_name, updated_by, updated_at_ns)
             VALUES ('Thu Tran', 'Tran Thi Thu', 'x', 0)",
            [],
        )
        .unwrap();
    s.conn
        .execute(
            "INSERT INTO customer (first_name, last_name, created_at_ns, updated_at_ns)
             VALUES ('Zoe', 'Park', 0, 0)",
            [],
        )
        .unwrap();
    let mut r = Redactor::new(&s.conn).unwrap();
    let out = r.text("Compare Thu Tran, Tran Thi Thu and zoe park");
    assert_eq!(r.map.len(), 3, "{out}");
    for (t, v) in &r.map {
        assert!(
            out.contains(t.as_str()) && !out.contains(v.as_str()),
            "{out}"
        );
    }
}

#[test]
fn nothing_is_sent_until_the_key_and_a_spend_limit_are_set() {
    let s = sample();
    assert!(paused(begin(&s.conn, &at(OWNER)).unwrap()).contains("connects Anthropic"));
    integrations::connect(&s.conn, &at(OWNER), SERVICE, KEY, None).unwrap();
    assert!(paused(begin(&s.conn, &at(OWNER)).unwrap()).contains("monthly spend limit"));
    with_cap(&s, 5_000);
    match begin(&s.conn, &at(STAFF)).unwrap() {
        Begin::Ready {
            model,
            key,
            today,
            roles,
        } => {
            assert_eq!(model, DEFAULT_MODEL);
            assert_eq!(key, KEY);
            assert_eq!(today, "2026-12-13");
            assert_eq!(roles, vec!["staff".to_string()]);
        }
        Begin::Paused(m) => panic!("{m}"),
    }
    let audit: Vec<(String, Option<String>)> = s
        .conn
        .prepare("SELECT actor, record FROM audit_event WHERE action = 'assistant.ask'")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        audit,
        vec![(STAFF.to_string(), None)],
        "who, never the words"
    );
    assert!(matches!(
        begin(&s.conn, &at("stranger")),
        Err(CoreError::Denied(_))
    ));
}

#[test]
fn only_the_owner_changes_spending_and_admins_the_switches() {
    let s = connected();
    let mut st = settings(&s.conn).unwrap();
    st.monthly_cap_cents = 9_000;
    assert!(matches!(
        set_settings(&s.conn, &at(ADMIN), &st),
        Err(CoreError::Denied(_))
    ));
    let mut st = settings(&s.conn).unwrap();
    st.model = "claude-haiku-5-5".into();
    assert!(matches!(
        set_settings(&s.conn, &at(ADMIN), &st),
        Err(CoreError::Denied(_))
    ));
    let mut st = settings(&s.conn).unwrap();
    st.roles_off = vec!["staff".into()];
    st.daily_limit = 10;
    set_settings(&s.conn, &at(ADMIN), &st).unwrap();
    assert_eq!(
        settings(&s.conn).unwrap().roles_off,
        vec!["staff".to_string()]
    );
    st.model = "gpt".into();
    assert!(matches!(
        set_settings(&s.conn, &at(OWNER), &st),
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        set_settings(&s.conn, &at(MANAGER), &settings(&s.conn).unwrap()),
        Err(CoreError::Denied(_))
    ));
    assert!(matches!(
        overview(&s.conn, &at(STAFF)),
        Err(CoreError::Denied(_))
    ));
    let o = overview(&s.conn, &at(ADMIN)).unwrap();
    assert!(o.connected && !o.can_set_cap);
    assert!(overview(&s.conn, &at(OWNER)).unwrap().can_set_cap);
}

#[test]
fn role_switch_daily_limit_and_monthly_cap_pause_asking() {
    let s = connected();
    with_cap(&s, 100);
    let mut st = settings(&s.conn).unwrap();
    st.roles_off = vec!["staff".into()];
    st.daily_limit = 2;
    set_settings(&s.conn, &at(OWNER), &st).unwrap();
    assert!(paused(begin(&s.conn, &at(STAFF)).unwrap()).contains("your role"));
    for _ in 0..2 {
        assert!(matches!(
            begin(&s.conn, &at(MANAGER)).unwrap(),
            Begin::Ready { .. }
        ));
    }
    assert!(paused(begin(&s.conn, &at(MANAGER)).unwrap()).contains("daily limit"));
    // $1 cap: a call costing $0.80 leaves less than the reserve for another.
    let cost = record_call(
        &s.conn,
        &at(OWNER),
        "claude-opus-5-5",
        &Usage {
            input_tokens: 200_000,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(cost, 800_000);
    assert!(paused(begin(&s.conn, &at(OWNER)).unwrap()).contains("spend limit is reached"));
    let o = overview(&s.conn, &at(OWNER)).unwrap();
    assert_eq!(
        (o.month.as_str(), o.questions, o.spent_micros),
        ("2026-12", 2, 800_000)
    );
    st.enabled = false;
    set_settings(&s.conn, &at(OWNER), &st).unwrap();
    assert!(paused(begin(&s.conn, &at(OWNER)).unwrap()).contains("turned off for this business"));
}

#[test]
fn tools_run_with_the_callers_access() {
    let s = sample();
    let mut r = Redactor::default();
    let pnl = json!({
        "kind": "pnl", "scope": "organization", "scope_id": null,
        "from_period": 202601, "to_period": 202612, "cash_basis": false
    });
    let o = run_tool(&s.conn, &at(OWNER), &mut r, "financial_statement", &pnl);
    assert!(!o.is_error, "{}", o.content);
    assert!(o.content.contains("\"statement\":\"Profit and loss\""));
    assert_eq!(
        o.link.unwrap().path,
        "/reports?kind=pnl&scope=org&from=202601&to=202612"
    );
    let denied = run_tool(&s.conn, &at(STAFF), &mut r, "financial_statement", &pnl);
    assert!(denied.is_error && denied.content.contains("not allowed"));
    let other = json!({
        "kind": "pnl", "scope": "place", "scope_id": s.location_2,
        "from_period": 202601, "to_period": 202612, "cash_basis": true
    });
    let o = run_tool(&s.conn, &at(MANAGER), &mut r, "financial_statement", &other);
    assert!(o.is_error, "a manager can't read another location");
    let mine = json!({
        "kind": "pnl", "scope": "place", "scope_id": s.location_1,
        "from_period": 202601, "to_period": 202612, "cash_basis": true
    });
    let o = run_tool(&s.conn, &at(MANAGER), &mut r, "financial_statement", &mine);
    assert!(!o.is_error, "{}", o.content);
    assert!(o.link.unwrap().path.ends_with("&basis=cash"));
    assert!(!run_tool(&s.conn, &at(OWNER), &mut r, "list_places", &json!({})).is_error);
    assert!(!run_tool(&s.conn, &at(OWNER), &mut r, "home_summary", &json!({})).is_error);
    assert!(run_tool(&s.conn, &at(OWNER), &mut r, "approve_journal", &json!({})).is_error);
}

#[test]
fn the_request_carries_no_key_and_no_personal_details() {
    let mut r = Redactor::with_names(vec!["anna smith".into()]);
    let q = r.text("What did Anna Smith (anna@example.com) spend?");
    let mut messages = first_messages(&q, "2026-12-13", &["owner".into()]);
    let body = String::from_utf8(request_body(DEFAULT_MODEL, &messages)).unwrap();
    for secret in ["Anna Smith", "anna@example.com", KEY] {
        assert!(!body.contains(secret), "{secret}");
    }
    let v: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["model"], DEFAULT_MODEL);
    assert_eq!(v["tool_choice"]["type"], "auto");
    assert_eq!(v["tools"].as_array().unwrap().len(), 3);
    assert!(v["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("[P1]"));

    // A tool round: the assistant turn goes back unchanged, then the results.
    let reply = parse_reply(
        200,
        br#"{"stop_reason":"tool_use","content":[
            {"type":"thinking","thinking":"","signature":"sig"},
            {"type":"text","text":"Checking."},
            {"type":"tool_use","id":"toolu_1","name":"list_places","input":{}}],
            "usage":{"input_tokens":1200,"output_tokens":80,"cache_read_input_tokens":900}}"#,
    )
    .unwrap();
    assert_eq!(reply.stop_reason, "tool_use");
    assert_eq!(reply.text(), "Checking.");
    assert_eq!(
        reply.tool_calls(),
        vec![("toolu_1".into(), "list_places".into(), json!({}))]
    );
    assert_eq!(reply.usage.cache_read_tokens, 900);
    messages.push(json!({"role": "assistant", "content": reply.content}));
    messages.push(tool_results(&[(
        "toolu_1".into(),
        ToolOutput {
            content: "[]".into(),
            is_error: false,
            link: None,
        },
    )]));
    let v: Value = serde_json::from_slice(&request_body(DEFAULT_MODEL, &messages)).unwrap();
    assert_eq!(v["messages"][1]["content"][0]["signature"], "sig");
    assert_eq!(v["messages"][2]["content"][0]["tool_use_id"], "toolu_1");
}

#[test]
fn errors_read_plainly() {
    let e = parse_reply(
        401,
        br#"{"type":"error","error":{"type":"authentication_error","message":"x"}}"#,
    );
    assert!(e.unwrap_err().contains("refused the key"));
    assert!(
        parse_reply(429, br#"{"error":{"type":"rate_limit_error"}}"#)
            .unwrap_err()
            .contains("busy")
    );
    assert!(parse_reply(200, b"not json").is_err());
}
