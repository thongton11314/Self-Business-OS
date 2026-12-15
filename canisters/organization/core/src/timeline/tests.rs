use super::*;
use crate::access::{Mode, Role};
use crate::catalogs::PayType;
use crate::fixture::{give, sample, Sample, HR, MANAGER, STRANGER};
use crate::people::{self, JobInput, PersonInput};
use crate::time::{clock_in, clock_out, fix_entry, my_time, ClockOut};

const ANN: &str = "aaaaa-aaaaa";
const BAO: &str = "bbbbb-bbbbb";
const HOUR: u64 = 60 * NS_PER_MIN;
/// 2026-12-11.
const NOW: u64 = 1_797_000_000_000_000_000;

fn at(actor: &str, now_ns: u64) -> Ctx {
    Ctx {
        actor: actor.into(),
        now_ns,
    }
}

/// Ann and Bao both work at Location 1.
fn setup() -> Sample {
    let s = sample();
    for (name, p) in [("Ann", ANN), ("Bao", BAO)] {
        give(
            &s.conn,
            MANAGER,
            p,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        people::save_person(
            &s.conn,
            &at(HR, NOW),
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
    }
    s
}

fn shift(s: &Sample, who: &str, start: u64, end: Option<u64>) -> i64 {
    let job = my_time(&s.conn, &at(who, start), start - HOUR, start + HOUR)
        .unwrap()
        .places[0]
        .job_id;
    let id = clock_in(&s.conn, &at(who, start), job, None).unwrap();
    if let Some(e) = end {
        clock_out(&s.conn, &at(who, e), &ClockOut::default()).unwrap();
    }
    id
}

#[test]
fn managers_see_their_people_and_staff_only_themselves() {
    let s = setup();
    shift(&s, ANN, NOW, Some(NOW + 9 * HOUR));
    // Crosses into the next day and is never clocked out.
    shift(&s, ANN, NOW + 22 * HOUR, None);
    let bao = shift(&s, BAO, NOW, Some(NOW + 8 * HOUR));
    // The manager fixes Bao's clock-out.
    fix_entry(
        &s.conn,
        &at(MANAGER, NOW + 10 * HOUR),
        bao,
        NOW,
        Some(NOW + 7 * HOUR),
        "left early",
    )
    .unwrap();

    let later = NOW + 40 * HOUR;
    let day = |who: &str| {
        timeline(
            &s.conn,
            &at(who, later),
            None,
            NOW + 2 * HOUR,
            NOW + 26 * HOUR,
        )
        .unwrap()
    };
    let m = day(MANAGER);
    assert!(!m.own_only);
    let names: Vec<_> = m.rows.iter().map(|r| r.person_name.as_str()).collect();
    assert_eq!(names, ["Ann", "Bao"]);
    let ann = &m.rows[0];
    assert_eq!(ann.bars.len(), 2);
    // 7 hours of the first shift, 4 of the open one, inside the range.
    assert_eq!(ann.minutes, 11 * 60);
    assert_eq!(ann.overtime_minutes, 0);
    assert!(ann.bars[1].ended_at_ns.is_none() && ann.bars[1].forgotten);
    assert_eq!(ann.bars[0].edited_by, None);
    assert_eq!(m.rows[1].bars[0].edited_by.as_deref(), Some("a manager"));
    assert_eq!(day(HR).rows.len(), 2);

    // Staff: only their own row.
    let own = day(ANN);
    assert!(own.own_only);
    assert_eq!(own.rows.len(), 1);
    assert_eq!(own.rows[0].person_name, "Ann");
    // A place filter outside the caller's reach shows nothing more.
    let other = timeline(
        &s.conn,
        &at(MANAGER, later),
        Some(s.location_3),
        NOW,
        NOW + 24 * HOUR,
    )
    .unwrap();
    assert!(other.rows.is_empty());

    assert!(timeline(&s.conn, &at(STRANGER, later), None, NOW, NOW + HOUR).is_err());
    assert!(matches!(
        timeline(
            &s.conn,
            &at(MANAGER, later),
            None,
            NOW,
            NOW + 40 * 24 * HOUR
        ),
        Err(CoreError::Invalid(_))
    ));
}

#[test]
fn over_forty_hours_in_a_week_is_overtime() {
    let s = setup();
    for d in 0..5 {
        let start = NOW + d * 24 * HOUR;
        shift(&s, ANN, start, Some(start + 9 * HOUR));
    }
    let week = timeline(
        &s.conn,
        &at(MANAGER, NOW + 6 * 24 * HOUR),
        Some(s.location_1),
        NOW,
        NOW + 7 * 24 * HOUR,
    )
    .unwrap();
    assert_eq!(week.rows[0].minutes, 45 * 60);
    assert_eq!(week.rows[0].overtime_minutes, 5 * 60);
}

#[test]
fn the_export_has_the_same_rows_guarded_and_audited() {
    let s = setup();
    let bao = shift(&s, BAO, NOW, Some(NOW + 8 * HOUR));
    fix_entry(
        &s.conn,
        &at(MANAGER, NOW + 10 * HOUR),
        bao,
        NOW,
        Some(NOW + 7 * HOUR + 30 * NS_PER_MIN),
        "=HYPERLINK(\"x\")",
    )
    .unwrap();
    // A name that looks like a formula stays text in a spreadsheet.
    s.conn
        .execute(
            "UPDATE person SET display_name = '=SUM(1)' WHERE principal = ?1",
            [BAO],
        )
        .unwrap();
    let events = audit::count(&s.conn).unwrap();
    let csv = timeline_csv(
        &s.conn,
        &at(MANAGER, NOW + 11 * HOUR),
        None,
        NOW - HOUR,
        NOW + 23 * HOUR,
    )
    .unwrap();
    let lines: Vec<_> = csv.lines().collect();
    assert_eq!(lines[0], "Person,Place,Date,Clock in,Clock out,Hours,Notes");
    assert_eq!(lines.len(), 2);
    assert!(lines[1].starts_with("'=SUM(1),Location 1,2026-12-1"));
    assert!(lines[1].contains(",7.50,edited by a manager"));
    assert_eq!(audit::count(&s.conn).unwrap(), events + 1);
    // Staff export only their own.
    let own = timeline_csv(
        &s.conn,
        &at(ANN, NOW + 11 * HOUR),
        None,
        NOW - HOUR,
        NOW + 23 * HOUR,
    )
    .unwrap();
    assert_eq!(own.lines().count(), 1);
}

#[test]
fn the_dashboard_widget_reads_the_same_timeline() {
    use crate::dashboards::{widget, Filter, Slot};
    let s = setup();
    // Midday in Chicago, so the shift is today there.
    let start = NOW + 2 * HOUR;
    shift(&s, ANN, start, None);
    let slot = Slot {
        widget: "who_worked_today".into(),
        wide: false,
        period_lock: None,
    };
    let f = Filter {
        period: None,
        company_id: None,
        location_id: None,
        client_id: None,
    };
    let w = widget(&s.conn, &at(MANAGER, start + 3 * HOUR), &slot, &f).unwrap();
    assert_eq!(w.rows.len(), 1);
    assert_eq!(w.rows[0].label, "Ann");
    assert_eq!(w.rows[0].values, [180]);
    assert_eq!(w.rows[0].status, 1);
    assert!(w.finding.contains("1 clocked in now"), "{}", w.finding);
    // Staff have no time access: nothing there.
    let own = widget(&s.conn, &at(ANN, start + 3 * HOUR), &slot, &f).unwrap();
    assert!(own.rows.is_empty());
}
