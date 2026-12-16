use super::*;
use crate::catalogs::PayType;
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF, STRANGER};
use crate::people::PersonInput;
use crate::schedule::{self, ShiftInput};

/// 2026-12-16 (a Wednesday), noon in Chicago.
fn now() -> u64 {
    hiring::local_midnight_ns("2026-12-16", "America/Chicago").unwrap() + 12 * 3_600_000_000_000
}

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

/// Puts STAFF in the directory with a job at Location 1 since September.
fn staff_job(s: &Sample) -> (i64, i64) {
    let ctx = at(HR, now());
    let person = people::save_person(
        &s.conn,
        &ctx,
        &PersonInput {
            id: None,
            display_name: "Mai Sample".into(),
            work_email: Some("mai@example.com".into()),
            work_phone: None,
            principal: None,
            personal: None,
        },
        Some(&JobInput {
            id: None,
            person_id: 0,
            company_id: s.company_a,
            location_id: Some(s.location_1),
            job_title_id: None,
            manager_id: None,
            start_date: "2026-09-02".into(),
            end_date: None,
            pay_type: PayType::Hourly,
            remote: None,
        }),
    )
    .unwrap();
    // Test principals aren't real ones, so link the sign-in directly.
    s.conn
        .execute(
            "UPDATE person SET principal = ?1 WHERE id = ?2",
            rusqlite::params![STAFF, person],
        )
        .unwrap();
    let job = people::get_person(&s.conn, &ctx, person).unwrap().jobs[0].id;
    (person, job)
}

fn to(_s: &Sample, job: i64, company: i64, location: i64, day: &str) -> MoveInput {
    MoveInput {
        job_id: job,
        company_id: company,
        location_id: Some(location),
        first_day: day.into(),
        job_title_id: None,
        manager_id: None,
        reason: Some("Needs another technician".into()),
    }
}

fn places_at(s: &Sample, who: &str, t: u64) -> Vec<i64> {
    access::active_grants(&s.conn, who, t)
        .unwrap()
        .into_iter()
        .map(|g| g.node_id)
        .collect()
}

#[test]
fn access_moves_at_local_midnight_with_no_gap() {
    let s = sample();
    let (person, job) = staff_job(&s);
    let m = to(&s, job, s.company_a, s.location_2, "2026-12-21");
    let plan = preview(&s.conn, &at(HR, now()), &m).unwrap();
    assert_eq!(plan.last_day, "2026-12-20");
    assert_eq!(plan.access_moving, vec!["staff".to_string()]);
    assert!(plan.access_left.is_empty());
    assert!(!plan.new_employer);
    let midnight = plan.moves_at_ns;
    assert_eq!(localtime::to_rfc3339(midnight), "2026-12-21T06:00:00Z");

    move_person(&s.conn, &at(HR, now()), &m).unwrap();
    assert_eq!(places_at(&s, STAFF, midnight - 1), vec![s.location_1]);
    assert_eq!(places_at(&s, STAFF, midnight), vec![s.location_2]);

    // Both jobs, in order and linked.
    let p = people::get_person(&s.conn, &at(HR, now()), person).unwrap();
    let ends: Vec<_> = p
        .jobs
        .iter()
        .map(|j| (j.location_id, j.start_date.as_str(), j.end_date.as_deref()))
        .collect();
    assert!(ends.contains(&(Some(s.location_1), "2026-09-02", Some("2026-12-20"))));
    assert!(ends.contains(&(Some(s.location_2), "2026-12-21", None)));
    let moves = list(&s.conn, &at(HR, now()), person).unwrap();
    assert_eq!(moves.len(), 1);
    assert!(moves[0].can_cancel);
    assert_eq!(moves[0].reason.as_deref(), Some("Needs another technician"));
}

#[test]
fn only_people_managers_at_both_places_move_and_never_themselves() {
    let s = sample();
    let (_, job) = staff_job(&s);
    let m = to(&s, job, s.company_a, s.location_2, "2026-12-21");
    for who in [STAFF, MANAGER, STRANGER] {
        assert!(move_person(&s.conn, &at(who, now()), &m).is_err(), "{who}");
    }
    // HR holds Company A only, so Company B is out of reach.
    let b = to(&s, job, s.company_b, s.location_3, "2026-12-21");
    assert!(move_person(&s.conn, &at(HR, now()), &b).is_err());
    // Same place, past or far dates, and a date before the job started.
    let same = to(&s, job, s.company_a, s.location_1, "2026-12-21");
    assert!(preview(&s.conn, &at(HR, now()), &same).is_err());
    for day in ["2026-12-15", "2027-06-01", "2026-09-02"] {
        let m = to(&s, job, s.company_a, s.location_2, day);
        assert!(preview(&s.conn, &at(HR, now()), &m).is_err(), "{day}");
    }
}

#[test]
fn between_companies_is_a_new_employer_and_the_owner_moves_it() {
    let s = sample();
    let (person, job) = staff_job(&s);
    let m = to(&s, job, s.company_b, s.location_3, "2026-12-21");
    let plan = preview(&s.conn, &at(OWNER, now()), &m).unwrap();
    assert!(plan.new_employer);
    move_person(&s.conn, &at(OWNER, now()), &m).unwrap();
    assert_eq!(places_at(&s, STAFF, plan.moves_at_ns), vec![s.location_3]);
    let p = people::get_person(&s.conn, &at(OWNER, now()), person).unwrap();
    assert!(p.jobs.iter().any(|j| j.company_id == s.company_b));
    // The owner has a task for the payroll ID and private details.
    let tasks = crate::tasks::inbox(&s.conn, &at(OWNER, now())).unwrap();
    assert!(tasks.iter().any(|t| t.title.contains("payroll ID")));
}

