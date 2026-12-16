use super::*;
use crate::access::{Mode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, CONTROLLER, HR, MANAGER, OWNER, STRANGER};
use crate::people::{self, JobInput, PersonInput};
use crate::schedule::{self, ShiftInput};
use crate::time::{clock_in, clock_out, my_time, ClockOut};
use crate::time_fix::{set_rules, RuleSetting};

const ANN: &str = "aaaaa-aaaaa";
const BAO: &str = "bbbbb-bbbbb";
const CY: &str = "ccccc-ccccc";
const HOUR: u64 = 60 * NS_PER_MIN;
const TZ: &str = "America/Chicago";

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

/// Local time in Chicago on a day of the week of Monday 2026-12-14.
fn t(day: &str, h: u32, m: u32) -> u64 {
    localtime::local_ns(day, h * 60 + m, TZ).unwrap()
}

fn monday() -> u64 {
    t("2026-12-14", 0, 0)
}

/// Thursday noon: Ann and Bao are staff at Location 1.
fn now() -> u64 {
    t("2026-12-17", 12, 0)
}

fn setup() -> (Sample, i64, i64) {
    let s = sample();
    let mut ids = Vec::new();
    for (name, p) in [("Ann", ANN), ("Bao", BAO)] {
        give(
            &s.conn,
            MANAGER,
            p,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        let id = people::save_person(
            &s.conn,
            &at(HR, monday() - 30 * 24 * HOUR),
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
                location_id: Some(s.location_1),
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: None,
            }),
        )
        .unwrap();
        ids.push(id);
    }
    (s, ids[0], ids[1])
}

fn work(s: &Sample, who: &str, start: u64, end: Option<u64>) {
    let job = my_time(&s.conn, &at(who, start), start - HOUR, start + HOUR)
        .unwrap()
        .places[0]
        .job_id;
    clock_in(&s.conn, &at(who, start), job, None).unwrap();
    if let Some(e) = end {
        clock_out(&s.conn, &at(who, e), &ClockOut::default()).unwrap();
    }
}

fn plan(s: &Sample, person: i64, day: &str) {
    schedule::save(
        &s.conn,
        &at(MANAGER, monday() - 3 * 24 * HOUR),
        &ShiftInput {
            id: None,
            place_id: s.location_1,
            person_id: person,
            day: day.into(),
            start_min: 9 * 60,
            end_min: 17 * 60,
        },
    )
    .unwrap();
}

/// Ann: on time Monday, 20 minutes late Tuesday, no-show Wednesday, a day off
/// Friday. Bao: 45 hours Monday to Wednesday, scheduled Thursday, not in yet.
fn week() -> (Sample, i64, i64) {
    let (s, ann, bao) = setup();
    for d in ["2026-12-14", "2026-12-15", "2026-12-16"] {
        plan(&s, ann, d);
    }
    plan(&s, bao, "2026-12-17");
    schedule::publish(
        &s.conn,
        &at(MANAGER, monday() - 3 * 24 * HOUR),
        s.location_1,
        "2026-12-14",
    )
    .unwrap();
    work(&s, ANN, t("2026-12-14", 9, 3), Some(t("2026-12-14", 17, 0)));
    work(
        &s,
        ANN,
        t("2026-12-15", 9, 20),
        Some(t("2026-12-15", 17, 0)),
    );
    for d in ["2026-12-14", "2026-12-15", "2026-12-16"] {
        work(&s, BAO, t(d, 8, 0), Some(t(d, 23, 0)));
    }
    s.conn
        .execute(
            "INSERT INTO time_off_request (person_id, company_id, place_id, first_day, last_day,
                 kind, minutes_per_day, status, requested_by, requested_at_ns)
             VALUES (?1, ?2, ?3, '2026-12-18', '2026-12-18', 'vacation', 480, 'approved', ?4, 1)",
            rusqlite::params![ann, s.company_a, s.location_1, ANN],
        )
        .unwrap();
    (s, ann, bao)
}

fn this_week(s: &Sample, who: &str) -> CoreResult<TeamHours> {
    team_hours(
        &s.conn,
        &at(who, now()),
        None,
        monday(),
        monday() + 7 * 24 * HOUR,
    )
}

