use super::*;
use crate::catalogs::PayType;
use crate::fixture::*;
use crate::people::{self, JobInput};

// 2027-11-10 (a Wednesday) 12:00 UTC.
const WED: u64 = 1_825_848_000 * 1_000_000_000;
const DAY: u64 = 86_400 * 1_000_000_000;

fn at(actor: &str, now: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns: now,
    }
}

struct World {
    s: Sample,
    tech: i64,
    mai: i64,
    kim: i64,
}

fn title(conn: &Connection, name: &str) -> i64 {
    conn.execute(
        "INSERT INTO job_title (name, pay_type, billable, default_role, updated_by, updated_at_ns)
         VALUES (?1, 'hourly', 0, 'staff', 'test', 0)",
        [name],
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn person(conn: &Connection, principal: Option<&str>, name: &str, email: Option<&str>) -> i64 {
    conn.execute(
        "INSERT INTO person (principal, display_name, work_email, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, 'test', 0)",
        params![principal, name, email],
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn job(
    conn: &Connection,
    p: i64,
    company: i64,
    place: i64,
    t: i64,
    start: &str,
    end: Option<&str>,
) {
    conn.execute(
        "INSERT INTO job (person_id, company_id, location_id, job_title_id, start_date, end_date,
             pay_type, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'hourly', 'test', 0)",
        params![p, company, place, t, start, end],
    )
    .unwrap();
}

/// Mai and Bao at place 1 (tech, front desk), Kim at place 2 (tech) in
/// company A, Lan at place 3 in company B, Old left in June.
fn world() -> World {
    let s = sample();
    let c = &s.conn;
    let tech = title(c, "Nail technician");
    let desk = title(c, "Front desk");
    let mai = person(c, Some(STAFF), "Mai", Some("mai@example.com"));
    let bao = person(c, Some("bao"), "Bao", None);
    let kim = person(c, Some("kim"), "Kim", Some("kim@example.com"));
    let lan = person(c, None, "Lan", Some("lan@example.com"));
    let old = person(c, Some("old"), "Old", Some("old@example.com"));
    job(c, mai, s.company_a, s.location_1, tech, "2027-01-01", None);
    job(c, bao, s.company_a, s.location_1, desk, "2027-01-01", None);
    job(c, kim, s.company_a, s.location_2, tech, "2027-01-01", None);
    job(c, lan, s.company_b, s.location_3, tech, "2027-01-01", None);
    job(
        c,
        old,
        s.company_a,
        s.location_1,
        tech,
        "2026-01-01",
        Some("2027-06-30"),
    );
    World { s, tech, mai, kim }
}

fn read_step(t: &str) -> Step {
    Step {
        kind: StepKind::Read,
        title: t.into(),
        body: "Clean every tool after each client.".into(),
        file_id: None,
        url: None,
        minutes: 5,
        pass_mark: 0,
        max_tries: 0,
        questions: vec![],
        doc_id: None,
    }
}

fn plan(a: Audience) -> Plan {
    Plan {
        title: "Tool cleaning".into(),
        audience: a,
        due_new_days: Some(7),
        due_fixed: None,
        repeat_months: Some(12),
        steps: vec![read_step("Why we disinfect")],
    }
}

fn place(p: i64) -> Audience {
    Audience {
        places: vec![p],
        ..Default::default()
    }
}

fn copies(c: &Connection, id: i64) -> Vec<(i64, u32, String, bool, bool)> {
    c.prepare(
        "SELECT person_id, version, due_date, completed_at_ns IS NOT NULL, closed_at_ns IS NOT NULL
         FROM training_assignment WHERE program_id = ?1 ORDER BY person_id, id",
    )
    .unwrap()
    .query_map([id], |r| {
        Ok((
            r.get(0)?,
            r.get::<_, i64>(1)? as u32,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
        ))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

fn outbox(c: &Connection) -> i64 {
    c.query_row(
        "SELECT count(*) FROM email_outbox WHERE kind = 'training'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn finish(c: &Connection, id: i64, person: i64) {
    c.execute(
        "UPDATE training_assignment SET completed_at_ns = 1, completed_version = version
         WHERE program_id = ?1 AND person_id = ?2 AND completed_at_ns IS NULL AND closed_at_ns IS NULL",
        params![id, person],
    )
    .unwrap();
}

#[test]
fn owner_publishes_for_nail_technicians_and_each_gets_one_copy() {
    let w = world();
    let o = at(OWNER, WED);
    let a = Audience {
        job_titles: vec![w.tech],
        ..Default::default()
    };
    let id = save(&w.s.conn, &o, None, &plan(a)).unwrap();
    // A draft assigns nobody.
    assert!(copies(&w.s.conn, id).is_empty());
    let p = preview_publish(&w.s.conn, &o, id).unwrap();
    assert!(p.first);
    assert_eq!((p.reach, p.finished, p.working), (3, 0, 0));
    assert_eq!(p.due_now, "2027-11-17");
    assert_eq!(publish(&w.s.conn, &o, id, false, true).unwrap(), 3);
    let c = copies(&w.s.conn, id);
    assert_eq!(
        c.len(),
        3,
        "Mai, Kim and Lan; not Bao (front desk) or Old (left)"
    );
    assert!(c.iter().all(|x| x.1 == 1 && x.2 == "2027-11-17"));
    // Mai, Kim and Lan have work emails: one each.
    assert_eq!(outbox(&w.s.conn), 3);
    let body: String =
        w.s.conn
            .query_row(
                "SELECT body_text FROM email_outbox WHERE kind = 'training' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert!(body.contains("Tool cleaning") && !body.contains("Clean every tool"));
    let l = list(&w.s.conn, &o).unwrap();
    assert_eq!(
        (l[0].assigned, l[0].done, l[0].late, l[0].steps),
        (3, 0, 0, 1)
    );
    assert_eq!(l[0].status, "published");
}

#[test]
fn a_fixed_date_applies_to_people_already_here() {
    let w = world();
    let o = at(OWNER, WED);
    let mut p = plan(place(w.s.location_1));
    p.due_fixed = Some("2027-12-31".into());
    let id = save(&w.s.conn, &o, None, &p).unwrap();
    publish(&w.s.conn, &o, id, false, false).unwrap();
    assert!(copies(&w.s.conn, id).iter().all(|c| c.2 == "2027-12-31"));
    assert_eq!(outbox(&w.s.conn), 0, "notifications off");
}

#[test]
fn small_fix_keeps_finished_people_and_again_reassigns_everyone() {
    let w = world();
    let o = at(OWNER, WED);
    let id = save(&w.s.conn, &o, None, &plan(place(w.s.location_1))).unwrap();
    publish(&w.s.conn, &o, id, false, false).unwrap();
    finish(&w.s.conn, id, w.mai);
    // A small fix: Mai stays done; Bao, part-way, moves to version 2.
    let mut p2 = plan(place(w.s.location_1));
    p2.steps.push(read_step("Storing tools"));
    save(&w.s.conn, &o, Some(id), &p2).unwrap();
    let pv = preview_publish(&w.s.conn, &o, id).unwrap();
    assert_eq!(
        (pv.version, pv.first, pv.finished, pv.working),
        (2, false, 1, 1)
    );
    assert_eq!(publish(&w.s.conn, &o, id, false, false).unwrap(), 2);
    let c = copies(&w.s.conn, id);
    assert_eq!(c.len(), 2);
    assert!(c.iter().any(|x| x.0 == w.mai && x.1 == 1 && x.3));
    assert!(c.iter().any(|x| x.0 != w.mai && x.1 == 2 && !x.3));
    // Everyone does it again: Mai's completion stays on record, both get v3.
    save(&w.s.conn, &o, Some(id), &p2).unwrap();
    assert_eq!(publish(&w.s.conn, &o, id, true, false).unwrap(), 2);
    let c = copies(&w.s.conn, id);
    assert_eq!(c.iter().filter(|x| x.1 == 3 && !x.3 && !x.4).count(), 2);
    assert!(
        c.iter().any(|x| x.0 == w.mai && x.3),
        "earlier completion kept"
    );
    assert_eq!(
        c.iter().filter(|x| x.4).count(),
        1,
        "Bao's open v2 copy closed"
    );
    let l = list(&w.s.conn, &o).unwrap();
    assert_eq!((l[0].assigned, l[0].done), (2, 0));
}

#[test]
fn publishing_needs_a_draft_steps_and_people() {
    let w = world();
    let o = at(OWNER, WED);
    let mut empty = plan(place(w.s.location_1));
    empty.steps.clear();
    let id = save(&w.s.conn, &o, None, &empty).unwrap();
    assert!(
        publish(&w.s.conn, &o, id, false, false).is_err(),
        "no steps"
    );
    let nobody = Audience {
        places: vec![w.s.location_3],
        job_titles: vec![title(&w.s.conn, "Barista")],
        ..Default::default()
    };
    let id2 = save(&w.s.conn, &o, None, &plan(nobody)).unwrap();
    assert!(
        publish(&w.s.conn, &o, id2, false, false).is_err(),
        "nobody matches"
    );
    let id3 = save(&w.s.conn, &o, None, &plan(place(w.s.location_1))).unwrap();
    publish(&w.s.conn, &o, id3, false, false).unwrap();
    assert!(
        publish(&w.s.conn, &o, id3, false, false).is_err(),
        "no changes to publish"
    );
}

#[test]
fn new_hires_moves_and_titles_get_matching_programs_by_themselves() {
    let w = world();
    let o = at(OWNER, WED);
    let id = save(&w.s.conn, &o, None, &plan(place(w.s.location_1))).unwrap();
    publish(&w.s.conn, &o, id, false, false).unwrap();
    // A hire starting at place 1 in two weeks: due 7 days after the start.
    let new = person(&w.s.conn, Some("new"), "Newbie", Some("new@example.com"));
    let hire = JobInput {
        id: None,
        person_id: new,
        company_id: w.s.company_a,
        location_id: Some(w.s.location_1),
        job_title_id: Some(w.tech),
        manager_id: None,
        start_date: "2027-11-24".into(),
        end_date: None,
        pay_type: PayType::Hourly,
        remote: None,
    };
    people::save_job(&w.s.conn, &o, &hire).unwrap();
    let c = copies(&w.s.conn, id);
    assert!(c.iter().any(|x| x.0 == new && x.2 == "2027-12-01"));
    assert_eq!(outbox(&w.s.conn), 1);
    // Saving the job again (a title change) keeps the one copy.
    people::save_job(
        &w.s.conn,
        &o,
        &JobInput {
            id: Some(job_id(&w.s.conn, new)),
            ..hire.clone()
        },
    )
    .unwrap();
    assert_eq!(
        copies(&w.s.conn, id).iter().filter(|x| x.0 == new).count(),
        1
    );
    // Kim moves to place 1: a second job there gives her the program.
    let later = at(OWNER, WED + DAY);
    people::save_job(
        &w.s.conn,
        &later,
        &JobInput {
            person_id: w.kim,
            start_date: "2027-11-11".into(),
            ..hire.clone()
        },
    )
    .unwrap();
    assert!(copies(&w.s.conn, id)
        .iter()
        .any(|x| x.0 == w.kim && x.2 == "2027-11-18"));
    // Someone finished stays finished when their job changes.
    finish(&w.s.conn, id, w.kim);
    people::save_job(
        &w.s.conn,
        &later,
        &JobInput {
            id: Some(job_id_at(&w.s.conn, w.kim, w.s.location_1)),
            person_id: w.kim,
            start_date: "2027-11-11".into(),
            job_title_id: None,
            ..hire
        },
    )
    .unwrap();
    assert_eq!(
        copies(&w.s.conn, id)
            .iter()
            .filter(|x| x.0 == w.kim)
            .count(),
        1
    );
}

fn job_id(c: &Connection, p: i64) -> i64 {
    c.query_row("SELECT max(id) FROM job WHERE person_id = ?1", [p], |r| {
        r.get(0)
    })
    .unwrap()
}

fn job_id_at(c: &Connection, p: i64, place: i64) -> i64 {
    c.query_row(
        "SELECT id FROM job WHERE person_id = ?1 AND location_id = ?2",
        [p, place],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn archived_and_draft_programs_assign_nobody() {
    let w = world();
    let o = at(OWNER, WED);
    let draft_only = save(&w.s.conn, &o, None, &plan(place(w.s.location_1))).unwrap();
    let live = save(&w.s.conn, &o, None, &plan(place(w.s.location_1))).unwrap();
    publish(&w.s.conn, &o, live, false, false).unwrap();
    archive(&w.s.conn, &o, live).unwrap();
    assert!(
        copies(&w.s.conn, live).iter().all(|c| c.4),
        "open copies closed"
    );
    assert!(save(&w.s.conn, &o, Some(live), &plan(place(w.s.location_1))).is_err());
    let new = person(&w.s.conn, None, "Newbie", None);
    assert_eq!(assign_person(&w.s.conn, &o, new).unwrap(), 0);
    job(
        &w.s.conn,
        new,
        w.s.company_a,
        w.s.location_1,
        w.tech,
        "2027-11-01",
        None,
    );
    assert_eq!(assign_person(&w.s.conn, &o, new).unwrap(), 0);
    assert!(copies(&w.s.conn, draft_only).is_empty());
    assert!(list(&w.s.conn, &o).unwrap().iter().all(|s| s.id != live));
}

#[test]
fn a_manager_builds_for_their_place_only_and_cant_edit_the_owners() {
    let w = world();
    let m = at(MANAGER, WED);
    let mine = save(&w.s.conn, &m, None, &plan(place(w.s.location_1))).unwrap();
    assert_eq!(publish(&w.s.conn, &m, mine, false, false).unwrap(), 2);
    assert!(matches!(
        save(&w.s.conn, &m, None, &plan(place(w.s.location_2))),
        Err(CoreError::Denied(_))
    ));
    assert!(save(&w.s.conn, &m, None, &plan(Audience::default())).is_err());
    // The owner's program for place 1: the manager sees it but can't edit it.
    let o = at(OWNER, WED);
    let owners = save(&w.s.conn, &o, None, &plan(place(w.s.location_1))).unwrap();
    publish(&w.s.conn, &o, owners, false, false).unwrap();
    assert!(matches!(
        save(&w.s.conn, &m, Some(owners), &plan(place(w.s.location_1))),
        Err(CoreError::Denied(_))
    ));
    let l = list(&w.s.conn, &m).unwrap();
    assert_eq!(l.len(), 2);
    assert!(l.iter().any(|s| s.id == owners && !s.can_edit));
    assert!(l.iter().any(|s| s.id == mine && s.can_edit));
    // The owner can edit the manager's.
    assert!(save(&w.s.conn, &o, Some(mine), &plan(place(w.s.location_1))).is_ok());
    // A program for everyone shows to the manager too (it covers their place).
    let all = save(&w.s.conn, &o, None, &plan(Audience::default())).unwrap();
    assert!(list(&w.s.conn, &m).unwrap().iter().any(|s| s.id == all));
    // Staff see nothing and change nothing.
    let st = at(STAFF, WED);
    assert!(list(&w.s.conn, &st).unwrap().is_empty());
    assert!(save(&w.s.conn, &st, Some(mine), &plan(place(w.s.location_1))).is_err());
    assert!(get(&w.s.conn, &st, mine).is_err());
}

#[test]
fn hr_builds_within_their_companies() {
    let w = world();
    let h = at(HR, WED);
    let a = Audience {
        companies: vec![w.s.company_a],
        ..Default::default()
    };
    let id = save(&w.s.conn, &h, None, &plan(a)).unwrap();
    assert_eq!(publish(&w.s.conn, &h, id, false, false).unwrap(), 3);
    let b = Audience {
        companies: vec![w.s.company_b],
        ..Default::default()
    };
    assert!(save(&w.s.conn, &h, None, &plan(b)).is_err());
    // HR edits a manager's program at a place in their company.
    let m = at(MANAGER, WED);
    let mine = save(&w.s.conn, &m, None, &plan(place(w.s.location_1))).unwrap();
    assert!(save(&w.s.conn, &h, Some(mine), &plan(place(w.s.location_1))).is_ok());
    // A manager can't edit HR's program for their own place.
    let hrs = save(&w.s.conn, &h, None, &plan(place(w.s.location_1))).unwrap();
    assert!(save(&w.s.conn, &m, Some(hrs), &plan(place(w.s.location_1))).is_err());
}

#[test]
fn steps_are_checked() {
    let w = world();
    let o = at(OWNER, WED);
    let with = |s: Step| {
        let mut p = plan(place(w.s.location_1));
        p.steps = vec![s];
        save(&w.s.conn, &o, None, &p)
    };
    let watch = |url: &str| Step {
        kind: StepKind::Watch,
        url: Some(url.into()),
        body: String::new(),
        ..read_step("Video")
    };
    assert!(with(watch("https://www.youtube.com/watch?v=abc")).is_ok());
    assert!(with(watch("https://youtu.be/abc")).is_ok());
    assert!(with(watch("https://vimeo.com/123")).is_ok());
    assert!(with(watch("https://example.com/video.mp4")).is_err());
    assert!(with(watch("http://youtube.com/watch?v=abc")).is_err());
    assert!(with(watch("https://youtube.com.evil.example/x")).is_err());
    assert!(with(watch("javascript:alert(1)")).is_err());
    let q = |answers: &[&str], right: u32, pass: u32| Step {
        kind: StepKind::Quiz,
        pass_mark: pass,
        max_tries: 3,
        questions: vec![Question {
            prompt: "What do you do with a used file?".into(),
            answers: answers.iter().map(|a| (*a).into()).collect(),
            right,
        }],
        ..read_step("Quiz")
    };
    assert!(with(q(&["Reuse", "Throw away"], 1, 1)).is_ok());
    assert!(with(q(&["Only one"], 0, 1)).is_err());
    assert!(
        with(q(&["A", "B"], 2, 1)).is_err(),
        "right answer out of range"
    );
    assert!(
        with(q(&["A", "B"], 0, 2)).is_err(),
        "pass mark above the questions"
    );
    assert!(with(Step {
        body: String::new(),
        ..read_step("Empty")
    })
    .is_err());
    assert!(with(Step {
        kind: StepKind::Show,
        body: String::new(),
        ..read_step("Show")
    })
    .is_err());
    assert!(with(Step {
        minutes: 999,
        ..read_step("Long")
    })
    .is_err());
    let mut p = plan(place(w.s.location_1));
    p.due_fixed = Some("2020-01-01".into());
    assert!(
        save(&w.s.conn, &o, None, &p).is_err(),
        "due date in the past"
    );
    p.due_fixed = None;
    p.repeat_months = Some(0);
    assert!(save(&w.s.conn, &o, None, &p).is_err());
    p.repeat_months = None;
    p.title = " ".into();
    assert!(save(&w.s.conn, &o, None, &p).is_err());
}

#[test]
fn templates_start_drafts_for_the_callers_people() {
    let w = world();
    for (key, _) in TEMPLATES {
        let id = from_template(&w.s.conn, &at(OWNER, WED), key).unwrap();
        let p = get(&w.s.conn, &at(OWNER, WED), id).unwrap();
        assert_eq!(p.status, "draft");
        assert!(!p.plan.steps.is_empty());
    }
    let m = at(MANAGER, WED);
    let id = from_template(&w.s.conn, &m, "tools").unwrap();
    let p = get(&w.s.conn, &m, id).unwrap();
    assert_eq!(p.plan.audience.places, vec![w.s.location_1]);
    assert_eq!(p.reach, 2);
    assert!(from_template(&w.s.conn, &m, "nope").is_err());
}

#[test]
fn reach_counts_current_and_upcoming_people() {
    let w = world();
    let o = at(OWNER, WED);
    assert_eq!(reach(&w.s.conn, &o, &place(w.s.location_1)).unwrap(), 2);
    let new = person(&w.s.conn, None, "Newbie", None);
    job(
        &w.s.conn,
        new,
        w.s.company_a,
        w.s.location_1,
        w.tech,
        "2027-12-01",
        None,
    );
    assert_eq!(reach(&w.s.conn, &o, &place(w.s.location_1)).unwrap(), 3);
    assert!(reach(&w.s.conn, &at(MANAGER, WED), &place(w.s.location_2)).is_err());
}
