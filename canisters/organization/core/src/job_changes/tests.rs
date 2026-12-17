use super::*;
use crate::catalogs::{save_job_title, JobTitle};
use crate::fixture::{sample, Sample, HR, MANAGER, OWNER, STAFF};
use crate::hiring::{approve, local_midnight_ns, record_last_day, request_hire, HireInput};
use crate::invitations;

const ORIGIN: &str = "https://7exqs-eyaaa-aaaay-aafrq-cai.icp0.io";
const KIM: &str = "kim-principal";
const HOUR: u64 = 3_600_000_000_000;
const TZ: &str = "America/Chicago";

/// 2026-12-13, noon in Chicago.
fn now() -> u64 {
    local_midnight_ns("2026-12-13", TZ).unwrap() + 12 * HOUR
}

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

fn title(s: &Sample, name: &str, min: Option<i64>, max: Option<i64>) -> i64 {
    save_job_title(
        &s.conn,
        &at(OWNER, now()),
        &JobTitle {
            id: None,
            name: name.into(),
            pay_type: PayType::Hourly,
            pay_min_cents: min,
            pay_max_cents: max,
            billable: false,
            bill_rate_cents: None,
            cost_rate_cents: None,
            default_role: crate::access::Role::Staff,
            archived: false,
        },
    )
    .unwrap()
}

