//! Licenses for people and places, with expiry reminders (#587, decision 0075,
//! board 94).
//!
//! A company names the license types it tracks, each for a person or a place,
//! and which job titles or places require one. A license records its type,
//! issuer, the number's last 4 characters (never more), its expiry and a card
//! photo in Files. HR and the owner (`people.manage`) add and check licenses;
//! a person can add their own, which counts once HR checks it. Managers read
//! their places' licenses (`people.read`).
//!
//! The hourly run sends one task and one email for each of the 60, 30 and 7
//! day milestones: to the person and their manager, or to the owner for a
//! place license. An expired or missing license only warns when a manager
//! schedules the person (the owner chose warn only); it never blocks clock-in.

use crate::access::{self, cap};
use crate::hiring::{access_principals, owners};
use crate::{audit, localtime, org, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Reminder milestones, in days before expiry.
pub const MILESTONES: [i64; 3] = [60, 30, 7];
const MAX_NAME: usize = 80;
const MAX_ISSUER: usize = 80;
/// Licenses looked at per hourly run.
const SCAN: i64 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeInput {
    pub id: Option<i64>,
    pub company_id: i64,
    pub name: String,
    pub for_place: bool,
    pub archived: bool,
    /// Job titles that require it (person licenses).
    pub title_ids: Vec<i64>,
    /// Places that require it (place licenses).
    pub place_ids: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseType {
    pub id: i64,
    pub company_id: i64,
    pub name: String,
    pub for_place: bool,
    pub archived: bool,
    pub title_ids: Vec<i64>,
    pub place_ids: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseInput {
    pub type_id: i64,
    pub person_id: Option<i64>,
    pub place_id: Option<i64>,
    pub issuer: String,
    /// The full number as typed; only its last 4 characters are kept.
    pub number: String,
    /// YYYY-MM-DD; none for a license that doesn't expire.
    pub expires_on: Option<String>,
    pub file_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct License {
    pub id: i64,
    pub type_id: i64,
    pub type_name: String,
    pub person_id: Option<i64>,
    /// The person's name, or the place's for a place license.
    pub holder: String,
    /// The place it is shown under: the license's place, or the person's.
    pub place_id: Option<i64>,
    pub place: Option<String>,
    pub issuer: String,
    pub number_last4: String,
    pub expires_on: Option<String>,
    /// Days until it expires (negative once expired), in the holder's time zone.
    pub days_left: Option<i64>,
    pub file_id: Option<i64>,
    pub checked: bool,
    pub added_by: String,
    pub added_at_ns: u64,
}

/// Someone or somewhere without a license their title or place requires.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    pub type_id: i64,
    pub type_name: String,
    pub person_id: Option<i64>,
    pub holder: String,
    pub place_id: i64,
    pub place: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// Current licenses, soonest expiry first.
    pub licenses: Vec<License>,
    pub missing: Vec<Missing>,
}

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::Invalid(m.into())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in first".into()));
    }
    Ok(())
}

fn line(s: &str, max: usize, what: &str) -> CoreResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > max || s.contains(['\r', '\n']) {
        return Err(invalid(format!(
            "{what}: one line of up to {max} characters"
        )));
    }
    Ok(s.to_string())
}

fn company_of(conn: &Connection, place: i64) -> CoreResult<i64> {
    let n = org::get(conn, place)?;
    Ok(n.legal_entity_id.unwrap_or(n.id))
}

fn can(conn: &Connection, ctx: &Ctx, c: access::Cap, place: i64) -> bool {
    access::authorize(conn, ctx, c, place).is_ok()
}

