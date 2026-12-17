use super::*;
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::hiring::{approve, local_midnight_ns, record_last_day, request_hire, HireInput};
use crate::invitations;
use crate::joining::{progress, Kind as JKind, State, WaitsOn};

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const NEWBIE: &str = "newbie-principal";
const HOUR: u64 = 3_600_000_000_000;

/// 2026-12-13, noon in Chicago.
fn now() -> u64 {
    local_midnight_ns("2026-12-13", "America/Chicago").unwrap() + 12 * HOUR
}

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

/// An approved, signed-in hire at location 1 starting on `start`.
fn hired(s: &Sample, start: &str) -> i64 {
    let input = HireInput {
        company_id: s.company_a,
        location_id: Some(s.location_1),
        person_id: None,
        display_name: "Anh Le".into(),
        email: None,
        job_title_id: None,
        role: crate::access::Role::Staff,
        pay_type: crate::catalogs::PayType::Hourly,
        pay_cents: 1_800,
        start_date: start.into(),
    };
    let id = request_hire(&s.conn, &at(MANAGER, now()), &input).unwrap();
    let ok = approve(&s.conn, &at(OWNER, now()), id, ORIGIN, [7; 32]).unwrap();
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(NEWBIE, now()), &code).unwrap();
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    ok.person_id
}

fn item(s: &Sample, kind: &str, label: &str, last4: Option<&str>) -> i64 {
    save_item(
        &s.conn,
        &at(MANAGER, now()),
        &ItemInput {
            id: None,
            place_id: s.location_1,
            kind: kind.into(),
            label: label.into(),
            value_cents: Some(2_500),
            serial: None,
            card_last4: last4.map(str::to_string),
        },
    )
    .unwrap()
}

