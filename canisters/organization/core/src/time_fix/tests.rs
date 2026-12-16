use super::*;
use crate::access::{Mode as GrantMode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, ADMIN, MANAGER, OWNER};
use crate::people::{JobInput, PersonInput};
use crate::time::{ClockOut, Tag};

const ANN: &str = "aaaaa-aaaaa";
const MIN: u64 = 60 * NS_PER_SEC;
const HOUR: u64 = NS_PER_HOUR;
const NOW: u64 = 1_797_000_000_000_000_000;

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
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
        &at(crate::fixture::HR, NOW - 30 * NS_PER_DAY),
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

fn job(s: &Sample, now: u64) -> i64 {
    time::my_time(&s.conn, &at(ANN, now), now - HOUR, now + HOUR)
        .unwrap()
        .places[0]
        .job_id
}

fn clock_in(s: &Sample, now: u64) -> i64 {
    time::clock_in(&s.conn, &at(ANN, now), job(s, now), None).unwrap()
}

fn clock_out(s: &Sample, now: u64) {
    time::clock_out(
        &s.conn,
        &at(ANN, now),
        &ClockOut {
            tag: Tag {
                client_id: None,
                project: None,
            },
            cash_tips_cents: 0,
            note: None,
            device_time_ns: None,
        },
    )
    .unwrap();
}

fn titles(s: &Sample, who: &str, now: u64) -> Vec<String> {
    tasks::inbox(&s.conn, &at(who, now))
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

#[test]
fn rules_default_follow_the_place_above_and_only_owners_or_admins_set_them() {
    let (s, _) = setup();
    assert_eq!(rules_at(&s.conn, s.location_1).unwrap(), Rules::default());
    let org = RuleSetting {
        auto_out_hours: Some(10),
        busy_punches: None,
        fix_days: Some(3),
        late_grace_min: Some(10),
    };
    assert!(set_rules(&s.conn, &at(MANAGER, NOW), s.location_1, &org).is_err());
    set_rules(&s.conn, &at(OWNER, NOW), s.root, &org).unwrap();
    let here = RuleSetting {
        busy_punches: Some(8),
        ..RuleSetting::default()
    };
    set_rules(&s.conn, &at(ADMIN, NOW), s.location_1, &here).unwrap();
    assert_eq!(
        rules_at(&s.conn, s.location_1).unwrap(),
        Rules {
            auto_out_hours: 10,
            busy_punches: 8,
            fix_days: 3,
            late_grace_min: 10,
        }
    );
    let bad = RuleSetting {
        auto_out_hours: Some(30),
        ..RuleSetting::default()
    };
    assert!(set_rules(&s.conn, &at(OWNER, NOW), s.root, &bad).is_err());
    let slow = RuleSetting {
        late_grace_min: Some(61),
        ..RuleSetting::default()
    };
    assert!(set_rules(&s.conn, &at(OWNER, NOW), s.root, &slow).is_err());
    set_rules(
        &s.conn,
        &at(OWNER, NOW),
        s.location_1,
        &RuleSetting::default(),
    )
    .unwrap();
    assert_eq!(rules_at(&s.conn, s.location_1).unwrap().busy_punches, 6);
    assert_eq!(rule_settings(&s.conn, &at(OWNER, NOW)).unwrap().len(), 1);
}

#[test]
fn undo_takes_back_a_tap_for_one_minute() {
    let (s, _) = setup();
    let id = clock_in(&s, NOW);
    assert_eq!(
        undo(&s.conn, &at(ANN, NOW + 30 * NS_PER_SEC)).unwrap(),
        Undone::ClockIn
    );
    assert!(
        time::entry(&s.conn, id, NOW).is_err(),
        "the clock-in is gone"
    );

    let id = clock_in(&s, NOW + MIN);
    assert!(undo(&s.conn, &at(ANN, NOW + 3 * MIN)).is_err(), "too late");
    clock_out(&s, NOW + 2 * HOUR);
    assert_eq!(
        undo(&s.conn, &at(ANN, NOW + 2 * HOUR + 10 * NS_PER_SEC)).unwrap(),
        Undone::ClockOut
    );
    assert_eq!(
        time::entry(&s.conn, id, NOW + 3 * HOUR)
            .unwrap()
            .ended_at_ns,
        None
    );
    assert!(
        undo(&s.conn, &at(MANAGER, NOW + 2 * HOUR)).is_err(),
        "only your own"
    );
}

#[test]
fn a_fix_waits_for_the_manager_who_approves_or_sends_it_back() {
    let (s, ann) = setup();
    let id = clock_in(&s, NOW);
    clock_out(&s, NOW + 8 * HOUR);
    let fix_id = request(
        &s.conn,
        &at(ANN, NOW + 9 * HOUR),
        &FixInput {
            entry_id: Some(id),
            job_id: None,
            start_ns: Some(NOW - HOUR),
            end_ns: None,
            reason: "My phone was dead when I got in".into(),
        },
    )
    .unwrap();
    assert!(titles(&s, MANAGER, NOW + 9 * HOUR)
        .iter()
        .any(|t| t.starts_with("Ann asks to fix their time")));
    let waiting = to_approve(&s.conn, &at(MANAGER, NOW + 9 * HOUR)).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].was_start_ns, Some(NOW));
    assert!(to_approve(&s.conn, &at(ANN, NOW + 9 * HOUR))
        .unwrap()
        .is_empty());
    assert!(decide(&s.conn, &at(ANN, NOW + 9 * HOUR), fix_id, true, None).is_err());
    assert!(
        decide(&s.conn, &at(MANAGER, NOW + 9 * HOUR), fix_id, false, None).is_err(),
        "sending back needs a reason"
    );
    decide(&s.conn, &at(MANAGER, NOW + 10 * HOUR), fix_id, true, None).unwrap();
    let e = time::entry(&s.conn, id, NOW + 10 * HOUR).unwrap();
    assert_eq!(
        (e.started_at_ns, e.ended_at_ns),
        (NOW - HOUR, Some(NOW + 8 * HOUR))
    );
    assert!(e.note.unwrap().contains("My phone was dead"));
    assert_eq!(
        mine(&s.conn, &at(ANN, NOW + 10 * HOUR)).unwrap()[0].status,
        Status::Approved
    );
    assert!(titles(&s, ANN, NOW + 10 * HOUR).contains(&"Your time fix was approved".to_string()));
    assert!(decide(&s.conn, &at(MANAGER, NOW + 10 * HOUR), fix_id, true, None).is_err());

    let back = request(
        &s.conn,
        &at(ANN, NOW + 11 * HOUR),
        &FixInput {
            entry_id: Some(id),
            job_id: None,
            start_ns: None,
            end_ns: Some(NOW + 9 * HOUR),
            reason: "Stayed late".into(),
        },
    )
    .unwrap();
    decide(
        &s.conn,
        &at(MANAGER, NOW + 11 * HOUR),
        back,
        false,
        Some("You left at 4"),
    )
    .unwrap();
    assert_eq!(
        time::entry(&s.conn, id, NOW + 11 * HOUR)
            .unwrap()
            .ended_at_ns,
        Some(NOW + 8 * HOUR)
    );
    let _ = ann;
}

