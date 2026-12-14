use super::*;
use crate::fixture::*;
use crate::integrations;
use crate::ledger::{approve_journal, create_journal, JournalInput, LineInput};
use crate::period::{self, CheckInput, CheckState};

const NOV: u32 = 202611;

fn acct(s: &Sample, code: &str) -> i64 {
    s.conn
        .query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
            (s.company_a, code),
            |r| r.get(0),
        )
        .unwrap()
}

fn post(s: &Sample, date: &str, dr: &str, cr: &str, cents: i64) {
    let line = |code: &str, d: i64, c: i64| LineInput {
        account_id: acct(s, code),
        unit_id: s.location_1,
        debit_cents: d,
        credit_cents: c,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    };
    let id = create_journal(
        &s.conn,
        &ctx(ACCOUNTANT),
        &JournalInput {
            legal_entity_id: s.company_a,
            entry_date: date.into(),
            memo: String::new(),
            lines: vec![line(dr, cents, 0), line(cr, 0, cents)],
            submit: true,
        },
    )
    .unwrap();
    approve_journal(&s.conn, &ctx(OWNER), id, "").unwrap();
}

fn close(s: &Sample, p: u32) {
    for c in period::checklist(&s.conn, &ctx(ACCOUNTANT), s.company_a, p).unwrap() {
        period::set_check(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            p,
            &CheckInput {
                unit_id: c.unit_id,
                item: c.item,
                state: Some(CheckState::Done),
                note: String::new(),
            },
        )
        .unwrap();
    }
    period::soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, p).unwrap();
    period::hard_close(&s.conn, &ctx(OWNER), s.company_a, p).unwrap();
}

/// November signed off, with sales and rent.
fn signed_off() -> (Sample, i64) {
    let s = sample();
    post(&s, "2026-11-05", "1000", "4000", 50_000);
    close(&s, NOV);
    let v = report_versions::list(&s.conn, &ctx(OWNER), s.company_a).unwrap()[0].id;
    (s, v)
}

fn ask_ready(s: &Sample) {
    integrations::connect(
        &s.conn,
        &ctx(OWNER),
        assistant::SERVICE,
        "sk-ant-test-0000",
        None,
    )
    .unwrap();
    let mut st = assistant::settings(&s.conn).unwrap();
    st.monthly_cap_cents = 5_000;
    assistant::set_settings(&s.conn, &ctx(OWNER), &st).unwrap();
}

#[test]
fn the_facts_are_figures_without_names() {
    let (s, v) = signed_off();
    let version = report_versions::get(&s.conn, &ctx(OWNER), v).unwrap();
    let f = facts(&version, None);
    assert!(f.starts_with("Month: November 2026"), "{f}");
    assert!(f.contains("Sales (revenue): $500.00."), "{f}");
    assert!(f.contains("Profit (net income): $500.00."), "{f}");
    assert!(!f.contains("Company A"), "the company's name stays home");
    assert!(!f.contains("month before"));
    let body = String::from_utf8(request_body("claude-x", &f)).unwrap();
    assert!(!body.contains("tools"));
    assert!(body.contains("## What to watch"));
}

#[test]
fn written_once_for_book_readers_within_the_limit() {
    let (s, v) = signed_off();
    // No key yet: a plain note, nothing written or held.
    assert_eq!(next_to_write(&s.conn, &ctx(OWNER)).unwrap(), Some(v));
    match start(&s.conn, &ctx(OWNER), v).unwrap() {
        Start::Paused(why) => assert!(why.contains("Integrations"), "{why}"),
        _ => panic!("expected a note"),
    }
    ask_ready(&s);
    // Staff don't read the books: nothing to write, and they can't start one.
    assert_eq!(next_to_write(&s.conn, &ctx(STAFF)).unwrap(), None);
    assert!(start(&s.conn, &ctx(STAFF), v).is_err());

    let Start::Write { begin, .. } = start(&s.conn, &ctx(OWNER), v).unwrap() else {
        panic!("expected a write");
    };
    if let Begin::Ready { slot, .. } = begin {
        assistant::finish_question(slot);
    }
    // While it's being written, nobody starts it again.
    assert!(matches!(
        start(&s.conn, &ctx(ACCOUNTANT), v).unwrap(),
        Start::Done
    ));
    assert_eq!(next_to_write(&s.conn, &ctx(OWNER)).unwrap(), None);
    finish(
        &s.conn,
        &ctx(OWNER),
        v,
        "## Sales\nSales were $500.\u{7}",
        "claude-x",
    )
    .unwrap();
    assert!(matches!(
        start(&s.conn, &ctx(OWNER), v).unwrap(),
        Start::Done
    ));

    let seen = latest(&s.conn, &ctx(CPA)).unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].body, "## Sales\nSales were $500.");
    assert_eq!(seen[0].period, NOV);
    assert!(latest(&s.conn, &ctx(STAFF)).unwrap().is_empty());
    assert!(latest(&s.conn, &ctx(MANAGER)).unwrap().is_empty());

    let events = audit::count(&s.conn).unwrap();
    let pdf = pdf(&s.conn, &ctx(OWNER), seen[0].id).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert!(String::from_utf8_lossy(&pdf).contains("November 2026 in review"));
    assert_eq!(audit::count(&s.conn).unwrap(), events + 1);
    assert!(super::pdf(&s.conn, &ctx(STAFF), seen[0].id).is_err());
}

#[test]
fn a_failed_write_can_be_tried_again_later() {
    let (s, v) = signed_off();
    ask_ready(&s);
    assert!(matches!(
        start(&s.conn, &ctx(OWNER), v).unwrap(),
        Start::Write { .. }
    ));
    fail(&s.conn, v).unwrap();
    assert!(matches!(
        start(&s.conn, &ctx(OWNER), v).unwrap(),
        Start::Done
    ));
    let later = Ctx {
        actor: OWNER.into(),
        now_ns: NOW + STALE_WRITE_NS + 1,
    };
    assert_eq!(next_to_write(&s.conn, &later).unwrap(), Some(v));
}

#[test]
fn text_is_wrapped_for_the_page() {
    let w = wrap("one two three four\n\nfive", 9);
    assert_eq!(w, ["one two", "three", "four", "", "five"]);
    assert_eq!(clean_body("  a\u{0}b\nc  "), "ab\nc");
}
