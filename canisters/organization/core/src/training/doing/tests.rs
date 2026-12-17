use super::super::{publish, save, Plan, Question, Step, StepKind};
use super::*;
use crate::announcements::Audience;
use crate::fixture::*;

// 2027-11-10 (a Wednesday) 12:00 UTC.
const WED: u64 = 1_825_848_000 * 1_000_000_000;
const DAY: u64 = 86_400 * 1_000_000_000;

fn at(actor: &str, now: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns: now,
    }
}

fn step(kind: StepKind, title: &str) -> Step {
    Step {
        kind,
        title: title.into(),
        body: "Do it like this.".into(),
        file_id: None,
        url: (kind == StepKind::Watch).then(|| "https://youtu.be/abc".to_string()),
        minutes: 5,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
    }
}

fn quiz(pass: u32, tries: u32) -> Step {
    Step {
        pass_mark: pass,
        max_tries: tries,
        questions: vec![
            Question {
                prompt: "Used file?".into(),
                answers: vec!["Reuse".into(), "Throw away".into()],
                right: 1,
            },
            Question {
                prompt: "Soak time?".into(),
                answers: vec!["A dip".into(), "The label's time".into()],
                right: 1,
            },
        ],
        ..step(StepKind::Quiz, "Check what you learned")
    }
}

struct World {
    s: Sample,
    mai: i64,
}

/// Mai (STAFF) at place 1 with a job and a principal; MANAGER manages place 1.
fn world() -> World {
    let s = sample();
    let c = &s.conn;
    c.execute(
        "INSERT INTO person (principal, display_name, work_email, updated_by, updated_at_ns)
         VALUES (?1, 'Mai', NULL, 'test', 0)",
        [STAFF],
    )
    .unwrap();
    let mai = c.last_insert_rowid();
    c.execute(
        "INSERT INTO person (principal, display_name, updated_by, updated_at_ns) VALUES (?1, 'Tina Vo', 'test', 0)",
        [MANAGER],
    )
    .unwrap();
    c.execute(
        "INSERT INTO job (person_id, company_id, location_id, start_date, pay_type, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, '2027-01-01', 'hourly', 'test', 0)",
        params![mai, s.company_a, s.location_1],
    )
    .unwrap();
    World { s, mai }
}

fn publish_plan(w: &World, steps: Vec<Step>, repeat: Option<u32>) -> i64 {
    let o = at(OWNER, WED);
    let plan = Plan {
        title: "Tool cleaning".into(),
        audience: Audience {
            places: vec![w.s.location_1],
            ..Default::default()
        },
        due_new_days: Some(7),
        due_fixed: Some("2027-11-12".into()),
        repeat_months: repeat,
        steps,
    };
    let id = save(&w.s.conn, &o, None, &plan).unwrap();
    publish(&w.s.conn, &o, id, false, false).unwrap();
    id
}

