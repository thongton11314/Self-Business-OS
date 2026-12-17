use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, MANAGER, OWNER};
use crate::people::{JobInput, PersonInput};

const ANN: &str = "aaaaa-aaaaa";
const BOB: &str = "bbbbb-bbbbb";
const TZ: &str = "America/Chicago";

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

/// Wednesday Dec 16, 2026, 9 AM in Chicago.
fn now() -> u64 {
    localtime::local_ns("2026-12-16", 9 * 60, TZ).unwrap()
}

fn staff(s: &Sample, who: &str, name: &str) -> i64 {
    if who != MANAGER {
        give(
            &s.conn,
            MANAGER,
            who,
            Role::Staff,
            s.location_1,
            GrantMode::Operate,
        );
    }
    people::save_person(
        &s.conn,
        &at(crate::fixture::HR, now() - 30 * NS_PER_DAY),
        &PersonInput {
            id: None,
            display_name: name.into(),
            work_email: None,
            work_phone: None,
            principal: Some(who.into()),
            personal: None,
        },
        Some(&JobInput {
            id: None,
            person_id: 0,
            company_id: s.company_a,
            location_id: Some(s.location_1),
            job_title_id: None,
            manager_id: None,
            start_date: "2026-01-05".into(),
            end_date: None,
            pay_type: PayType::Hourly,
            remote: None,
        }),
    )
    .unwrap()
}

fn slot(s: &Sample, day: &str, start: u32, end: u32) -> AskInput {
    AskInput::Slot(SlotInput {
        place_id: s.location_1,
        day: day.into(),
        start_min: start * 60,
        end_min: end * 60,
        note: Some("I can stay late".into()),
    })
}

fn titles(s: &Sample, who: &str, now: u64) -> Vec<String> {
    tasks::inbox(&s.conn, &at(who, now))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

#[test]
fn staff_ask_a_manager_approves_and_the_shift_is_published() {
    let s = sample();
    let ann = staff(&s, ANN, "Ann");
    let a = at(ANN, now());
    let id = ask(&s.conn, &a, &slot(&s, "2026-12-26", 10, 18)).unwrap();
    // The manager has a task; the request shows who it waits on.
    assert!(titles(&s, MANAGER, now())
        .iter()
        .any(|t| t.contains("Ann asks for a shift on 2026-12-26, 10:00 AM to 6:00 PM")));
    // Needs you opens the Schedule's Requests panel for the approver.
    let task = tasks::inbox(&s.conn, &at(MANAGER, now()))
        .unwrap()
        .into_iter()
        .find(|t| t.title.contains("Ann asks for a shift"))
        .unwrap();
    assert_eq!(task.path().as_deref(), Some("/time?tab=schedule"));
    let mine_now = mine(&s.conn, &a).unwrap();
    assert_eq!(mine_now.len(), 1);
    assert_eq!(mine_now[0].status, Status::Pending);
    assert!(mine_now[0].waiting_on.contains(&"a manager".to_string()));
    assert!(mine_now[0].waiting_on.contains(&"the owner".to_string()));
    // The manager sees it with the person's week so far.
    let m = at(MANAGER, now() + NS_PER_HOUR);
    let list = to_approve(&s.conn, &m).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].week_min, 0);
    assert!(!list[0].clash);
    // Staff can't approve.
    assert!(decide(&s.conn, &at(ANN, now()), id, true, None).is_err());
    decide(&s.conn, &m, id, true, None).unwrap();
    let shifts = schedule::mine(&s.conn, &a).unwrap().shifts;
    assert_eq!(shifts.len(), 1);
    assert!(shifts[0].published);
    assert_eq!(shifts[0].person_id, ann);
    // Needs you compares timesheets with these published hours (#617).
    let week = |w: &str| tasks::scheduled_minutes(&s.conn, ann, s.location_1, w).unwrap();
    assert_eq!(week("2026-12-21"), 8 * 60);
    assert_eq!(week("2026-12-28"), 0);
    let check = |worked, scheduled, overtime| tasks::SheetCheck {
        worked_min: worked,
        scheduled_min: scheduled,
        overtime_min: overtime,
    };
    assert!(check(480, 480, 0).matches());
    assert!(check(495, 480, 0).matches());
    assert!(!check(496, 480, 0).matches());
    assert!(!check(480, 480, 30).matches());
    assert!(!check(0, 0, 0).matches());
    assert!(titles(&s, ANN, now() + NS_PER_HOUR)
        .iter()
        .any(|t| t.starts_with("You got the shift on 2026-12-26")));
    assert!(!titles(&s, MANAGER, now() + NS_PER_HOUR)
        .iter()
        .any(|t| t.contains("Ann asks for a shift")));
    assert!(to_approve(&s.conn, &m).unwrap().is_empty());
    // Answered once only.
    assert!(decide(&s.conn, &m, id, false, Some("no")).is_err());
}

