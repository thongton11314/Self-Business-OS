use super::*;
use crate::access::Role;
use crate::catalogs::{save_job_title, JobTitle, PayType};
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::hiring::{approve, record_last_day, request_hire, set_task, HireInput};
use crate::invitations;

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const NEWBIE: &str = "newbie-principal";
const HOUR: u64 = 3_600_000_000_000;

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

fn hire(s: &Sample, location: i64, start: &str) -> HireInput {
    let title = save_job_title(
        &s.conn,
        &at(OWNER, now()),
        &JobTitle {
            id: None,
            name: format!("Barista {location} {start}"),
            pay_type: PayType::Hourly,
            pay_min_cents: Some(1_600),
            pay_max_cents: Some(2_200),
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: Role::Staff,
            archived: false,
        },
    )
    .unwrap();
    HireInput {
        company_id: s.company_a,
        location_id: Some(location),
        person_id: None,
        display_name: "Riley New".into(),
        email: None,
        job_title_id: Some(title),
        role: Role::Staff,
        pay_type: PayType::Hourly,
        pay_cents: 1_800,
        start_date: start.into(),
    }
}

fn one(s: &Sample, who: &str, t: u64) -> Pipeline {
    let all = progress(&s.conn, &at(who, t), None).unwrap();
    assert_eq!(all.len(), 1, "{all:?}");
    all.into_iter().next().unwrap()
}

fn st<'a>(p: &'a Pipeline, key: &str) -> &'a Step {
    p.steps.iter().find(|s| s.key == key).unwrap()
}

#[test]
fn a_hire_moves_through_its_steps() {
    let s = sample();
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, s.location_1, "2026-12-20"),
    )
    .unwrap();

    // Asked for: waits on HR's approval.
    let p = one(&s, HR, now());
    assert_eq!((p.kind, p.status), (Kind::Joining, Status::Waiting));
    assert_eq!(st(&p, "hire_requested").state, State::Done);
    let next = &p.steps[p.next.unwrap()];
    assert_eq!(
        (next.key.as_str(), next.waits_on),
        ("hire_approved", WaitsOn::Hr)
    );
    assert_eq!(st(&p, "access_starts").state, State::Scheduled);

    // Approved: the invite is out and waits on the new hire, with its expiry.
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [1; 32]).unwrap();
    let p = one(&s, HR, now());
    assert_eq!(st(&p, "invite_sent").state, State::Done);
    let opened = st(&p, "invite_opened");
    assert_eq!(
        (opened.state, opened.waits_on),
        (State::Waiting, WaitsOn::Person)
    );
    assert!(opened.due_ns.is_some());
    assert_eq!(p.person_id, Some(ok.person_id));

    // Opened: a link with no email waits for the manager to let them in.
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(NEWBIE, now()), &code).unwrap();
    let p = one(&s, HR, now());
    assert_eq!(st(&p, "invite_opened").state, State::Done);
    let let_in = st(&p, "let_in");
    assert_eq!(
        (let_in.state, let_in.waits_on),
        (State::Waiting, WaitsOn::Manager)
    );

    // Let in: the email is next, then the checklist side by side.
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    let p = one(&s, HR, now());
    assert_eq!(st(&p, "let_in").state, State::Done);
    assert_eq!(st(&p, "email_confirmed").state, State::Waiting);
    s.conn
        .execute(
            "INSERT INTO email_confirmation (principal, address, created_at_ns, expires_at_ns, confirmed_at_ns)
             VALUES (?1, 'riley@example.com', ?2, ?3, ?2)",
            rusqlite::params![NEWBIE, now() as i64, (now() + HOUR) as i64],
        )
        .unwrap();
    let p = one(&s, HR, now());
    assert_eq!(st(&p, "email_confirmed").state, State::Done);
    let items: Vec<&Step> = p.steps.iter().filter(|s| s.key == "checklist").collect();
    assert_eq!(items.len(), crate::hiring::ONBOARDING.len());
    assert!(items.iter().all(|s| s.state == State::Waiting));
    assert!(items.iter().any(|s| s.waits_on == WaitsOn::Person));
    assert!(items.iter().any(|s| s.waits_on == WaitsOn::Manager));

    // Every item ticked and the start date reached: done.
    for t in items.iter().map(|s| s.task_id.unwrap()).collect::<Vec<_>>() {
        set_task(&s.conn, &at(MANAGER, now()), t, true).unwrap();
    }
    // Documents need HR's review before they count (#591).
    let p = one(&s, HR, now());
    let review: Vec<&Step> = p.steps.iter().filter(|s| s.submitted).collect();
    assert_eq!(review.len(), 1);
    assert_eq!(
        (review[0].state, review[0].waits_on),
        (State::Waiting, WaitsOn::Hr)
    );
    crate::hr_checklist::review(&s.conn, &at(HR, now()), review[0].task_id.unwrap(), true).unwrap();
    let p = one(&s, HR, now());
    assert_eq!(p.status, Status::OnTrack, "only the start date is left");
    let start = st(&p, "access_starts").at_ns.unwrap();
    assert_eq!(crate::localtime::to_rfc3339(start), "2026-12-20T06:00:00Z");
    let p = one(&s, HR, start);
    assert_eq!(p.status, Status::Done);
    assert_eq!(p.next, None);
    // Gone from the page 30 days after.
    assert!(progress(&s.conn, &at(HR, start + 31 * DAY_NS), None)
        .unwrap()
        .is_empty());
}

