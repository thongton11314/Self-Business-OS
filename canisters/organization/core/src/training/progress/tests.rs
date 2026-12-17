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
        url: None,
        minutes: 5,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id: None,
    }
}

fn quiz() -> Step {
    Step {
        pass_mark: 1,
        max_tries: 1,
        questions: vec![Question {
            prompt: "Used file?".into(),
            answers: vec!["Reuse".into(), "Throw away".into()],
            right: 1,
        }],
        ..step(StepKind::Quiz, "Check what you learned")
    }
}

struct World {
    s: Sample,
    mai: i64,
}

/// Mai (STAFF) and Tina (MANAGER, who manages place 1) both work at place 1;
/// Cam works at place 2.
fn world() -> World {
    let s = sample();
    let c = &s.conn;
    let add = |principal: Option<&str>, name: &str, place: i64| -> i64 {
        c.execute(
            "INSERT INTO person (principal, display_name, updated_by, updated_at_ns) VALUES (?1, ?2, 'test', 0)",
            params![principal, name],
        )
        .unwrap();
        let id = c.last_insert_rowid();
        c.execute(
            "INSERT INTO job (person_id, company_id, location_id, start_date, pay_type, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, '2027-01-01', 'hourly', 'test', 0)",
            params![id, s.company_a, place],
        )
        .unwrap();
        id
    };
    let mai = add(Some(STAFF), "Mai", s.location_1);
    add(Some(MANAGER), "Tina Vo", s.location_1);
    add(None, "Cam", s.location_2);
    World { s, mai }
}

fn publish_plan(
    w: &World,
    title: &str,
    steps: Vec<Step>,
    places: Vec<i64>,
    repeat: Option<u32>,
) -> i64 {
    let o = at(OWNER, WED);
    let plan = Plan {
        title: title.into(),
        audience: Audience {
            places,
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

fn copy_of(w: &World, who: &str) -> i64 {
    doing::mine(&w.s.conn, &at(who, WED)).unwrap()[0].id
}

fn open_tasks(c: &Connection, who: &str, kind: &str) -> i64 {
    c.query_row(
        "SELECT count(*) FROM task WHERE assignee = ?1 AND record LIKE ?2 || ':%' AND done_at_ns IS NULL",
        params![who, kind],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn the_grid_shows_each_person_by_program() {
    let w = world();
    let l1 = w.s.location_1;
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Read, "Why")],
        vec![l1, w.s.location_2],
        None,
    );
    publish_plan(
        &w,
        "Front desk",
        vec![step(StepKind::Read, "Book")],
        vec![l1],
        None,
    );
    let m = at(MANAGER, WED);
    let g = grid(&w.s.conn, &m, l1).unwrap();
    assert_eq!(
        g.columns
            .iter()
            .map(|c| c.title.as_str())
            .collect::<Vec<_>>(),
        ["Tool cleaning", "Front desk"]
    );
    assert_eq!(
        g.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["Mai", "Tina Vo"]
    );
    assert!(g
        .rows
        .iter()
        .all(|r| r.cells.iter().all(|c| c.status == CellStatus::NotStarted)));
    // Mai finishes tool cleaning; four days after it was due, Front desk is late.
    doing::step_done(&w.s.conn, &at(STAFF, WED), copy_of(&w, STAFF), 0).unwrap();
    let g = grid(&w.s.conn, &at(MANAGER, WED + 6 * DAY), l1).unwrap();
    let mai = &g.rows[0];
    assert_eq!(mai.cells[0].status, CellStatus::Done);
    assert_eq!(mai.cells[0].date.as_deref(), Some("2027-11-10"));
    assert_eq!(
        (mai.cells[1].status, mai.cells[1].late_days),
        (CellStatus::Late, 4)
    );
    assert_eq!(g.late.len(), 3, "Mai's front desk and both of Tina's");
    // The manager sees only their place; a stranger sees none.
    assert!(grid(&w.s.conn, &m, w.s.location_2).is_err());
    assert!(grid(&w.s.conn, &at(STAFF, WED), l1).is_err());
    assert!(grid(&w.s.conn, &at(OWNER, WED), w.s.location_2).is_ok());
    assert_eq!(places(&w.s.conn, &m).unwrap(), vec![l1]);
}

#[test]
fn a_manager_signs_off_with_a_note_and_the_request_leaves_needs_you() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Show, "Disinfect a full set")],
        vec![w.s.location_1],
        None,
    );
    let id = copy_of(&w, STAFF);
    doing::step_done(&w.s.conn, &at(STAFF, WED), id, 0).unwrap();
    assert_eq!(open_tasks(&w.s.conn, MANAGER, "training_signoff"), 1);
    let g = grid(&w.s.conn, &at(MANAGER, WED), w.s.location_1).unwrap();
    assert_eq!(g.sign_offs.len(), 1);
    assert!(g.sign_offs[0].can_sign && g.sign_offs[0].person == "Mai");
    assert_eq!(g.rows[0].cells[0].status, CellStatus::SignOff);
    assert!(sign_off(&w.s.conn, &at(STRANGER, WED), id, 0, None).is_err());
    sign_off(
        &w.s.conn,
        &at(MANAGER, WED),
        id,
        0,
        Some("Watched on Dec 16, all good"),
    )
    .unwrap();
    assert_eq!(open_tasks(&w.s.conn, MANAGER, "training_signoff"), 0);
    let (by, note): (String, String) =
        w.s.conn
            .query_row(
                "SELECT signed_by, note FROM training_progress WHERE assignment_id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
    assert_eq!(
        (by.as_str(), note.as_str()),
        (MANAGER, "Watched on Dec 16, all good")
    );
    // Every step done: finished, and the minutes go to Mai's timesheet, not Tina's.
    assert!(doing::mine(&w.s.conn, &at(STAFF, WED)).unwrap()[0]
        .completed_at_ns
        .is_some());
    let fix_for: i64 =
        w.s.conn
            .query_row("SELECT person_id FROM time_fix", [], |r| r.get(0))
            .unwrap();
    assert_eq!(fix_for, w.mai);
    assert!(
        sign_off(&w.s.conn, &at(MANAGER, WED), id, 0, None).is_err(),
        "not waiting any more"
    );
    let csv = csv(&w.s.conn, &at(MANAGER, WED), w.s.location_1).unwrap();
    assert!(
        csv.lines()
            .any(|l| l.starts_with("Mai,,Tool cleaning,1,Done,") && l.ends_with("Tina Vo")),
        "{csv}"
    );
}

