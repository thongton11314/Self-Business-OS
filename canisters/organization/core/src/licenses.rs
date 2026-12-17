//! Licenses for people, places and the business, with expiry reminders (#587,
//! decision 0075, board 94; flexible types #706, decision 0096, boards 138 to
//! 140).
//!
//! A company names the license types it tracks. Each type is held by a
//! person, by each place or by the business itself, and carries its own
//! group, usual issuer, short name, whether it runs out and for how long,
//! reminder days, a renewal note and what to ask for. Job titles or places
//! require a type, or any one of several ("any one of" groups). A license
//! records its type, issuer, the number's last 4 characters (never more), its
//! expiry and a card photo in Files. HR and the owner (`people.manage`) add,
//! edit, merge and archive types and add and check licenses; a person can add
//! their own, which counts once HR checks it. Anyone adding a license may name
//! a type nobody set up yet ("Something else"): it is made at once, marked for
//! review, and only HR or the owner keeps, renames or folds it. Managers read
//! their places' licenses (`people.read`).
//!
//! The hourly run sends one task and one email at each of a type's reminder
//! milestones (60, 30 and 7 days unless the type says otherwise): to the
//! person and their manager, or to the owners for a place's or the business's
//! license. An expired or missing license only warns when a manager schedules
//! the person (the owner chose warn only); it never blocks clock-in.

use crate::access::{self, cap};
use crate::hiring::{access_principals, owners};
use crate::{audit, localtime, org, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Reminder milestones, in days before expiry, for a type that sets none.
pub const MILESTONES: [i64; 3] = [60, 30, 7];
/// At most this many reminder milestones per type.
pub const MAX_REMINDERS: usize = 4;
const MAX_NAME: usize = 80;
const MAX_ISSUER: usize = 80;
const MAX_GROUP: usize = 40;
const MAX_SHORT: usize = 12;
const MAX_NOTE: usize = 300;
/// Licenses looked at per hourly run.
const SCAN: i64 = 500;

/// Whether a type asks for a photo of the card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Photo {
    No,
    #[default]
    Optional,
    Required,
}