#[test]
fn a_shift_nobody_clocked_is_added_once_approved() {
    let (s, _) = setup();
    let j = job(&s, NOW);
    let fix_id = request(
        &s.conn,
        &at(ANN, NOW + 30 * HOUR),
        &FixInput {
            entry_id: None,
            job_id: Some(j),
            start_ns: Some(NOW),
            end_ns: Some(NOW + 8 * HOUR),
            reason: "Forgot my phone at home".into(),
        },
    )
    .unwrap();
    decide(&s.conn, &at(MANAGER, NOW + 31 * HOUR), fix_id, true, None).unwrap();
    let recent = time::my_time(
        &s.conn,
        &at(ANN, NOW + 31 * HOUR),
        NOW - HOUR,
        NOW + 32 * HOUR,
    )
    .unwrap()
    .recent;
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].ended_at_ns, Some(NOW + 8 * HOUR));
}

#[test]
fn fixes_stay_within_the_days_allowed_and_the_past() {
    let (s, _) = setup();
    let j = job(&s, NOW);
    let ask = |start: u64, end: Option<u64>, now: u64| {
        request(
            &s.conn,
            &at(ANN, now),
            &FixInput {
                entry_id: None,
                job_id: Some(j),
                start_ns: Some(start),
                end_ns: end,
                reason: "missed".into(),
            },
        )
    };
    assert!(
        ask(NOW, Some(NOW + HOUR), NOW + 8 * NS_PER_DAY).is_err(),
        "too old"
    );
    assert!(
        ask(NOW, Some(NOW + 2 * HOUR), NOW + HOUR).is_err(),
        "future"
    );
    assert!(
        ask(NOW, Some(NOW + 25 * HOUR), NOW + 26 * HOUR).is_err(),
        "too long"
    );
    assert!(
        ask(NOW + HOUR, Some(NOW), NOW + 2 * HOUR).is_err(),
        "backwards"
    );
    let blank = request(
        &s.conn,
        &at(ANN, NOW + HOUR),
        &FixInput {
            entry_id: None,
            job_id: Some(j),
            start_ns: Some(NOW),
            end_ns: Some(NOW + HOUR),
            reason: "  ".into(),
        },
    );
    assert!(blank.is_err(), "a reason is required");
}