fn audited(s: &Sample, action: &str) -> i64 {
    s.conn
        .query_row(
            "SELECT COUNT(*) FROM audit_event WHERE action = ?1",
            [action],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn an_item_handed_out_shows_on_the_person_the_place_and_their_phone() {
    let s = sample();
    let anh = hired(&s, "2026-12-13");
    let key = item(&s, "key", "Front door key", None);
    let card = item(&s, "card", "Supplies card", Some("4821"));
    let h = give(&s.conn, &at(MANAGER, now()), key, anh).unwrap();
    give(&s.conn, &at(MANAGER, now()), card, anh).unwrap();
    assert_eq!(audited(&s, "holding.give"), 2);

    let hers = of_person(&s.conn, &at(HR, now()), anh).unwrap();
    assert_eq!(hers.len(), 2);
    let k = hers.iter().find(|x| x.id == h).unwrap();
    assert_eq!(
        (
            k.label.as_str(),
            k.kind.as_str(),
            k.status.as_str(),
            k.given_by.as_str()
        ),
        ("Front door key", "key", "held", MANAGER)
    );
    assert_eq!(k.given_on, "2026-12-13");

    // Every item at the place, with who holds it.
    let place = at_place(&s.conn, &at(MANAGER, now()), s.location_1, false).unwrap();
    assert_eq!(place.len(), 2);
    assert!(place
        .iter()
        .all(|i| i.holding.as_ref().is_some_and(|h| h.person == "Anh Le")));
    // The company sees its locations' items too.
    assert_eq!(
        at_place(&s.conn, &at(HR, now()), s.company_a, false)
            .unwrap()
            .len(),
        2
    );

    // Anh sees her own on Me, and confirms she has the key.
    assert_eq!(mine(&s.conn, &at(NEWBIE, now())).unwrap().len(), 2);
    assert!(confirm(&s.conn, &at(MANAGER, now()), h).is_err());
    confirm(&s.conn, &at(NEWBIE, now()), h).unwrap();
    assert!(load(&s.conn, h).unwrap().confirmed_at_ns.is_some());
    // Staff see nobody else's.
    assert!(of_person(&s.conn, &at(STAFF, now()), anh).is_err());
    assert!(mine(&s.conn, &at(STAFF, now())).unwrap().is_empty());
}

#[test]
fn items_are_checked() {
    let s = sample();
    let anh = hired(&s, "2026-12-13");
    let input = |kind: &str, last4: Option<&str>| ItemInput {
        id: None,
        place_id: s.location_1,
        kind: kind.into(),
        label: "Thing".into(),
        value_cents: None,
        serial: None,
        card_last4: last4.map(str::to_string),
    };
    let ctx = at(MANAGER, now());
    // Never more than the last 4 digits, and only on a card.
    assert!(save_item(&s.conn, &ctx, &input("card", Some("41111"))).is_err());
    assert!(save_item(&s.conn, &ctx, &input("card", Some("41a1"))).is_err());
    assert!(save_item(&s.conn, &ctx, &input("key", Some("4111"))).is_err());
    assert!(save_item(&s.conn, &ctx, &input("boat", None)).is_err());
    // Staff can't add items.
    assert!(save_item(&s.conn, &at(STAFF, now()), &input("key", None)).is_err());
    let key = save_item(&s.conn, &ctx, &input("key", None)).unwrap();
    give(&s.conn, &ctx, key, anh).unwrap();
    // One holder at a time.
    assert!(give(&s.conn, &ctx, key, anh).is_err());
    // Not returned needs a note.
    let h = list_of(&s.conn, anh).unwrap()[0].id;
    assert!(close(&s.conn, &ctx, h, Outcome::NotReturned, None).is_err());
    close(
        &s.conn,
        &ctx,
        h,
        Outcome::NotReturned,
        Some("Kept it after the move"),
    )
    .unwrap();
    assert!(close(&s.conn, &ctx, h, Outcome::Returned, None).is_err());
    let place = at_place(&s.conn, &ctx, s.location_1, false).unwrap();
    assert_eq!(place[0].last_outcome.as_deref(), Some("not_returned"));
    assert_eq!(place[0].last_holder.as_deref(), Some("Anh Le"));
}

#[test]
fn someone_not_started_gets_it_on_their_start_date() {
    let s = sample();
    let mai = hired(&s, "2026-12-21");
    let key = item(&s, "key", "Back door key", None);
    let h = give(&s.conn, &at(MANAGER, now()), key, mai).unwrap();
    assert_eq!(load(&s.conn, h).unwrap().given_on, "2026-12-21");
    // The joining page counts it.
    let p = progress(&s.conn, &at(HR, now()), None).unwrap();
    let j = p.iter().find(|p| p.kind == JKind::Joining).unwrap();
    let step = j.steps.iter().find(|x| x.key == "items_handed").unwrap();
    assert_eq!((step.state, step.count), (State::Done, 1));
}

#[test]
fn a_last_day_turns_each_held_item_into_a_hand_back_row() {
    let s = sample();
    let anh = hired(&s, "2026-12-13");
    let mut ids = Vec::new();
    for (kind, label, last4) in [
        ("key", "Front door key", None),
        ("card", "Supplies card", Some("4821")),
        ("equipment", "Tablet", None),
        ("uniform", "Apron", None),
        ("cash_drawer", "Drawer 1", None),
    ] {
        let i = item(&s, kind, label, last4);
        ids.push(give(&s.conn, &at(MANAGER, now()), i, anh).unwrap());
    }
    record_last_day(
        &s.conn,
        &at(MANAGER, now()),
        anh,
        "2026-12-18",
        "Moving away",
    )
    .unwrap();

    let rows = |when: u64| {
        progress(&s.conn, &at(HR, when), None)
            .unwrap()
            .into_iter()
            .find(|p| p.kind == JKind::Leaving)
            .unwrap()
            .steps
            .into_iter()
            .filter(|x| x.key == "hand_back")
            .collect::<Vec<_>>()
    };
    let r = rows(now());
    assert_eq!(r.len(), 5);
    assert!(r.iter().all(|x| x.waits_on == WaitsOn::Manager
        && x.due_date.as_deref() == Some("2026-12-18")
        && x.state != State::Done));

    let ctx = at(MANAGER, now());
    close(&s.conn, &ctx, ids[0], Outcome::Returned, None).unwrap();
    close(
        &s.conn,
        &ctx,
        ids[1],
        Outcome::WrittenOff,
        Some("Lost, card cancelled"),
    )
    .unwrap();
    close(&s.conn, &ctx, ids[3], Outcome::WrittenOff, Some("Worn out")).unwrap();
    assert_eq!(audited(&s, "holding.return"), 1);
    assert_eq!(audited(&s, "holding.write_off"), 2);
    // A written-off card reaches the owner; a uniform doesn't.
    let owner_tasks: Vec<String> = s
        .conn
        .prepare("SELECT title FROM task WHERE assignee = ?1 AND record LIKE 'holding:%'")
        .unwrap()
        .query_map([OWNER], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        owner_tasks,
        vec!["Written off: Supplies card (Anh Le)".to_string()]
    );

    let r = rows(now());
    assert_eq!(r.len(), 5, "closed rows stay on the leaving page");
    let done: Vec<_> = r.iter().filter(|x| x.state == State::Done).collect();
    assert_eq!(done.len(), 3);
    assert!(done
        .iter()
        .any(|x| x.outcome.as_deref() == Some("written_off")));
    // Her Holds list updates; written-off items leave the place's list.
    let hers = of_person(&s.conn, &at(HR, now()), anh).unwrap();
    assert_eq!(hers.iter().filter(|h| h.status == "held").count(), 2);
    assert_eq!(
        at_place(&s.conn, &ctx, s.location_1, false).unwrap().len(),
        3
    );
    assert_eq!(
        at_place(&s.conn, &ctx, s.location_1, true).unwrap().len(),
        5
    );

    // After the last day, what's still held is late.
    let after = local_midnight_ns("2026-12-19", "America/Chicago").unwrap() + HOUR;
    let r = rows(after);
    assert_eq!(r.iter().filter(|x| x.state == State::Late).count(), 2);
}