#[test]
fn a_week_shows_worked_scheduled_on_time_overtime_and_days_off() {
    let (s, ann, bao) = week();
    let w = this_week(&s, MANAGER).unwrap();
    assert!(!w.own_only);
    assert_eq!(w.rows.len(), 2);
    let a = &w.rows[0];
    assert_eq!((a.person_id, a.person_name.as_str()), (ann, "Ann"));
    assert_eq!(a.place_id, Some(s.location_1));
    assert_eq!(a.minutes, 8 * 60 - 3 + 8 * 60 - 20);
    assert_eq!(a.scheduled_minutes, 3 * 8 * 60);
    assert_eq!((a.on_time, a.late, a.no_shows, a.not_in_yet), (1, 1, 1, 0));
    assert_eq!(a.on_time_pct(), Some(33));
    assert_eq!(a.time_off_days, 1);
    assert_eq!(a.overtime_minutes, 0);
    assert_eq!(a.first_in_ns, Some(t("2026-12-14", 9, 3)));
    assert!(!a.clocked_in_now);
    let b = &w.rows[1];
    assert_eq!(b.person_id, bao);
    assert_eq!(b.minutes, 45 * 60);
    assert_eq!(b.overtime_minutes, 5 * 60);
    assert_eq!(b.last_week_minutes, 45 * 60);
    assert_eq!((b.on_time, b.late, b.no_shows, b.not_in_yet), (0, 0, 0, 1));
    assert_eq!(b.on_time_pct(), None);
}

#[test]
fn today_shows_who_is_in_and_open_time_counts_to_now() {
    let (s, _, _) = week();
    work(&s, BAO, t("2026-12-17", 9, 30), None);
    let day = team_hours(
        &s.conn,
        &at(OWNER, now()),
        None,
        t("2026-12-17", 0, 0),
        t("2026-12-18", 0, 0),
    )
    .unwrap();
    assert_eq!(day.rows.len(), 1);
    let b = &day.rows[0];
    assert!(b.clocked_in_now);
    assert_eq!(b.minutes, 150);
    assert_eq!(b.scheduled_minutes, 8 * 60);
    assert_eq!((b.on_time, b.late), (0, 1));
    assert_eq!(b.last_out_ns, None);
}

#[test]
fn the_grace_follows_the_place_rule() {
    let (s, _, _) = week();
    set_rules(
        &s.conn,
        &at(OWNER, now()),
        s.location_1,
        &RuleSetting {
            late_grace_min: Some(30),
            ..RuleSetting::default()
        },
    )
    .unwrap();
    let a = &this_week(&s, MANAGER).unwrap().rows[0];
    assert_eq!((a.on_time, a.late, a.no_shows), (2, 0, 1));
}

#[test]
fn staff_see_only_themselves_and_strangers_nothing() {
    let (s, ann, _) = week();
    let mine = this_week(&s, ANN).unwrap();
    assert!(mine.own_only);
    assert_eq!(mine.rows.len(), 1);
    assert_eq!(mine.rows[0].person_id, ann);
    assert!(this_week(&s, STRANGER).is_err());
    let other = team_hours(
        &s.conn,
        &at(MANAGER, now()),
        Some(s.location_2),
        monday(),
        monday() + 7 * 24 * HOUR,
    )
    .unwrap();
    assert!(other.rows.is_empty());
}

#[test]
fn a_year_is_allowed_and_longer_is_not() {
    let (s, _, _) = week();
    let jan1 = t("2026-01-01", 0, 0);
    let y = team_hours(&s.conn, &at(OWNER, now()), None, jan1, now()).unwrap();
    assert_eq!(y.rows[1].minutes, 45 * 60);
    assert!(team_hours(
        &s.conn,
        &at(OWNER, now()),
        None,
        jan1 - 400 * 24 * HOUR,
        now()
    )
    .is_err());
    assert!(team_hours(&s.conn, &at(OWNER, now()), None, now(), now()).is_err());
}

#[test]
fn the_export_has_one_line_a_person_and_is_audited() {
    let (s, _, _) = week();
    let csv = team_hours_csv(
        &s.conn,
        &at(MANAGER, now()),
        None,
        monday(),
        monday() + 7 * 24 * HOUR,
    )
    .unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("Person,Place,Hours"));
    assert!(lines[1].starts_with("Ann,Location 1,15.61,24.00,0.00,33,1,1,0,1"));
    let n: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM audit_event WHERE action = 'time.team_hours.export'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn the_dashboard_widget_reads_the_same_team_hours() {
    use crate::dashboards::{widget, Filter, Slot};
    let (s, _, _) = week();
    let slot = Slot {
        widget: "team_hours_week".into(),
        wide: false,
        period_lock: None,
    };
    let f = Filter {
        period: None,
        company_id: None,
        location_id: None,
        client_id: None,
    };
    let w = widget(&s.conn, &at(MANAGER, now()), &slot, &f).unwrap();
    assert_eq!(w.rows.len(), 2);
    assert_eq!(w.rows[0].label, "Ann");
    assert_eq!(w.rows[0].values, [937, 1440]);
    assert_eq!(w.rows[0].status, 3);
    assert_eq!(w.rows[1].status, 2);
    assert!(
        w.finding
            .contains("33% of shifts started on time; 1 over 40 hours"),
        "{}",
        w.finding
    );
    let own = widget(&s.conn, &at(ANN, now()), &slot, &f).unwrap();
    assert!(own.rows.is_empty());
}

