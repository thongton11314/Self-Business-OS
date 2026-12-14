//! Client job sites (#330; board 40, decision 0037).
//!
//! A job site is an address on a client's record; a client can have several.
//! Sites show on the locations map next to the organization's own offices and
//! locations, with the next visit and the nearest location.
//!
//! - Who sees them: whoever may read the client's books (`ledger.read` on its
//!   company) or its time (`time.read` at its office or location). Nobody else
//!   gets them from any call.
//! - Who changes them: whoever may change the client (`ledger.draft` on its
//!   company).
//! - A pin comes from the address search or a point typed or clicked by hand.
//!   Nobody's live location is ever stored.
//! - Archived sites, and sites of archived clients, leave the map.

use rusqlite::{Connection, OptionalExtension};

use crate::access::{self, cap};
use crate::{audit, invoices, localtime, CoreError, CoreResult, Ctx};

/// A site as saved (id 0 adds one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteInput {
    pub id: i64,
    pub client_id: i64,
    pub name: String,
    pub address: String,
    /// YYYY-MM-DD, or none.
    pub next_visit_on: Option<String>,
    /// What the visit is for, such as "Cleaning 9:00".
    pub next_visit_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub name: String,
    pub address: String,
    pub lat_e6: Option<i64>,
    pub lng_e6: Option<i64>,
    pub next_visit_on: Option<String>,
    pub next_visit_note: String,
    /// The next visit is within the next 7 days (today included).
    pub this_week: bool,
    /// The nearest placed office or location the viewer sees, and how far.
    pub nearest: Option<(String, i64)>,
    /// The viewer may change it.
    pub can_edit: bool,
}

const MAX_SITES_PER_CLIENT: i64 = 50;

fn clean(s: &str, what: &str, max: usize, required: bool) -> CoreResult<String> {
    let t = s.trim();
    if (required && t.is_empty()) || t.chars().count() > max || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} must be {} to {max} characters",
            if required { 1 } else { 0 }
        )));
    }
    Ok(t.to_string())
}

fn norm(addr: &str) -> String {
    addr.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn can_read(conn: &Connection, ctx: &Ctx, entity: i64, unit: i64) -> bool {
    access::allows(conn, ctx, cap::LEDGER_READ, entity)
        || access::allows(conn, ctx, cap::TIME_READ, unit)
}

fn is_date(d: &str) -> bool {
    localtime::day_number(d).is_some_and(|n| {
        let (y, m, dd) = localtime::civil_from_days(n);
        format!("{y:04}-{m:02}-{dd:02}") == d
    })
}

fn client_of_site(conn: &Connection, site: i64) -> CoreResult<i64> {
    conn.query_row(
        "SELECT client_id FROM client_site WHERE id = ?1",
        [site],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("job site {site}")))
}

