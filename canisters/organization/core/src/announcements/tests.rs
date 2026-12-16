use super::*;
use crate::fixture::*;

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
    desk: i64,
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

#[allow(clippy::too_many_arguments)]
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
    World { s, tech, desk }
}

fn draft(a: Audience) -> Draft {
    Draft {
        id: None,
        title: "Holiday hours".into(),
        body: "Both salons close Fri Dec 25.\nOpen at noon Jan 1.".into(),
        ask_read: true,
        notify: true,
        show_until: "2027-12-31".into(),
        audience: a,
    }
}

fn outbox(c: &Connection) -> i64 {
    c.query_row(
        "SELECT count(*) FROM email_outbox WHERE kind = 'announcement'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn owner_sends_to_everyone_once_each() {
    let w = world();
    let o = at(OWNER, WED);
    let id = save(&w.s.conn, &o, &draft(Audience::default())).unwrap();
    assert_eq!(preview(&w.s.conn, &o, &Audience::default()).unwrap(), 4);
    assert_eq!(send(&w.s.conn, &o, id).unwrap(), 4);
    // Mai, Kim and Lan have work emails; Old left in June.
    assert_eq!(outbox(&w.s.conn), 3);
    // Only the title leaves the app; the message is read on Today.
    let leaked: i64 = w
        .s
        .conn
        .query_row(
            "SELECT count(*) FROM email_outbox WHERE kind = 'announcement' AND (body_text LIKE '%' || ?1 || '%')",
            [draft(Audience::default()).body],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(leaked, 0);
    assert!(send(&w.s.conn, &o, id).is_err(), "sent twice");
    let l = list(&w.s.conn, &o).unwrap();
    assert_eq!(l[0].audience_count, 4);
    assert_eq!(l[0].read_count, 0);
    assert_eq!(l[0].audience_label, "Everyone");
}

#[test]
fn global_admin_may_send_anywhere() {
    let w = world();
    let id = save(&w.s.conn, &at(ADMIN, WED), &draft(Audience::default())).unwrap();
    assert_eq!(send(&w.s.conn, &at(ADMIN, WED), id).unwrap(), 4);
}

#[test]
fn audience_matches_company_place_and_title() {
    let w = world();
    let o = at(OWNER, WED);
    let a = Audience {
        companies: vec![w.s.company_a],
        places: vec![],
        job_titles: vec![w.tech],
    };
    assert_eq!(preview(&w.s.conn, &o, &a).unwrap(), 2, "Mai and Kim");
    let a = Audience {
        companies: vec![],
        places: vec![w.s.location_1],
        job_titles: vec![w.desk],
    };
    assert_eq!(preview(&w.s.conn, &o, &a).unwrap(), 1, "Bao");
}

#[test]
fn manager_reaches_only_their_place() {
    let w = world();
    let m = at(MANAGER, WED);
    let own = Audience {
        places: vec![w.s.location_1],
        ..Default::default()
    };
    let id = save(&w.s.conn, &m, &draft(own)).unwrap();
    assert_eq!(send(&w.s.conn, &m, id).unwrap(), 2);
    let other = Audience {
        places: vec![w.s.location_2],
        ..Default::default()
    };
    assert!(matches!(
        save(&w.s.conn, &m, &draft(other)),
        Err(CoreError::Denied(_))
    ));
    let whole = Audience {
        companies: vec![w.s.company_a],
        ..Default::default()
    };
    assert!(save(&w.s.conn, &m, &draft(whole)).is_err());
    assert!(save(&w.s.conn, &m, &draft(Audience::default())).is_err());
}

#[test]
fn hr_reaches_their_companies_only() {
    let w = world();
    let h = at(HR, WED);
    let a = Audience {
        companies: vec![w.s.company_a],
        ..Default::default()
    };
    let id = save(&w.s.conn, &h, &draft(a)).unwrap();
    assert_eq!(send(&w.s.conn, &h, id).unwrap(), 3);
    let b = Audience {
        companies: vec![w.s.company_b],
        ..Default::default()
    };
    assert!(save(&w.s.conn, &h, &draft(b)).is_err());
    // An announcement HR can't reach is hidden from HR's list.
    let o = at(OWNER, WED);
    save(&w.s.conn, &o, &draft(Audience::default())).unwrap();
    assert_eq!(list(&w.s.conn, &h).unwrap().len(), 1);
}

#[test]
fn staff_cannot_send() {
    let w = world();
    let a = Audience {
        places: vec![w.s.location_1],
        ..Default::default()
    };
    assert!(save(&w.s.conn, &at(STAFF, WED), &draft(a)).is_err());
    assert!(save(&w.s.conn, &at(STRANGER, WED), &draft(Audience::default())).is_err());
}

#[test]
fn reading_and_reminding() {
    let w = world();
    let o = at(OWNER, WED);
    let a = Audience {
        places: vec![w.s.location_1],
        ..Default::default()
    };
    let id = save(&w.s.conn, &o, &draft(a)).unwrap();
    // A draft doesn't show.
    assert!(mine(&w.s.conn, &at(STAFF, WED)).unwrap().is_empty());
    send(&w.s.conn, &o, id).unwrap();
    let m = mine(&w.s.conn, &at(STAFF, WED)).unwrap();
    assert_eq!(m.len(), 1);
    assert!(!m[0].read);
    mark_read(&w.s.conn, &at(STAFF, WED), id).unwrap();
    mark_read(&w.s.conn, &at(STAFF, WED), id).unwrap();
    assert!(mine(&w.s.conn, &at(STAFF, WED)).unwrap()[0].read);
    // Kim isn't in it.
    assert!(mark_read(&w.s.conn, &at("kim", WED), id).is_err());
    let l = list(&w.s.conn, &o).unwrap();
    assert_eq!((l[0].read_count, l[0].audience_count), (1, 2));
    assert!(l[0].can_remind);
    // Only Bao hasn't read it; Bao has no email.
    assert_eq!(remind(&w.s.conn, &o, id).unwrap(), 1);
    assert!(remind(&w.s.conn, &o, id).is_err(), "once a day");
    assert_eq!(remind(&w.s.conn, &at(OWNER, WED + DAY), id).unwrap(), 1);
}

#[test]
fn later_hires_see_it_and_it_stops_after_show_until() {
    let w = world();
    let o = at(OWNER, WED);
    let id = save(&w.s.conn, &o, &draft(Audience::default())).unwrap();
    send(&w.s.conn, &o, id).unwrap();
    let new = person(&w.s.conn, Some("new"), "New", None);
    job(
        &w.s.conn,
        new,
        w.s.company_a,
        w.s.location_2,
        w.tech,
        "2027-11-12",
        None,
    );
    assert!(
        mine(&w.s.conn, &at("new", WED)).unwrap().is_empty(),
        "not started yet"
    );
    assert_eq!(mine(&w.s.conn, &at("new", WED + 2 * DAY)).unwrap().len(), 1);
    // Jan 1 2028 is past Dec 31.
    assert!(mine(&w.s.conn, &at(STAFF, WED + 52 * DAY))
        .unwrap()
        .is_empty());
}

#[test]
fn edits_after_sending_keep_receipts_and_dont_notify() {
    let w = world();
    let o = at(OWNER, WED);
    let id = save(&w.s.conn, &o, &draft(Audience::default())).unwrap();
    send(&w.s.conn, &o, id).unwrap();
    mark_read(&w.s.conn, &at(STAFF, WED), id).unwrap();
    let mails = outbox(&w.s.conn);
    let mut d = draft(Audience::default());
    d.id = Some(id);
    d.title = "Holiday hours (updated)".into();
    save(&w.s.conn, &o, &d).unwrap();
    assert_eq!(outbox(&w.s.conn), mails);
    assert!(mine(&w.s.conn, &at(STAFF, WED)).unwrap()[0].read);
    assert!(delete_draft(&w.s.conn, &o, id).is_err(), "sent ones stay");
}

#[test]
fn bad_input_is_refused() {
    let w = world();
    let o = at(OWNER, WED);
    let mut d = draft(Audience::default());
    d.show_until = "2027-11-09".into();
    assert!(save(&w.s.conn, &o, &d).is_err(), "past");
    d.show_until = "2029-01-01".into();
    assert!(save(&w.s.conn, &o, &d).is_err(), "too far");
    let mut d = draft(Audience::default());
    d.title = " ".into();
    assert!(save(&w.s.conn, &o, &d).is_err());
    let d = draft(Audience {
        places: vec![w.s.company_a],
        ..Default::default()
    });
    assert!(save(&w.s.conn, &o, &d).is_err(), "a company isn't a place");
    // Nobody matches: front desk at location 2.
    let id = save(
        &w.s.conn,
        &o,
        &draft(Audience {
            places: vec![w.s.location_2],
            job_titles: vec![w.desk],
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(send(&w.s.conn, &o, id).is_err());
    delete_draft(&w.s.conn, &o, id).unwrap();
}
