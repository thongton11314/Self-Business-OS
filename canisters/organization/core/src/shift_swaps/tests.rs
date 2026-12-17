use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, MANAGER, OWNER};
use crate::people::{JobInput, PersonInput};
use crate::schedule::ShiftInput;

const HANNAH: &str = "aaaaa-aaaaa";
const LILY: &str = "bbbbb-bbbbb";
const TINA: &str = "ccccc-ccccc";
const SAM: &str = "ddddd-ddddd";
const TZ: &str = "America/Chicago";
const NS_PER_HOUR: u64 = 60 * NS_PER_MIN;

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
    give(
        &s.conn,
        MANAGER,
        who,
        Role::Staff,
        s.location_1,
        GrantMode::Operate,
    );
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

/// A published shift.
fn shift(s: &Sample, person: i64, day: &str, start: u32, end: u32) -> i64 {
    let m = at(MANAGER, now());
    let id = schedule::save(
        &s.conn,
        &m,
        &ShiftInput {
            id: None,
            place_id: s.location_1,
            person_id: person,
            day: day.into(),
            start_min: start * 60,
            end_min: end * 60,
        },
    )
    .unwrap();
    schedule::publish(&s.conn, &m, s.location_1, day).unwrap();
    id
}

fn person_of(s: &Sample, shift: i64) -> i64 {
    schedule::get(&s.conn, shift).unwrap().person_id
}

fn titles(s: &Sample, who: &str, now: u64) -> Vec<String> {
    tasks::inbox(&s.conn, &at(who, now))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

fn give_to(shift_id: i64, person_id: i64) -> Input {
    Input {
        shift_id,
        offer: Offer::GiveTo { person_id },
        note: Some("Family thing".into()),
    }
}

#[test]
fn a_give_away_waits_on_the_coworker_then_the_approvers_then_moves() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(wed, lily)).unwrap();
    // Lily is asked first; nothing waits on the approvers yet.
    let task = tasks::inbox(&s.conn, &at(LILY, now()))
        .unwrap()
        .into_iter()
        .find(|t| {
            t.title
                .contains("Hannah asks you to take their shift on 2026-12-23")
        })
        .unwrap();
    assert_eq!(task.path().as_deref(), Some("/time?tab=shifts"));
    assert!(to_approve(&s.conn, &at(MANAGER, now())).unwrap().is_empty());
    assert_eq!(mine(&s.conn, &at(LILY, now())).unwrap().to_answer.len(), 1);
    // Only Lily answers.
    assert!(answer(&s.conn, &at(HANNAH, now()), id, true).is_err());
    assert_eq!(
        answer(&s.conn, &at(LILY, now()), id, true).unwrap(),
        Outcome::Done
    );
    assert!(titles(&s, MANAGER, now())
        .iter()
        .any(|t| t.contains("Hannah gives Lily the shift on 2026-12-23")
            && t.contains("Lily said yes")));
    let mine_now = mine(&s.conn, &at(HANNAH, now())).unwrap();
    assert_eq!(mine_now.asked[0].status, Status::Pending);
    assert!(mine_now.asked[0]
        .waiting_on
        .contains(&"the owner".to_string()));
    let list = to_approve(&s.conn, &at(MANAGER, now())).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].sides.len(), 1);
    assert_eq!(list[0].sides[0].week_min, 8 * 60);
    assert_eq!(list[0].sides[0].overtime_min, 0);
    // Staff can't approve.
    assert!(decide(&s.conn, &at(LILY, now()), id, &Decision::Approve).is_err());
    decide(&s.conn, &at(MANAGER, now()), id, &Decision::Approve).unwrap();
    assert_eq!(person_of(&s, wed), lily);
    assert!(schedule::get(&s.conn, wed).unwrap().published);
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Approved);
    assert!(titles(&s, HANNAH, now())
        .iter()
        .any(|t| t.starts_with("Approved: Hannah gives Lily")));
    assert!(titles(&s, LILY, now())
        .iter()
        .any(|t| t.starts_with("Approved: Hannah gives Lily")));
}

