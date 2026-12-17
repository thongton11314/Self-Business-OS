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
            ..Default::default()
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
        ..Default::default()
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
            ..Default::default()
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
        ..Default::default()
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

fn person_type(s: &Sample, name: &str, titles: Vec<i64>) -> i64 {
    save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            company_id: s.company_a,
            name: name.into(),
            title_ids: titles,
            ..Default::default()
        },
    )
    .unwrap()
}

fn type_of(s: &Sample, id: i64) -> LicenseType {
    types(&s.conn, &at(HR, now()), s.company_a)
        .unwrap()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap()
}

#[test]
fn a_type_is_renamed_and_its_reminder_days_change() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let t = tdlr(&s, title);
    // Expires 2027-02-20: 69 days out, before any default milestone.
    save(&s.conn, &at(HR, now()), &license(t, bao, "2027-02-20")).unwrap();
    assert_eq!(remind(&s.conn, now()).unwrap(), 0);
    let mut input = TypeInput {
        id: Some(t),
        company_id: s.company_a,
        name: "Manicurist".into(),
        title_ids: vec![title],
        group: "Professional".into(),
        issuer: "Texas TDLR".into(),
        valid_months: 24,
        remind_days: vec![14, 90],
        renew_note: "Take 4 hours of classes first.".into(),
        ..Default::default()
    };
    // Staff and managers can't change types.
    assert!(save_type(&s.conn, &at(MANAGER, now()), &input).is_err());
    save_type(&s.conn, &at(HR, now()), &input).unwrap();
    let ty = type_of(&s, t);
    assert_eq!(
        (ty.name.as_str(), ty.group.as_str(), ty.remind_days.clone()),
        ("Manicurist", "Professional", vec![90, 14])
    );
    let l = list(&s.conn, &at(HR, now()), None).unwrap();
    assert_eq!(l.licenses[0].type_name, "Manicurist");
    // 90 days is already inside: one reminder now, with the renewal note.
    assert_eq!(remind(&s.conn, now()).unwrap(), 1);
    assert_eq!(remind(&s.conn, now() + HOUR).unwrap(), 0);
    let bodies: Vec<String> = s
        .conn
        .prepare("SELECT COALESCE(body_text, '') FROM email_outbox WHERE kind = 'license_reminder'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(bodies
        .iter()
        .all(|b| b.contains("Before renewing: Take 4 hours of classes first.")));
    // Moving the days back to 60 doesn't remind again for a milestone behind.
    input.remind_days = vec![60];
    save_type(&s.conn, &at(HR, now()), &input).unwrap();
    assert_eq!(remind(&s.conn, now() + 2 * DAY).unwrap(), 0);
    assert_eq!(remind(&s.conn, now() + 9 * DAY).unwrap(), 1);
    // Bad days are refused.
    input.remind_days = vec![1, 2, 3, 4, 5];
    assert!(save_type(&s.conn, &at(HR, now()), &input).is_err());
    input.remind_days = vec![];
    assert!(save_type(&s.conn, &at(HR, now()), &input).is_err());
}

#[test]
fn merging_moves_licenses_and_requirements_and_archives_the_old_type() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let old = person_type(&s, "Nail tech (old)", vec![title]);
    let new = person_type(&s, "Manicurist", vec![]);
    let id = save(&s.conn, &at(HR, now()), &license(old, bao, "2027-06-30")).unwrap();
    let place = save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            company_id: s.company_a,
            name: "Salon".into(),
            for_place: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(merge_types(&s.conn, &at(HR, now()), old, place).is_err());
    assert!(merge_types(&s.conn, &at(MANAGER, now()), old, new).is_err());
    assert_eq!(merge_types(&s.conn, &at(HR, now()), old, new).unwrap(), 1);
    let ty = type_of(&s, old);
    assert!(ty.archived);
    assert_eq!(ty.merged_into, Some(new));
    let into = type_of(&s, new);
    assert_eq!((into.title_ids.clone(), into.on_file), (vec![title], 1));
    let l = list(&s.conn, &at(HR, now()), None).unwrap();
    assert_eq!(l.licenses[0].id, id);
    assert_eq!(l.licenses[0].type_name, "Manicurist");
    assert!(l.licenses[0].checked);
    assert!(l.missing.is_empty());
    assert_eq!(audited(&s, "license_type.merge"), 1);
    // Renaming another type to a taken name is refused.
    let x = person_type(&s, "CPR", vec![]);
    let r = save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            id: Some(x),
            company_id: s.company_a,
            name: "Manicurist".into(),
            ..Default::default()
        },
    );
    assert!(r.is_err());
}