/// Adds (id 0) or changes a job site. Whoever may change the client.
pub fn save(conn: &Connection, ctx: &Ctx, s: &SiteInput) -> CoreResult<i64> {
    let client = invoices::load_client(conn, s.client_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    if s.id != 0 && client_of_site(conn, s.id)? != s.client_id {
        return Err(CoreError::Invalid(
            "a job site stays with its client".into(),
        ));
    }
    let name = clean(&s.name, "a site name", 80, true)?;
    let address = clean(&s.address, "an address", 200, true)?;
    let note = clean(&s.next_visit_note, "the visit note", 80, false)?;
    if let Some(d) = &s.next_visit_on {
        if !is_date(d) {
            return Err(CoreError::Invalid("the next visit is not a date".into()));
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, address FROM client_site WHERE client_id = ?1 AND archived = 0",
    )?;
    let others: Vec<(i64, String)> = stmt
        .query_map([s.client_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    if others
        .iter()
        .any(|(id, a)| *id != s.id && norm(a) == norm(&address))
    {
        return Err(CoreError::Invalid(
            "this client already has a job site at that address".into(),
        ));
    }
    let id = if s.id == 0 {
        if others.len() as i64 >= MAX_SITES_PER_CLIENT {
            return Err(CoreError::Invalid(format!(
                "a client can have at most {MAX_SITES_PER_CLIENT} job sites"
            )));
        }
        conn.execute(
            "INSERT INTO client_site (client_id, name, address, next_visit_on, next_visit_note, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![s.client_id, name, address, s.next_visit_on, note, &ctx.actor, ctx.now_ns as i64],
        )?;
        conn.last_insert_rowid()
    } else {
        // A new address clears the pin, so it is placed again.
        conn.execute(
            "UPDATE client_site SET name = ?2, next_visit_on = ?4, next_visit_note = ?5,
                 lat_e6 = CASE WHEN address = ?3 THEN lat_e6 END,
                 lng_e6 = CASE WHEN address = ?3 THEN lng_e6 END,
                 address = ?3, updated_by = ?6, updated_at_ns = ?7
             WHERE id = ?1",
            rusqlite::params![
                s.id,
                name,
                address,
                s.next_visit_on,
                note,
                &ctx.actor,
                ctx.now_ns as i64
            ],
        )?;
        s.id
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if s.id == 0 {
            "client_site.add"
        } else {
            "client_site.edit"
        })
        .node(client.legal_entity_id)
        .record(&format!("client_site:{id}"))
        .after(format!("{name}|{address}|{:?}|{note}", s.next_visit_on).as_bytes()),
    )?;
    Ok(id)
}

/// Places or moves a site's pin.
pub fn set_pin(
    conn: &Connection,
    ctx: &Ctx,
    site: i64,
    lat_e6: i64,
    lng_e6: i64,
    from_search: bool,
) -> CoreResult<()> {
    let client = invoices::load_client(conn, client_of_site(conn, site)?)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    if !(-90_000_000..=90_000_000).contains(&lat_e6)
        || !(-180_000_000..=180_000_000).contains(&lng_e6)
    {
        return Err(CoreError::Invalid("that point is not on the map".into()));
    }
    conn.execute(
        "UPDATE client_site SET lat_e6 = ?2, lng_e6 = ?3, updated_by = ?4, updated_at_ns = ?5 WHERE id = ?1",
        rusqlite::params![site, lat_e6, lng_e6, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("client_site.pin")
            .node(client.legal_entity_id)
            .record(&format!("client_site:{site}"))
            .after(
                format!(
                    "{lat_e6},{lng_e6},{}",
                    if from_search { "search" } else { "manual" }
                )
                .as_bytes(),
            ),
    )?;
    Ok(())
}

/// Archives a site: it leaves the map and the client's list.
pub fn archive(conn: &Connection, ctx: &Ctx, site: i64) -> CoreResult<()> {
    let client = invoices::load_client(conn, client_of_site(conn, site)?)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    conn.execute(
        "UPDATE client_site SET archived = 1, updated_by = ?2, updated_at_ns = ?3 WHERE id = ?1",
        rusqlite::params![site, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("client_site.archive")
            .node(client.legal_entity_id)
            .record(&format!("client_site:{site}")),
    )?;
    Ok(())
}

/// Metres between two points (equirectangular; fine at city scale).
pub fn distance_m(a: (i64, i64), b: (i64, i64)) -> i64 {
    let r = 6_371_000.0_f64;
    let (la1, lo1) = (a.0 as f64 / 1e6, a.1 as f64 / 1e6);
    let (la2, lo2) = (b.0 as f64 / 1e6, b.1 as f64 / 1e6);
    let x = (lo2 - lo1).to_radians() * ((la1 + la2) / 2.0).to_radians().cos();
    let y = (la2 - la1).to_radians();
    ((x * x + y * y).sqrt() * r).round() as i64
}

fn sites_where(
    conn: &Connection,
    ctx: &Ctx,
    filter: &str,
    arg: i64,
    places: &[(String, i64, i64)],
) -> CoreResult<Vec<Site>> {
    let today = localtime::local_date(ctx.now_ns, &crate::home::org_time_zone(conn)?);
    let today_n = localtime::day_number(&today).unwrap_or(0);
    let mut stmt = conn.prepare(&format!(
        "SELECT s.id, s.client_id, c.name, s.name, s.address, s.lat_e6, s.lng_e6, s.next_visit_on,
                s.next_visit_note, c.unit_id, c.legal_entity_id
         FROM client_site s JOIN client c ON c.id = s.client_id
         WHERE s.archived = 0 AND c.archived = 0 AND {filter}
         ORDER BY c.name COLLATE NOCASE, s.name COLLATE NOCASE, s.id"
    ))?;
    let rows = stmt.query_map([arg], |r| {
        Ok((
            Site {
                id: r.get(0)?,
                client_id: r.get(1)?,
                client_name: r.get(2)?,
                name: r.get(3)?,
                address: r.get(4)?,
                lat_e6: r.get(5)?,
                lng_e6: r.get(6)?,
                next_visit_on: r.get(7)?,
                next_visit_note: r.get(8)?,
                this_week: false,
                nearest: None,
                can_edit: false,
            },
            r.get::<_, i64>(9)?,
            r.get::<_, i64>(10)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (mut s, unit, entity) = row?;
        if !can_read(conn, ctx, entity, unit) {
            continue;
        }
        s.can_edit = access::allows(conn, ctx, cap::LEDGER_DRAFT, entity);
        s.this_week = s
            .next_visit_on
            .as_deref()
            .and_then(localtime::day_number)
            .is_some_and(|d| (today_n..today_n + 7).contains(&d));
        if let (Some(la), Some(lo)) = (s.lat_e6, s.lng_e6) {
            s.nearest = places
                .iter()
                .map(|(n, pla, plo)| (n.clone(), distance_m((la, lo), (*pla, *plo))))
                .min_by_key(|(_, d)| *d);
        }
        out.push(s);
    }
    Ok(out)
}

/// One client's job sites. Whoever may see the client.
pub fn list(conn: &Connection, ctx: &Ctx, client_id: i64) -> CoreResult<Vec<Site>> {
    let client = invoices::load_client(conn, client_id)?;
    if !can_read(conn, ctx, client.legal_entity_id, client.unit_id) {
        access::authorize(conn, ctx, cap::LEDGER_READ, client.legal_entity_id)?;
    }
    sites_where(conn, ctx, "s.client_id = ?1", client_id, &[])
}

/// Every job site the viewer may see, for the map; `places` are the viewer's
/// placed offices and locations (name, lat, lng) for the nearest one.
pub fn for_map(
    conn: &Connection,
    ctx: &Ctx,
    places: &[(String, i64, i64)],
) -> CoreResult<Vec<Site>> {
    sites_where(conn, ctx, "?1 = ?1", 0, places)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, ACCOUNTANT, CPA, MANAGER, STAFF, STRANGER};
    use crate::invoices::{BillingMethod, Client, Delivery};

    fn client(s: &Sample, unit: i64, name: &str) -> i64 {
        invoices::save_client(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Client {
                id: 0,
                legal_entity_id: s.company_a,
                name: name.into(),
                email: String::new(),
                billing_method: BillingMethod::Fixed,
                hourly_rate_cents: 0,
                terms_days: 15,
                delivery: Delivery::Link,
                unit_id: unit,
                business_line_id: None,
                archived: false,
            },
        )
        .unwrap()
    }

    fn site(
        s: &Sample,
        client: i64,
        name: &str,
        addr: &str,
        visit: Option<&str>,
    ) -> CoreResult<i64> {
        save(
            &s.conn,
            &ctx(ACCOUNTANT),
            &SiteInput {
                id: 0,
                client_id: client,
                name: name.into(),
                address: addr.into(),
                next_visit_on: visit.map(Into::into),
                next_visit_note: "Cleaning 9:00".into(),
            },
        )
    }

    fn today(s: &Sample) -> String {
        localtime::local_date(
            ctx(ACCOUNTANT).now_ns,
            &crate::home::org_time_zone(&s.conn).unwrap(),
        )
    }

    #[test]
    fn a_client_has_several_sites_and_the_map_shows_them_with_the_nearest_place() {
        let s = sample();
        let c = client(&s, s.location_1, "Harbor Dental");
        let a = site(&s, c, "Main office", "1 Sample St", None).unwrap();
        site(&s, c, "Annex", "2 Sample St", None).unwrap();
        set_pin(&s.conn, &ctx(ACCOUNTANT), a, 47_610_000, -122_330_000, true).unwrap();
        assert_eq!(list(&s.conn, &ctx(ACCOUNTANT), c).unwrap().len(), 2);
        let places = vec![
            ("Location 1".to_string(), 47_620_000, -122_330_000),
            ("Location 2".to_string(), 47_000_000, -122_000_000),
        ];
        let m = for_map(&s.conn, &ctx(ACCOUNTANT), &places).unwrap();
        let main = m.iter().find(|x| x.id == a).unwrap();
        let (near, d) = main.nearest.clone().unwrap();
        assert_eq!(near, "Location 1");
        assert!((1_000..1_200).contains(&d), "{d}");
        assert!(main.can_edit);
        assert!(m.iter().find(|x| x.id != a).unwrap().nearest.is_none());
    }

    #[test]
    fn only_people_who_see_the_client_see_its_sites() {
        let s = sample();
        let here = client(&s, s.location_1, "Harbor Dental");
        let there = client(&s, s.location_2, "Lakeview HOA");
        site(&s, here, "Office", "1 Sample St", None).unwrap();
        site(&s, there, "Clubhouse", "45 Sample Ave", None).unwrap();
        // The manager reads time at Location 1 only.
        let m = for_map(&s.conn, &ctx(MANAGER), &[]).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].client_name, "Harbor Dental");
        assert!(!m[0].can_edit);
        assert!(list(&s.conn, &ctx(MANAGER), there).is_err());
        assert!(for_map(&s.conn, &ctx(STRANGER), &[]).unwrap().is_empty());
        assert_eq!(for_map(&s.conn, &ctx(CPA), &[]).unwrap().len(), 2);
        // Seeing is not changing.
        let e = save(
            &s.conn,
            &ctx(MANAGER),
            &SiteInput {
                id: 0,
                client_id: here,
                name: "X".into(),
                address: "9 Sample St".into(),
                next_visit_on: None,
                next_visit_note: String::new(),
            },
        );
        assert!(e.is_err());
    }

    #[test]
    fn this_week_covers_the_next_seven_days() {
        let s = sample();
        let c = client(&s, s.location_1, "Pine Street Cafe");
        let t = today(&s);
        site(&s, c, "Today", "1 A St", Some(&t)).unwrap();
        site(
            &s,
            c,
            "Day 6",
            "2 A St",
            Some(&localtime::add_days(&t, 6).unwrap()),
        )
        .unwrap();
        site(
            &s,
            c,
            "Day 7",
            "3 A St",
            Some(&localtime::add_days(&t, 7).unwrap()),
        )
        .unwrap();
        site(
            &s,
            c,
            "Past",
            "4 A St",
            Some(&localtime::add_days(&t, -1).unwrap()),
        )
        .unwrap();
        let m = for_map(&s.conn, &ctx(ACCOUNTANT), &[]).unwrap();
        let week: Vec<_> = m
            .iter()
            .filter(|x| x.this_week)
            .map(|x| x.name.as_str())
            .collect();
        assert_eq!(week, vec!["Day 6", "Today"]);
    }

    #[test]
    fn duplicates_bad_input_and_a_new_address_are_handled() {
        let s = sample();
        let c = client(&s, s.location_1, "Harbor Dental");
        let a = site(&s, c, "Office", "1 Sample  St", None).unwrap();
        assert!(site(&s, c, "Again", "1 sample st", None).is_err());
        assert!(site(&s, c, "", "5 Sample St", None).is_err());
        assert!(site(&s, c, "Bad date", "6 Sample St", Some("2026-13-40")).is_err());
        assert!(set_pin(&s.conn, &ctx(ACCOUNTANT), a, 91_000_000, 0, false).is_err());
        set_pin(
            &s.conn,
            &ctx(ACCOUNTANT),
            a,
            47_000_000,
            -122_000_000,
            false,
        )
        .unwrap();
        let edit = |addr: &str| {
            save(
                &s.conn,
                &ctx(ACCOUNTANT),
                &SiteInput {
                    id: a,
                    client_id: c,
                    name: "Office".into(),
                    address: addr.into(),
                    next_visit_on: None,
                    next_visit_note: String::new(),
                },
            )
            .unwrap()
        };
        edit("1 Sample  St");
        assert!(list(&s.conn, &ctx(ACCOUNTANT), c).unwrap()[0]
            .lat_e6
            .is_some());
        edit("7 Other Rd");
        assert!(list(&s.conn, &ctx(ACCOUNTANT), c).unwrap()[0]
            .lat_e6
            .is_none());
    }

    #[test]
    fn archived_sites_and_clients_leave_the_map() {
        let s = sample();
        let c = client(&s, s.location_1, "Harbor Dental");
        let a = site(&s, c, "Office", "1 Sample St", None).unwrap();
        site(&s, c, "Annex", "2 Sample St", None).unwrap();
        archive(&s.conn, &ctx(ACCOUNTANT), a).unwrap();
        assert_eq!(for_map(&s.conn, &ctx(ACCOUNTANT), &[]).unwrap().len(), 1);
        // The address of an archived site can be used again.
        site(&s, c, "Office again", "1 Sample St", None).unwrap();
        let mut cl = invoices::load_client(&s.conn, c).unwrap();
        cl.archived = true;
        invoices::save_client(&s.conn, &ctx(ACCOUNTANT), &cl).unwrap();
        assert!(for_map(&s.conn, &ctx(ACCOUNTANT), &[]).unwrap().is_empty());
    }

    #[test]
    fn search_finds_a_client_by_its_job_site_address() {
        let s = sample();
        let c = client(&s, s.location_1, "Harbor Dental");
        site(&s, c, "Clubhouse", "45 Lakeview Ave", None).unwrap();
        let hits = crate::search::everything(&s.conn, &ctx(ACCOUNTANT), "lakeview").unwrap();
        let h = hits.iter().find(|h| h.id == c).unwrap();
        assert_eq!(h.title, "Harbor Dental");
        assert!(h.detail.contains("Clubhouse"));
        assert!(crate::search::everything(&s.conn, &ctx(STAFF), "lakeview")
            .unwrap()
            .iter()
            .all(|h| h.id != c || h.kind != crate::search::HitKind::Client));
    }

    #[test]
    fn ask_lists_sites_with_the_callers_access_and_no_street_address() {
        let s = sample();
        let c = client(&s, s.location_1, "Harbor Dental");
        // Home needs a real date: 2026-12-11.
        let real = |who: &str| Ctx {
            now_ns: 1_797_000_000_000_000_000,
            ..ctx(who)
        };
        let t = localtime::local_date(
            real(ACCOUNTANT).now_ns,
            &crate::home::org_time_zone(&s.conn).unwrap(),
        );
        site(&s, c, "Main office", "1 Secret St", Some(&t)).unwrap();
        let mut red = crate::assistant::Redactor::default();
        let out = crate::assistant::run_tool(
            &s.conn,
            &real(ACCOUNTANT),
            &mut red,
            "job_sites",
            &serde_json::json!({"this_week_only": true}),
        );
        assert!(!out.is_error, "{}", out.content);
        assert!(out.content.contains("Main office"));
        assert!(!out.content.contains("Secret"));
        assert_eq!(out.link.unwrap().path, "/locations");
        let none = crate::assistant::run_tool(
            &s.conn,
            &real(STRANGER),
            &mut red,
            "job_sites",
            &serde_json::json!({"this_week_only": false}),
        );
        assert!(!none.content.contains("Main office"));
    }
}