#[test]
fn the_approver_sees_overtime_in_hours() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    for day in [
        "2026-12-21",
        "2026-12-22",
        "2026-12-24",
        "2026-12-25",
        "2026-12-26",
    ] {
        shift(&s, lily, day, 9, 17);
    }
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(wed, lily)).unwrap();
    answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    let side = &to_approve(&s.conn, &at(MANAGER, now())).unwrap()[0].sides[0];
    assert_eq!(side.name, "Lily");
    assert_eq!(side.week_min, 48 * 60);
    assert_eq!(side.overtime_min, 8 * 60);
    // A warning only: approving anyway works.
    decide(&s.conn, &at(MANAGER, now()), id, &Decision::Approve).unwrap();
    assert_eq!(person_of(&s, wed), lily);
}

#[test]
fn a_decline_tells_the_person_and_nothing_waits_on_approvers() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let sam = staff(&s, SAM, "Sam");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(wed, lily)).unwrap();
    answer(&s.conn, &at(LILY, now()), id, false).unwrap();
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Declined);
    assert!(titles(&s, HANNAH, now())
        .iter()
        .any(|t| t.contains("Lily can't take your shift") && t.contains("pick someone else")));
    assert!(to_approve(&s.conn, &at(MANAGER, now())).unwrap().is_empty());
    assert!(titles(&s, MANAGER, now()).is_empty());
    // Hannah picks Sam instead.
    ask(&s.conn, &at(HANNAH, now()), &give_to(wed, sam)).unwrap();
}

#[test]
fn a_swap_moves_both_shifts_in_one_step() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let mine_wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let her_thu = shift(&s, lily, "2026-12-24", 9, 17);
    // Hannah sees Lily and her shift that week.
    let opts = options(&s.conn, &at(HANNAH, now()), mine_wed).unwrap();
    let l = opts.iter().find(|c| c.person_id == lily).unwrap();
    assert_eq!(l.shifts.len(), 1);
    assert_eq!(l.shifts[0].shift_id, her_thu);
    let id = ask(
        &s.conn,
        &at(HANNAH, now()),
        &Input {
            shift_id: mine_wed,
            offer: Offer::Swap {
                their_shift_id: her_thu,
            },
            note: None,
        },
    )
    .unwrap();
    assert!(titles(&s, LILY, now())
        .iter()
        .any(|t| t.contains("asks to swap their shift on 2026-12-23")));
    answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    let list = to_approve(&s.conn, &at(MANAGER, now())).unwrap();
    // Both sides: same week, so each stays at 8 hours.
    assert_eq!(list[0].sides.len(), 2);
    assert!(list[0].sides.iter().all(|x| x.week_min == 8 * 60));
    decide(&s.conn, &at(MANAGER, now()), id, &Decision::Approve).unwrap();
    assert_eq!(person_of(&s, mine_wed), lily);
    assert_eq!(person_of(&s, her_thu), hannah);
}

#[test]
fn a_failed_approval_leaves_both_shifts_alone() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let mine_wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let her_thu = shift(&s, lily, "2026-12-24", 9, 17);
    let id = ask(
        &s.conn,
        &at(HANNAH, now()),
        &Input {
            shift_id: mine_wed,
            offer: Offer::Swap {
                their_shift_id: her_thu,
            },
            note: None,
        },
    )
    .unwrap();
    answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    // Hannah gets another shift on Thursday that clashes with Lily's.
    shift(&s, hannah, "2026-12-24", 12, 20);
    let before = (person_of(&s, mine_wed), person_of(&s, her_thu));
    // The canister runs each call in one transaction; here the refusal comes
    // before any write.
    assert!(decide(&s.conn, &at(MANAGER, now()), id, &Decision::Approve).is_err());
    assert_eq!((person_of(&s, mine_wed), person_of(&s, her_thu)), before);
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Pending);
}