#[test]
fn any_one_of_a_group_is_enough() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let mani = person_type(&s, "Manicurist", vec![title]);
    let op = save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            company_id: s.company_a,
            name: "Operator".into(),
            title_ids: vec![title],
            any_of: vec![(title, vec![mani])],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(type_of(&s, mani).any_of, vec![(title, vec![op])]);
    let l = list(&s.conn, &at(HR, now()), None).unwrap();
    assert_eq!(l.missing.len(), 1);
    assert_eq!(l.missing[0].type_name, "Manicurist or Operator");
    assert_eq!(
        schedule_warning(&s.conn, bao, "2026-12-14").unwrap(),
        Some("No checked Manicurist or Operator license on file".into())
    );
    save(&s.conn, &at(HR, now()), &license(op, bao, "2027-06-30")).unwrap();
    assert!(list(&s.conn, &at(HR, now()), None)
        .unwrap()
        .missing
        .is_empty());
    assert_eq!(schedule_warning(&s.conn, bao, "2026-12-14").unwrap(), None);
    assert_eq!(
        hire_status(&s.conn, Some(bao), s.company_a, Some(title))
            .unwrap()
            .map(|(n, c, _)| (n, c)),
        Some((1, 1))
    );
    // Without the group both are needed again.
    save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            id: Some(op),
            company_id: s.company_a,
            name: "Operator".into(),
            title_ids: vec![title],
            ..Default::default()
        },
    )
    .unwrap();
    // Manicurist keeps its old group number alone, so it is needed by itself.
    let l = list(&s.conn, &at(HR, now()), None).unwrap();
    assert_eq!(l.missing.len(), 1);
    assert_eq!(l.missing[0].type_name, "Manicurist");
    // "Any one of" can't name a place license or another company's type.
    let place = save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            company_id: s.company_a,
            name: "Salon".into(),
            for_place: true,
            ..Default::default()
        },
    )
    .unwrap();
    let r = save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            id: Some(op),
            company_id: s.company_a,
            name: "Operator".into(),
            title_ids: vec![title],
            any_of: vec![(title, vec![place])],
            ..Default::default()
        },
    );
    assert!(r.is_err());
}

#[test]
fn something_else_makes_a_type_for_review() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let lash = |name: &str| LicenseInput {
        person_id: Some(bao),
        issuer: "Lash Academy".into(),
        number: "LA-4410".into(),
        expires_on: Some("2028-03-01".into()),
        new_type: Some(NewType {
            company_id: s.company_a,
            name: name.into(),
            for_business: false,
        }),
        ..Default::default()
    };
    save(
        &s.conn,
        &at(BAO, now()),
        &lash("Lash extension certificate"),
    )
    .unwrap();
    let all = types(&s.conn, &at(BAO, now()), s.company_a).unwrap();
    assert_eq!(all.len(), 1);
    let t = all[0].clone();
    assert!(t.review && !t.for_place);
    assert_eq!(t.remind_days, vec![60, 30, 7]);
    assert!(!mine(&s.conn, &at(BAO, now())).unwrap()[0].checked);
    // The same name in another case finds the same type.
    save(
        &s.conn,
        &at(BAO, now()),
        &lash("lash EXTENSION certificate"),
    )
    .unwrap();
    assert_eq!(
        types(&s.conn, &at(BAO, now()), s.company_a).unwrap().len(),
        1
    );
    // Someone not working there can't add one, and no type is left behind
    // (the canister runs each call in one transaction; here the refusal
    // comes before the type is made only when the name exists, so check
    // the refusal itself).
    assert!(save(
        &s.conn,
        &at(STAFF, now()),
        &lash("Lash extension certificate")
    )
    .is_err());
    // Staff can't keep or rename it; HR keeps it by saving.
    let keep = TypeInput {
        id: Some(t.id),
        company_id: s.company_a,
        name: "Lash extension certificate".into(),
        ..Default::default()
    };
    assert!(save_type(&s.conn, &at(BAO, now()), &keep).is_err());
    save_type(&s.conn, &at(HR, now()), &keep).unwrap();
    assert!(!type_of(&s, t.id).review);
    assert_eq!(audited(&s, "license_type.new"), 1);
}

