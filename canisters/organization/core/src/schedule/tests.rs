use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, MANAGER};
use crate::people::{JobInput, PersonInput};

const ANN: &str = "aaaaa-aaaaa";
const MIN: u64 = NS_PER_MIN;
const HOUR: u64 = 60 * MIN;
const TZ: &str = "America/Chicago";

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

/// Friday before the planned week, noon in Chicago.
fn now() -> u64 {
    localtime::local_ns("2026-12-18", 12 * 60, TZ).unwrap()
}

/// Ann is staff at Location 1; Manager manages time there.
fn setup() -> (Sample, i64) {
    let s = sample();
    give(
        &s.conn,
        MANAGER,
        ANN,
        Role::Staff,
        s.location_1,
        GrantMode::Operate,
    );
    let ann = people::save_person(
        &s.conn,
        &at(crate::fixture::HR, now() - 30 * 24 * HOUR),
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
    .unwrap();
    (s, ann)
}

fn shift(s: &Sample, ann: i64, day: &str, start: u32, end: u32) -> ShiftInput {
    ShiftInput {
        id: None,
        place_id: s.location_1,
        person_id: ann,
        day: day.into(),
        start_min: start * 60,
        end_min: end * 60,
    }
}

fn titles(s: &Sample, who: &str, now: u64) -> Vec<String> {
    tasks::inbox(&s.conn, &at(who, now))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

#[test]
fn a_manager_plans_and_publishes_and_the_person_sees_their_shifts() {
    let (s, ann) = setup();
    let m = at(MANAGER, now());
    // Staff can't plan.
    assert!(save(
        &s.conn,
        &at(ANN, now()),
        &shift(&s, ann, "2026-12-22", 9, 17)
    )
    .is_err());
    let id = save(&s.conn, &m, &shift(&s, ann, "2026-12-22", 9, 17)).unwrap();
    let w = week(&s.conn, &m, s.location_1, "2026-12-24").unwrap();
    assert_eq!(w.week_start, "2026-12-21");
    assert!(w.people.iter().any(|(p, n)| *p == ann && n == "Ann"));
    assert_eq!(w.shifts.len(), 1);
    assert!(!w.shifts[0].published);
    let first = &w.shifts[0];
    assert_eq!(
        first.start_ns,
        localtime::local_ns("2026-12-22", 9 * 60, TZ).unwrap()
    );
    assert_eq!(first.end_ns - first.start_ns, 8 * HOUR);
    // Drafts are not shown to the person.
    assert!(mine(&s.conn, &at(ANN, now())).unwrap().shifts.is_empty());
    // No overlaps, no shift past 16 hours; overnight runs past midnight.
    assert!(save(&s.conn, &m, &shift(&s, ann, "2026-12-22", 12, 20)).is_err());
    assert!(save(&s.conn, &m, &shift(&s, ann, "2026-12-23", 6, 23)).is_err());
    let night = save(&s.conn, &m, &shift(&s, ann, "2026-12-23", 22, 6)).unwrap();
    let n = get(&s.conn, night).unwrap();
    assert_eq!(n.end_ns - n.start_ns, 8 * HOUR);
    assert_eq!(publish(&s.conn, &m, s.location_1, "2026-12-21").unwrap(), 2);
    assert_eq!(publish(&s.conn, &m, s.location_1, "2026-12-21").unwrap(), 0);
    let me = mine(&s.conn, &at(ANN, now())).unwrap();
    assert_eq!(
        me.shifts.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![id, night]
    );
    assert!(titles(&s, ANN, now())
        .iter()
        .any(|t| t.contains("schedule") && t.contains("2026-12-21")));
    // A change goes back to draft until published again.
    let moved = ShiftInput {
        id: Some(id),
        ..shift(&s, ann, "2026-12-22", 10, 18)
    };
    save(&s.conn, &m, &moved).unwrap();
    assert_eq!(mine(&s.conn, &at(ANN, now())).unwrap().shifts.len(), 1);
    remove(&s.conn, &m, night).unwrap();
    assert!(titles(&s, ANN, now())
        .iter()
        .any(|t| t.contains("taken off the schedule")));
}

#[test]
fn last_week_copies_as_drafts_without_doubling() {
    let (s, ann) = setup();
    let m = at(MANAGER, now());
    save(&s.conn, &m, &shift(&s, ann, "2026-12-21", 9, 17)).unwrap();
    save(&s.conn, &m, &shift(&s, ann, "2026-12-22", 9, 17)).unwrap();
    save(&s.conn, &m, &shift(&s, ann, "2026-12-29", 8, 12)).unwrap();
    assert_eq!(
        copy_last_week(&s.conn, &m, s.location_1, "2026-12-28").unwrap(),
        1
    );
    let w = week(&s.conn, &m, s.location_1, "2026-12-28").unwrap();
    assert_eq!(w.shifts.len(), 2);
    assert!(w.shifts.iter().all(|s| !s.published));
}

#[test]
fn reminders_come_once_before_the_start_and_after_the_end() {
    let (s, ann) = setup();
    let m = at(MANAGER, now());
    save(&s.conn, &m, &shift(&s, ann, "2026-12-21", 9, 17)).unwrap();
    save(&s.conn, &m, &shift(&s, ann, "2026-12-22", 9, 17)).unwrap();
    publish(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    let start = localtime::local_ns("2026-12-21", 9 * 60, TZ).unwrap();
    assert_eq!(remind(&s.conn, start - 20 * MIN).unwrap(), 0);
    assert!(titles(&s, ANN, start - 20 * MIN)
        .iter()
        .all(|t| !t.contains("starts at")));
    remind(&s.conn, start - 8 * MIN).unwrap();
    let starts = |t: u64| {
        titles(&s, ANN, t)
            .into_iter()
            .filter(|t| t.contains("starts at 9:00 AM"))
            .count()
    };
    assert_eq!(starts(start - 8 * MIN), 1);
    remind(&s.conn, start - 3 * MIN).unwrap();
    assert_eq!(starts(start - 3 * MIN), 1);
    // Ann clocks in; at the end she is still in, so she hears about it once.
    let job = time::my_time(&s.conn, &at(ANN, start), start - HOUR, start + HOUR)
        .unwrap()
        .places[0]
        .job_id;
    time::clock_in(&s.conn, &at(ANN, start), job, None).unwrap();
    let end = start + 8 * HOUR;
    remind(&s.conn, end + 2 * MIN).unwrap();
    assert!(titles(&s, ANN, end).iter().all(|t| !t.contains("ended at")));
    remind(&s.conn, end + 6 * MIN).unwrap();
    remind(&s.conn, end + 11 * MIN).unwrap();
    let ended: Vec<String> = titles(&s, ANN, end + 11 * MIN)
        .into_iter()
        .filter(|t| t.contains("ended at 5:00 PM"))
        .collect();
    assert_eq!(ended.len(), 1);
    // Still clocked in the next morning: no "starts soon" for the next shift.
    let next = localtime::local_ns("2026-12-22", 9 * 60, TZ).unwrap();
    remind(&s.conn, next - 8 * MIN).unwrap();
    assert!(titles(&s, ANN, next)
        .iter()
        .all(|t| !t.contains("starts at")));
}

#[test]
fn reminders_reach_phones_that_turned_notifications_on() {
    let (s, ann) = setup();
    let m = at(MANAGER, now());
    save(&s.conn, &m, &shift(&s, ann, "2026-12-21", 9, 17)).unwrap();
    publish(&s.conn, &m, s.location_1, "2026-12-21").unwrap();
    push::subscribe(
        &s.conn,
        &at(ANN, now()),
        &push::Subscribe {
            endpoint: "https://web.push.apple.com/ann".into(),
            p256dh: "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4".into(),
            auth: "BTBZMqHH6r4Tts7J_aSIgg".into(),
            label: "iPhone".into(),
        },
    )
    .unwrap();
    let start = localtime::local_ns("2026-12-21", 9 * 60, TZ).unwrap();
    remind(&s.conn, start - 8 * MIN).unwrap();
    let waiting = push::due(&s.conn, start - 8 * MIN, 10).unwrap();
    assert_eq!(waiting.len(), 1);
    let v: serde_json::Value = serde_json::from_str(&waiting[0].payload).unwrap();
    assert!(v["title"].as_str().unwrap().contains("starts at 9:00 AM"));
    assert_eq!(v["url"], "/today");
}
