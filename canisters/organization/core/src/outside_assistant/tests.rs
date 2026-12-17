use super::*;
use crate::fixture::{sample, ADMIN, MANAGER, OWNER, STAFF};
use crate::localtime;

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

fn denied(r: CoreResult<Reply>) -> String {
    match r {
        Err(CoreError::Denied(m)) => m,
        other => panic!("expected denied, got {other:?}"),
    }
}

#[test]
fn off_until_the_owner_turns_it_on() {
    let s = sample();
    assert!(!enabled(&s.conn).unwrap());
    let m = denied(call(
        &s.conn,
        &at(OWNER),
        INTERFACE_VERSION,
        "list_places",
        "{}",
    ));
    assert!(m.contains("turned off"), "{m}");
    let st = status(&s.conn, &at(MANAGER)).unwrap();
    assert!(!st.enabled && !st.can_change);
    assert!(status(&s.conn, &at(OWNER)).unwrap().can_change);
}

#[test]
fn only_the_owner_turns_it_on_and_it_is_audited() {
    let s = sample();
    for who in [MANAGER, STAFF] {
        assert!(matches!(
            set_enabled(&s.conn, &at(who), true),
            Err(CoreError::Denied(_))
        ));
    }
    // The owner or a Global Admin (0088).
    set_enabled(&s.conn, &at(ADMIN), true).unwrap();
    set_enabled(&s.conn, &at(OWNER), true).unwrap();
    assert!(enabled(&s.conn).unwrap());
    let n: i64 = s
        .conn
        .query_row(
            "SELECT COUNT(*) FROM audit_event WHERE action = 'assistant.outside_settings'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 2);
}

#[test]
fn the_owner_reads_and_each_call_is_audited_without_the_input() {
    let s = sample();
    set_enabled(&s.conn, &at(OWNER), true).unwrap();
    let r = call(&s.conn, &at(OWNER), INTERFACE_VERSION, "list_places", "{}").unwrap();
    assert!(!r.is_error, "{}", r.content);
    assert!(r.content.starts_with('{') || r.content.starts_with('['));
    let r = call(&s.conn, &at(OWNER), INTERFACE_VERSION, "home_summary", "").unwrap();
    assert!(!r.is_error, "{}", r.content);
    let rows: Vec<(String, Option<String>)> = s
        .conn
        .prepare("SELECT actor, record FROM audit_event WHERE action = 'assistant.outside_call' ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![
            (OWNER.to_string(), Some("list_places".to_string())),
            (OWNER.to_string(), Some("home_summary".to_string())),
        ]
    );
}

#[test]
fn others_and_strangers_are_refused() {
    let s = sample();
    set_enabled(&s.conn, &at(OWNER), true).unwrap();
    // A Global Admin uses it like the owner (0088).
    assert!(call(&s.conn, &at(ADMIN), INTERFACE_VERSION, "list_places", "{}").is_ok());
    for who in [MANAGER, STAFF] {
        let m = denied(call(
            &s.conn,
            &at(who),
            INTERFACE_VERSION,
            "list_places",
            "{}",
        ));
        assert!(m.contains("owner"), "{m}");
    }
    let m = denied(call(
        &s.conn,
        &at("stranger-principal"),
        INTERFACE_VERSION,
        "list_places",
        "{}",
    ));
    assert!(m.contains("access"), "{m}");
}

#[test]
fn drafts_and_unknown_tools_are_not_offered() {
    let s = sample();
    set_enabled(&s.conn, &at(OWNER), true).unwrap();
    for t in LEFT_OUT
        .iter()
        .chain(["approve_journal", "grant_access"].iter())
    {
        assert!(
            matches!(
                call(&s.conn, &at(OWNER), INTERFACE_VERSION, t, "{}"),
                Err(CoreError::Invalid(_))
            ),
            "{t}"
        );
    }
    let names: Vec<String> = tools()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"list_places".to_string()));
    assert!(names.contains(&"plan_move".to_string()));
    for n in &names {
        for word in [
            "approve", "pay", "post", "grant", "delete", "erase", "export", "transfer",
        ] {
            assert!(!n.contains(word), "{n} looks like a change");
        }
    }
}

#[test]
fn bad_input_a_wrong_version_and_the_daily_limit() {
    let s = sample();
    set_enabled(&s.conn, &at(OWNER), true).unwrap();
    assert!(matches!(
        call(&s.conn, &at(OWNER), INTERFACE_VERSION, "list_places", "[1]"),
        Err(CoreError::Invalid(_))
    ));
    assert!(matches!(
        call(
            &s.conn,
            &at(OWNER),
            INTERFACE_VERSION,
            "list_places",
            "not json"
        ),
        Err(CoreError::Invalid(_))
    ));
    match call(
        &s.conn,
        &at(OWNER),
        INTERFACE_VERSION + 1,
        "list_places",
        "{}",
    ) {
        Err(CoreError::Invalid(m)) => assert!(m.contains("out of step"), "{m}"),
        other => panic!("{other:?}"),
    }
    s.conn
        .execute(
            "INSERT INTO outside_assistant_usage (day, actor, calls) VALUES ('2026-12-13', ?1, ?2)",
            rusqlite::params![OWNER, DAILY_CALLS],
        )
        .unwrap();
    match call(&s.conn, &at(OWNER), INTERFACE_VERSION, "list_places", "{}") {
        Err(CoreError::Invalid(m)) => assert!(m.contains("daily limit"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_guide_lists_every_offered_tool_with_its_schema() {
    let doc = api_doc();
    for t in tools() {
        let n = t["name"].as_str().unwrap();
        assert!(doc.contains(&format!("### {n}")), "{n}");
    }
    for n in LEFT_OUT {
        assert!(!doc.contains(&format!("### {n}")), "{n}");
    }
    assert!(doc.contains("call_tool"));
}
