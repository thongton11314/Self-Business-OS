use super::*;
use crate::catalogs::{save_job_title, JobTitle, PayType};
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::hiring::{
    approve, checklists, move_start, my_onboarding, record_last_day, record_last_day_as,
    request_hire, set_task, HireInput,
};
use crate::invitations;
use crate::joining::{progress, Kind as JKind, State, Status, WaitsOn};

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const NEWBIE: &str = "newbie-principal";
const HOUR: u64 = 3_600_000_000_000;
const DAY: u64 = 24 * HOUR;

/// 2026-12-13, noon in Chicago.
fn now() -> u64 {
    local_midnight_ns("2026-12-13", "America/Chicago").unwrap() + 12 * HOUR
}

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

fn nail_tech(s: &Sample) -> i64 {
    save_job_title(
        &s.conn,
        &at(OWNER, now()),
        &JobTitle {
            id: None,
            name: "Nail technician".into(),
            pay_type: PayType::Hourly,
            pay_min_cents: Some(1_600),
            pay_max_cents: Some(2_200),
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: crate::access::Role::Staff,
            archived: false,
        },
    )
    .unwrap()
}

fn hire_input(s: &Sample, title: Option<i64>, start: &str) -> HireInput {
    HireInput {
        company_id: s.company_a,
        location_id: Some(s.location_1),
        person_id: None,
        display_name: "Mai Pham".into(),
        email: None,
        job_title_id: title,
        role: crate::access::Role::Staff,
        pay_type: PayType::Hourly,
        pay_cents: 1_800,
        start_date: start.into(),
    }
}

/// An approved, signed-in hire. Returns (person, starts_at_ns).
fn hired(s: &Sample, title: Option<i64>, start: &str) -> (i64, u64) {
    let id = request_hire(&s.conn, &at(MANAGER, now()), &hire_input(s, title, start)).unwrap();
    // Without a title the pay has no range, so the owner approves.
    let by = if title.is_some() { HR } else { OWNER };
    let ok = approve(&s.conn, &at(by, now()), id, ORIGIN, [7; 32]).unwrap();
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(NEWBIE, now()), &code).unwrap();
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    (ok.person_id, ok.starts_at_ns)
}

fn items(s: &Sample, person: i64, kind: &str) -> Vec<crate::hiring::Task> {
    checklists(&s.conn, &at(HR, now()), person)
        .unwrap()
        .0
        .into_iter()
        .filter(|t| t.kind == kind)
        .collect()
}

fn equipment() -> TemplateItem {
    TemplateItem {
        item: "Equipment ready".into(),
        owner_role: "location_manager".into(),
        due_offset_days: Some(-3),
        needs_review: false,
        tag: None,
    }
}

fn audited(s: &Sample, action: &str) -> i64 {
    s.conn
        .query_row(
            "SELECT COUNT(*) FROM audit_event WHERE action = ?1",
            [action],
            |r| r.get(0),
        )
        .unwrap()
}

#[test]
fn a_title_template_gives_the_item_its_owner_and_due_date() {
    let s = sample();
    let title = nail_tech(&s);
    // Built in until HR saves one.
    let t = template(
        &s.conn,
        &at(HR, now()),
        s.company_a,
        Some(title),
        Kind::Onboarding,
    )
    .unwrap();
    assert_eq!(t.source, "built_in");
    // Only people.manage saves templates.
    assert!(save_template(
        &s.conn,
        &at(MANAGER, now()),
        s.company_a,
        Some(title),
        Kind::Onboarding,
        &[equipment()]
    )
    .is_err());
    save_template(
        &s.conn,
        &at(HR, now()),
        s.company_a,
        Some(title),
        Kind::Onboarding,
        &[equipment()],
    )
    .unwrap();
    assert_eq!(audited(&s, "hr_template.save"), 1);
    let t = template(
        &s.conn,
        &at(HR, now()),
        s.company_a,
        Some(title),
        Kind::Onboarding,
    )
    .unwrap();
    assert_eq!((t.source, t.items.len()), ("title", 1));

    let (person, _) = hired(&s, Some(title), "2026-12-21");
    let got = items(&s, person, "onboarding");
    assert_eq!(got.len(), 1);
    assert_eq!(
        (
            got[0].item.as_str(),
            got[0].owner_role.as_deref(),
            got[0].due_date.as_deref()
        ),
        (
            "Equipment ready",
            Some("location_manager"),
            Some("2026-12-18")
        )
    );

    // Changing the template later leaves the items made.
    save_template(
        &s.conn,
        &at(HR, now()),
        s.company_a,
        Some(title),
        Kind::Onboarding,
        &[],
    )
    .unwrap();
    assert_eq!(items(&s, person, "onboarding").len(), 1);

    // A hire with no title gets the company default, else the built-in list.
    let t = template(&s.conn, &at(HR, now()), s.company_a, None, Kind::Onboarding).unwrap();
    assert_eq!(t.items, built_in(Kind::Onboarding));
}