impl Photo {
    fn code(self) -> i64 {
        match self {
            Photo::No => 0,
            Photo::Optional => 1,
            Photo::Required => 2,
        }
    }
    fn from_code(c: i64) -> Self {
        match c {
            0 => Photo::No,
            2 => Photo::Required,
            _ => Photo::Optional,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeInput {
    pub id: Option<i64>,
    pub company_id: i64,
    pub name: String,
    pub for_place: bool,
    /// Held by the business itself: a place license whose only holder is the company.
    pub for_business: bool,
    pub archived: bool,
    /// Job titles that require it (person licenses).
    pub title_ids: Vec<i64>,
    /// Places that require it (place licenses; the company for a business license).
    pub place_ids: Vec<i64>,
    /// For a title in `title_ids`, the other person types that also satisfy
    /// it ("any one of"). Titles not listed need this type itself.
    pub any_of: Vec<(i64, Vec<i64>)>,
    pub group: String,
    pub issuer: String,
    pub short_name: String,
    /// False: it never runs out; no expiry and no reminders.
    pub expires: bool,
    /// Usually good for this many months; 0 when unknown.
    pub valid_months: i64,
    /// Reminder milestones in days before expiry, at most 4.
    pub remind_days: Vec<i64>,
    pub renew_note: String,
    pub photo: Photo,
    pub ask_issued_on: bool,
}

impl Default for TypeInput {
    fn default() -> Self {
        Self {
            id: None,
            company_id: 0,
            name: String::new(),
            for_place: false,
            for_business: false,
            archived: false,
            title_ids: Vec::new(),
            place_ids: Vec::new(),
            any_of: Vec::new(),
            group: String::new(),
            issuer: String::new(),
            short_name: String::new(),
            expires: true,
            valid_months: 0,
            remind_days: MILESTONES.to_vec(),
            renew_note: String::new(),
            photo: Photo::Optional,
            ask_issued_on: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseType {
    pub id: i64,
    pub company_id: i64,
    pub name: String,
    pub for_place: bool,
    pub for_business: bool,
    pub archived: bool,
    pub title_ids: Vec<i64>,
    pub place_ids: Vec<i64>,
    pub any_of: Vec<(i64, Vec<i64>)>,
    pub group: String,
    pub issuer: String,
    pub short_name: String,
    pub expires: bool,
    pub valid_months: i64,
    pub remind_days: Vec<i64>,
    pub renew_note: String,
    pub photo: Photo,
    pub ask_issued_on: bool,
    /// Made with "Something else" and not yet reviewed by HR.
    pub review: bool,
    pub merged_into: Option<i64>,
    /// Licenses of this type on file (every one, current or not).
    pub on_file: u32,
}

/// A type nobody set up yet, named while adding a license ("Something else").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewType {
    pub company_id: i64,
    pub name: String,
    /// Held by the business itself (the license's place is the company).
    pub for_business: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LicenseInput {
    /// Ignored when `new_type` is set.
    pub type_id: i64,
    pub person_id: Option<i64>,
    pub place_id: Option<i64>,
    /// Empty: the type's usual issuer.
    pub issuer: String,
    /// The full number as typed; only its last 4 characters are kept.
    pub number: String,
    /// YYYY-MM-DD; none for a license that doesn't expire.
    pub expires_on: Option<String>,
    pub file_id: Option<i64>,
    /// YYYY-MM-DD.
    pub issued_on: Option<String>,
    pub new_type: Option<NewType>,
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
    pub issued_on: Option<String>,
}

/// Someone or somewhere without a license their title or place requires.
/// For an "any one of" group, `type_id` is the first type and `type_name`
/// names them all ("Manicurist or Operator").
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

/// Like `line`, but may be empty.
fn optional_line(s: &str, max: usize, what: &str) -> CoreResult<String> {
    if s.trim().is_empty() {
        return Ok(String::new());
    }
    line(s, max, what)
}

fn date(d: Option<&str>, what: &str) -> CoreResult<Option<String>> {
    match d.map(str::trim) {
        None | Some("") => Ok(None),
        Some(d) => {
            localtime::day_number(d).ok_or_else(|| invalid(format!("{what} is YYYY-MM-DD")))?;
            Ok(Some(d.to_string()))
        }
    }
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

/// Reminder days as kept: "60,30,7".
fn days_text(days: &[i64]) -> String {
    days.iter()
        .map(|d| d.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_days(s: &str) -> Vec<i64> {
    s.split(',').filter_map(|d| d.trim().parse().ok()).collect()
}

/// Reminder days checked and sorted, latest first.
fn check_days(days: &[i64], expires: bool) -> CoreResult<Vec<i64>> {
    let mut out: Vec<i64> = days.to_vec();
    out.sort_unstable_by(|a, b| b.cmp(a));
    out.dedup();
    if out.len() > MAX_REMINDERS || out.iter().any(|d| !(1..=365).contains(d)) {
        return Err(invalid(format!(
            "reminders: up to {MAX_REMINDERS}, each 1 to 365 days before it runs out"
        )));
    }
    if expires && out.is_empty() {
        return Err(invalid(
            "pick at least one reminder for a license that runs out",
        ));
    }
    Ok(out)
}

/// (company, for_place, for_business, archived) of a type.
fn type_row(conn: &Connection, id: i64) -> CoreResult<(i64, bool, bool, bool)> {
    conn.query_row(
        "SELECT company_id, for_place, for_business, archived FROM license_type WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound("no such license type".into()))
}

fn name_taken(e: rusqlite::Error) -> CoreError {
    match e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            invalid("the company already has a license type with this name; merge them instead")
        }
        e => e.into(),
    }
}

/// Adds or changes a license type: its settings and which titles or places
/// require it (people.manage at the company). Saving also marks a type made
/// with "Something else" as reviewed.
pub fn save_type(conn: &Connection, ctx: &Ctx, input: &TypeInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, input.company_id)?;
    let name = line(&input.name, MAX_NAME, "the license's name")?;
    let group = optional_line(&input.group, MAX_GROUP, "the group")?;
    let issuer = optional_line(&input.issuer, MAX_ISSUER, "who usually issues it")?;
    let short = optional_line(&input.short_name, MAX_SHORT, "the short name")?;
    let note = input.renew_note.trim().to_string();
    if note.chars().count() > MAX_NOTE || note.chars().any(|c| c.is_control() && c != '\n') {
        return Err(invalid(format!(
            "the renewal note: up to {MAX_NOTE} characters"
        )));
    }
    if !(0..=120).contains(&input.valid_months) {
        return Err(invalid("usually good for: 0 to 120 months"));
    }
    let days = check_days(&input.remind_days, input.expires)?;
    let for_place = input.for_place || input.for_business;
    if for_place && !input.title_ids.is_empty() {
        return Err(invalid(
            "a place license is required by places, not job titles",
        ));
    }
    if !for_place && !input.place_ids.is_empty() {
        return Err(invalid(
            "a person's license is required by job titles, not places",
        ));
    }
    if input.for_business && input.place_ids.iter().any(|p| *p != input.company_id) {
        return Err(invalid(
            "the business's license is held by the company only",
        ));
    }
    for p in &input.place_ids {
        if company_of(conn, *p)? != input.company_id {
            return Err(invalid("a required place belongs to another company"));
        }
    }
    for (title, others) in &input.any_of {
        if !input.title_ids.contains(title) {
            return Err(invalid("\"any one of\" is for a title that requires it"));
        }
        for o in others {
            let (company, o_place, _, o_archived) = type_row(conn, *o)?;
            if company != input.company_id || o_place || o_archived || Some(*o) == input.id {
                return Err(invalid(
                    "\"any one of\" lists other current person licenses of this company",
                ));
            }
        }
    }
    let id = match input.id {
        Some(id) => {
            let (company, was_place, was_business, _) = type_row(conn, id)?;
            if company != input.company_id {
                return Err(invalid("a license type stays with its company"));
            }
            if (was_place, was_business) != (for_place, input.for_business) {
                let held: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM license WHERE type_id = ?1",
                    [id],
                    |r| r.get(0),
                )?;
                if held > 0 {
                    return Err(invalid(
                        "who holds it can't change once licenses are on file; make a new type and merge",
                    ));
                }
            }
            conn.execute(
                "UPDATE license_type SET name = ?2, for_place = ?3, archived = ?4,
                     updated_by = ?5, updated_at_ns = ?6, grp = ?7, issuer = ?8, short_name = ?9,
                     for_business = ?10, expires = ?11, valid_months = ?12, remind_days = ?13,
                     renew_note = ?14, photo = ?15, ask_issued_on = ?16, review = 0,
                     merged_into = CASE WHEN ?4 THEN merged_into END
                 WHERE id = ?1",
                rusqlite::params![
                    id,
                    name,
                    for_place,
                    input.archived,
                    ctx.actor,
                    ctx.now_ns as i64,
                    group,
                    issuer,
                    short,
                    input.for_business,
                    input.expires,
                    input.valid_months,
                    days_text(&days),
                    note,
                    input.photo.code(),
                    input.ask_issued_on,
                ],
            )
            .map_err(name_taken)?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO license_type (company_id, name, for_place, archived, updated_by,
                     updated_at_ns, grp, issuer, short_name, for_business, expires, valid_months,
                     remind_days, renew_note, photo, ask_issued_on)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                rusqlite::params![
                    input.company_id,
                    name,
                    for_place,
                    input.archived,
                    ctx.actor,
                    ctx.now_ns as i64,
                    group,
                    issuer,
                    short,
                    input.for_business,
                    input.expires,
                    input.valid_months,
                    days_text(&days),
                    note,
                    input.photo.code(),
                    input.ask_issued_on,
                ],
            )
            .map_err(name_taken)?;
            conn.last_insert_rowid()
        }
    };
    conn.execute("DELETE FROM license_requirement WHERE type_id = ?1", [id])?;
    for t in &input.title_ids {
        let others: &[i64] = input
            .any_of
            .iter()
            .find(|(title, _)| title == t)
            .map(|(_, o)| o.as_slice())
            .unwrap_or(&[]);
        let group = if others.is_empty() {
            0
        } else {
            any_of_group(conn, *t, others)?
        };
        conn.execute(
            "INSERT OR IGNORE INTO license_requirement (type_id, job_title_id, any_of) VALUES (?1, ?2, ?3)",
            (id, t, group),
        )?;
        for o in others {
            conn.execute(
                "INSERT INTO license_requirement (type_id, job_title_id, place_id, any_of)
                 VALUES (?1, ?2, 0, ?3)
                 ON CONFLICT (type_id, job_title_id, place_id) DO UPDATE SET any_of = excluded.any_of",
                (o, t, group),
            )?;
        }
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

/// The "any one of" group number for a title: the group one of `others`
/// is already in, else a new one.
fn any_of_group(conn: &Connection, title: i64, others: &[i64]) -> CoreResult<i64> {
    for o in others {
        let g: Option<i64> = conn
            .query_row(
                "SELECT any_of FROM license_requirement
                 WHERE type_id = ?1 AND job_title_id = ?2 AND any_of != 0",
                (o, title),
                |r| r.get(0),
            )
            .optional()?;
        if let Some(g) = g {
            return Ok(g);
        }
    }
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(any_of), 0) + 1 FROM license_requirement WHERE job_title_id = ?1",
        [title],
        |r| r.get(0),
    )?)
}

type Requirements = (Vec<i64>, Vec<i64>, Vec<(i64, Vec<i64>)>);

fn requirements(conn: &Connection, type_id: i64) -> CoreResult<Requirements> {
    let mut titles = Vec::new();
    let mut places = Vec::new();
    let mut any_of = Vec::new();
    let rows: Vec<(i64, i64, i64)> = conn
        .prepare_cached(
            "SELECT job_title_id, place_id, any_of FROM license_requirement WHERE type_id = ?1
             ORDER BY job_title_id, place_id",
        )?
        .query_map([type_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (t, p, g) in rows {
        if t != 0 {
            titles.push(t);
            if g != 0 {
                let others: Vec<i64> = conn
                    .prepare_cached(
                        "SELECT r.type_id FROM license_requirement r
                         JOIN license_type x ON x.id = r.type_id AND x.archived = 0
                         WHERE r.job_title_id = ?1 AND r.any_of = ?2 AND r.type_id != ?3
                         ORDER BY x.name",
                    )?
                    .query_map((t, g, type_id), |r| r.get(0))?
                    .collect::<Result<_, _>>()?;
                if !others.is_empty() {
                    any_of.push((t, others));
                }
            }
        }
        if p != 0 {
            places.push(p);
        }
    }
    Ok((titles, places, any_of))
}

/// A company's license types. Anyone signed in may read the names (a person
/// adds their own license by type).
pub fn types(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<Vec<LicenseType>> {
    signed_in(ctx)?;
    let mut out = Vec::new();
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, t.name, t.for_place, t.archived, t.for_business, t.grp, t.issuer,
                t.short_name, t.expires, t.valid_months, t.remind_days, t.renew_note, t.photo,
                t.ask_issued_on, t.review, t.merged_into,
                (SELECT COUNT(*) FROM license l WHERE l.type_id = t.id)
         FROM license_type t WHERE t.company_id = ?1
         ORDER BY t.archived, t.grp = '', t.grp, t.name",
    )?;
    let rows = stmt.query_map([company], |r| {
        Ok(LicenseType {
            id: r.get(0)?,
            company_id: company,
            name: r.get(1)?,
            for_place: r.get(2)?,
            archived: r.get(3)?,
            for_business: r.get(4)?,
            group: r.get(5)?,
            issuer: r.get(6)?,
            short_name: r.get(7)?,
            expires: r.get(8)?,
            valid_months: r.get(9)?,
            remind_days: parse_days(&r.get::<_, String>(10)?),
            renew_note: r.get(11)?,
            photo: Photo::from_code(r.get(12)?),
            ask_issued_on: r.get(13)?,
            review: r.get(14)?,
            merged_into: r.get(15)?,
            on_file: r.get::<_, i64>(16)? as u32,
            title_ids: Vec::new(),
            place_ids: Vec::new(),
            any_of: Vec::new(),
        })
    })?;
    for r in rows {
        let mut t = r?;
        (t.title_ids, t.place_ids, t.any_of) = requirements(conn, t.id)?;
        out.push(t);
    }
    Ok(out)
}

/// Folds one type into another (people.manage at the company): its licenses
/// (numbers, dates, photos, checks) and requirements move, and it is
/// archived, noting where they went. Both must be held by the same kind of
/// holder. Returns how many licenses moved.
pub fn merge_types(conn: &Connection, ctx: &Ctx, from: i64, into: i64) -> CoreResult<u32> {
    signed_in(ctx)?;
    if from == into {
        return Err(invalid("pick another type to merge into"));
    }
    let (company, place, business, _) = type_row(conn, from)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    let (into_company, into_place, into_business, into_archived) = type_row(conn, into)?;
    if into_company != company {
        return Err(invalid("both types must belong to the same company"));
    }
    if into_archived {
        return Err(invalid("restore the type you merge into first"));
    }
    if (place, business) != (into_place, into_business) {
        return Err(invalid(
            "both types must be held by the same kind of holder",
        ));
    }
    let moved = conn.execute(
        "UPDATE license SET type_id = ?2 WHERE type_id = ?1",
        (from, into),
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO license_requirement (type_id, job_title_id, place_id, any_of)
         SELECT ?2, job_title_id, place_id, any_of FROM license_requirement WHERE type_id = ?1",
        (from, into),
    )?;
    conn.execute("DELETE FROM license_requirement WHERE type_id = ?1", [from])?;
    conn.execute(
        "UPDATE license_type SET archived = 1, review = 0, merged_into = ?2,
             updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1",
        rusqlite::params![from, into, ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("license_type.merge")
            .node(company)
            .record(&format!("license_type:{from}"))
            .after(format!("into license_type:{into}, {moved} licenses").as_bytes()),
    )?;
    Ok(moved as u32)
}

/// The type a "Something else" license goes under: one of the company's
/// types with that name (any case), else a new one marked for review.
fn something_else(conn: &Connection, ctx: &Ctx, nt: &NewType, for_place: bool) -> CoreResult<i64> {
    let name = line(&nt.name, MAX_NAME, "the license's name")?;
    let for_place = for_place || nt.for_business;
    let found: Option<(i64, bool, bool, bool)> = conn
        .query_row(
            "SELECT id, for_place, for_business, archived FROM license_type
             WHERE company_id = ?1 AND name = ?2 COLLATE NOCASE",
            rusqlite::params![nt.company_id, name],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((id, place, business, archived)) = found {
        if archived {
            return Err(invalid(format!(
                "{name} is no longer used; ask HR to restore it"
            )));
        }
        if (place, business) != (for_place, nt.for_business) {
            return Err(invalid(format!(
                "{name} is already a license type held by someone else; pick it from the list"
            )));
        }
        return Ok(id);
    }
    org::get(conn, nt.company_id)?;
    if company_of(conn, nt.company_id)? != nt.company_id {
        return Err(invalid("pick the company"));
    }
    conn.execute(
        "INSERT INTO license_type (company_id, name, for_place, for_business, review,
             updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)",
        rusqlite::params![
            nt.company_id,
            name,
            for_place,
            nt.for_business,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("license_type.new")
            .node(nt.company_id)
            .record(&format!("license_type:{id}")),
    )?;
    Ok(id)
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
/// adds their own, which counts once HR checks it. With `new_type` the type
/// is found by name or made for review ("Something else"); nothing is kept
/// if the license itself is refused (the call is one transaction).
pub fn save(conn: &Connection, ctx: &Ctx, input: &LicenseInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    let type_id = match &input.new_type {
        Some(nt) => something_else(conn, ctx, nt, input.place_id.is_some())?,
        None => input.type_id,
    };
    let (company, for_place, for_business, archived, expires, photo, issuer_default): (
        i64,
        bool,
        bool,
        bool,
        bool,
        i64,
        String,
    ) = conn
        .query_row(
            "SELECT company_id, for_place, for_business, archived, expires, photo, issuer
             FROM license_type WHERE id = ?1",
            [type_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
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
            if for_business && place != company {
                return Err(invalid("the business's license is held by the company"));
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
    let issuer = if input.issuer.trim().is_empty() && !issuer_default.is_empty() {
        issuer_default
    } else {
        line(&input.issuer, MAX_ISSUER, "who issued it")?
    };
    let number = last4(&input.number)?;
    let expires_on = if expires {
        date(input.expires_on.as_deref(), "an expiry")?
    } else {
        None
    };
    let issued_on = date(input.issued_on.as_deref(), "an issue date")?;
    if Photo::from_code(photo) == Photo::Required && input.file_id.is_none() {
        return Err(invalid("add a photo of the card"));
    }
    conn.execute(
        "INSERT INTO license (type_id, person_id, place_id, issuer, number_last4, expires_on,
             file_id, added_by, added_at_ns, checked_by, checked_at_ns, issued_on)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        rusqlite::params![
            type_id,
            input.person_id,
            input.place_id,
            issuer,
            number,
            expires_on,
            input.file_id,
            ctx.actor,
            ctx.now_ns as i64,
            checked.then_some(&ctx.actor),
            checked.then_some(ctx.now_ns as i64),
            issued_on,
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
                COALESCE(p.display_name, n.name), l.issued_on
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
                issued_on: r.get(14)?,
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

/// What a job title needs at a company: each entry is one type, or an "any
/// one of" group where holding one is enough.
fn needs(conn: &Connection, title: i64, company: i64) -> CoreResult<Vec<Vec<(i64, String)>>> {
    let rows: Vec<(i64, String, i64)> = conn
        .prepare_cached(
            "SELECT t.id, t.name, r.any_of FROM license_requirement r
             JOIN license_type t ON t.id = r.type_id
             WHERE r.job_title_id = ?1 AND t.company_id = ?2 AND t.archived = 0
             ORDER BY r.any_of, t.name",
        )?
        .query_map((title, company), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut out: Vec<Vec<(i64, String)>> = Vec::new();
    let mut last = 0;
    for (id, name, g) in rows {
        if g != 0 && g == last {
            if let Some(group) = out.last_mut() {
                group.push((id, name));
                continue;
            }
        }
        out.push(vec![(id, name)]);
        last = g;
    }
    Ok(out)
}

/// "Manicurist or Operator".
fn names(group: &[(i64, String)]) -> String {
    group
        .iter()
        .map(|(_, n)| n.as_str())
        .collect::<Vec<_>>()
        .join(" or ")
}

/// Every required license nobody has on file: people by their current job's
/// title (one of an "any one of" group is enough), places by their
/// requirement.
fn missing_all(conn: &Connection, now_ns: u64) -> CoreResult<Vec<Missing>> {
    let today = localtime::local_date(now_ns, "America/Chicago");
    let mut out = Vec::new();
    let jobs: Vec<(i64, i64, i64, String, i64, String)> = conn
        .prepare_cached(
            "SELECT DISTINCT j.job_title_id, j.company_id, p.id, p.display_name,
                    COALESCE(j.location_id, j.company_id), n.name
             FROM job j JOIN person p ON p.id = j.person_id
             JOIN node n ON n.id = COALESCE(j.location_id, j.company_id)
             WHERE j.job_title_id IN (SELECT job_title_id FROM license_requirement WHERE job_title_id != 0)
               AND (j.end_date IS NULL OR j.end_date >= ?1)
             ORDER BY p.display_name, p.id",
        )?
        .query_map([&today], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut seen: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
    for (title, company, person, holder, place_id, place) in jobs {
        for group in needs(conn, title, company)? {
            let first = group[0].0;
            if seen.contains(&(person, first)) {
                continue;
            }
            let mut held = false;
            for (t, _) in &group {
                held |= conn
                    .query_row(
                        "SELECT 1 FROM license WHERE type_id = ?1 AND person_id = ?2 LIMIT 1",
                        (t, person),
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
            }
            if !held {
                seen.insert((person, first));
                out.push(Missing {
                    type_id: first,
                    type_name: names(&group),
                    person_id: Some(person),
                    holder: holder.clone(),
                    place_id,
                    place: place.clone(),
                });
            }
        }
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
    let titles: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT DISTINCT j.job_title_id, j.company_id FROM job j
             WHERE j.person_id = ?1 AND j.job_title_id IS NOT NULL
               AND j.start_date <= ?2 AND (j.end_date IS NULL OR j.end_date >= ?2)",
        )?
        .query_map(rusqlite::params![person, day], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut groups: Vec<Vec<(i64, String)>> = Vec::new();
    for (title, company) in titles {
        for g in needs(conn, title, company)? {
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
    }
    groups.sort_by_key(|g| names(g));
    for group in groups {
        let mut valid = false;
        let mut expired: Option<(String, String)> = None;
        for (type_id, name) in &group {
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
                None => {}
                Some(Some(e)) if e.as_str() < day => {
                    if expired.as_ref().is_none_or(|(_, x)| e > *x) {
                        expired = Some((name.clone(), e));
                    }
                }
                Some(_) => valid = true,
            }
        }
        if valid {
            continue;
        }
        return Ok(Some(match expired {
            Some((name, e)) => format!("{name} license expired on {e}"),
            None => format!("No checked {} license on file", names(&group)),
        }));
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

/// Hourly: for each license reaching one of its type's reminder milestones
/// (60, 30 and 7 days unless the type says otherwise), one task and one email
/// to the person and their manager (place and business licenses: the
/// owners), once per milestone. Only the nearest milestone not yet passed
/// counts, so changing a type's days never sends a reminder for a milestone
/// already behind. Returns how many licenses were reminded.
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
        let (expires, days, note): (bool, String, String) = conn.query_row(
            "SELECT expires, remind_days, renew_note FROM license_type WHERE id = ?1",
            [l.type_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if !expires {
            continue;
        }
        let due: Vec<i64> = parse_days(&days)
            .into_iter()
            .filter(|m| left <= *m)
            .collect();
        let Some(nearest) = due.iter().copied().min() else {
            continue;
        };
        let done: Vec<i64> = conn
            .prepare_cached("SELECT days FROM license_reminder WHERE license_id = ?1")?
            .query_map([l.id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        if done.contains(&nearest) {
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
                     Add the renewed license in Business OS under People › Licenses.{}",
                    l.holder,
                    l.type_name,
                    l.number_last4,
                    if note.is_empty() {
                        String::new()
                    } else {
                        format!("\n\nBefore renewing: {note}")
                    }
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
    let groups = needs(conn, title, company)?;
    if groups.is_empty() {
        return Ok(None);
    }
    let mut checked = 0;
    let mut at: Option<u64> = None;
    if let Some(p) = person {
        for group in &groups {
            let mut best: Option<u64> = None;
            for (t, _) in group {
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
                    best = best.max(Some(c as u64));
                }
            }
            if best.is_some() {
                checked += 1;
                at = at.max(best);
            }
        }
    }
    Ok(Some((groups.len() as u32, checked, at)))
}

#[cfg(test)]
mod tests;
