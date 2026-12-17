use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, MANAGER, OWNER};
use crate::people::{JobInput, PersonInput};
use crate::shift_requests::{self as sr, AskInput, SlotInput};

const ANN: &str = "aaaaa-aaaaa";
const TZ: &str = "America/Chicago";
const NS_PER_HOUR: u64 = 3_600_000_000_000;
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

fn ann(s: &Sample) -> i64 {
    give(
        &s.conn,
        MANAGER,
        ANN,
        Role::Staff,
        s.location_1,
        GrantMode::Operate,
    );
    people::save_person(
        &s.conn,
        &at(crate::fixture::HR, now() - 30 * NS_PER_DAY),
        &PersonInput {
            id: None,
            display_name: "Ann".into(),
            work_email: None,
            work_phone: None,
            principal: Some(ANN.into()),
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

/// Weekdays 9 to 5, Thursdays off from `from`.
fn no_thursdays(from: &str) -> Input {
    let h = Day::Hours {
        start_min: 9 * 60,
        end_min: 17 * 60,
    };
    Input {
        effective_from: from.into(),
        days: [h, h, h, Day::Off, h, Day::Any, Day::Any],
        max_week_min: Some(30 * 60),
        open_alerts: true,
        note: Some("Class on Thursdays".into()),
    }
}

fn titles(s: &Sample, who: &str, t: u64) -> Vec<String> {
    tasks::inbox(&s.conn, &at(who, t))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

#[test]
fn days_fit_slots_including_past_midnight() {
    let day = Day::Hours {
        start_min: 9 * 60,
        end_min: 17 * 60,
    };
    assert!(day.fits(9 * 60, 17 * 60));
    assert!(!day.fits(8 * 60, 12 * 60));
    assert!(!day.fits(16 * 60, 18 * 60));
    let night = Day::Hours {
        start_min: 20 * 60,
        end_min: 2 * 60,
    };
    assert!(night.fits(22 * 60, 60));
    assert!(!night.fits(22 * 60, 3 * 60));
    assert!(Day::Any.fits(0, 60));
    assert!(!Day::Off.fits(9 * 60, 10 * 60));
    assert_eq!(Day::from_key(&night.key()), night);
}

#[test]
fn a_change_waits_on_the_manager_and_starts_on_its_date() {
    let s = sample();
    let person = ann(&s);
    let a = at(ANN, now());
    // Nothing set: any time, no warning.
    assert_eq!(fits(&s.conn, person, "2027-01-07", 540, 600).unwrap(), None);
    let id = ask(&s.conn, &a, &no_thursdays("2027-01-04")).unwrap();
    assert!(titles(&s, MANAGER, now())
        .iter()
        .any(|t| t == "Ann asks to change when they can work, from 2027-01-04"));
    let m = mine(&s.conn, &a).unwrap();
    assert_eq!(m.pending.as_ref().unwrap().id, id);
    assert!(m
        .pending
        .unwrap()
        .waiting_on
        .contains(&"a manager".to_string()));
    assert!(m.in_force.is_none());
    // One change at a time; staff can't approve, not even their own.
    assert!(ask(&s.conn, &a, &no_thursdays("2027-01-11")).is_err());
    assert!(decide(&s.conn, &a, id, true, None).is_err());
    let mgr = at(MANAGER, now() + NS_PER_HOUR);
    assert_eq!(to_approve(&s.conn, &mgr).unwrap().len(), 1);
    // Sending back needs a reason.
    assert!(decide(&s.conn, &mgr, id, false, None).is_err());
    decide(&s.conn, &mgr, id, true, None).unwrap();
    assert!(to_approve(&s.conn, &mgr).unwrap().is_empty());
    assert!(!titles(&s, MANAGER, now() + NS_PER_HOUR)
        .iter()
        .any(|t| t.starts_with("Ann asks")));
    assert!(titles(&s, ANN, now() + NS_PER_HOUR)
        .iter()
        .any(|t| t == "Your change to when you can work starts 2027-01-04"));
    // Not in force until its date.
    assert_eq!(fits(&s.conn, person, "2026-12-31", 540, 600).unwrap(), None);
    assert_eq!(mine(&s.conn, &a).unwrap().upcoming.len(), 1);
    // From Jan 4: Thursdays are off, and a Thursday shift request is flagged.
    assert_eq!(
        fits(&s.conn, person, "2027-01-07", 540, 600).unwrap(),
        Some(false)
    );
    assert_eq!(
        fits(&s.conn, person, "2027-01-06", 540, 600).unwrap(),
        Some(true)
    );
    let week = at_place(&s.conn, &mgr, s.location_1, "2027-01-07").unwrap();
    assert_eq!(week.len(), 1);
    assert_eq!(week[0].days[3], Some(Day::Off));
    assert_eq!(week[0].max_week_min, Some(1800));
    // Staff can't read the place's availability.
    assert!(at_place(&s.conn, &a, s.location_1, "2027-01-07").is_err());
    let later = localtime::local_ns("2027-01-02", 9 * 60, TZ).unwrap();
    let req = sr::ask(
        &s.conn,
        &at(ANN, later),
        &AskInput::Slot(SlotInput {
            place_id: s.location_1,
            day: "2027-01-07".into(),
            start_min: 9 * 60,
            end_min: 13 * 60,
            note: None,
        }),
    )
    .unwrap();
    let list = sr::to_approve(&s.conn, &at(MANAGER, later)).unwrap();
    let r = list.iter().find(|r| r.id == req).unwrap();
    assert!(r.outside_availability);
}

#[test]
fn changes_are_checked() {
    let s = sample();
    ann(&s);
    let a = at(ANN, now());
    assert!(
        ask(&s.conn, &a, &no_thursdays("2026-12-15")).is_err(),
        "past"
    );
    assert!(
        ask(&s.conn, &a, &no_thursdays("2028-12-15")).is_err(),
        "too far"
    );
    let mut bad = no_thursdays("2027-01-04");
    bad.days[0] = Day::Hours {
        start_min: 600,
        end_min: 600,
    };
    assert!(ask(&s.conn, &a, &bad).is_err(), "same from and to");
    // Today is fine; cancel takes it off the manager's list.
    let id = ask(&s.conn, &a, &no_thursdays("2026-12-16")).unwrap();
    cancel(&s.conn, &a, id).unwrap();
    assert!(to_approve(&s.conn, &at(MANAGER, now())).unwrap().is_empty());
    assert!(cancel(&s.conn, &a, id).is_err());
}

#[test]
fn a_manager_sets_it_directly_but_not_their_own() {
    let s = sample();
    let person = ann(&s);
    let mgr = at(MANAGER, now());
    set_for(&s.conn, &mgr, person, &no_thursdays("2026-12-16")).unwrap();
    assert_eq!(
        fits(&s.conn, person, "2026-12-17", 540, 600).unwrap(),
        Some(false)
    );
    assert!(titles(&s, ANN, now())
        .iter()
        .any(|t| t.starts_with("Your manager set when you can work")));
    // Staff can't set anyone's, and nobody sets their own directly.
    assert!(set_for(
        &s.conn,
        &at(ANN, now()),
        person,
        &no_thursdays("2026-12-16")
    )
    .is_err());
    // A location manager who also works there can't set their own.
    const TINA: &str = "ccccc-ccccc";
    give(
        &s.conn,
        OWNER,
        TINA,
        Role::LocationManager,
        s.location_1,
        GrantMode::Operate,
    );
    let tina = people::save_person(
        &s.conn,
        &at(crate::fixture::HR, now()),
        &PersonInput {
            id: None,
            display_name: "Tina".into(),
            work_email: None,
            work_phone: None,
            principal: Some(TINA.into()),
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
    .unwrap();
    assert!(set_for(&s.conn, &at(TINA, now()), tina, &no_thursdays("2026-12-16")).is_err());
    assert!(set_for(
        &s.conn,
        &at(TINA, now()),
        person,
        &no_thursdays("2026-12-17")
    )
    .is_ok());
}

#[test]
fn remind_every_12_hours_and_the_hourly_run() {
    let s = sample();
    ann(&s);
    let a = at(ANN, now());
    let id = ask(&s.conn, &a, &no_thursdays("2027-01-04")).unwrap();
    assert!(remind(&s.conn, &a, id).unwrap() >= 1);
    assert!(remind(&s.conn, &at(ANN, now() + NS_PER_HOUR), id).is_err());
    assert!(remind(&s.conn, &at(ANN, now() + 13 * NS_PER_HOUR), id).is_ok());
    assert_eq!(tick(&s.conn, now() + NS_PER_HOUR).unwrap(), (0, 0));
    let (reminded, _) = tick(&s.conn, now() + 25 * NS_PER_HOUR).unwrap();
    assert_eq!(reminded, 1);
    // Wed + 2 business days = Fri.
    let fri = localtime::local_ns("2026-12-18", 10 * 60, TZ).unwrap();
    assert_eq!(tick(&s.conn, fri).unwrap(), (0, 1));
    assert_eq!(tick(&s.conn, fri + NS_PER_HOUR).unwrap(), (0, 0));
}

#[test]
fn open_shifts_alert_people_who_fit() {
    let s = sample();
    let person = ann(&s);
    let mgr = at(MANAGER, now());
    set_for(&s.conn, &mgr, person, &no_thursdays("2026-12-16")).unwrap();
    // Thursday is off: no alert; Friday 10 to 2 fits: one alert.
    let none = alert_open(&s.conn, &mgr, s.location_1, "North", "2026-12-24", 600, 840).unwrap();
    assert_eq!(none, 0);
    let one = alert_open(&s.conn, &mgr, s.location_1, "North", "2026-12-25", 600, 840).unwrap();
    assert_eq!(one, 1);
    // Alerts off: none.
    let mut quiet = no_thursdays("2026-12-17");
    quiet.open_alerts = false;
    set_for(&s.conn, &at(MANAGER, now() + 1), person, &quiet).unwrap();
    assert_eq!(
        alert_open(&s.conn, &mgr, s.location_1, "North", "2026-12-25", 600, 840).unwrap(),
        0
    );
}