#[test]
fn a_moved_start_date_moves_the_due_dates() {
    let s = sample();
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire_input(&s, None, "2026-12-21"),
    )
    .unwrap();
    let ok = approve(&s.conn, &at(OWNER, now()), id, ORIGIN, [8; 32]).unwrap();
    let first = items(&s, ok.person_id, "onboarding")[0].due_date.clone();
    assert_eq!(first.as_deref(), Some("2026-12-18"));
    move_start(&s.conn, &at(HR, now()), id, "2026-12-28").unwrap();
    let moved = items(&s, ok.person_id, "onboarding")[0].due_date.clone();
    assert_eq!(moved.as_deref(), Some("2026-12-25"));
}

#[test]
fn a_late_item_reaches_its_owners_tasks_and_turns_red() {
    let s = sample();
    let title = nail_tech(&s);
    save_template(
        &s.conn,
        &at(HR, now()),
        s.company_a,
        Some(title),
        Kind::Onboarding,
        &[equipment()],
    )
    .unwrap();
    let (person, _) = hired(&s, Some(title), "2026-12-16");
    // Due Dec 13 (today): not late yet, nothing raised.
    assert_eq!(raise_late(&s.conn, now()).unwrap(), 0);
    let step = |t: u64| {
        let all = progress(&s.conn, &at(HR, t), None).unwrap();
        let p = all.into_iter().find(|p| p.kind == JKind::Joining).unwrap();
        p.steps.into_iter().find(|s| s.key == "checklist").unwrap()
    };
    let st = step(now());
    assert_ne!(st.state, State::Late);
    assert_eq!(
        (st.waits_on, st.due_date.as_deref()),
        (WaitsOn::Manager, Some("2026-12-13"))
    );

    // The next day it is late: red on the page, and in the manager's Tasks once.
    let next = now() + DAY;
    assert_eq!(step(next).state, State::Late);
    assert_eq!(raise_late(&s.conn, next).unwrap(), 1);
    assert_eq!(raise_late(&s.conn, next + HOUR).unwrap(), 0);
    let inbox = tasks::inbox(&s.conn, &at(MANAGER, next)).unwrap();
    let t = inbox
        .iter()
        .find(|t| {
            t.record
                .as_deref()
                .is_some_and(|r| r.starts_with("hr_task:"))
        })
        .unwrap();
    assert!(t.late);
    assert_eq!(t.title, "Equipment ready for Mai Pham");
    assert!(t.path().unwrap().starts_with("/people/joining?item="));

    // Ticked: it leaves the manager's Tasks.
    let id = items(&s, person, "onboarding")[0].id;
    set_task(&s.conn, &at(MANAGER, next), id, true).unwrap();
    assert!(tasks::inbox(&s.conn, &at(MANAGER, next))
        .unwrap()
        .iter()
        .all(|t| !t
            .record
            .as_deref()
            .is_some_and(|r| r.starts_with("hr_task:"))));
}

#[test]
fn a_reviewed_item_counts_once_hr_approves() {
    let s = sample();
    let (person, _) = hired(&s, None, "2026-12-21");
    let docs = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.needs_review)
        .unwrap();
    assert!(docs.by_new_hire);

    // The hire ticks it: it waits on HR, who get a Tasks reminder.
    set_task(&s.conn, &at(NEWBIE, now()), docs.id, true).unwrap();
    let t = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.id == docs.id)
        .unwrap();
    assert!(t.submitted && t.done_at_ns.is_none());
    assert!(tasks::inbox(&s.conn, &at(HR, now()))
        .unwrap()
        .iter()
        .any(|t| t.title.starts_with("Review Documents uploaded")));
    // Still open for the hire's own page.
    assert!(my_onboarding(&s.conn, &at(NEWBIE, now()))
        .unwrap()
        .is_some());

    // Nobody reviews their own item; the hire can't approve it.
    assert!(review(&s.conn, &at(NEWBIE, now()), docs.id, true).is_err());
    // Sent back: open again.
    review(&s.conn, &at(HR, now()), docs.id, false).unwrap();
    let t = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.id == docs.id)
        .unwrap();
    assert!(!t.submitted && t.done_at_ns.is_none());
    // Ticked again and approved: done, and HR's reminder is gone.
    set_task(&s.conn, &at(NEWBIE, now()), docs.id, true).unwrap();
    review(&s.conn, &at(HR, now()), docs.id, true).unwrap();
    let t = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.id == docs.id)
        .unwrap();
    assert!(t.done_at_ns.is_some());
    assert!(tasks::inbox(&s.conn, &at(HR, now()))
        .unwrap()
        .iter()
        .all(|t| !t.title.starts_with("Review")));
    assert_eq!(audited(&s, "hr_task.review"), 2);
}