#[test]
fn moving_today_switches_now() {
    let s = sample();
    let (_, job) = staff_job(&s);
    let m = to(&s, job, s.company_a, s.location_2, "2026-12-16");
    move_person(&s.conn, &at(HR, now()), &m).unwrap();
    assert_eq!(places_at(&s, STAFF, now()), vec![s.location_2]);
}

#[test]
fn shifts_at_the_old_place_from_the_first_day_are_removed() {
    let s = sample();
    let (person, job) = staff_job(&s);
    for day in ["2026-12-18", "2026-12-21", "2026-12-23"] {
        schedule::save(
            &s.conn,
            &at(OWNER, now()),
            &ShiftInput {
                id: None,
                place_id: s.location_1,
                person_id: person,
                day: day.into(),
                start_min: 9 * 60,
                end_min: 17 * 60,
            },
        )
        .unwrap();
    }
    let m = to(&s, job, s.company_a, s.location_2, "2026-12-21");
    assert_eq!(
        preview(&s.conn, &at(HR, now()), &m).unwrap().shifts_removed,
        2
    );
    move_person(&s.conn, &at(HR, now()), &m).unwrap();
    let left: i64 = s
        .conn
        .query_row(
            "SELECT COUNT(*) FROM shift WHERE person_id = ?1",
            [person],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 1, "the shift before the move stays");
}

#[test]
fn a_cancelled_move_puts_the_job_and_access_back() {
    let s = sample();
    let (person, job) = staff_job(&s);
    let m = to(&s, job, s.company_a, s.location_2, "2026-12-21");
    let id = move_person(&s.conn, &at(HR, now()), &m).unwrap();
    let midnight = list(&s.conn, &at(HR, now()), person).unwrap()[0].moves_at_ns;
    cancel(&s.conn, &at(HR, now()), id).unwrap();
    assert_eq!(places_at(&s, STAFF, midnight), vec![s.location_1]);
    let p = people::get_person(&s.conn, &at(HR, now()), person).unwrap();
    assert_eq!(p.jobs.len(), 1);
    assert_eq!(p.jobs[0].end_date, None);
    assert!(cancel(&s.conn, &at(HR, now()), id).is_err(), "only once");
    // After the first day a move can't be cancelled.
    let id = move_person(&s.conn, &at(HR, now()), &m).unwrap();
    assert!(cancel(&s.conn, &at(HR, midnight), id).is_err());
}

#[test]
fn access_hr_cant_give_stays_and_goes_to_the_owner() {
    let s = sample();
    let (_, job) = staff_job(&s);
    // A second, company-level-only role at Location 1 that HR can't move.
    s.conn
        .execute(
            "INSERT INTO access_grant (principal, role, node_id, mode, valid_from_ns, created_by, created_at_ns)
             VALUES (?1, 'accountant', ?2, 'operate', 0, 'owner-principal', 0)",
            rusqlite::params![STAFF, s.location_1],
        )
        .unwrap();
    let m = to(&s, job, s.company_a, s.location_2, "2026-12-21");
    let plan = preview(&s.conn, &at(HR, now()), &m).unwrap();
    assert_eq!(plan.access_moving, vec!["staff".to_string()]);
    assert_eq!(plan.access_left, vec!["accountant".to_string()]);
    move_person(&s.conn, &at(HR, now()), &m).unwrap();
    let tasks = crate::tasks::inbox(&s.conn, &at(OWNER, now())).unwrap();
    assert!(tasks.iter().any(|t| t.title.contains("access at")));
}

#[test]
fn ask_plans_a_move_and_links_the_filled_in_form() {
    let s = sample();
    let (person, job) = staff_job(&s);
    let mut red = crate::assistant::Redactor::with_names(vec!["mai sample".into()]);
    let q = red.text("Move Mai Sample to Location 2 from Monday");
    assert!(q.contains("[P1]") && !q.contains("Mai Sample"));
    let out = crate::assistant::run_tool(
        &s.conn,
        &at(HR, now()),
        &mut red,
        "plan_move",
        &serde_json::json!({"person": "[P1]", "place_id": s.location_2, "first_day": "2026-12-21"}),
    );
    assert!(!out.is_error, "{}", out.content);
    assert!(!out.content.contains("Mai Sample"), "names stay redacted");
    assert!(out.content.contains("\"last_day\":\"2026-12-20\""));
    assert_eq!(
        out.link.unwrap().path,
        format!(
            "/admin/people?person={person}&move={job}&to={}&day=2026-12-21",
            s.location_2
        )
    );
    // Nothing was saved.
    assert!(list(&s.conn, &at(HR, now()), person).unwrap().is_empty());
    // Staff can't plan moves.
    let out = crate::assistant::run_tool(
        &s.conn,
        &at(STAFF, now()),
        &mut red,
        "plan_move",
        &serde_json::json!({"person": "[P1]", "place_id": s.location_2, "first_day": "2026-12-21"}),
    );
    assert!(out.is_error);
}
