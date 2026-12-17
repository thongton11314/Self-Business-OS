use super::*;
use crate::catalogs::{save_job_title, JobTitle, PayType};
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::hiring::{approve, local_midnight_ns, request_hire, HireInput};
use crate::invitations;
use crate::joining::{progress, Kind as JKind, State};
use crate::schedule::{save_checked, ShiftInput};

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const BAO: &str = "bao-principal";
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

/// Bao, a nail technician at location 1 from `start`, signed in.
fn hired(s: &Sample, title: i64, start: &str) -> i64 {
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &HireInput {
            company_id: s.company_a,
            location_id: Some(s.location_1),
            person_id: None,
            display_name: "Bao Tran".into(),
            email: None,
            job_title_id: Some(title),
            role: crate::access::Role::Staff,
            pay_type: PayType::Hourly,
            pay_cents: 1_800,
            start_date: start.into(),
        },
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [7; 32]).unwrap();
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(BAO, now()), &code).unwrap();
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    ok.person_id
}

fn tdlr(s: &Sample, title: i64) -> i64 {
    save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            id: None,
            company_id: s.company_a,
            name: "Nail technician (TDLR)".into(),
            for_place: false,
            archived: false,
            title_ids: vec![title],
            place_ids: vec![],
        },
    )
    .unwrap()
}

fn license(type_id: i64, person: i64, expires: &str) -> LicenseInput {
    LicenseInput {
        type_id,
        person_id: Some(person),
        place_id: None,
        issuer: "TDLR".into(),
        number: "MAN-0012345678".into(),
        expires_on: Some(expires.into()),
        file_id: None,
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
fn only_the_last_4_are_kept_and_shown() {
    assert_eq!(last4("MAN-0012345678").unwrap(), "5678");
    assert_eq!(last4(" 12 ").unwrap(), "12");
    assert!(last4("--").is_err());
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let t = tdlr(&s, title);
    let id = save(&s.conn, &at(HR, now()), &license(t, bao, "2027-06-30")).unwrap();
    let stored: String = s
        .conn
        .query_row(
            "SELECT number_last4 FROM license WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stored, "5678");
    // HR's own entry counts at once.
    let l = list(&s.conn, &at(MANAGER, now()), None).unwrap();
    assert_eq!(l.licenses.len(), 1);
    assert!(l.licenses[0].checked);
    assert_eq!(l.licenses[0].place_id, Some(s.location_1));
    assert_eq!(audited(&s, "license.save"), 1);
    // Staff don't see others'; Bao sees his own.
    assert!(list(&s.conn, &at(STAFF, now()), None)
        .unwrap()
        .licenses
        .is_empty());
    assert_eq!(mine(&s.conn, &at(BAO, now())).unwrap().len(), 1);
}

#[test]
fn a_person_adds_their_own_and_it_counts_once_hr_checks_it() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-21");
    let t = tdlr(&s, title);
    let step = |s: &Sample| {
        progress(&s.conn, &at(HR, now()), None)
            .unwrap()
            .into_iter()
            .find(|p| p.kind == JKind::Joining)
            .unwrap()
            .steps
            .into_iter()
            .find(|x| x.key == "license")
            .unwrap()
    };
    assert_ne!(step(&s).state, State::Done);
    assert_eq!(step(&s).count, 1);
    // Missing shows on the list.
    let l = list(&s.conn, &at(HR, now()), None).unwrap();
    assert_eq!(l.missing.len(), 1);
    assert_eq!(l.missing[0].holder, "Bao Tran");

    // A stranger to Bao can't add one for him; Bao can, unchecked.
    assert!(save(&s.conn, &at(STAFF, now()), &license(t, bao, "2027-06-30")).is_err());
    let id = save(&s.conn, &at(BAO, now()), &license(t, bao, "2027-06-30")).unwrap();
    assert!(!mine(&s.conn, &at(BAO, now())).unwrap()[0].checked);
    assert_ne!(step(&s).state, State::Done);
    // Bao can't check his own; HR does.
    assert!(check(&s.conn, &at(BAO, now()), id).is_err());
    check(&s.conn, &at(HR, now()), id).unwrap();
    assert_eq!(step(&s).state, State::Done);
    assert_eq!(audited(&s, "license.check"), 1);
}

#[test]
fn reminders_go_once_at_each_milestone() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let t = tdlr(&s, title);
    // Expires 2027-02-20: 69 days from 2026-12-13.
    save(&s.conn, &at(HR, now()), &license(t, bao, "2027-02-20")).unwrap();
    assert_eq!(remind(&s.conn, now()).unwrap(), 0);
    let tasks_for = |who: &str| -> i64 {
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND record LIKE 'license:%'",
                [who],
                |r| r.get(0),
            )
            .unwrap()
    };
    // 60 days out: Bao and his manager, once.
    let d60 = now() + 9 * DAY;
    assert_eq!(remind(&s.conn, d60).unwrap(), 1);
    assert_eq!(remind(&s.conn, d60 + HOUR).unwrap(), 0);
    assert_eq!((tasks_for(BAO), tasks_for(MANAGER)), (1, 1));
    // 30 and 7 days out.
    assert_eq!(remind(&s.conn, now() + 39 * DAY).unwrap(), 1);
    assert_eq!(remind(&s.conn, now() + 62 * DAY).unwrap(), 1);
    assert_eq!(remind(&s.conn, now() + 63 * DAY).unwrap(), 0);
    assert_eq!(audited(&s, "license.remind"), 3);
}

