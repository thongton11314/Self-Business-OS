use super::*;
use crate::access::{Mode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, HR, MANAGER, NOW, OWNER, STAFF, STRANGER};
use crate::people::{self, JobInput, PersonInput};

const ANN: &str = "aaaaa-aaaaa";
const MIA: &str = "ccccc-ccccc";
const SAM: &str = "ddddd-ddddd";

fn at(actor: &str) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns: NOW,
    }
}

fn person(s: &Sample, name: &str, p: &str, place: Option<i64>, manager: Option<i64>) -> i64 {
    people::save_person(
        &s.conn,
        &at(HR),
        &PersonInput {
            id: None,
            display_name: name.into(),
            work_email: None,
            work_phone: None,
            principal: Some(p.into()),
            personal: None,
        },
        Some(&JobInput {
            id: None,
            person_id: 0,
            company_id: s.company_a,
            location_id: place,
            job_title_id: None,
            manager_id: manager,
            start_date: "2025-01-06".into(),
            end_date: None,
            pay_type: PayType::Hourly,
            remote: None,
        }),
    )
    .unwrap()
}

struct World {
    s: Sample,
    cycle: i64,
    ann: i64,
    mia: i64,
    staff: i64,
}

/// Mia manages Location 1. Ann works there with no manager on her job, so Mia
/// reviews her; Sam (STAFF) names Mia as manager.
fn world() -> World {
    let s = sample();
    give(
        &s.conn,
        MANAGER,
        ANN,
        Role::Staff,
        s.location_1,
        Mode::Operate,
    );
    give(
        &s.conn,
        MANAGER,
        SAM,
        Role::Staff,
        s.location_1,
        Mode::Operate,
    );
    give(
        &s.conn,
        crate::fixture::ADMIN,
        MIA,
        Role::LocationManager,
        s.location_1,
        Mode::Operate,
    );
    let mia = person(&s, "Mia", MIA, Some(s.location_1), None);
    let ann = person(&s, "Ann", ANN, Some(s.location_1), None);
    let staff = person(&s, "Sam", SAM, Some(s.location_1), Some(mia));
    let (cycle, n) = start_cycle(&s.conn, &at(HR), &input()).unwrap();
    assert_eq!(n, 3);
    World {
        s,
        cycle,
        ann,
        mia,
        staff,
    }
}

fn input() -> CycleInput {
    CycleInput {
        name: "2026 review".into(),
        first_day: "2026-01-01".into(),
        last_day: "2026-12-31".into(),
        self_due: "2027-01-10".into(),
        manager_due: "2027-01-20".into(),
        company_id: None,
    }
}

fn sealed(tag: u8) -> Sealed3 {
    Sealed3 {
        hr: vec![tag, 1],
        person: vec![tag, 2],
        reviewer: vec![tag, 3],
    }
}

fn review_of(w: &World, person: i64) -> i64 {
    w.s.conn
        .query_row(
            "SELECT id FROM perf_review WHERE cycle_id = ?1 AND person_id = ?2",
            [w.cycle, person],
            |r| r.get(0),
        )
        .unwrap()
}

fn all_ratings(conn: &Connection, r: u8) -> Vec<(i64, u8)> {
    active_areas(conn)
        .unwrap()
        .into_iter()
        .map(|a| (a.id, r))
        .collect()
}

fn task_open(conn: &Connection, record: &str) -> bool {
    conn.query_row(
        "SELECT count(*) FROM task WHERE record = ?1 AND done_at_ns IS NULL",
        [record],
        |r| r.get::<_, i64>(0),
    )
    .unwrap()
        > 0
}

#[test]
fn cycle_assigns_reviewers_and_tasks() {
    let w = world();
    let ann = review_of(&w, w.ann);
    let sam = review_of(&w, w.staff);
    let mia = review_of(&w, w.mia);
    let t = team(&w.s.conn, &at(HR), w.cycle).unwrap();
    let by = |id: i64| t.iter().find(|r| r.id == id).unwrap().clone();
    // A location manager reviews Ann; Sam's job names Mia.
    assert_eq!(by(ann).reviewer_id, Some(w.mia));
    assert_eq!(by(sam).reviewer_id, Some(w.mia));
    // Nobody reviews themselves: Mia's reviewer is not Mia (no owner person,
    // so none, and HR writes it).
    assert_ne!(by(mia).reviewer_id, Some(w.mia));
    assert!(task_open(&w.s.conn, &format!("perf_self:{ann}")));
    assert!(task_open(&w.s.conn, &format!("perf_review:{ann}")));
    // Staff can't start a cycle.
    assert!(start_cycle(&w.s.conn, &at(STAFF), &input()).is_err());
    // Bad dates.
    let mut bad = input();
    bad.last_day = "2025-12-31".into();
    assert!(start_cycle(&w.s.conn, &at(HR), &bad).is_err());
}