#[test]
fn sending_back_needs_a_note_and_the_person_can_cancel() {
    let s = sample();
    staff(&s, ANN, "Ann");
    let a = at(ANN, now());
    let m = at(MANAGER, now());
    let one = ask(&s.conn, &a, &slot(&s, "2026-12-26", 10, 18)).unwrap();
    assert!(decide(&s.conn, &m, one, false, Some("  ")).is_err());
    decide(&s.conn, &m, one, false, Some("We're full that day")).unwrap();
    assert!(titles(&s, ANN, now())
        .iter()
        .any(|t| t.ends_with("was sent back: We're full that day")));
    let two = ask(&s.conn, &a, &slot(&s, "2026-12-27", 10, 18)).unwrap();
    // Not someone else's to cancel.
    let bob = staff(&s, BOB, "Bob");
    assert!(bob > 0);
    assert!(cancel(&s.conn, &at(BOB, now()), two).is_err());
    cancel(&s.conn, &a, two).unwrap();
    assert!(to_approve(&s.conn, &m).unwrap().is_empty());
    assert!(cancel(&s.conn, &a, two).is_err());
}

#[test]
fn asking_is_checked() {
    let s = sample();
    let ann = staff(&s, ANN, "Ann");
    let a = at(ANN, now());
    // Less than 24 hours ahead, too far ahead, past 16 hours.
    assert!(ask(&s.conn, &a, &slot(&s, "2026-12-16", 18, 22)).is_err());
    assert!(ask(&s.conn, &a, &slot(&s, "2027-06-01", 10, 18)).is_err());
    assert!(ask(&s.conn, &a, &slot(&s, "2026-12-26", 6, 23)).is_err());
    // Not at a place they work.
    let elsewhere = AskInput::Slot(SlotInput {
        place_id: s.location_2,
        day: "2026-12-26".into(),
        start_min: 600,
        end_min: 1080,
        note: None,
    });
    assert!(matches!(
        ask(&s.conn, &a, &elsewhere),
        Err(CoreError::Denied(_))
    ));
    // Someone not on the team list.
    assert!(ask(
        &s.conn,
        &at("nobody", now()),
        &slot(&s, "2026-12-26", 10, 18)
    )
    .is_err());
    // Not twice for the same time, not over a shift they have.
    ask(&s.conn, &a, &slot(&s, "2026-12-26", 10, 18)).unwrap();
    assert!(ask(&s.conn, &a, &slot(&s, "2026-12-26", 12, 20)).is_err());
    schedule::save(
        &s.conn,
        &at(MANAGER, now()),
        &ShiftInput {
            id: None,
            place_id: s.location_1,
            person_id: ann,
            day: "2026-12-28".into(),
            start_min: 540,
            end_min: 1020,
        },
    )
    .unwrap();
    assert!(ask(&s.conn, &a, &slot(&s, "2026-12-28", 12, 20)).is_err());
}

#[test]
fn nobody_approves_their_own_request() {
    let s = sample();
    // Tina manages Location 1 and also works there.
    const TINA: &str = "ccccc-ccccc";
    give(
        &s.conn,
        OWNER,
        TINA,
        Role::LocationManager,
        s.location_1,
        GrantMode::Operate,
    );
    let tina = staff(&s, TINA, "Tina");
    let id = ask(&s.conn, &at(TINA, now()), &slot(&s, "2026-12-26", 10, 18)).unwrap();
    assert!(to_approve(&s.conn, &at(TINA, now())).unwrap().is_empty());
    assert!(matches!(
        decide(&s.conn, &at(TINA, now()), id, true, None),
        Err(CoreError::Denied(_))
    ));
    // Tina isn't listed as someone it waits on.
    assert!(!mine(&s.conn, &at(TINA, now())).unwrap()[0]
        .waiting_on
        .contains(&"Tina".to_string()));
    decide(&s.conn, &at(OWNER, now()), id, true, None).unwrap();
    assert_eq!(get(&s.conn, id).unwrap().person_id, tina);
}

#[test]
fn open_shifts_go_to_one_person_and_the_rest_are_told() {
    let s = sample();
    staff(&s, ANN, "Ann");
    staff(&s, BOB, "Bob");
    let m = at(MANAGER, now());
    let input = SlotInput {
        place_id: s.location_1,
        day: "2026-12-23".into(),
        start_min: 12 * 60,
        end_min: 20 * 60,
        note: Some("Nail tech".into()),
    };
    // Staff can't post one; nor in the past.
    assert!(post_open(&s.conn, &at(ANN, now()), &input).is_err());
    let open = post_open(&s.conn, &m, &input).unwrap();
    let seen = open_for_me(&s.conn, &at(ANN, now())).unwrap();
    assert_eq!(seen.len(), 1);
    assert!(!seen[0].asked_by_me);
    let ask_open = AskInput::Open {
        open_shift_id: open,
        note: None,
    };
    let a = ask(&s.conn, &at(ANN, now()), &ask_open).unwrap();
    let b = ask(&s.conn, &at(BOB, now()), &ask_open).unwrap();
    let seen = open_for_me(&s.conn, &at(ANN, now())).unwrap();
    assert!(seen[0].asked_by_me);
    assert_eq!(seen[0].asked, 2);
    assert_eq!(open_at(&s.conn, &m, s.location_1).unwrap()[0].asked, 2);
    decide(&s.conn, &m, b, true, None).unwrap();
    assert_eq!(get(&s.conn, a).unwrap().status, Status::Filled);
    assert!(titles(&s, ANN, now())
        .iter()
        .any(|t| t.starts_with("Someone else got the open shift")));
    assert!(open_for_me(&s.conn, &at(ANN, now())).unwrap().is_empty());
    assert!(ask(&s.conn, &at(ANN, now()), &ask_open).is_err());
}