/// The places of the person's current jobs.
fn places_of(conn: &Connection, person: i64, today: &str) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT DISTINCT COALESCE(location_id, company_id) FROM job
             WHERE person_id = ?1 AND (end_date IS NULL OR end_date >= ?2)",
        )?
        .query_map(rusqlite::params![person, today], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

fn today_at(conn: &Connection, place: Option<i64>, now_ns: u64) -> CoreResult<String> {
    let tz = match place {
        Some(p) => org::get(conn, p)?.time_zone,
        None => "America/Chicago".to_string(),
    };
    Ok(localtime::local_date(now_ns, &tz))
}

fn is_me(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    Ok(access_principals(conn, person)?.contains(&ctx.actor))
}

/// Adds or changes a license type and which titles or places require it
/// (people.manage at the company).
pub fn save_type(conn: &Connection, ctx: &Ctx, input: &TypeInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, input.company_id)?;
    let name = line(&input.name, MAX_NAME, "the license's name")?;
    if input.for_place && !input.title_ids.is_empty() {
        return Err(invalid(
            "a place license is required by places, not job titles",
        ));
    }
    if !input.for_place && !input.place_ids.is_empty() {
        return Err(invalid(
            "a person's license is required by job titles, not places",
        ));
    }
    for p in &input.place_ids {
        if company_of(conn, *p)? != input.company_id {
            return Err(invalid("a required place belongs to another company"));
        }
    }
    let id = match input.id {
        Some(id) => {
            let company: i64 = conn
                .query_row(
                    "SELECT company_id FROM license_type WHERE id = ?1",
                    [id],
                    |r| r.get(0),
                )
                .optional()?
                .ok_or_else(|| CoreError::NotFound("no such license type".into()))?;
            if company != input.company_id {
                return Err(invalid("a license type stays with its company"));
            }
            conn.execute(
                "UPDATE license_type SET name = ?2, for_place = ?3, archived = ?4,
                     updated_by = ?5, updated_at_ns = ?6 WHERE id = ?1",
                rusqlite::params![
                    id,
                    name,
                    input.for_place,
                    input.archived,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO license_type (company_id, name, for_place, archived, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![
                    input.company_id,
                    name,
                    input.for_place,
                    input.archived,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _)
                    if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    invalid("the company already has a license with this name")
                }
                e => e.into(),
            })?;
            conn.last_insert_rowid()
        }
    };
    conn.execute("DELETE FROM license_requirement WHERE type_id = ?1", [id])?;
    for t in &input.title_ids {
        conn.execute(
            "INSERT OR IGNORE INTO license_requirement (type_id, job_title_id) VALUES (?1, ?2)",
            (id, t),
        )?;
    }
    for p in &input.place_ids {
        conn.execute(
            "INSERT OR IGNORE INTO license_requirement (type_id, place_id) VALUES (?1, ?2)",
            (id, p),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("license_type.save")
            .node(input.company_id)
            .record(&format!("license_type:{id}")),
    )?;
    Ok(id)
}

fn requirements(conn: &Connection, type_id: i64) -> CoreResult<(Vec<i64>, Vec<i64>)> {
    let mut titles = Vec::new();
    let mut places = Vec::new();
    for r in conn
        .prepare_cached(
            "SELECT job_title_id, place_id FROM license_requirement WHERE type_id = ?1
             ORDER BY job_title_id, place_id",
        )?
        .query_map([type_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?
    {
        let (t, p) = r?;
        if t != 0 {
            titles.push(t);
        }
        if p != 0 {
            places.push(p);
        }
    }
    Ok((titles, places))
}

/// A company's license types. Anyone signed in may read the names (a person
/// adds their own license by type).
pub fn types(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<Vec<LicenseType>> {
    signed_in(ctx)?;
    let rows: Vec<(i64, String, bool, bool)> = conn
        .prepare_cached(
            "SELECT id, name, for_place, archived FROM license_type WHERE company_id = ?1
             ORDER BY archived, name",
        )?
        .query_map([company], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|(id, name, for_place, archived)| {
            let (title_ids, place_ids) = requirements(conn, id)?;
            Ok(LicenseType {
                id,
                company_id: company,
                name,
                for_place,
                archived,
                title_ids,
                place_ids,
            })
        })
        .collect()
}

/// The last 4 letters or digits of a number, as kept.
pub fn last4(number: &str) -> CoreResult<String> {
    let chars: Vec<char> = number
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if chars.is_empty() || number.chars().count() > 40 {
        return Err(invalid("type the license number, up to 40 characters"));
    }
    Ok(chars[chars.len().saturating_sub(4)..].iter().collect())
}

/// Adds a license. HR and the owner add anyone's, checked at once; a person
/// adds their own, which counts once HR checks it.
pub fn save(conn: &Connection, ctx: &Ctx, input: &LicenseInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    let (company, for_place, archived): (i64, bool, bool) = conn
        .query_row(
            "SELECT company_id, for_place, archived FROM license_type WHERE id = ?1",
            [input.type_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound("no such license type".into()))?;
    if archived {
        return Err(invalid("this license type is no longer used"));
    }
    let checked = match (input.person_id, input.place_id) {
        (Some(person), None) if !for_place => {
            let today = today_at(conn, Some(company), ctx.now_ns)?;
            let places = places_of(conn, person, &today)?;
            let mut in_company = false;
            for p in &places {
                in_company |= company_of(conn, *p)? == company;
            }
            if !in_company {
                return Err(invalid("they don't work for this company"));
            }
            if places
                .iter()
                .any(|p| can(conn, ctx, cap::PEOPLE_MANAGE, *p))
            {
                true
            } else if is_me(conn, ctx, person)? {
                false
            } else {
                return Err(CoreError::Denied(
                    "only HR adds someone else's license".into(),
                ));
            }
        }
        (None, Some(place)) if for_place => {
            if company_of(conn, place)? != company {
                return Err(invalid("this place belongs to another company"));
            }
            access::authorize(conn, ctx, cap::PEOPLE_MANAGE, place)?;
            true
        }
        _ => {
            return Err(invalid(
                "a license belongs to a person or a place, as its type says",
            ))
        }
    };
    let issuer = line(&input.issuer, MAX_ISSUER, "who issued it")?;
    let number = last4(&input.number)?;
    let expires = match input.expires_on.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d) => {
            localtime::day_number(d).ok_or_else(|| invalid("an expiry is YYYY-MM-DD"))?;
            Some(d.to_string())
        }
    };
    conn.execute(
        "INSERT INTO license (type_id, person_id, place_id, issuer, number_last4, expires_on,
             file_id, added_by, added_at_ns, checked_by, checked_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![
            input.type_id,
            input.person_id,
            input.place_id,
            issuer,
            number,
            expires,
            input.file_id,
            ctx.actor,
            ctx.now_ns as i64,
            checked.then_some(&ctx.actor),
            checked.then_some(ctx.now_ns as i64),
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("license.save")
            .node(company)
            .record(&format!("license:{id}")),
    )?;
    Ok(id)
}

/// HR or the owner checked a license someone added against the card. Never
/// the license's own holder.
pub fn check(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let (person, place, company): (Option<i64>, Option<i64>, i64) = conn
        .query_row(
            "SELECT l.person_id, l.place_id, t.company_id FROM license l
             JOIN license_type t ON t.id = l.type_id WHERE l.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound("no such license".into()))?;
    let ok = match (person, place) {
        (Some(p), _) => {
            if is_me(conn, ctx, p)? {
                return Err(CoreError::Denied("someone else checks your license".into()));
            }
            let today = today_at(conn, Some(company), ctx.now_ns)?;
            places_of(conn, p, &today)?
                .iter()
                .any(|x| can(conn, ctx, cap::PEOPLE_MANAGE, *x))
        }
        (None, Some(pl)) => can(conn, ctx, cap::PEOPLE_MANAGE, pl),
        _ => false,
    };
    if !ok {
        return Err(CoreError::Denied("HR or the owner checks licenses".into()));
    }
    conn.execute(
        "UPDATE license SET checked_by = ?2, checked_at_ns = ?3 WHERE id = ?1 AND checked_by IS NULL",
        rusqlite::params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("license.check")
            .node(company)
            .record(&format!("license:{id}")),
    )?;
    Ok(())
}

/// Every current license: the newest by expiry for each holder and type.
fn current(conn: &Connection) -> CoreResult<Vec<(License, i64)>> {
    let mut out: Vec<(License, i64)> = Vec::new();
    let mut stmt = conn.prepare_cached(
        "SELECT l.id, l.type_id, t.name, l.person_id, l.place_id, l.issuer, l.number_last4,
                l.expires_on, l.file_id, l.checked_by IS NOT NULL, l.added_by, l.added_at_ns,
                t.company_id,
                COALESCE(p.display_name, n.name)
         FROM license l JOIN license_type t ON t.id = l.type_id
         LEFT JOIN person p ON p.id = l.person_id
         LEFT JOIN node n ON n.id = l.place_id
         WHERE t.archived = 0
           AND NOT EXISTS (
             SELECT 1 FROM license o WHERE o.type_id = l.type_id
               AND o.person_id IS l.person_id AND o.place_id IS l.place_id
               AND (COALESCE(o.expires_on, '9999') > COALESCE(l.expires_on, '9999')
                    OR (COALESCE(o.expires_on, '9999') = COALESCE(l.expires_on, '9999') AND o.id > l.id)))
         ORDER BY COALESCE(l.expires_on, '9999'), l.id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            License {
                id: r.get(0)?,
                type_id: r.get(1)?,
                type_name: r.get(2)?,
                person_id: r.get(3)?,
                holder: r.get(13)?,
                place_id: r.get(4)?,
                place: None,
                issuer: r.get(5)?,
                number_last4: r.get(6)?,
                expires_on: r.get(7)?,
                days_left: None,
                file_id: r.get(8)?,
                checked: r.get(9)?,
                added_by: r.get(10)?,
                added_at_ns: r.get::<_, i64>(11)? as u64,
            },
            r.get::<_, i64>(12)?,
        ))
    })?;
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Fills in the place a license shows under and its days left.
fn place_and_days(conn: &Connection, l: &mut License, company: i64, now_ns: u64) -> CoreResult<()> {
    let place = match (l.place_id, l.person_id) {
        (Some(p), _) => Some(p),
        (None, Some(person)) => {
            let today = today_at(conn, Some(company), now_ns)?;
            let mut at = None;
            for p in places_of(conn, person, &today)? {
                if company_of(conn, p)? == company {
                    at = Some(p);
                    break;
                }
            }
            at
        }
        _ => None,
    };
    l.place_id = place;
    let node = org::get(conn, place.unwrap_or(company))?;
    l.place = place.map(|_| node.name.clone());
    let today = localtime::local_date(now_ns, &node.time_zone);
    l.days_left = match (&l.expires_on, localtime::day_number(&today)) {
        (Some(e), Some(t)) => localtime::day_number(e).map(|d| d - t),
        _ => None,
    };
    Ok(())
}

fn under(conn: &Connection, place: i64, filter: Option<i64>) -> CoreResult<bool> {
    Ok(match filter {
        None => true,
        Some(f) => access::ancestors(conn, place)?.contains(&f),
    })
}

/// The licenses the caller may read, soonest expiry first, and who lacks a
/// required one (`place` narrows to a place and what is under it).
pub fn list(conn: &Connection, ctx: &Ctx, place: Option<i64>) -> CoreResult<Listing> {
    signed_in(ctx)?;
    let mut licenses = Vec::new();
    for (mut l, company) in current(conn)? {
        place_and_days(conn, &mut l, company, ctx.now_ns)?;
        let readable = match (l.person_id, l.place_id) {
            (Some(p), _) if is_me(conn, ctx, p)? => true,
            (_, Some(at)) => can(conn, ctx, cap::PEOPLE_READ, at),
            _ => can(conn, ctx, cap::PEOPLE_MANAGE, company),
        };
        if !readable {
            continue;
        }
        if let Some(at) = l.place_id {
            if !under(conn, at, place)? {
                continue;
            }
        } else if place.is_some() {
            continue;
        }
        licenses.push(l);
    }
    let mut missing = Vec::new();
    for m in missing_all(conn, ctx.now_ns)? {
        if can(conn, ctx, cap::PEOPLE_READ, m.place_id) && under(conn, m.place_id, place)? {
            missing.push(m);
        }
    }
    Ok(Listing { licenses, missing })
}

/// The caller's own licenses.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<License>> {
    signed_in(ctx)?;
    let person: Option<i64> = conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    let Some(person) = person else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (mut l, company) in current(conn)? {
        if l.person_id == Some(person) {
            place_and_days(conn, &mut l, company, ctx.now_ns)?;
            out.push(l);
        }
    }
    Ok(out)
}

/// Every required license nobody has on file: people by their current job's
/// title, places by their requirement.
fn missing_all(conn: &Connection, now_ns: u64) -> CoreResult<Vec<Missing>> {
    let today = localtime::local_date(now_ns, "America/Chicago");
    let mut out = Vec::new();
    let people: Vec<(i64, String, i64, String, i64, String)> = conn
        .prepare_cached(
            "SELECT DISTINCT t.id, t.name, p.id, p.display_name,
                    COALESCE(j.location_id, j.company_id), n.name
             FROM license_requirement r JOIN license_type t ON t.id = r.type_id
             JOIN job j ON j.job_title_id = r.job_title_id AND j.company_id = t.company_id
             JOIN person p ON p.id = j.person_id
             JOIN node n ON n.id = COALESCE(j.location_id, j.company_id)
             WHERE r.job_title_id != 0 AND t.archived = 0
               AND (j.end_date IS NULL OR j.end_date >= ?1)
               AND NOT EXISTS (SELECT 1 FROM license l WHERE l.type_id = t.id AND l.person_id = p.id)
             ORDER BY p.display_name",
        )?
        .query_map([&today], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    for (type_id, type_name, person, holder, place_id, place) in people {
        out.push(Missing {
            type_id,
            type_name,
            person_id: Some(person),
            holder,
            place_id,
            place,
        });
    }
    let places: Vec<(i64, String, i64, String)> = conn
        .prepare_cached(
            "SELECT t.id, t.name, n.id, n.name FROM license_requirement r
             JOIN license_type t ON t.id = r.type_id JOIN node n ON n.id = r.place_id
             WHERE r.place_id != 0 AND t.archived = 0
               AND NOT EXISTS (SELECT 1 FROM license l WHERE l.type_id = t.id AND l.place_id = n.id)
             ORDER BY n.name",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    for (type_id, type_name, place_id, place) in places {
        out.push(Missing {
            type_id,
            type_name,
            person_id: None,
            holder: place.clone(),
            place_id,
            place,
        });
    }
    Ok(out)
}

/// Why scheduling this person on `day` deserves a second look: a license
/// their title requires that is missing, unchecked or expired on that day.
/// Warn only: it never blocks.
pub fn schedule_warning(conn: &Connection, person: i64, day: &str) -> CoreResult<Option<String>> {
    let needed: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT DISTINCT t.id, t.name FROM job j
             JOIN license_requirement r ON r.job_title_id = j.job_title_id AND r.job_title_id != 0
             JOIN license_type t ON t.id = r.type_id AND t.company_id = j.company_id AND t.archived = 0
             WHERE j.person_id = ?1 AND j.start_date <= ?2 AND (j.end_date IS NULL OR j.end_date >= ?2)
             ORDER BY t.name",
        )?
        .query_map(rusqlite::params![person, day], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (type_id, name) in needed {
        let best: Option<Option<String>> = conn
            .query_row(
                "SELECT expires_on FROM license WHERE type_id = ?1 AND person_id = ?2
                   AND checked_by IS NOT NULL
                 ORDER BY COALESCE(expires_on, '9999') DESC LIMIT 1",
                (type_id, person),
                |r| r.get(0),
            )
            .optional()?;
        match best {
            None => return Ok(Some(format!("No checked {name} license on file"))),
            Some(Some(e)) if e.as_str() < day => {
                return Ok(Some(format!("{name} license expired on {e}")))
            }
            _ => {}
        }
    }
    Ok(None)
}

fn address_of(conn: &Connection, principal: &str) -> CoreResult<Option<String>> {
    if let Some(a) = crate::email_confirm::confirmed_email(conn, principal)? {
        return Ok(Some(a));
    }
    Ok(conn
        .query_row(
            "SELECT work_email FROM person WHERE principal = ?1",
            [principal],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Hourly: for each license reaching 60, 30 or 7 days before expiry, one
/// task and one email to the person and their manager (place licenses: the
/// owner), once per milestone. Returns how many licenses were reminded.
pub fn remind(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let mut sent = 0;
    for (mut l, company) in current(conn)?.into_iter().take(SCAN as usize) {
        if l.expires_on.is_none() {
            continue;
        }
        place_and_days(conn, &mut l, company, now_ns)?;
        let Some(left) = l.days_left else { continue };
        if left < 0 {
            continue;
        }
        let due: Vec<i64> = MILESTONES.iter().copied().filter(|m| left <= *m).collect();
        if due.is_empty() {
            continue;
        }
        let done: Vec<i64> = conn
            .prepare_cached("SELECT days FROM license_reminder WHERE license_id = ?1")?
            .query_map([l.id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        if due.iter().all(|m| done.contains(m)) {
            continue;
        }
        for m in &due {
            conn.execute(
                "INSERT OR IGNORE INTO license_reminder (license_id, days, sent_at_ns) VALUES (?1, ?2, ?3)",
                rusqlite::params![l.id, m, now_ns as i64],
            )?;
        }
        let expires = l.expires_on.clone().unwrap_or_default();
        let mut who: Vec<String> = Vec::new();
        match (l.person_id, l.place_id) {
            (Some(person), Some(place)) => {
                who.extend(access_principals(conn, person)?);
                for m in crate::hr_checklist::holders(conn, person, None, place, now_ns)? {
                    if !who.contains(&m) {
                        who.push(m);
                    }
                }
            }
            (Some(person), None) => who.extend(access_principals(conn, person)?),
            (None, _) => who.extend(owners(conn, now_ns)?),
        }
        let title = format!("Renew {} for {} by {expires}", l.type_name, l.holder);
        for p in &who {
            tasks::assign(
                conn,
                &ctx,
                p,
                &title,
                &format!("license:{}", l.id),
                l.place_id,
                Some(&expires),
            )?;
            if let Some(addr) = address_of(conn, p)? {
                let text = format!(
                    "{}'s {} license (ending {}) expires on {expires}, in {left} days. \
                     Add the renewed license in Business OS under People › Licenses.",
                    l.holder, l.type_name, l.number_last4
                );
                crate::email::enqueue(conn, &ctx, "license_reminder", &addr, &title, &text, None)?;
            }
        }
        audit::record(
            conn,
            &ctx,
            &audit::Event::ok("license.remind")
                .record(&format!("license:{}", l.id))
                .after(format!("{left}").as_bytes()),
        )?;
        sent += 1;
    }
    Ok(sent)
}

/// For the joining page: the licenses a hire's title requires, and how many
/// are on file and checked.
pub(crate) fn hire_status(
    conn: &Connection,
    person: Option<i64>,
    company: i64,
    title: Option<i64>,
) -> CoreResult<Option<(u32, u32, Option<u64>)>> {
    let Some(title) = title else { return Ok(None) };
    let types: Vec<i64> = conn
        .prepare_cached(
            "SELECT t.id FROM license_requirement r JOIN license_type t ON t.id = r.type_id
             WHERE r.job_title_id = ?1 AND t.company_id = ?2 AND t.archived = 0",
        )?
        .query_map((title, company), |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if types.is_empty() {
        return Ok(None);
    }
    let mut checked = 0;
    let mut at: Option<u64> = None;
    if let Some(p) = person {
        for t in &types {
            let c: Option<i64> = conn
                .query_row(
                    "SELECT MAX(checked_at_ns) FROM license WHERE type_id = ?1 AND person_id = ?2
                       AND checked_by IS NOT NULL",
                    (t, p),
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if let Some(c) = c {
                checked += 1;
                at = at.max(Some(c as u64));
            }
        }
    }
    Ok(Some((types.len() as u32, checked, at)))
}

#[cfg(test)]
mod tests;