/// #618: a cycle for one company leaves the starter's other companies alone.
#[test]
fn cycle_for_one_company() {
    let w = world();
    let s = &w.s;
    people::save_person(
        &s.conn,
        &at(OWNER),
        &PersonInput {
            id: None,
            display_name: "Bo".into(),
            work_email: None,
            work_phone: None,
            principal: None,
            personal: None,
        },
        Some(&JobInput {
            id: None,
            person_id: 0,
            company_id: s.company_b,
            location_id: Some(s.location_3),
            job_title_id: None,
            manager_id: None,
            start_date: "2025-01-06".into(),
            end_date: None,
            pay_type: PayType::Hourly,
            remote: None,
        }),
    )
    .unwrap();
    let only = |company: Option<i64>| CycleInput {
        company_id: company,
        ..input()
    };
    let companies_of = |cycle: i64| -> Vec<i64> {
        let mut st = s
            .conn
            .prepare("SELECT DISTINCT company_id FROM perf_review WHERE cycle_id = ?1 ORDER BY 1")
            .unwrap();
        st.query_map([cycle], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    // Company B alone: only Bo.
    let (b, n) = start_cycle(&s.conn, &at(OWNER), &only(Some(s.company_b))).unwrap();
    assert_eq!(n, 1);
    assert_eq!(companies_of(b), vec![s.company_b]);
    // Company A alone: the three at Location 1.
    let (a, n) = start_cycle(&s.conn, &at(OWNER), &only(Some(s.company_a))).unwrap();
    assert_eq!(n, 3);
    assert_eq!(companies_of(a), vec![s.company_a]);
    // No company: everything the owner manages, as before.
    let (all, n) = start_cycle(&s.conn, &at(OWNER), &only(None)).unwrap();
    assert_eq!(n, 4);
    assert_eq!(companies_of(all), vec![s.company_a, s.company_b]);
    // Each company's people see only cycles that reach their company.
    let ids = |actor: &str| -> Vec<i64> {
        cycles(&s.conn, &at(actor))
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect()
    };
    assert_eq!(ids(OWNER), vec![all, a, b, w.cycle]);
    assert_eq!(ids(HR), vec![all, a, w.cycle]);
    assert_eq!(ids(STAFF), vec![all, a, w.cycle]);
    // HR at Company A can't start one for Company B; nothing is made.
    let before: i64 = s
        .conn
        .query_row("SELECT count(*) FROM review_cycle", [], |r| r.get(0))
        .unwrap();
    assert!(matches!(
        start_cycle(&s.conn, &at(HR), &only(Some(s.company_b))),
        Err(CoreError::Denied(_))
    ));
    // A location or a missing id isn't a company.
    for bad in [s.location_1, 999_999] {
        assert!(matches!(
            start_cycle(&s.conn, &at(OWNER), &only(Some(bad))),
            Err(CoreError::Invalid(_))
        ));
    }
    let after: i64 = s
        .conn
        .query_row("SELECT count(*) FROM review_cycle", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after);
    // The audit names the company.
    let audited: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'people.review_cycle' AND outcome = 'ok'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(audited, 4);
}

#[test]
fn steps_self_sign_acknowledge() {
    let w = world();
    let id = review_of(&w, w.ann);
    let c = &w.s.conn;
    // Only Ann writes her self review.
    assert!(save_self(c, &at(MIA), id, 1, &sealed(1)).is_err());
    save_self(c, &at(ANN), id, 1, &sealed(1)).unwrap();
    assert!(!task_open(c, &format!("perf_self:{id}")));
    // The HR key changed: refuse stale seals.
    assert!(save_self(c, &at(ANN), id, 2, &sealed(1)).is_err());
    // Ann can't review herself; a stranger can't either.
    let draft = ManagerInput {
        hr_version: 1,
        ratings: vec![(all_ratings(c, 4)[0].0, 4)],
        text: sealed(2),
        sign: false,
        reason: None,
    };
    assert!(save_manager(c, &at(ANN), id, &draft).is_err());
    assert!(save_manager(c, &at(STRANGER), id, &draft).is_err());
    save_manager(c, &at(MIA), id, &draft).unwrap();
    // Before sign-off Ann sees her own text, not Mia's, and no ratings.
    let mine = get(c, &at(ANN), id).unwrap();
    assert_eq!(mine.opens_with, Opener::Person);
    assert_eq!(mine.self_text, Some(vec![1, 2]));
    assert_eq!(mine.manager_text, None);
    assert!(mine.ratings.is_empty());
    // She can't acknowledge yet, and her row isn't in her team view.
    assert!(acknowledge(c, &at(ANN), id, 1, None).is_err());
    // Signing needs every area rated.
    let mut sign = ManagerInput {
        sign: true,
        ..draft
    };
    assert!(save_manager(c, &at(MIA), id, &sign).is_err());
    sign.ratings = all_ratings(c, 4);
    save_manager(c, &at(MIA), id, &sign).unwrap();
    assert!(!task_open(c, &format!("perf_review:{id}")));
    assert!(task_open(c, &format!("perf_ack:{id}")));
    // Ann now sees the manager copy sealed to her, and the ratings.
    let mine = get(c, &at(ANN), id).unwrap();
    assert_eq!(mine.manager_text, Some(vec![2, 2]));
    assert_eq!(mine.ratings.len(), 4);
    assert_eq!(mine.summary.rating_x10, Some(40));
    // Ann can't change her self review after sign-off.
    assert!(save_self(c, &at(ANN), id, 1, &sealed(9)).is_err());
    // A change after sign-off needs a reason, and is audited.
    let mut change = ManagerInput {
        ratings: all_ratings(c, 5),
        ..sign.clone()
    };
    change.sign = false;
    assert!(save_manager(c, &at(MIA), id, &change).is_err());
    change.reason = Some("Added the holiday rush".into());
    save_manager(c, &at(MIA), id, &change).unwrap();
    let changed: i64 = c
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'people.review_change'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(changed, 1);
    acknowledge(c, &at(ANN), id, 1, Some(&sealed(3))).unwrap();
    assert!(!task_open(c, &format!("perf_ack:{id}")));
    let r = get(c, &at(MIA), id).unwrap();
    assert_eq!(r.summary.step, Step::Acknowledged);
    assert_eq!(r.opens_with, Opener::Reviewer);
    assert_eq!(r.reply_text, Some(vec![3, 3]));
    // HR opens the HR copies.
    let hr = get(c, &at(HR), id).unwrap();
    assert_eq!(hr.opens_with, Opener::Hr);
    assert_eq!(hr.self_text, Some(vec![1, 1]));
}

#[test]
fn who_sees_what() {
    let w = world();
    let c = &w.s.conn;
    let ann = review_of(&w, w.ann);
    // Ann (staff) sees no team rows while her review is open.
    assert!(team(c, &at(ANN), w.cycle).unwrap().is_empty());
    // Mia sees the people she reviews, marked hers to write, and her own row
    // only once it is signed.
    let t = team(c, &at(MIA), w.cycle).unwrap();
    assert!(t.iter().all(|r| r.person_id != w.mia));
    assert!(t.iter().find(|r| r.id == ann).unwrap().mine_to_write);
    // A stranger sees nothing and can't open a review.
    assert!(team(c, &at(STRANGER), w.cycle).is_err());
    assert!(get(c, &at(STRANGER), ann).is_err());
    // Another staff member can't open Ann's review.
    assert!(get(c, &at(SAM), ann).is_err());
    // Viewing text is audited.
    save_self(c, &at(ANN), ann, 1, &sealed(1)).unwrap();
    get(c, &at(HR), ann).unwrap();
    let views: i64 = c
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'people.review_view'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(views, 1);
    assert_eq!(mine(c, &at(ANN)).unwrap().len(), 1);
}

#[test]
fn size_limits_and_areas() {
    let w = world();
    let c = &w.s.conn;
    let id = review_of(&w, w.ann);
    let mut big = sealed(1);
    big.hr = vec![0; MAX_CIPHERTEXT + 1];
    assert!(save_self(c, &at(ANN), id, 1, &big).is_err());
    assert!(save_self(c, &at(ANN), id, 1, &Sealed3::default()).is_err());
    let areas = areas(c, &at(ANN)).unwrap();
    assert_eq!(areas.len(), 4);
    assert!(set_areas(c, &at(STAFF), &[(None, "Speed".into())]).is_err());
    assert!(set_areas(c, &at(OWNER), &[]).is_err());
    set_areas(
        c,
        &at(OWNER),
        &[
            (Some(areas[0].id), "Shows up".into()),
            (None, "Speed".into()),
        ],
    )
    .unwrap();
    let now = areas_now(c);
    assert_eq!(now, vec!["Shows up".to_string(), "Speed".to_string()]);
    // A rating must be 1 to 5 and for a listed area.
    let bad = ManagerInput {
        hr_version: 1,
        ratings: vec![(areas[1].id, 3)],
        text: sealed(2),
        sign: false,
        reason: None,
    };
    assert!(save_manager(c, &at(MIA), id, &bad).is_err());
}

fn areas_now(c: &Connection) -> Vec<String> {
    active_areas(c)
        .unwrap()
        .into_iter()
        .map(|a| a.name)
        .collect()
}