#[test]
fn an_invite_close_to_expiry_is_late() {
    let s = sample();
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, s.location_1, "2026-12-30"),
    )
    .unwrap();
    approve(&s.conn, &at(HR, now()), id, ORIGIN, [2; 32]).unwrap();
    let due = st(&one(&s, HR, now()), "invite_opened").due_ns.unwrap();
    let p = one(&s, HR, due - INVITE_LATE_NS + 1);
    assert_eq!(st(&p, "invite_opened").state, State::Late);
    assert_eq!(p.status, Status::Stuck);
}

#[test]
fn a_turned_down_hire_is_cancelled() {
    let s = sample();
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, s.location_1, "2026-12-30"),
    )
    .unwrap();
    crate::hiring::reject(&s.conn, &at(HR, now()), id, "No budget").unwrap();
    let p = one(&s, HR, now());
    assert_eq!(p.status, Status::Cancelled);
    assert_eq!(p.next, None);
    assert_eq!(st(&p, "access_starts").state, State::Skipped);
}

#[test]
fn a_leaver_shows_access_ending_and_roles_left_for_the_owner() {
    let s = sample();
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, s.location_1, "2026-12-13"),
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [3; 32]).unwrap();
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(NEWBIE, now()), &code).unwrap();
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    // A company-wide role the manager can't end.
    crate::fixture::give(
        &s.conn,
        crate::fixture::ADMIN,
        NEWBIE,
        Role::Accountant,
        s.company_a,
        access::Mode::Operate,
    );
    let ends = record_last_day(
        &s.conn,
        &at(MANAGER, now()),
        ok.person_id,
        "2026-12-31",
        "Moving away",
    )
    .unwrap();

    let all = progress(&s.conn, &at(HR, now()), None).unwrap();
    let p = all.iter().find(|p| p.kind == Kind::Leaving).unwrap();
    assert_eq!(p.date, "2026-12-31");
    let a = st(p, "access_ends");
    assert_eq!((a.state, a.at_ns), (State::Scheduled, Some(ends)));
    let left = st(p, "roles_left");
    assert_eq!((left.waits_on, left.count), (WaitsOn::Owner, 1));
    assert_eq!(st(p, "invites_cancelled").state, State::Done);
    assert_eq!(
        p.steps.iter().filter(|s| s.key == "checklist").count(),
        crate::hiring::OFFBOARDING.len()
    );

    // After the midnight access ends, without any timer; the open role is now late.
    let all = progress(&s.conn, &at(HR, ends), None).unwrap();
    let p = all.iter().find(|p| p.kind == Kind::Leaving).unwrap();
    assert_eq!(st(p, "access_ends").state, State::Done);
    assert_eq!(st(p, "roles_left").state, State::Late);
    assert_eq!(p.status, Status::Stuck);
}

#[test]
fn each_role_sees_only_its_places() {
    let s = sample();
    request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, s.location_1, "2026-12-20"),
    )
    .unwrap();
    request_hire(
        &s.conn,
        &at(HR, now()),
        &hire(&s, s.location_2, "2026-12-21"),
    )
    .unwrap();
    assert_eq!(progress(&s.conn, &at(HR, now()), None).unwrap().len(), 2);
    assert_eq!(progress(&s.conn, &at(OWNER, now()), None).unwrap().len(), 2);
    let mine = progress(&s.conn, &at(MANAGER, now()), None).unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].place_id, s.location_1);
    assert!(progress(&s.conn, &at(STAFF, now()), None)
        .unwrap()
        .is_empty());
    // A place narrows it, the company includes its locations.
    assert_eq!(
        progress(&s.conn, &at(HR, now()), Some(s.location_2))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        progress(&s.conn, &at(HR, now()), Some(s.company_a))
            .unwrap()
            .len(),
        2
    );
    assert!(progress(&s.conn, &at(crate::access::ANONYMOUS, now()), None).is_err());
}