/// Posts one day's sales and labor at a place, as the books would.
fn book(s: &Sample, unit: i64, day: &str, sales: i64, labor: i64) {
    let c = &s.conn;
    for (code, kind) in [("4000", "revenue"), ("6000", "expense"), ("1000", "asset")] {
        c.execute(
            "INSERT OR IGNORE INTO account (legal_entity_id, code, name, account_type, created_at_ns)
             VALUES (?1, ?2, ?2, ?3, 1)",
            rusqlite::params![s.company_a, code, kind],
        )
        .unwrap();
    }
    let acct = |code: &str| -> i64 {
        c.query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
            rusqlite::params![s.company_a, code],
            |r| r.get(0),
        )
        .unwrap()
    };
    c.execute(
        "INSERT INTO journal (legal_entity_id, entry_date, period, status, total_cents, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, 'draft', ?4, 'test', 1)",
        rusqlite::params![s.company_a, day, day[..7].replace('-', "").parse::<i64>().unwrap(), sales + labor],
    )
    .unwrap();
    let j = c.last_insert_rowid();
    let line = |a: i64, d: i64, cr: i64| {
        c.execute(
            "INSERT INTO journal_line (journal_id, account_id, unit_id, debit_cents, credit_cents) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![j, a, unit, d, cr],
        )
        .unwrap();
    };
    line(acct("1000"), sales, 0);
    line(acct("4000"), 0, sales);
    line(acct("6000"), labor, 0);
    line(acct("1000"), 0, labor);
    c.execute("UPDATE journal SET status = 'posted' WHERE id = ?1", [j])
        .unwrap();
}

fn share(s: &Sample, who: &str) -> CoreResult<(Vec<LaborShare>, LaborShare)> {
    labor_share(
        &s.conn,
        &at(who, now()),
        None,
        monday(),
        monday() + 7 * 24 * HOUR,
    )
}

#[test]
fn labor_share_needs_the_books_and_hides_pay_below_three_people() {
    let (s, _, _) = week();
    book(&s, s.location_1, "2026-12-15", 400_000, 100_000);
    book(&s, s.location_1, "2026-12-07", 999_999, 999_999);
    // Managers and HR see hours, not labor cost.
    for who in [MANAGER, HR, ANN, STRANGER] {
        assert!(share(&s, who).is_err(), "{who}");
    }
    // Two people worked: sales show, labor stays hidden.
    let (rows, total) = share(&s, OWNER).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].place_id, rows[0].sales_cents, rows[0].people),
        (Some(s.location_1), 400_000, 2)
    );
    assert_eq!(rows[0].labor_cents, None);
    assert_eq!(total.pct(), None);
    // A third person: labor is 25% of sales, for the owner and the controller.
    give(
        &s.conn,
        MANAGER,
        CY,
        Role::Staff,
        s.location_1,
        Mode::Operate,
    );
    people::save_person(
        &s.conn,
        &at(HR, monday() - 30 * 24 * HOUR),
        &PersonInput {
            id: None,
            display_name: "Cy".into(),
            work_email: None,
            work_phone: None,
            principal: Some(CY.into()),
            personal: None,
        },
        Some(&JobInput {
            id: None,
            person_id: 0,
            company_id: s.company_a,
            location_id: Some(s.location_1),
            job_title_id: None,
            manager_id: None,
            start_date: "2026-01-05".into(),
            end_date: None,
            pay_type: PayType::Hourly,
            remote: None,
        }),
    )
    .unwrap();
    work(&s, CY, t("2026-12-14", 9, 0), Some(t("2026-12-14", 12, 0)));
    for who in [OWNER, CONTROLLER] {
        let (rows, total) = share(&s, who).unwrap();
        assert_eq!(rows[0].labor_cents, Some(100_000), "{who}");
        assert_eq!(rows[0].pct(), Some(25));
        assert_eq!(
            (total.sales_cents, total.labor_cents, total.people),
            (400_000, Some(100_000), 3)
        );
    }
    // Another place: nothing posted, so nothing to show.
    let (rows, total) = labor_share(
        &s.conn,
        &at(OWNER, now()),
        Some(s.location_2),
        monday(),
        monday() + 7 * 24 * HOUR,
    )
    .unwrap();
    assert!(rows.is_empty());
    assert_eq!((total.sales_cents, total.pct()), (0, None));
}