/// Kim, a nail technician at location 1 since today; returns (person, job).
fn kim(s: &Sample, t: i64) -> (i64, i64) {
    let id = request_hire(
        &s.conn,
        &at(MANAGER, now()),
        &HireInput {
            company_id: s.company_a,
            location_id: Some(s.location_1),
            person_id: None,
            display_name: "Kim Dang".into(),
            email: None,
            job_title_id: Some(t),
            role: crate::access::Role::Staff,
            pay_type: PayType::Hourly,
            pay_cents: 1_600,
            start_date: "2026-12-13".into(),
        },
    )
    .unwrap();
    let ok = approve(&s.conn, &at(HR, now()), id, ORIGIN, [7; 32]).unwrap();
    let code = ok.invite.code.clone().unwrap();
    invitations::redeem(&s.conn, &at(KIM, now()), &code).unwrap();
    invitations::let_in(&s.conn, &at(OWNER, now()), ok.invite.id).unwrap();
    let job: i64 = s
        .conn
        .query_row("SELECT job_id FROM hire_request WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap();
    (ok.person_id, job)
}

fn pay(cents: i64) -> NewPay {
    NewPay {
        cents,
        hr_version: 1,
        ciphertext: vec![1; 40],
    }
}

fn raise(job: i64, date: &str, cents: i64) -> ChangeInput {
    ChangeInput {
        job_id: job,
        kind: Kind::Pay,
        effective_date: date.into(),
        reason: "After her 2026 review".into(),
        new_title_id: None,
        new_pay_type: None,
        new_pay: Some(pay(cents)),
    }
}

fn sealed(base: u64) -> ApplySealed {
    ApplySealed {
        hr_version: 1,
        hr_ciphertext: vec![2; 40],
        self_ciphertext: vec![3; 40],
        base_ns: base,
        history_ciphertext: vec![4; 40],
    }
}

fn open_tasks(s: &Sample, who: &str, id: i64) -> i64 {
    s.conn
        .query_row(
            "SELECT count(*) FROM task WHERE assignee = ?1 AND record = ?2 AND done_at_ns IS NULL",
            rusqlite::params![who, format!("job_change:{id}")],
            |r| r.get(0),
        )
        .unwrap()
}

fn status(s: &Sample, id: i64) -> Status {
    load(&s.conn, id).unwrap().status
}

#[test]
fn a_raise_inside_the_range_goes_to_hr_and_applies_at_midnight_on_the_date() {
    let s = sample();
    let t = title(&s, "Nail technician", Some(1_400), Some(2_000));
    let (person, job) = kim(&s, t);
    // The manager sees the band, never the range.
    assert_eq!(
        band(&s.conn, &at(MANAGER, now()), job, None, None, 1_750).unwrap(),
        Band::Inside
    );
    assert_eq!(
        band(&s.conn, &at(MANAGER, now()), job, None, None, 2_100).unwrap(),
        Band::Outside
    );
    assert!(band(&s.conn, &at(STAFF, now()), job, None, None, 1_750).is_err());
    // Staff can't ask; the manager can.
    assert!(request(&s.conn, &at(STAFF, now()), &raise(job, "2027-01-03", 1_750)).is_err());
    let id = request(
        &s.conn,
        &at(MANAGER, now()),
        &raise(job, "2027-01-03", 1_750),
    )
    .unwrap();
    assert_eq!(open_tasks(&s, HR, id), 1);
    let c = &waiting(&s.conn, &at(MANAGER, now())).unwrap()[0];
    assert_eq!(
        (c.band, c.needs_owner, c.can_decide),
        (Band::Inside, false, false)
    );
    // A manager never gets the sealed pay.
    assert!(c.pay_ciphertext.is_none());
    // A second change for the same date waits for the first.
    assert!(request(
        &s.conn,
        &at(MANAGER, now()),
        &raise(job, "2027-01-03", 1_800)
    )
    .is_err());

    // HR approves; without the sealed record a pay change can't be approved.
    assert!(decide(&s.conn, &at(HR, now()), id, true, "", None).is_err());
    assert!(decide(&s.conn, &at(MANAGER, now()), id, true, "", Some(&sealed(0))).is_err());
    decide(&s.conn, &at(HR, now()), id, true, "", Some(&sealed(0))).unwrap();
    assert_eq!(status(&s, id), Status::Approved);
    assert_eq!(open_tasks(&s, HR, id), 0);

    // Nothing happens before the date; at its local midnight the record is written.
    let eve = local_midnight_ns("2027-01-03", TZ).unwrap() - HOUR;
    assert_eq!(apply_due(&s.conn, eve).unwrap(), 0);
    let day = local_midnight_ns("2027-01-03", TZ).unwrap() + HOUR;
    assert_eq!(apply_due(&s.conn, day).unwrap(), 1);
    assert_eq!(status(&s, id), Status::Applied);
    let ct: Vec<u8> = s
        .conn
        .query_row(
            "SELECT hr_ciphertext FROM person_sensitive WHERE person_id = ?1",
            [person],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(ct, vec![2; 40]);
    // Kim hears about it on Me (a task).
    assert_eq!(open_tasks(&s, KIM, id), 1);

    // Payroll splits the period's hours at the date: 4 before, 6 from it.
    let shift = |day: &str, hours: u64| {
        let start = local_midnight_ns(day, TZ).unwrap() + 9 * HOUR;
        s.conn
            .execute(
                "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, ended_at_ns,
                     created_by, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'x', 'x', ?4)",
                rusqlite::params![
                    person,
                    job,
                    s.location_1,
                    start as i64,
                    (start + hours * HOUR) as i64
                ],
            )
            .unwrap();
    };
    shift("2027-01-02", 4);
    shift("2027-01-03", 6);
    let split = rate_splits(&s.conn, s.company_a, "2026-12-28", "2027-01-10").unwrap();
    assert_eq!(split.len(), 1);
    assert_eq!((split[0].minutes_before, split[0].minutes_from), (240, 360));

    // History: the hire and the pay change, newest first, no figures.
    let h = history(&s.conn, &at(MANAGER, day), person).unwrap();
    assert_eq!(h[0].kind, EventKind::PayChange);
    assert_eq!(h[0].text, "Pay change");
    assert!(h[0].history_ciphertext.is_none());
    assert_eq!(h.last().unwrap().kind, EventKind::Hired);
    let hr = history(&s.conn, &at(HR, day), person).unwrap();
    assert_eq!(hr[0].history_ciphertext, Some(vec![4; 40]));
    assert!(history(&s.conn, &at(STAFF, day), person).is_err());
}

#[test]
fn outside_the_range_or_back_dated_goes_to_the_owner() {
    let s = sample();
    let t = title(&s, "Nail technician", Some(1_400), Some(2_000));
    let (_, job) = kim(&s, t);
    let out = request(
        &s.conn,
        &at(MANAGER, now()),
        &raise(job, "2027-01-03", 2_100),
    )
    .unwrap();
    assert_eq!(open_tasks(&s, OWNER, out), 1);
    assert_eq!(open_tasks(&s, HR, out), 0);
    assert!(decide(&s.conn, &at(HR, now()), out, true, "", Some(&sealed(0))).is_err());
    decide(
        &s.conn,
        &at(OWNER, now()),
        out,
        false,
        "Not this year",
        None,
    )
    .unwrap();
    assert_eq!(status(&s, out), Status::Rejected);

    // Back-dated: the owner approves, it applies at once and payroll gets a task.
    let week = local_midnight_ns("2026-12-20", TZ).unwrap() + 12 * HOUR;
    assert!(request(
        &s.conn,
        &at(MANAGER, week),
        &raise(job, "2026-12-01", 1_700)
    )
    .is_err());
    let back = request(
        &s.conn,
        &at(MANAGER, week),
        &raise(job, "2026-12-15", 1_700),
    )
    .unwrap();
    assert!(load(&s.conn, back).unwrap().needs_owner);
    assert!(decide(&s.conn, &at(HR, week), back, true, "", Some(&sealed(0))).is_err());
    decide(&s.conn, &at(OWNER, week), back, true, "", Some(&sealed(0))).unwrap();
    assert_eq!(status(&s, back), Status::Applied);
    let payroll: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM task WHERE record = ?1 AND title LIKE 'Pay Kim Dang the difference%'",
            [format!("job_change:{back}")],
            |r| r.get(0),
        )
        .unwrap();
    assert!(payroll >= 1);
}