#[test]
fn skipping_needs_a_reason_and_is_audited() {
    let s = sample();
    let (person, _) = hired(&s, None, "2026-12-21");
    let uniform = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.item == "Uniform")
        .unwrap();
    assert!(skip(&s.conn, &at(HR, now()), uniform.id, "  ").is_err());
    // Staff at another place can't.
    assert!(skip(&s.conn, &at(STAFF, now()), uniform.id, "Not needed").is_err());
    skip(
        &s.conn,
        &at(HR, now()),
        uniform.id,
        "Front desk, no uniform",
    )
    .unwrap();
    assert_eq!(audited(&s, "hr_task.skip"), 1);
    let t = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.id == uniform.id)
        .unwrap();
    assert_eq!(t.skip_reason.as_deref(), Some("Front desk, no uniform"));
    let all = progress(&s.conn, &at(HR, now()), None).unwrap();
    let step = all[0]
        .steps
        .iter()
        .find(|s| s.task_id == Some(uniform.id))
        .unwrap();
    assert_eq!(step.state, State::Skipped);
    // Unticking reopens it.
    set_task(&s.conn, &at(HR, now()), uniform.id, false).unwrap();
    let t = items(&s, person, "onboarding")
        .into_iter()
        .find(|t| t.id == uniform.id)
        .unwrap();
    assert_eq!(t.skip_reason, None);
}

#[test]
fn the_first_clock_in_ends_onboarding() {
    let s = sample();
    let (person, starts) = hired(&s, None, "2026-12-14");
    let job: i64 = s
        .conn
        .query_row("SELECT id FROM job WHERE person_id = ?1", [person], |r| {
            r.get(0)
        })
        .unwrap();
    let all = progress(&s.conn, &at(HR, starts + HOUR), None).unwrap();
    assert_ne!(all[0].status, Status::Done);
    s.conn
        .execute(
            "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, ended_at_ns,
                 created_by, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?5, ?4)",
            rusqlite::params![
                person,
                job,
                s.location_1,
                (starts + 9 * HOUR) as i64,
                NEWBIE
            ],
        )
        .unwrap();
    let all = progress(&s.conn, &at(HR, starts + 10 * HOUR), None).unwrap();
    let p = &all[0];
    assert_eq!(p.status, Status::Done);
    let first = p.steps.iter().find(|s| s.key == "first_clock_in").unwrap();
    assert_eq!(first.state, State::Done);
}

fn shift(s: &Sample, person: i64, day: &str) {
    let start = local_midnight_ns(day, "America/Chicago").unwrap() + 9 * HOUR;
    s.conn
        .execute(
            "INSERT INTO shift (place_id, person_id, day, start_min, end_min, start_ns, end_ns,
                 published, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, 540, 1020, ?4, ?5, 1, ?6, ?7)",
            rusqlite::params![
                s.location_1,
                person,
                day,
                start as i64,
                (start + 8 * HOUR) as i64,
                MANAGER,
                now() as i64
            ],
        )
        .unwrap();
}