#[test]
fn a_busy_day_is_flagged_once_and_never_blocked() {
    let (s, _) = setup();
    let mut t = NOW;
    for _ in 0..4 {
        clock_in(&s, t);
        clock_out(&s, t + 10 * MIN);
        t += 20 * MIN;
    }
    let flags = titles(&s, MANAGER, t)
        .into_iter()
        .filter(|x| x.contains("more than usual"))
        .count();
    assert_eq!(flags, 1, "7th punch flags it, the 8th doesn't again");
    let tl = crate::timeline::timeline(&s.conn, &at(MANAGER, t), None, NOW - HOUR, NOW + 6 * HOUR)
        .unwrap();
    assert_eq!(tl.rows[0].busy_days.len(), 1);
    assert_eq!(tl.rows[0].busy_days[0].1, 8);
}

#[test]
fn a_shift_left_open_is_nudged_then_clocked_out_at_the_limit() {
    let (s, _) = setup();
    let id = clock_in(&s, NOW);
    assert_eq!(
        auto_close(&s.conn, NOW + 9 * HOUR).unwrap(),
        AutoOut::default()
    );
    let nudge = auto_close(&s.conn, NOW + 10 * HOUR).unwrap();
    assert_eq!(
        nudge,
        AutoOut {
            nudged: 1,
            closed: 0
        }
    );
    assert!(titles(&s, ANN, NOW + 10 * HOUR)
        .iter()
        .any(|t| t.starts_with("Still working?")));
    // Asked once, not every hour.
    assert_eq!(
        auto_close(&s.conn, NOW + 11 * HOUR).unwrap(),
        AutoOut::default()
    );
    let later = NOW + 12 * HOUR + 20 * MIN;
    assert_eq!(
        auto_close(&s.conn, later).unwrap(),
        AutoOut {
            nudged: 0,
            closed: 1
        }
    );
    let e = time::entry(&s.conn, id, later).unwrap();
    assert_eq!(e.ended_at_ns, Some(NOW + 12 * HOUR));
    assert!(e.auto_closed);
    let ann = titles(&s, ANN, later);
    assert!(!ann.iter().any(|t| t.starts_with("Still working?")));
    assert!(ann.iter().any(|t| t.contains("clocked out after 12 hours")));
    assert!(titles(&s, MANAGER, later)
        .iter()
        .any(|t| t.contains("Ann was clocked out after 12 hours")));
    // Closed shifts aren't touched again; a manager's fix clears the flag.
    assert_eq!(
        auto_close(&s.conn, later + HOUR).unwrap(),
        AutoOut::default()
    );
    time::fix_entry(
        &s.conn,
        &at(MANAGER, later + HOUR),
        id,
        NOW,
        Some(NOW + 8 * HOUR),
        "left at 5",
    )
    .unwrap();
    assert!(!time::entry(&s.conn, id, later + HOUR).unwrap().auto_closed);
}

#[test]
fn the_limit_follows_the_place_and_a_clock_out_in_time_is_left_alone() {
    let (s, _) = setup();
    let four = RuleSetting {
        auto_out_hours: Some(4),
        ..RuleSetting::default()
    };
    set_rules(&s.conn, &at(OWNER, NOW - HOUR), s.root, &four).unwrap();
    let id = clock_in(&s, NOW);
    clock_out(&s, NOW + 3 * HOUR);
    assert_eq!(
        auto_close(&s.conn, NOW + 5 * HOUR).unwrap(),
        AutoOut::default()
    );
    assert!(
        !time::entry(&s.conn, id, NOW + 5 * HOUR)
            .unwrap()
            .auto_closed
    );
    let next = clock_in(&s, NOW + 6 * HOUR);
    assert_eq!(
        auto_close(&s.conn, NOW + 10 * HOUR).unwrap(),
        AutoOut {
            nudged: 0,
            closed: 1
        }
    );
    let e = time::entry(&s.conn, next, NOW + 10 * HOUR).unwrap();
    assert_eq!(e.ended_at_ns, Some(NOW + 10 * HOUR));
    assert!(e.auto_closed);
}