#[test]
fn a_changed_shift_closes_the_swap_as_out_of_date() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(wed, lily)).unwrap();
    answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    // The manager moves the shift an hour later.
    let m = at(MANAGER, now());
    schedule::save(
        &s.conn,
        &m,
        &ShiftInput {
            id: Some(wed),
            place_id: s.location_1,
            person_id: hannah,
            day: "2026-12-23".into(),
            start_min: 10 * 60,
            end_min: 18 * 60,
        },
    )
    .unwrap();
    assert_eq!(
        decide(&s.conn, &m, id, &Decision::Approve).unwrap(),
        Outcome::OutOfDate
    );
    assert_eq!(get(&s.conn, id).unwrap().status, Status::OutOfDate);
    assert_eq!(person_of(&s, wed), hannah);
    assert!(titles(&s, HANNAH, now())
        .iter()
        .any(|t| t.contains("out of date")));
    // A removed shift too, when the coworker answers.
    let thu = shift(&s, hannah, "2026-12-24", 9, 17);
    let id2 = ask(&s.conn, &at(HANNAH, now()), &give_to(thu, lily)).unwrap();
    schedule::remove(&s.conn, &m, thu).unwrap();
    assert_eq!(
        answer(&s.conn, &at(LILY, now()), id2, true).unwrap(),
        Outcome::OutOfDate
    );
}

#[test]
fn nobody_approves_a_swap_they_are_in() {
    let s = sample();
    give(
        &s.conn,
        OWNER,
        TINA,
        Role::LocationManager,
        s.location_1,
        GrantMode::Operate,
    );
    let hannah = staff(&s, HANNAH, "Hannah");
    let tina = staff(&s, TINA, "Tina");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(wed, tina)).unwrap();
    answer(&s.conn, &at(TINA, now()), id, true).unwrap();
    assert!(to_approve(&s.conn, &at(TINA, now())).unwrap().is_empty());
    assert!(matches!(
        decide(&s.conn, &at(TINA, now()), id, &Decision::Approve),
        Err(CoreError::Denied(_))
    ));
    assert!(!mine(&s.conn, &at(HANNAH, now())).unwrap().asked[0]
        .waiting_on
        .contains(&"Tina".to_string()));
    decide(&s.conn, &at(OWNER, now()), id, &Decision::Approve).unwrap();
    assert_eq!(person_of(&s, wed), tina);
}

#[test]
fn asking_is_checked() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let h = at(HANNAH, now());
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let lily_wed = shift(&s, lily, "2026-12-23", 12, 20);
    // Not your shift.
    assert!(ask(&s.conn, &h, &give_to(lily_wed, hannah)).is_err());
    // Lily already works then.
    assert!(ask(&s.conn, &h, &give_to(wed, lily)).is_err());
    // Not to yourself.
    assert!(ask(&s.conn, &h, &give_to(wed, hannah)).is_err());
    // Within 24 hours.
    let thu = shift(&s, hannah, "2026-12-17", 6, 14);
    assert!(ask(
        &s.conn,
        &h,
        &Input {
            shift_id: thu,
            offer: Offer::Anyone,
            note: None
        }
    )
    .is_err());
    // One swap per shift at a time.
    ask(
        &s.conn,
        &h,
        &Input {
            shift_id: wed,
            offer: Offer::Anyone,
            note: None,
        },
    )
    .unwrap();
    assert!(ask(
        &s.conn,
        &h,
        &Input {
            shift_id: wed,
            offer: Offer::Anyone,
            note: None
        }
    )
    .is_err());
}