#[test]
fn archived_types_are_not_offered_and_restore_brings_them_back() {
    let s = sample();
    let title = nail_tech(&s);
    let bao = hired(&s, title, "2026-12-13");
    let t = tdlr(&s, title);
    save(&s.conn, &at(HR, now()), &license(t, bao, "2027-06-30")).unwrap();
    let mut input = TypeInput {
        id: Some(t),
        company_id: s.company_a,
        name: "Nail technician (TDLR)".into(),
        title_ids: vec![title],
        archived: true,
        ..Default::default()
    };
    save_type(&s.conn, &at(HR, now()), &input).unwrap();
    assert!(save(&s.conn, &at(HR, now()), &license(t, bao, "2028-06-30")).is_err());
    assert!(list(&s.conn, &at(HR, now()), None)
        .unwrap()
        .licenses
        .is_empty());
    input.archived = false;
    save_type(&s.conn, &at(HR, now()), &input).unwrap();
    assert_eq!(
        list(&s.conn, &at(HR, now()), None).unwrap().licenses.len(),
        1
    );
    // The holder can't change once licenses are on file.
    input.for_place = true;
    input.title_ids = vec![];
    assert!(save_type(&s.conn, &at(HR, now()), &input).is_err());
}

#[test]
fn business_licenses_never_expiring_types_and_required_photos() {
    let s = sample();
    let biz = save_type(
        &s.conn,
        &at(OWNER, now()),
        &TypeInput {
            company_id: s.company_a,
            name: "Sales and use tax permit".into(),
            for_business: true,
            expires: false,
            remind_days: vec![],
            place_ids: vec![s.company_a],
            ..Default::default()
        },
    )
    .unwrap();
    let ty = type_of(&s, biz);
    assert!(ty.for_place && ty.for_business && !ty.expires);
    let permit = |place: i64| LicenseInput {
        type_id: biz,
        place_id: Some(place),
        issuer: String::new(),
        number: "32012345678".into(),
        expires_on: Some("2027-01-01".into()),
        ..Default::default()
    };
    // Held by the company only; no issuer falls back to the type's (none here).
    assert!(save(&s.conn, &at(OWNER, now()), &permit(s.location_1)).is_err());
    let mut p = permit(s.company_a);
    p.issuer = "Texas Comptroller".into();
    save(&s.conn, &at(OWNER, now()), &p).unwrap();
    // It never runs out: the expiry is dropped and nothing reminds.
    let l = list(&s.conn, &at(OWNER, now()), None).unwrap();
    assert_eq!(l.licenses[0].expires_on, None);
    assert!(l.missing.is_empty());
    assert_eq!(remind(&s.conn, now()).unwrap(), 0);
    // A type that requires a photo refuses a license without one, and the
    // usual issuer fills in a blank one.
    let cpr = save_type(
        &s.conn,
        &at(HR, now()),
        &TypeInput {
            company_id: s.company_a,
            name: "Salon establishment".into(),
            for_place: true,
            issuer: "Texas TDLR".into(),
            photo: Photo::Required,
            ..Default::default()
        },
    )
    .unwrap();
    let mut est = LicenseInput {
        type_id: cpr,
        place_id: Some(s.location_1),
        number: "EST-1".into(),
        expires_on: Some("2028-01-01".into()),
        ..Default::default()
    };
    assert!(save(&s.conn, &at(HR, now()), &est).is_err());
    est.file_id = Some(7);
    save(&s.conn, &at(HR, now()), &est).unwrap();
    let l = list(&s.conn, &at(HR, now()), Some(s.location_1)).unwrap();
    assert_eq!(l.licenses[0].issuer, "Texas TDLR");
}
