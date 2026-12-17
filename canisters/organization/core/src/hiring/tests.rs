use super::*;
use crate::catalogs::{save_job_title, JobTitle};
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const NEWBIE: &str = "newbie-principal";

/// 2026-12-13, noon in Chicago.
fn now() -> u64 {
    local_midnight_ns("2026-12-13", "America/Chicago").unwrap() + 12 * 3_600_000_000_000
}

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

fn barista(s: &Sample) -> i64 {
    save_job_title(
        &s.conn,
        &at(OWNER, now()),
        &JobTitle {
            id: None,
            name: "Barista".into(),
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
    .unwrap()
}

fn hire(s: &Sample, title: Option<i64>, pay: i64, start: &str) -> HireInput {
    HireInput {
        company_id: s.company_a,
        location_id: Some(s.location_1),
        person_id: None,
        display_name: "Riley New".into(),
        email: None,
        job_title_id: title,
        role: Role::Staff,
        pay_type: PayType::Hourly,
        pay_cents: pay,
        start_date: start.into(),
    }
}

/// A hire's link carries no email, so the first sign-in waits until someone
/// who can give the role lets them in (#394).
fn join(s: &Sample, invite: &invitations::Issued) -> invitations::Joined {
    let code = invite.code.clone().unwrap();
    let held = invitations::redeem(&s.conn, &at(NEWBIE, now()), &code).unwrap();
    assert!(held.waiting);
    invitations::let_in(&s.conn, &at(OWNER, now()), invite.id).unwrap()
}

fn grants_of(s: &Sample, who: &str, t: u64) -> usize {
    access::active_grants(&s.conn, who, t).unwrap().len()
}

#[test]
fn midnight_is_local() {
    // Chicago is UTC-6 in December: local midnight is 06:00 UTC.
    let ns = local_midnight_ns("2026-12-14", "America/Chicago").unwrap();
    assert_eq!(localtime::to_rfc3339(ns), "2026-12-14T06:00:00Z");
}

#[test]
fn a_hire_within_range_is_approved_by_hr_and_starts_on_its_day() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 1_800, "2026-12-20"),
    )
    .unwrap();
    let h = load(&s.conn, id).unwrap();
    assert!(!h.needs_owner);
    // The manager can't approve their own request; HR can.
    assert!(approve(&s.conn, &at(MANAGER, now()), id, ORIGIN, [1; 32]).is_err());
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [1; 32]).unwrap();
    assert_eq!(
        localtime::to_rfc3339(ok.starts_at_ns),
        "2026-12-20T06:00:00Z"
    );

    // Signing in early: the grant exists but isn't in force; onboarding shows.
    let joined = join(&s, &ok.invite);
    assert_eq!(joined.starts_at_ns, ok.starts_at_ns);
    assert_eq!(grants_of(&s, NEWBIE, now()), 0);
    assert!(has_current_or_future_grant(&s.conn, NEWBIE, now()).unwrap());
    let mine = my_onboarding(&s.conn, &at(NEWBIE, now())).unwrap().unwrap();
    assert_eq!(
        (mine.person_id, mine.start_date.as_str()),
        (ok.person_id, "2026-12-20")
    );
    assert_eq!(mine.tasks.len(), ONBOARDING.len());
    // Board 92 (#592): what the phone page shows at the top.
    assert_eq!(mine.job_title.as_deref(), Some("Barista"));
    assert_eq!(mine.company, "Company A");
    assert!(
        mine.manager.is_some(),
        "the requester when the job has no manager"
    );
    assert_eq!(mine.signed_in_at_ns, Some(now()));
    // From the start date's local midnight the full app opens instead.
    assert!(my_onboarding(&s.conn, &at(NEWBIE, mine.starts_at_ns))
        .unwrap()
        .is_none());
    assert!(access::authorize(&s.conn, &at(NEWBIE, now()), cap::ORG_READ, s.location_1).is_err());

    // The new hire ticks their own items, not the manager's.
    let own = mine.tasks.iter().find(|t| t.by_new_hire).unwrap().id;
    let theirs = mine.tasks.iter().find(|t| !t.by_new_hire).unwrap().id;
    set_task(&s.conn, &at(NEWBIE, now()), own, true).unwrap();
    assert!(set_task(&s.conn, &at(NEWBIE, now()), theirs, true).is_err());
    set_task(&s.conn, &at(MANAGER, now()), theirs, true).unwrap();

    // From the start date, access is in force.
    assert_eq!(grants_of(&s, NEWBIE, ok.starts_at_ns), 1);
}

#[test]
fn pay_outside_the_range_waits_for_the_owner() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 2_500, "2026-12-20"),
    )
    .unwrap();
    assert!(load(&s.conn, id).unwrap().needs_owner);
    let denied = approve(&s.conn, &at(HR, now()), id, ORIGIN, [2; 32]).unwrap_err();
    assert!(matches!(denied, CoreError::Denied(m) if m.contains("owner")));
    approve(&s.conn, &at(OWNER, now()), id, ORIGIN, [2; 32]).unwrap();
}

