use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::availability::{self, Day};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, MANAGER, OWNER};
use crate::people::{self, JobInput, PersonInput};
use crate::shift_requests::{self as sr, AskInput, SlotInput};
use crate::shift_swaps::{self, Offer};

const HANNAH: &str = "aaaaa-aaaaa";
const LILY: &str = "bbbbb-bbbbb";
const TZ: &str = "America/Chicago";
const NS_PER_DAY: u64 = 24 * NS_PER_HOUR;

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

fn titles(s: &Sample, who: &str, t: u64) -> Vec<String> {
    tasks::inbox(&s.conn, &at(who, t))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

/// Tue, Thu and Sat 10 to 6 with a 30 minute break.
fn tts(s: &Sample, person: Option<i64>, week_of: &str, until: Option<&str>) -> AddInput {
    AddInput {
        place_id: s.location_1,
        person_id: person,
        week_of: week_of.into(),
        weekdays: vec![1, 3, 5],
        start_min: 10 * 60,
        end_min: 18 * 60,
        break_min: 30,
        until: until.map(Into::into),
        note: Some("Open the register".into()),
    }
}

fn one(s: &Sample, person: i64, day: &str, start: u32, end: u32) -> i64 {
    schedule::save(
        &s.conn,
        &at(MANAGER, now()),
        &ShiftInput {
            id: None,
            place_id: s.location_1,
            person_id: person,
            day: day.into(),
            start_min: start * 60,
            end_min: end * 60,
        },
    )
    .unwrap()
}

#[test]
fn a_repeat_until_a_date_adds_every_week_and_a_clash_refuses_all() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let m = at(MANAGER, now());
    let input = tts(&s, Some(hannah), "2026-12-28", Some("2027-01-31"));
    let c = check(&s.conn, &m, &input).unwrap();
    assert_eq!(c.days.len(), 15);
    assert_eq!(c.weeks, 5);
    assert_eq!(c.days[0], "2026-12-29");
    assert_eq!(c.days[14], "2027-01-30");
    // A shift already on Thu Jan 7 refuses the batch, naming the day.
    let jan7 = one(&s, hannah, "2027-01-07", 12, 16);
    let err = add(&s.conn, &m, &input, false).unwrap_err();
    assert!(format!("{err:?}").contains("2027-01-07"), "{err:?}");
    let count = |s: &Sample| -> i64 {
        s.conn
            .query_row(
                "SELECT count(*) FROM shift WHERE person_id = ?1",
                [hannah],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(count(&s), 1);
    schedule::remove(&s.conn, &m, jan7).unwrap();
    let ids = add(&s.conn, &m, &input, false).unwrap();
    assert_eq!(ids.len(), 15);
    assert_eq!(count(&s), 15);
    let first = schedule::get(&s.conn, ids[0]).unwrap();
    assert_eq!(first.break_min, 30);
    assert_eq!(first.note.as_deref(), Some("Open the register"));
    assert!(!first.published);
    // Staff can't plan.
    assert!(check(&s.conn, &at(HANNAH, now()), &input).is_err());
}

#[test]
fn checks_warn_about_availability_time_off_and_40_hours_but_still_save() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let m = at(MANAGER, now());
    let h = Day::Hours {
        start_min: 9 * 60,
        end_min: 19 * 60,
    };
    availability::set_for(
        &s.conn,
        &m,
        hannah,
        &availability::Input {
            effective_from: "2026-12-16".into(),
            days: [h, h, h, Day::Off, h, Day::Any, Day::Any],
            max_week_min: None,
            open_alerts: false,
            note: None,
        },
    )
    .unwrap();
    // 8 hours Mon, Wed and Fri already.
    for d in ["2026-12-21", "2026-12-23", "2026-12-25"] {
        one(&s, hannah, d, 8, 16);
    }
    let mut input = tts(&s, Some(hannah), "2026-12-21", None);
    input.start_min = 6 * 60;
    input.end_min = 18 * 60;
    input.break_min = 60;
    let c = check(&s.conn, &m, &input).unwrap();
    // Thursday is off, and 6 AM is before 9 on every day with hours.
    assert!(c.outside_availability.contains(&"2026-12-24".to_string()));
    assert!(c.outside_availability.contains(&"2026-12-22".to_string()));
    assert!(!c.outside_availability.contains(&"2026-12-26".to_string()));
    assert_eq!(c.week_min, 24 * 60 + 3 * 11 * 60);
    assert_eq!(c.over_40, vec!["2026-12-21".to_string()]);
    assert!(c.clashes.is_empty());
    assert_eq!(add(&s.conn, &m, &input, false).unwrap().len(), 3);
}

#[test]
fn the_repeat_stops_at_the_persons_last_day() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    s.conn
        .execute(
            "UPDATE job SET end_date = '2027-01-08' WHERE person_id = ?1",
            [hannah],
        )
        .unwrap();
    let c = check(
        &s.conn,
        &at(MANAGER, now()),
        &tts(&s, Some(hannah), "2026-12-28", Some("2027-01-31")),
    )
    .unwrap();
    // Tue Dec 29 to Thu Jan 7; she leaves Friday Jan 8.
    assert_eq!(c.days.len(), 5);
    assert_eq!(c.stops_after.as_deref(), Some("2027-01-07"));
}