#[test]
fn nobody_signs_off_their_own_and_not_yet_sends_it_back() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Show, "Disinfect")],
        vec![w.s.location_1],
        None,
    );
    let tina = copy_of(&w, MANAGER);
    doing::step_done(&w.s.conn, &at(MANAGER, WED), tina, 0).unwrap();
    let g = grid(&w.s.conn, &at(MANAGER, WED), w.s.location_1).unwrap();
    assert!(
        !g.sign_offs
            .iter()
            .find(|s| s.person == "Tina Vo")
            .unwrap()
            .can_sign
    );
    assert!(matches!(
        sign_off(&w.s.conn, &at(MANAGER, WED), tina, 0, None),
        Err(CoreError::Denied(_))
    ));
    sign_off(&w.s.conn, &at(HR, WED), tina, 0, None).unwrap();

    let mai = copy_of(&w, STAFF);
    doing::step_done(&w.s.conn, &at(STAFF, WED), mai, 0).unwrap();
    not_yet(&w.s.conn, &at(MANAGER, WED), mai, 0).unwrap();
    assert_eq!(open_tasks(&w.s.conn, MANAGER, "training_signoff"), 0);
    let c = doing::open(&w.s.conn, &at(STAFF, WED), mai).unwrap();
    assert_eq!(c.steps[0].state, StepState::Now);
}

#[test]
fn a_manager_lets_someone_try_a_locked_quiz_again() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![quiz()],
        vec![w.s.location_1],
        None,
    );
    let id = copy_of(&w, STAFF);
    let r = doing::answer_quiz(&w.s.conn, &at(STAFF, WED), id, 0, &[0]).unwrap();
    assert!(r.locked);
    let g = grid(&w.s.conn, &at(MANAGER, WED), w.s.location_1).unwrap();
    assert_eq!(
        (g.locked.len(), g.rows[0].cells[0].status),
        (1, CellStatus::Locked)
    );
    assert!(reset_quiz(&w.s.conn, &at(STRANGER, WED), id, 0).is_err());
    reset_quiz(&w.s.conn, &at(MANAGER, WED), id, 0).unwrap();
    assert_eq!(open_tasks(&w.s.conn, MANAGER, "training_reset"), 0);
    assert!(
        doing::answer_quiz(&w.s.conn, &at(STAFF, WED), id, 0, &[1])
            .unwrap()
            .passed
    );
}