#[test]
fn staff_cant_request_hires_and_hires_cant_start_as_admin() {
    let s = sample();
    assert!(request_hire(
        &s.conn,
        &at(STAFF, now()),
        &hire(&s, None, 1_800, "2026-12-20")
    )
    .is_err());
    let mut admin = hire(&s, None, 1_800, "2026-12-20");
    admin.role = Role::Admin;
    assert!(request_hire(&s.conn, &at(MANAGER, now()), &admin).is_err());
    assert!(request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, None, 1_800, "2026-12-01")
    )
    .is_err());
}

#[test]
fn a_moved_start_date_moves_the_access() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 1_800, "2026-12-20"),
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [3; 32]).unwrap();
    join(&s, &ok.invite);
    let new = move_start(&s.conn, &at(HR, now()), id, "2026-12-27").unwrap();
    assert_eq!(grants_of(&s, NEWBIE, ok.starts_at_ns), 0);
    assert_eq!(grants_of(&s, NEWBIE, new), 1);
}

#[test]
fn a_last_day_ends_every_grant_at_local_midnight() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 1_800, "2026-12-13"),
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [4; 32]).unwrap();
    join(&s, &ok.invite);
    assert_eq!(grants_of(&s, NEWBIE, now()), 1);

    assert!(record_last_day(
        &s.conn,
        &at(STAFF, now()),
        ok.person_id,
        "2026-12-31",
        "Moving away"
    )
    .is_err());
    let ends = record_last_day(
        &s.conn,
        &at(MANAGER, now()),
        ok.person_id,
        "2026-12-31",
        "Moving away",
    )
    .unwrap();
    assert_eq!(localtime::to_rfc3339(ends), "2027-01-01T06:00:00Z");
    assert_eq!(
        grants_of(&s, NEWBIE, ends - 1),
        1,
        "the whole last day still works"
    );
    assert_eq!(
        grants_of(&s, NEWBIE, ends),
        0,
        "the next call after midnight is denied"
    );
    let (tasks, off) = checklists(&s.conn, &at(HR, now()), ok.person_id).unwrap();
    assert_eq!(off.unwrap().last_day, "2026-12-31");
    assert_eq!(
        tasks.iter().filter(|t| t.kind == "offboarding").count(),
        OFFBOARDING.len()
    );
    // The record stays.
    assert!(people::get_person(&s.conn, &at(HR, ends + 1), ok.person_id).is_ok());
}

#[test]
fn a_rehire_adds_a_job_to_the_same_person() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 1_800, "2026-12-13"),
    )
    .unwrap();
    let first = approve(&s.conn, &at(HR, now()), id, ORIGIN, [5; 32]).unwrap();
    join(&s, &first.invite);
    record_last_day(
        &s.conn,
        &at(MANAGER, now()),
        first.person_id,
        "2026-12-13",
        "Season ended",
    )
    .unwrap();

    let later = now() + 30 * 86_400_000_000_000;
    let mut again = hire(&s, Some(title), 1_900, "2027-01-20");
    again.person_id = Some(first.person_id);
    let id2 = request_hire(&s.conn, &at(MANAGER, later), &again).unwrap();
    let second = approve(&s.conn, &at(HR, later), id2, ORIGIN, [6; 32]).unwrap();
    assert_eq!(second.person_id, first.person_id);
    let persons: i64 = s
        .conn
        .query_row(
            "SELECT COUNT(*) FROM person WHERE display_name = 'Riley New'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(persons, 1);
}

#[test]
fn a_last_day_ends_only_what_the_recorder_could_give() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 1_800, "2026-12-13"),
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [8; 32]).unwrap();
    join(&s, &ok.invite);
    // The new hire also holds a company-wide role the manager can't give.
    crate::fixture::give(
        &s.conn,
        crate::fixture::ADMIN,
        NEWBIE,
        Role::Accountant,
        s.company_a,
        access::Mode::Operate,
    );
    assert_eq!(grants_of(&s, NEWBIE, now()), 2);
    let ends = record_last_day(
        &s.conn,
        &at(MANAGER, now()),
        ok.person_id,
        "2026-12-31",
        "Moving away",
    )
    .unwrap();
    // Only the location grant ends; the owner gets a task for the rest (#197).
    let left = access::active_grants(&s.conn, NEWBIE, ends).unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].role, Role::Accountant);
    let owner_tasks: i64 = s
        .conn
        .query_row(
            "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND record = ?2",
            (OWNER, format!("person:{}", ok.person_id)),
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owner_tasks, 1);
}

#[test]
fn a_last_day_finds_access_from_invites_too() {
    let s = sample();
    let title = barista(&s);
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &hire(&s, Some(title), 1_800, "2026-12-13"),
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [9; 32]).unwrap();
    join(&s, &ok.invite);
    // Unlink the record: the grant from the redeemed invite still ends (#197).
    s.conn
        .execute(
            "UPDATE person SET principal = NULL WHERE id = ?1",
            [ok.person_id],
        )
        .unwrap();
    let ends = record_last_day(
        &s.conn,
        &at(MANAGER, now()),
        ok.person_id,
        "2026-12-31",
        "Moved",
    )
    .unwrap();
    assert_eq!(grants_of(&s, NEWBIE, ends), 0);
}