#[test]
fn a_last_day_removes_later_shifts_and_asks_the_manager_to_cover() {
    let s = sample();
    let (person, _) = hired(&s, None, "2026-12-13");
    shift(&s, person, "2026-12-18");
    shift(&s, person, "2026-12-21");
    shift(&s, person, "2026-12-22");
    record_last_day_as(
        &s.conn,
        &at(MANAGER, now()),
        person,
        "2026-12-18",
        "Moving away",
        Some("resigned"),
    )
    .unwrap();
    let left: Vec<String> = s
        .conn
        .prepare("SELECT day FROM shift WHERE person_id = ?1")
        .unwrap()
        .query_map([person], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(left, vec!["2026-12-18".to_string()]);
    assert_eq!(audited(&s, "shift.remove_after_last_day"), 1);
    let cover = tasks::inbox(&s.conn, &at(MANAGER, now())).unwrap();
    assert!(cover
        .iter()
        .any(|t| t.title == "Cover 2 shifts after Mai Pham's last day"));

    // The progress page shows it, and the final pay item carries the rule.
    s.conn
        .execute(
            "UPDATE node SET address = '1 Main St, Plano, TX 75024' WHERE id = ?1",
            [s.location_1],
        )
        .unwrap();
    let all = progress(&s.conn, &at(HR, now()), None).unwrap();
    let p = all.iter().find(|p| p.kind == JKind::Leaving).unwrap();
    let removed = p.steps.iter().find(|s| s.key == "shifts_removed").unwrap();
    assert_eq!(removed.count, 2);
    let pay = p
        .steps
        .iter()
        .find(|s| s.rule.is_some())
        .expect("final pay");
    assert_eq!(pay.rule.as_deref(), Some("tx_resigned"));
    assert_eq!(pay.waits_on, WaitsOn::Hr);
    // Nobody clocked in: no last timesheet to approve.
    let sheet = p.steps.iter().find(|s| s.key == "last_timesheet").unwrap();
    assert_eq!(sheet.state, State::Skipped);
}

#[test]
fn end_access_now_ends_what_hr_may_end_and_tells_the_owner() {
    let s = sample();
    let (person, starts) = hired(&s, None, "2026-12-13");
    let ends =
        record_last_day(&s.conn, &at(MANAGER, now()), person, "2026-12-18", "Let go").unwrap();
    let t = now() + HOUR;
    assert!(crate::access::active_grants(&s.conn, NEWBIE, t)
        .unwrap()
        .iter()
        .any(|g| g.valid_to_ns == Some(ends)));
    // A reason is needed; a manager (no people.manage) can't.
    assert!(end_access_now(&s.conn, &at(HR, t), person, "").is_err());
    assert!(end_access_now(&s.conn, &at(MANAGER, t), person, "Asked to leave").is_err());
    // HR can't take away a role they couldn't give: it goes to the owner.
    let left = end_access_now(&s.conn, &at(HR, t), person, "Asked to leave today").unwrap();
    assert_eq!(left, 1);
    assert!(tasks::inbox(&s.conn, &at(OWNER, t))
        .unwrap()
        .iter()
        .any(|k| k.title == "End a leaver's remaining access"));
    // The owner ends the rest at once.
    let left = end_access_now(&s.conn, &at(OWNER, t), person, "Asked to leave today").unwrap();
    assert_eq!(left, 0);
    assert!(starts <= t);
    assert!(crate::access::active_grants(&s.conn, NEWBIE, t + 1)
        .unwrap()
        .is_empty());
    assert_eq!(audited(&s, "people.end_access_now"), 2);
    let all = progress(&s.conn, &at(HR, t + 1), None).unwrap();
    let p = all.iter().find(|p| p.kind == JKind::Leaving).unwrap();
    let a = p.steps.iter().find(|s| s.key == "access_ends").unwrap();
    assert_eq!(a.state, State::Done);
}

#[test]
fn templates_are_checked() {
    let s = sample();
    let bad = |i: TemplateItem, kind: Kind| {
        save_template(&s.conn, &at(HR, now()), s.company_a, None, kind, &[i]).is_err()
    };
    assert!(bad(
        TemplateItem {
            item: " ".into(),
            ..equipment()
        },
        Kind::Onboarding
    ));
    assert!(bad(
        TemplateItem {
            owner_role: "staff".into(),
            ..equipment()
        },
        Kind::Onboarding
    ));
    assert!(bad(
        TemplateItem {
            due_offset_days: Some(400),
            ..equipment()
        },
        Kind::Onboarding
    ));
    assert!(bad(
        TemplateItem {
            owner_role: "new_hire".into(),
            ..equipment()
        },
        Kind::Offboarding
    ));
    assert!(bad(
        TemplateItem {
            tag: Some("final_pay".into()),
            ..equipment()
        },
        Kind::Onboarding
    ));
    // A location isn't a company.
    assert!(save_template(
        &s.conn,
        &at(HR, now()),
        s.location_1,
        None,
        Kind::Onboarding,
        &[equipment()]
    )
    .is_err());
}

#[test]
fn final_pay_rules() {
    assert_eq!(final_pay_rule(Some("TX"), Some("resigned")), "tx_resigned");
    assert_eq!(final_pay_rule(Some("TX"), Some("let_go")), "tx_let_go");
    assert_eq!(final_pay_rule(Some("TX"), None), "tx_unsure");
    assert_eq!(final_pay_rule(Some("CA"), Some("resigned")), "check_state");
    assert_eq!(final_pay_rule(None, None), "check_state");
}