#[test]
fn remind_goes_once_a_day() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Read, "Why")],
        vec![w.s.location_1],
        None,
    );
    let id = copy_of(&w, STAFF);
    let later = WED + 6 * DAY;
    remind(&w.s.conn, &at(MANAGER, later), id).unwrap();
    assert!(remind(&w.s.conn, &at(MANAGER, later + 3600 * 1_000_000_000), id).is_err());
    let g = grid(&w.s.conn, &at(MANAGER, later), w.s.location_1).unwrap();
    assert!(g.late.iter().find(|l| l.copy_id == id).unwrap().reminded);
    remind(&w.s.conn, &at(MANAGER, later + DAY), id).unwrap();
    assert!(remind(&w.s.conn, &at(STRANGER, later + 2 * DAY), id).is_err());
}

#[test]
fn refreshers_remind_at_60_30_and_7_days_then_expire() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Read, "Why")],
        vec![w.s.location_1],
        Some(12),
    );
    let id = copy_of(&w, STAFF);
    doing::step_done(&w.s.conn, &at(STAFF, WED), id, 0).unwrap();
    // The next copy is due 2028-11-10.
    let next: i64 =
        w.s.conn
            .query_row(
                "SELECT id FROM training_assignment WHERE reason = 'repeat'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    let due = WED + 366 * DAY;
    assert_eq!(remind_due(&w.s.conn, due - 100 * DAY).unwrap(), 0);
    assert_eq!(remind_due(&w.s.conn, due - 60 * DAY).unwrap(), 1);
    assert_eq!(
        remind_due(&w.s.conn, due - 59 * DAY).unwrap(),
        0,
        "not again"
    );
    assert_eq!(remind_due(&w.s.conn, due - 30 * DAY).unwrap(), 1);
    assert_eq!(remind_due(&w.s.conn, due - 7 * DAY).unwrap(), 1);
    assert_eq!(remind_due(&w.s.conn, due - 6 * DAY).unwrap(), 0);
    assert_eq!(open_tasks(&w.s.conn, MANAGER, "training_late"), 3);
    // On the day after it lapses: one more, and the cell is Expired.
    assert_eq!(remind_due(&w.s.conn, due + DAY).unwrap(), 1);
    assert_eq!(remind_due(&w.s.conn, due + 2 * DAY).unwrap(), 0);
    let g = grid(&w.s.conn, &at(MANAGER, due + DAY), w.s.location_1).unwrap();
    let cell = &g.rows[0].cells[0];
    assert_eq!(
        (cell.copy_id, cell.status),
        (Some(next), CellStatus::Expired)
    );
    assert!(g.late.iter().any(|l| l.copy_id == next && l.expired));
}

#[test]
fn a_refresher_found_late_sends_only_the_nearest_reminder() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Read, "Why")],
        vec![w.s.location_1],
        Some(12),
    );
    doing::step_done(&w.s.conn, &at(STAFF, WED), copy_of(&w, STAFF), 0).unwrap();
    let due = WED + 366 * DAY;
    assert_eq!(remind_due(&w.s.conn, due - 5 * DAY).unwrap(), 1);
    assert_eq!(open_tasks(&w.s.conn, MANAGER, "training_late"), 1);
    assert_eq!(remind_due(&w.s.conn, due - 4 * DAY).unwrap(), 0);
}

#[test]
fn csv_cells_never_start_a_formula() {
    assert_eq!(csv_field("=SUM(A1)"), "'=SUM(A1)");
    assert_eq!(csv_field("Vo, Tina"), "\"Vo, Tina\"");
}

#[test]
fn the_schedule_warns_about_late_or_expired_training_only() {
    let w = world();
    publish_plan(
        &w,
        "Tool cleaning",
        vec![step(StepKind::Read, "Why")],
        vec![w.s.location_1],
        Some(12),
    );
    let m = at(MANAGER, WED);
    assert!(
        overdue_at(&w.s.conn, &m, w.s.location_1)
            .unwrap()
            .is_empty(),
        "not due yet"
    );
    doing::step_done(&w.s.conn, &at(STAFF, WED), copy_of(&w, STAFF), 0).unwrap();
    let later = at(MANAGER, WED + 6 * DAY);
    // Tina is late; Mai finished.
    let o = overdue_at(&w.s.conn, &later, w.s.location_1).unwrap();
    assert_eq!(o.len(), 1);
    assert_ne!(o[0].0, w.mai);
    assert_eq!(
        (o[0].1.clone(), o[0].2),
        (vec!["Tool cleaning".to_string()], false)
    );
    // A year on, Mai's refresher lapsed: expired.
    let o = overdue_at(&w.s.conn, &at(MANAGER, WED + 370 * DAY), w.s.location_1).unwrap();
    let mai = o.iter().find(|x| x.0 == w.mai).unwrap();
    assert!(mai.2);
    let week = crate::schedule::week(&w.s.conn, &later, w.s.location_1, "2027-11-16").unwrap();
    assert_eq!(week.training.len(), 1);
}