#[test]
fn taking_an_open_shift_down_closes_its_requests() {
    let s = sample();
    staff(&s, ANN, "Ann");
    let m = at(MANAGER, now());
    let open = post_open(
        &s.conn,
        &m,
        &SlotInput {
            place_id: s.location_1,
            day: "2026-12-23".into(),
            start_min: 600,
            end_min: 1080,
            note: None,
        },
    )
    .unwrap();
    let a = ask(
        &s.conn,
        &at(ANN, now()),
        &AskInput::Open {
            open_shift_id: open,
            note: None,
        },
    )
    .unwrap();
    assert!(remove_open(&s.conn, &at(ANN, now()), open).is_err());
    remove_open(&s.conn, &m, open).unwrap();
    assert_eq!(get(&s.conn, a).unwrap().status, Status::Filled);
    assert!(open_at(&s.conn, &m, s.location_1).unwrap().is_empty());
}

#[test]
fn the_person_reminds_at_most_every_12_hours() {
    let s = sample();
    staff(&s, ANN, "Ann");
    let id = ask(&s.conn, &at(ANN, now()), &slot(&s, "2026-12-26", 10, 18)).unwrap();
    let later = now() + 2 * NS_PER_HOUR;
    assert!(remind(&s.conn, &at(ANN, later), id).unwrap() >= 1);
    assert!(titles(&s, MANAGER, later)
        .iter()
        .any(|t| t.starts_with("Reminder from Ann")));
    let r = &mine(&s.conn, &at(ANN, later)).unwrap()[0];
    assert_eq!(r.remind_from_ns, Some(later + REMIND_EVERY_NS));
    // Not again within 12 hours, and nobody else can.
    assert!(remind(&s.conn, &at(ANN, later + 11 * NS_PER_HOUR), id).is_err());
    assert!(remind(&s.conn, &at(MANAGER, later + 13 * NS_PER_HOUR), id).is_err());
    assert!(remind(&s.conn, &at(ANN, later + 12 * NS_PER_HOUR), id).is_ok());
}

#[test]
fn the_hourly_run_reminds_tells_the_owner_and_expires() {
    let s = sample();
    staff(&s, ANN, "Ann");
    // Asked Wednesday 9 AM for the next Tuesday.
    let id = ask(&s.conn, &at(ANN, now()), &slot(&s, "2026-12-22", 10, 18)).unwrap();
    assert_eq!(tick(&s.conn, now() + NS_PER_HOUR).unwrap(), Tick::default());
    // After 24 hours: one reminder, once.
    let t = tick(&s.conn, now() + 25 * NS_PER_HOUR).unwrap();
    assert_eq!(t.reminded, 1);
    assert_eq!(t.owner_told, 0);
    assert_eq!(tick(&s.conn, now() + 26 * NS_PER_HOUR).unwrap().reminded, 0);
    // Friday is 2 business days later: the owner gets a task, once.
    let friday = localtime::local_ns("2026-12-18", 10 * 60, TZ).unwrap();
    assert_eq!(tick(&s.conn, friday).unwrap().owner_told, 1);
    assert!(titles(&s, OWNER, friday)
        .iter()
        .any(|t| t.contains("has waited 2 business days")));
    assert_eq!(tick(&s.conn, friday + NS_PER_HOUR).unwrap().owner_told, 0);
    // 24 hours before the shift it expires and Ann is told.
    let monday = localtime::local_ns("2026-12-21", 11 * 60, TZ).unwrap();
    assert_eq!(tick(&s.conn, monday).unwrap().expired, 1);
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Expired);
    assert!(titles(&s, ANN, monday)
        .iter()
        .any(|t| t.starts_with("Nobody answered your request")));
    assert!(to_approve(&s.conn, &at(MANAGER, monday))
        .unwrap()
        .is_empty());
}

#[test]
fn approving_over_a_new_clash_is_refused() {
    let s = sample();
    let ann = staff(&s, ANN, "Ann");
    let m = at(MANAGER, now());
    let id = ask(&s.conn, &at(ANN, now()), &slot(&s, "2026-12-26", 10, 18)).unwrap();
    schedule::save(
        &s.conn,
        &m,
        &ShiftInput {
            id: None,
            place_id: s.location_1,
            person_id: ann,
            day: "2026-12-26".into(),
            start_min: 9 * 60,
            end_min: 13 * 60,
        },
    )
    .unwrap();
    assert!(to_approve(&s.conn, &m).unwrap()[0].clash);
    assert!(decide(&s.conn, &m, id, true, None).is_err());
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Pending);
}