#[test]
fn nobody_approves_their_own_and_a_title_change_needs_no_sealed_pay() {
    let s = sample();
    let t = title(&s, "Nail technician", Some(1_400), Some(2_000));
    let senior = title(&s, "Senior technician", None, None);
    let (person, job) = kim(&s, t);
    let promo = ChangeInput {
        job_id: job,
        kind: Kind::Promotion,
        effective_date: "2027-01-17".into(),
        reason: "Leads the evening shift".into(),
        new_title_id: Some(senior),
        new_pay_type: None,
        new_pay: None,
    };
    let id = request(&s.conn, &at(HR, now()), &promo).unwrap();
    assert_eq!(load(&s.conn, id).unwrap().band, Band::None);
    assert!(decide(&s.conn, &at(HR, now()), id, true, "", None).is_err());
    decide(&s.conn, &at(OWNER, now()), id, true, "", None).unwrap();
    let day = local_midnight_ns("2027-01-17", TZ).unwrap() + HOUR;
    assert_eq!(apply_due(&s.conn, day).unwrap(), 1);
    let now_title: i64 = s
        .conn
        .query_row("SELECT job_title_id FROM job WHERE id = ?1", [job], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(now_title, senior);
    let h = history(&s.conn, &at(HR, day), person).unwrap();
    assert_eq!(h[0].text, "Promoted to Senior technician");
    // Pay with no range on the new title goes to the owner.
    let p = request(&s.conn, &at(MANAGER, day), &raise(job, "2027-02-01", 2_000)).unwrap();
    assert!(load(&s.conn, p).unwrap().needs_owner);
}

#[test]
fn a_changed_record_or_an_earlier_last_day_stops_the_change() {
    let s = sample();
    let t = title(&s, "Nail technician", Some(1_400), Some(2_000));
    let (person, job) = kim(&s, t);
    let id = request(
        &s.conn,
        &at(MANAGER, now()),
        &raise(job, "2027-01-03", 1_750),
    )
    .unwrap();
    decide(&s.conn, &at(HR, now()), id, true, "", Some(&sealed(0))).unwrap();
    // HR saves her address after the approval: the change waits for HR.
    crate::sensitive::save(
        &s.conn,
        &at(HR, now() + HOUR),
        person,
        s.company_a,
        1,
        &[5; 40],
        &[6; 40],
    )
    .unwrap();
    let day = local_midnight_ns("2027-01-03", TZ).unwrap() + HOUR;
    assert_eq!(apply_due(&s.conn, day).unwrap(), 0);
    assert_eq!(status(&s, id), Status::Approved);
    assert_eq!(open_tasks(&s, HR, id), 1);
    cancel(&s.conn, &at(MANAGER, day), id).unwrap();
    assert_eq!(status(&s, id), Status::Cancelled);

    // A last day before the date drops it.
    let t2 = request(
        &s.conn,
        &at(MANAGER, now()),
        &ChangeInput {
            job_id: job,
            kind: Kind::Title,
            effective_date: "2027-03-01".into(),
            reason: "New role".into(),
            new_title_id: Some(title(&s, "Lead", None, None)),
            new_pay_type: None,
            new_pay: None,
        },
    )
    .unwrap();
    decide(&s.conn, &at(HR, now()), t2, true, "", None).unwrap();
    record_last_day(&s.conn, &at(HR, now()), person, "2027-02-15", "Moving away").unwrap();
    let later = local_midnight_ns("2027-03-01", TZ).unwrap() + HOUR;
    apply_due(&s.conn, later).unwrap();
    assert_eq!(status(&s, t2), Status::Dropped);
}