#[test]
fn open_shifts_can_repeat_too() {
    let s = sample();
    let ids = add(
        &s.conn,
        &at(MANAGER, now()),
        &tts(&s, None, "2026-12-21", Some("2026-12-31")),
        false,
    )
    .unwrap();
    assert_eq!(ids.len(), 5);
    let open: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM open_shift WHERE removed = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(open, 5);
}

#[test]
fn people_confirm_their_week_or_say_whats_wrong_and_planners_remind_the_rest() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    let m = at(MANAGER, now());
    one(&s, hannah, "2026-12-22", 9, 17);
    one(&s, hannah, "2026-12-23", 9, 17);
    one(&s, lily, "2026-12-22", 12, 20);
    // Nothing to confirm before it's published.
    assert!(confirm_week(&s.conn, &at(HANNAH, now()), "2026-12-22", true, None).is_err());
    schedule::publish(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    let c = confirmations(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    assert_eq!((c.people, c.confirmed, c.waiting.len()), (2, 0, 2));
    assert_eq!(
        confirm_week(&s.conn, &at(HANNAH, now()), "2026-12-24", true, None).unwrap(),
        2
    );
    let c = confirmations(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    assert_eq!(c.confirmed, 1);
    assert_eq!(c.waiting[0].person_id, lily);
    // Remind Lily, then it rests 12 hours.
    remind_to_confirm(&s.conn, &m, s.location_1, "2026-12-21", lily).unwrap();
    assert!(titles(&s, LILY, now())
        .iter()
        .any(|t| t == "Please confirm your shifts for the week of 2026-12-21"));
    assert!(remind_to_confirm(&s.conn, &m, s.location_1, "2026-12-21", lily).is_err());
    let c = confirmations(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    assert_eq!(c.waiting[0].remind_from_ns, Some(now() + NUDGE_EVERY_NS));
    let later = at(MANAGER, now() + NUDGE_EVERY_NS);
    remind_to_confirm(&s.conn, &later, s.location_1, "2026-12-21", lily).unwrap();
    // Hannah is confirmed: nothing to remind.
    assert!(remind_to_confirm(&s.conn, &m, s.location_1, "2026-12-21", hannah).is_err());
    // Lily says something's wrong: a note is needed, planners get a task, her
    // reminder is done.
    let l = at(LILY, now() + NUDGE_EVERY_NS);
    assert!(confirm_week(&s.conn, &l, "2026-12-22", false, None).is_err());
    confirm_week(
        &s.conn,
        &l,
        "2026-12-22",
        false,
        Some("I have class until 1"),
    )
    .unwrap();
    assert!(titles(&s, MANAGER, l.now_ns)
        .iter()
        .any(|t| t
            == "Lily says something's wrong with their week of 2026-12-21: I have class until 1"));
    assert!(!titles(&s, LILY, l.now_ns)
        .iter()
        .any(|t| t.starts_with("Please confirm")));
    let c = confirmations(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    assert_eq!(
        c.waiting[0].problem.as_deref(),
        Some("I have class until 1")
    );
    // A change and a new publish asks Hannah again.
    let wed = schedule::shifts_in(&s.conn, s.location_1, "2026-12-21")
        .unwrap()
        .into_iter()
        .find(|x| x.person_id == hannah && x.day == "2026-12-23")
        .unwrap();
    schedule::save(
        &s.conn,
        &m,
        &ShiftInput {
            id: Some(wed.id),
            place_id: s.location_1,
            person_id: hannah,
            day: "2026-12-23".into(),
            start_min: 10 * 60,
            end_min: 18 * 60,
        },
    )
    .unwrap();
    schedule::publish(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    let c = confirmations(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    assert_eq!(c.confirmed, 0);
}

#[test]
fn only_owners_and_global_admins_change_the_rules() {
    let s = sample();
    let m = at(MANAGER, now());
    let r = rules(&s.conn, &m, s.location_1).unwrap();
    assert_eq!(r.rules, Rules::default());
    assert!(!r.can_change);
    let new = Rules {
        any_requests: false,
        close_hours: 48,
        publish_by: Some((3, 18 * 60)),
        usual_need: [3, 3, 3, 4, 5, 6, 4],
        ..Rules::default()
    };
    let closed = vec![("2026-12-25".to_string(), "Christmas".to_string())];
    assert!(set_rules(&s.conn, &m, s.location_1, &new, &closed).is_err());
    let o = at(OWNER, now());
    assert!(rules(&s.conn, &o, s.location_1).unwrap().can_change);
    // Closed days in the past are refused.
    assert!(set_rules(
        &s.conn,
        &o,
        s.location_1,
        &new,
        &[("2026-12-01".into(), "Gone".into())]
    )
    .is_err());
    set_rules(&s.conn, &o, s.location_1, &new, &closed).unwrap();
    let r = rules(&s.conn, &m, s.location_1).unwrap();
    assert_eq!(r.rules, new);
    assert_eq!(r.closed, closed);
}

#[test]
fn a_closed_day_shows_on_the_week_and_takes_no_shifts() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let o = at(OWNER, now());
    set_rules(
        &s.conn,
        &o,
        s.location_1,
        &Rules {
            usual_need: [2, 2, 2, 2, 2, 3, 3],
            ..Rules::default()
        },
        &[("2026-12-25".into(), "Christmas".into())],
    )
    .unwrap();
    let m = at(MANAGER, now());
    let w = schedule::week(&s.conn, &m, s.location_1, "2026-12-22").unwrap();
    assert_eq!(
        w.closed,
        vec![("2026-12-25".to_string(), "Christmas".to_string())]
    );
    assert_eq!(w.usual_need, vec![2, 2, 2, 2, 2, 3, 3]);
    let err = schedule::save(
        &s.conn,
        &m,
        &ShiftInput {
            id: None,
            place_id: s.location_1,
            person_id: hannah,
            day: "2026-12-25".into(),
            start_min: 9 * 60,
            end_min: 17 * 60,
        },
    )
    .unwrap_err();
    assert!(format!("{err:?}").contains("Christmas"), "{err:?}");
    let mut input = tts(&s, Some(hannah), "2026-12-21", None);
    input.weekdays = vec![3, 4];
    let c = check(&s.conn, &m, &input).unwrap();
    assert_eq!(c.closed, vec!["2026-12-25".to_string()]);
    assert!(add(&s.conn, &m, &input, false).is_err());
}

#[test]
fn rules_limit_what_staff_can_ask_for_and_how_late() {
    let s = sample();
    staff(&s, HANNAH, "Hannah");
    let o = at(OWNER, now());
    set_rules(
        &s.conn,
        &o,
        s.location_1,
        &Rules {
            any_requests: false,
            close_hours: 72,
            ..Rules::default()
        },
        &[],
    )
    .unwrap();
    let h = at(HANNAH, now());
    let slot = |day: &str| SlotInput {
        place_id: s.location_1,
        day: day.into(),
        start_min: 9 * 60,
        end_min: 17 * 60,
        note: None,
    };
    let err = sr::ask(&s.conn, &h, &AskInput::Slot(slot("2026-12-28"))).unwrap_err();
    assert!(
        format!("{err:?}").contains("only for open shifts"),
        "{err:?}"
    );
    let m = at(MANAGER, now());
    let soon = sr::post_open(&s.conn, &m, &slot("2026-12-18")).unwrap();
    let later = sr::post_open(&s.conn, &m, &slot("2026-12-28")).unwrap();
    // Two days ahead is inside the 72 hour close.
    let open = |id| AskInput::Open {
        open_shift_id: id,
        note: None,
    };
    let err = sr::ask(&s.conn, &h, &open(soon)).unwrap_err();
    assert!(format!("{err:?}").contains("72 hours"), "{err:?}");
    sr::ask(&s.conn, &h, &open(later)).unwrap();
    let mine = schedule::mine(&s.conn, &h).unwrap();
    assert_eq!(mine.asks, vec![(s.location_1, true, false)]);
}

#[test]
fn without_a_managers_ok_a_swap_moves_when_the_coworker_says_yes() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    let lily = staff(&s, LILY, "Lily");
    set_rules(
        &s.conn,
        &at(OWNER, now()),
        s.location_1,
        &Rules {
            swaps_need_ok: false,
            ..Rules::default()
        },
        &[],
    )
    .unwrap();
    let m = at(MANAGER, now());
    let wed = one(&s, hannah, "2026-12-23", 9, 17);
    schedule::publish(&s.conn, &m, s.location_1, "2026-12-23").unwrap();
    let id = shift_swaps::ask(
        &s.conn,
        &at(HANNAH, now()),
        &shift_swaps::Input {
            shift_id: wed,
            offer: Offer::GiveTo { person_id: lily },
            note: None,
        },
    )
    .unwrap();
    shift_swaps::answer(&s.conn, &at(LILY, now()), id, true).unwrap();
    assert_eq!(schedule::get(&s.conn, wed).unwrap().person_id, lily);
    assert!(shift_swaps::to_approve(&s.conn, &m).unwrap().is_empty());
}

#[test]
fn planners_get_one_reminder_to_publish_next_week() {
    let s = sample();
    let hannah = staff(&s, HANNAH, "Hannah");
    set_rules(
        &s.conn,
        &at(OWNER, now()),
        s.location_1,
        &Rules {
            publish_by: Some((3, 18 * 60)),
            ..Rules::default()
        },
        &[],
    )
    .unwrap();
    // Next week has a draft.
    one(&s, hannah, "2026-12-22", 9, 17);
    let thu = |h: u32, m: u32| localtime::local_ns("2026-12-17", h * 60 + m, TZ).unwrap();
    assert_eq!(tick(&s.conn, thu(17, 0)).unwrap(), 0);
    assert_eq!(tick(&s.conn, thu(18, 5)).unwrap(), 1);
    assert!(titles(&s, MANAGER, thu(18, 5)).iter().any(|t| t
        == "Publish next week's schedule at Downtown: 1 change not published"
        || t.starts_with("Publish next week's schedule at ")));
    // Once a week.
    assert_eq!(tick(&s.conn, thu(19, 5)).unwrap(), 0);
    // A week with everything published gets none.
    schedule::publish(&s.conn, &at(MANAGER, now()), s.location_1, "2026-12-22").unwrap();
    let next_thu = localtime::local_ns("2026-12-24", 19 * 60, TZ).unwrap();
    assert_eq!(tick(&s.conn, next_thu).unwrap(), 0);
}