fn tasks_for(c: &Connection, who: &str, kind: &str) -> i64 {
    c.query_row(
        "SELECT count(*) FROM task WHERE assignee = ?1 AND record LIKE ?2 || ':%' AND done_at_ns IS NULL",
        params![who, kind],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn steps_open_in_order_and_resume_where_she_stopped() {
    let w = world();
    publish_plan(
        &w,
        vec![
            step(StepKind::Read, "Why"),
            step(StepKind::Watch, "Video"),
            step(StepKind::Read, "Rules"),
        ],
        None,
    );
    let me = at(STAFF, WED);
    let mine = super::mine(&w.s.conn, &me).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(
        (mine[0].steps, mine[0].steps_done, mine[0].late_days),
        (3, 0, 0)
    );
    let id = mine[0].id;
    let c = open(&w.s.conn, &me, id).unwrap();
    assert_eq!(
        c.steps.iter().map(|s| s.state).collect::<Vec<_>>(),
        [StepState::Now, StepState::Later, StepState::Later]
    );
    assert!(
        step_done(&w.s.conn, &me, id, 1).is_err(),
        "can't skip ahead"
    );
    step_done(&w.s.conn, &me, id, 0).unwrap();
    // Two phones: the same tap again is refused, nothing breaks.
    assert!(step_done(&w.s.conn, &me, id, 0).is_err());
    // Four days late on Nov 16, resuming at step 2.
    let later = at(STAFF, WED + 6 * DAY);
    let c = open(&w.s.conn, &later, id).unwrap();
    assert_eq!(c.late_days, 4);
    assert_eq!(c.steps[1].state, StepState::Now);
    assert_eq!(super::mine(&w.s.conn, &later).unwrap()[0].steps_done, 1);
}

#[test]
fn a_quiz_locks_after_the_last_try_and_asks_the_manager() {
    let w = world();
    publish_plan(&w, vec![quiz(2, 3)], None);
    let me = at(STAFF, WED);
    let id = super::mine(&w.s.conn, &me).unwrap()[0].id;
    let c = open(&w.s.conn, &me, id).unwrap();
    // The right answers never reach the phone: only prompts and answers.
    assert_eq!(c.steps[0].questions[0].answers.len(), 2);
    let r = answer_quiz(&w.s.conn, &me, id, 0, &[1, 0]).unwrap();
    assert_eq!(
        (r.score, r.passed, r.tries_left, r.locked),
        (1, false, Some(2), false)
    );
    assert_eq!(r.copy.steps[0].state, StepState::Now);
    answer_quiz(&w.s.conn, &me, id, 0, &[0, 0]).unwrap();
    let r = answer_quiz(&w.s.conn, &me, id, 0, &[1, 0]).unwrap();
    assert!(r.locked);
    assert_eq!(r.copy.steps[0].state, StepState::Locked);
    assert_eq!(tasks_for(&w.s.conn, MANAGER, "training_reset"), 1);
    assert!(
        answer_quiz(&w.s.conn, &me, id, 0, &[1, 1]).is_err(),
        "locked until reset"
    );
    assert!(answer_quiz(&w.s.conn, &me, id, 0, &[1]).is_err());
}

#[test]
fn passing_the_quiz_finishes_the_program_and_adds_minutes_off_the_clock() {
    let w = world();
    publish_plan(&w, vec![step(StepKind::Read, "Why"), quiz(2, 3)], None);
    let me = at(STAFF, WED);
    let id = super::mine(&w.s.conn, &me).unwrap()[0].id;
    step_done(&w.s.conn, &me, id, 0).unwrap();
    let r = answer_quiz(&w.s.conn, &me, id, 1, &[1, 1]).unwrap();
    assert!(r.passed && r.copy.completed_at_ns.is_some());
    // Not clocked in: 10 minutes go to the manager as a time fix.
    let (reason, start, end): (String, i64, i64) =
        w.s.conn
            .query_row(
                "SELECT reason, start_ns, end_ns FROM time_fix WHERE person_id = ?1",
                [w.mai],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
    assert!(reason.contains("Training: Tool cleaning (10 minutes)"));
    assert_eq!((end - start) as u64, 10 * 60 * 1_000_000_000);
    let mine = super::mine(&w.s.conn, &me).unwrap();
    assert!(mine[0].completed_at_ns.is_some());
    assert!(step_done(&w.s.conn, &me, id, 0).is_err(), "finished");
}

#[test]
fn training_started_on_the_clock_adds_no_time_fix() {
    let w = world();
    publish_plan(&w, vec![step(StepKind::Read, "Why")], None);
    let job: i64 =
        w.s.conn
            .query_row("SELECT id FROM job WHERE person_id = ?1", [w.mai], |r| {
                r.get(0)
            })
            .unwrap();
    w.s.conn
        .execute(
            "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, created_by, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, 'test', 'test', ?4)",
            params![w.mai, job, w.s.location_1, (WED - 3600 * 1_000_000_000) as i64],
        )
        .unwrap();
    let me = at(STAFF, WED);
    let id = super::mine(&w.s.conn, &me).unwrap()[0].id;
    assert!(open(&w.s.conn, &me, id).unwrap().on_clock);
    step_done(&w.s.conn, &me, id, 0).unwrap();
    let n: i64 =
        w.s.conn
            .query_row("SELECT count(*) FROM time_fix", [], |r| r.get(0))
            .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn show_a_manager_waits_and_later_steps_still_open() {
    let w = world();
    publish_plan(
        &w,
        vec![
            step(StepKind::Show, "Disinfect a full set"),
            step(StepKind::Read, "Rules"),
        ],
        None,
    );
    let me = at(STAFF, WED);
    let id = super::mine(&w.s.conn, &me).unwrap()[0].id;
    let c = open(&w.s.conn, &me, id).unwrap();
    // HR (no person row, shown by principal) and the place manager can sign off.
    assert!(c.sign_off_by.contains(&"Tina Vo".to_string()));
    let c = step_done(&w.s.conn, &me, id, 0).unwrap();
    assert_eq!(c.steps[0].state, StepState::Waiting);
    assert_eq!(c.steps[1].state, StepState::Now);
    assert_eq!(tasks_for(&w.s.conn, MANAGER, "training_signoff"), 1);
    let c = step_done(&w.s.conn, &me, id, 1).unwrap();
    assert!(c.completed_at_ns.is_none(), "waits for the sign-off");
}

#[test]
fn a_repeating_program_gives_a_new_copy_months_later() {
    let w = world();
    let program = publish_plan(&w, vec![step(StepKind::Read, "Why")], Some(12));
    let me = at(STAFF, WED);
    let id = super::mine(&w.s.conn, &me).unwrap()[0].id;
    step_done(&w.s.conn, &me, id, 0).unwrap();
    let mine = super::mine(&w.s.conn, &me).unwrap();
    assert_eq!(mine.len(), 2);
    assert_eq!(mine[0].due_date, "2028-11-10");
    assert!(mine[0].completed_at_ns.is_none() && mine[1].completed_at_ns.is_some());
    assert_eq!(mine[0].program_id, program);
}

#[test]
fn nobody_opens_someone_elses_copy() {
    let w = world();
    publish_plan(&w, vec![step(StepKind::Read, "Why")], None);
    let id = super::mine(&w.s.conn, &at(STAFF, WED)).unwrap()[0].id;
    assert!(open(&w.s.conn, &at(MANAGER, WED), id).is_err());
    assert!(step_done(&w.s.conn, &at(MANAGER, WED), id, 0).is_err());
    assert!(super::mine(&w.s.conn, &at(STRANGER, WED)).is_err());
}