#[test]
fn giving_to_anyone_posts_an_open_shift_and_the_taker_gets_it() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(
        &s.conn,
        &at(HANNAH, now()),
        &Input {
            shift_id: wed,
            offer: Offer::Anyone,
            note: None,
        },
    )
    .unwrap();
    let w = get(&s.conn, id).unwrap();
    assert_eq!(w.status, Status::Offered);
    let open = w.open_shift_id.unwrap();
    // Lily sees it and asks; the manager approves as a shift request.
    let offered = sr::open_for_me(&s.conn, &at(LILY, now())).unwrap();
    assert!(offered.iter().any(|o| o.id == open));
    let req = sr::ask(
        &s.conn,
        &at(LILY, now()),
        &sr::AskInput::Open {
            open_shift_id: open,
            note: None,
        },
    )
    .unwrap();
    sr::decide(&s.conn, &at(MANAGER, now()), req, true, None).unwrap();
    // Hannah's shift is gone, Lily has one at that time, Hannah is told.
    assert!(schedule::get(&s.conn, wed).is_err());
    let lily_shifts = schedule::mine(&s.conn, &at(LILY, now())).unwrap().shifts;
    assert_eq!(lily_shifts.len(), 1);
    assert_eq!(lily_shifts[0].person_id, lily);
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Approved);
    assert!(titles(&s, HANNAH, now())
        .iter()
        .any(|t| t.contains("Lily takes your shift")));
}

#[test]
fn an_offer_nobody_takes_stays_with_the_person() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(
        &s.conn,
        &at(HANNAH, now()),
        &Input {
            shift_id: wed,
            offer: Offer::Anyone,
            note: None,
        },
    )
    .unwrap();
    assert_eq!(tick(&s.conn, now() + NS_PER_HOUR).unwrap(), Tick::default());
    let tuesday = localtime::local_ns("2026-12-22", 10 * 60, TZ).unwrap();
    assert_eq!(tick(&s.conn, tuesday).unwrap().expired, 1);
    assert_eq!(get(&s.conn, id).unwrap().status, Status::Expired);
    assert_eq!(person_of(&s, wed), hannah);
    assert!(titles(&s, HANNAH, tuesday)
        .iter()
        .any(|t| t.contains("Nobody took your shift") && t.contains("stays with you")));
    let open = get(&s.conn, id).unwrap().open_shift_id.unwrap();
    assert!(!sr::open_for_me(&s.conn, &at(HANNAH, now()))
        .unwrap()
        .iter()
        .any(|o| o.id == open));
}

#[test]
fn offer_to_someone_else_and_remind() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let wed = shift(&s, hannah, "2026-12-23", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(wed, lily)).unwrap();
    // No reminding before Lily says yes.
    assert!(remind(&s.conn, &at(HANNAH, now()), id).is_err());
    answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    assert!(remind(&s.conn, &at(HANNAH, now()), id).unwrap() >= 1);
    assert!(remind(&s.conn, &at(HANNAH, now() + NS_PER_HOUR), id).is_err());
    // Sending back needs a note.
    assert!(decide(
        &s.conn,
        &at(MANAGER, now()),
        id,
        &Decision::SendBack(" ".into())
    )
    .is_err());
    decide(&s.conn, &at(MANAGER, now()), id, &Decision::OfferToOthers).unwrap();
    let w = get(&s.conn, id).unwrap();
    assert_eq!(w.status, Status::Offered);
    assert!(w.open_shift_id.is_some());
    assert_eq!(person_of(&s, wed), hannah);
    // Hannah can take it back; the open shift comes down.
    cancel(&s.conn, &at(HANNAH, now()), id).unwrap();
    assert!(sr::open_at(&s.conn, &at(MANAGER, now()), s.location_1)
        .unwrap()
        .is_empty());
}

#[test]
fn the_hourly_run_reminds_and_tells_the_owner() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let sat = shift(&s, hannah, "2026-12-26", 9, 17);
    let id = ask(&s.conn, &at(HANNAH, now()), &give_to(sat, lily)).unwrap();
    answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    assert_eq!(tick(&s.conn, now() + 25 * NS_PER_HOUR).unwrap().reminded, 1);
    assert_eq!(tick(&s.conn, now() + 26 * NS_PER_HOUR).unwrap().reminded, 0);
    let friday = localtime::local_ns("2026-12-18", 10 * 60, TZ).unwrap();
    assert_eq!(tick(&s.conn, friday).unwrap().owner_told, 1);
    assert!(titles(&s, OWNER, friday)
        .iter()
        .any(|t| t.contains("A swap has waited 2 business days")));
}