#[test]
fn an_expired_license_warns_when_scheduling_but_never_blocks() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let t = tdlr(&s, title);
    save(&s.conn, &at(HR, now()), &license(t, bao, "2026-12-15")).unwrap();
    let shift = |day: &str| ShiftInput {
        id: None,
        place_id: s.location_1,
        person_id: bao,
        day: day.into(),
        start_min: 9 * 60,
        end_min: 17 * 60,
    };
    // Before expiry: no question.
    save_checked(&s.conn, &at(MANAGER, now()), &shift("2026-12-14"), false).unwrap();
    // After: the manager must confirm.
    let e = save_checked(&s.conn, &at(MANAGER, now()), &shift("2026-12-17"), false).unwrap_err();
    assert!(format!("{e:?}").contains("expired on 2026-12-15"));
    save_checked(&s.conn, &at(MANAGER, now()), &shift("2026-12-17"), true).unwrap();
    let week =
        crate::schedule::week(&s.conn, &at(MANAGER, now()), s.location_1, "2026-12-17").unwrap();
    let warned: Vec<_> = week
        .shifts
        .iter()
        .filter_map(|x| x.license_warning.clone())
        .collect();
    assert_eq!(warned.len(), 1);
    // A renewal clears it.
    save(&s.conn, &at(HR, now()), &license(t, bao, "2028-12-15")).unwrap();
    assert_eq!(schedule_warning(&s.conn, bao, "2026-12-17").unwrap(), None);
}

#[test]
fn place_licenses_go_to_the_owner() {
    let s = sample();
    let t = save_type(
        &s.conn,
        &at(OWNER, now()),
        &TypeInput {
            id: None,
            company_id: s.company_a,
            name: "Salon license".into(),
            for_place: true,
            archived: false,
            title_ids: vec![],
            place_ids: vec![s.location_1],
        },
    )
    .unwrap();
    assert_eq!(
        list(&s.conn, &at(OWNER, now()), None)
            .unwrap()
            .missing
            .len(),
        1
    );
    let input = LicenseInput {
        type_id: t,
        person_id: None,
        place_id: Some(s.location_1),
        issuer: "TDLR".into(),
        number: "SAL-99".into(),
        expires_on: Some("2027-01-10".into()),
        file_id: None,
    };
    // Managers read their place's licenses but don't add them.
    assert!(save(&s.conn, &at(MANAGER, now()), &input).is_err());
    save(&s.conn, &at(HR, now()), &input).unwrap();
    assert_eq!(
        list(&s.conn, &at(MANAGER, now()), Some(s.location_1))
            .unwrap()
            .licenses
            .len(),
        1
    );
    assert_eq!(remind(&s.conn, now()).unwrap(), 1);
    let owner: i64 = s
        .conn
        .query_row(
            "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND record LIKE 'license:%'",
            [OWNER],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(owner, 1);
}
