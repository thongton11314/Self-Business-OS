//! Team directory and job records (#76; design doc "People and HR", mockup board 12).
//!
//! A person is someone on the team. A job places them at a company, and optionally
//! at one of its locations, with a title, a manager, a start date and a pay type.
//! Someone who works at two locations has two jobs.
//!
//! Who sees what:
//! - `people.read` (HR, location managers at their location, admins): the directory
//!   and job records at the places they reach. A person shows with only the jobs the
//!   caller can see.
//! - `people.personal.read` (HR): legal name and emergency contact.
//! - `people.manage` (HR, per company): add people, change their work details and
//!   jobs.
//! - The person: their own profile ("Me"), where they change their preferred name,
//!   phone, legal name and emergency contact, and their language, theme and time
//!   zone. Never their jobs.
//!
//! Every change is audited with digests of the values before and after.

use crate::access::{self, cap, Cap, Grant};
use crate::catalogs::PayType;
use crate::{audit, ledger, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;

pub const MAX_NAME_LEN: usize = 120;
pub const MAX_EMAIL_LEN: usize = 254;
pub const MAX_PHONE_LEN: usize = 40;
pub const MAX_PRINCIPAL_LEN: usize = 63;
/// The directory returns at most this many people per call.
pub const MAX_LIST: usize = 2_000;
/// A profile picture is shrunk in the browser to about 50 KB (#389).
pub const MAX_PICTURE_BYTES: u64 = 100 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Vietnamese,
}

impl Language {
    fn key(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Vietnamese => "vi",
        }
    }
    fn from_key(k: &str) -> Self {
        if k == "vi" {
            Language::Vietnamese
        } else {
            Language::English
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    fn key(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        }
    }
}

/// Personal fields: HR and the person only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Personal {
    pub legal_name: Option<String>,
    pub emergency_name: Option<String>,
    pub emergency_phone: Option<String>,
}

/// Adds a person (`id: None`, with `first_job`) or changes one's work details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonInput {
    pub id: Option<i64>,
    pub display_name: String,
    pub work_email: Option<String>,
    pub work_phone: Option<String>,
    /// Internet Identity principal; `Some("")` unlinks.
    pub principal: Option<String>,
    /// `None` leaves personal fields as they are.
    pub personal: Option<Personal>,
}

/// Adds a job (`id: None`) or changes one. Ending a job is setting `end_date`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobInput {
    pub id: Option<i64>,
    pub person_id: i64,
    pub company_id: i64,
    pub location_id: Option<i64>,
    pub job_title_id: Option<i64>,
    pub manager_id: Option<i64>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub pay_type: PayType,
    /// Remote with a state and time zone; `None` works at the place (0056).
    pub remote: Option<RemoteInput>,
}

/// A remote job's state and time zone as entered; a blank zone takes the
/// state's usual one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteInput {
    pub state: String,
    pub time_zone: Option<String>,
}

/// Where a remote job's person works from (0056).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub state: String,
    pub time_zone: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: i64,
    pub person_id: i64,
    pub company_id: i64,
    pub location_id: Option<i64>,
    pub job_title_id: Option<i64>,
    pub job_title: Option<String>,
    pub title_archived: bool,
    pub manager_id: Option<i64>,
    pub manager_name: Option<String>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub pay_type: PayType,
    /// Not ended, or ends today or later.
    pub current: bool,
    /// Works remotely from this state and time zone (0056).
    pub remote: Option<Remote>,
}

impl Job {
    /// Where the job is: the location, or the company for company-wide jobs.
    pub fn place(&self) -> i64 {
        self.location_id.unwrap_or(self.company_id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: i64,
    pub display_name: String,
    pub work_email: Option<String>,
    pub work_phone: Option<String>,
    pub principal: Option<String>,
    /// The jobs the caller can see, current first.
    pub jobs: Vec<Job>,
    /// Only for HR and the person.
    pub personal: Option<Personal>,
    /// The caller may change this person's work details.
    pub can_manage: bool,
    /// Their profile picture (#389); `None` shows initials.
    pub picture_file_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub language: Language,
    pub theme: Theme,
    /// `None`: each place's own time zone.
    pub time_zone: Option<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            language: Language::English,
            theme: Theme::System,
            time_zone: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MyProfile {
    /// `None` when the caller is not in the directory yet.
    pub person: Option<Person>,
    pub prefs: Prefs,
}

/// What a person may change about themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelfUpdate {
    /// `None` leaves the directory record alone (or there is none).
    pub display_name: Option<String>,
    pub work_phone: Option<String>,
    pub personal: Option<Personal>,
    pub prefs: Prefs,
}

// ---------------------------------------------------------------- checks

fn clean(v: &Option<String>, max: usize, what: &str) -> CoreResult<Option<String>> {
    match v.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(s) if s.chars().count() <= max && !s.chars().any(char::is_control) => {
            Ok(Some(s.to_string()))
        }
        Some(_) => Err(CoreError::Invalid(format!(
            "{what} is up to {max} characters"
        ))),
    }
}

fn display_name(n: &str) -> CoreResult<String> {
    clean(&Some(n.to_string()), MAX_NAME_LEN, "a name")?
        .ok_or_else(|| CoreError::Invalid("a name is required".into()))
}

fn email(e: &Option<String>) -> CoreResult<Option<String>> {
    let e = clean(e, MAX_EMAIL_LEN, "an email address")?;
    if let Some(v) = &e {
        let ok = v.split_once('@').is_some_and(|(a, d)| {
            !a.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.')
        }) && !v.contains(char::is_whitespace);
        if !ok {
            return Err(CoreError::Invalid(format!("{v} is not an email address")));
        }
    }
    Ok(e)
}

fn phone(p: &Option<String>, what: &str) -> CoreResult<Option<String>> {
    let p = clean(p, MAX_PHONE_LEN, what)?;
    if let Some(v) = &p {
        if !v
            .chars()
            .all(|c| c.is_ascii_digit() || " +-().x".contains(c))
        {
            return Err(CoreError::Invalid(format!(
                "{what} has only digits, spaces and + - ( ) x"
            )));
        }
    }
    Ok(p)
}

fn personal(p: &Personal) -> CoreResult<Personal> {
    Ok(Personal {
        legal_name: clean(&p.legal_name, MAX_NAME_LEN, "a legal name")?,
        emergency_name: clean(&p.emergency_name, MAX_NAME_LEN, "an emergency contact")?,
        emergency_phone: phone(&p.emergency_phone, "an emergency phone")?,
    })
}

/// Principals are lowercase base32 groups joined by dashes.
fn principal(p: &str) -> CoreResult<Option<String>> {
    let p = p.trim();
    if p.is_empty() {
        return Ok(None);
    }
    let ok = p.len() <= MAX_PRINCIPAL_LEN
        && p != access::ANONYMOUS
        && p.split('-').all(|g| {
            !g.is_empty() && g.len() <= 5 && g.chars().all(|c| matches!(c, 'a'..='z' | '2'..='7'))
        });
    if ok {
        Ok(Some(p.to_string()))
    } else {
        Err(CoreError::Invalid(format!("{p} is not a principal")))
    }
}

fn date(d: &str) -> CoreResult<String> {
    let d = d.trim();
    ledger::period_of(d)?;
    Ok(d.to_string())
}

/// YYYY-MM-DD of a time, in UTC (days-to-civil, Howard Hinnant's algorithm).
pub fn date_at(now_ns: u64) -> String {
    let days = (now_ns / 86_400_000_000_000) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn unique_principal(e: rusqlite::Error) -> CoreError {
    match &e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            CoreError::Invalid("that sign-in is already linked to someone else".into())
        }
        _ => e.into(),
    }
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------- reach

/// The caller's grants and a cache of each place's ancestors, so a list checks
/// every row without a query per row.
struct Reach<'c> {
    conn: &'c Connection,
    grants: Vec<Grant>,
    ancestors: HashMap<i64, Vec<i64>>,
}

impl<'c> Reach<'c> {
    fn new(conn: &'c Connection, ctx: &Ctx) -> CoreResult<Self> {
        signed_in(ctx)?;
        Ok(Reach {
            conn,
            grants: access::active_grants(conn, &ctx.actor, ctx.now_ns)?,
            ancestors: HashMap::new(),
        })
    }

    fn allows(&mut self, c: Cap, place: i64) -> CoreResult<bool> {
        if !self.ancestors.contains_key(&place) {
            let anc = access::ancestors(self.conn, place)?;
            self.ancestors.insert(place, anc);
        }
        Ok(access::grants_allow(
            &self.grants,
            c,
            &self.ancestors[&place],
        ))
    }

    /// Someone in the directory with no job, like the owner (#389), is seen by
    /// people who read the directory where that person has access.
    fn sees_member(&mut self, row: &Row, ctx: &Ctx) -> CoreResult<bool> {
        self.reaches_member(row, ctx, cap::PEOPLE_READ)
    }

    /// Whether the caller holds `cap` at a place where this person has access.
    /// For someone with no job, like the owner, HR (or the owner themselves)
    /// managing people there may give them their first job (#731); `save_job`
    /// still checks the job's own place.
    fn reaches_member(&mut self, row: &Row, ctx: &Ctx, cap: Cap) -> CoreResult<bool> {
        let Some(p) = row.principal.as_deref() else {
            return Ok(false);
        };
        for g in access::active_grants(self.conn, p, ctx.now_ns)? {
            if self.allows(cap, g.node_id)? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

// ---------------------------------------------------------------- reads

const JOB_SELECT: &str = "SELECT j.id, j.person_id, j.company_id, j.location_id, j.job_title_id,
        t.name, COALESCE(t.archived, 0), j.manager_id, m.display_name, j.start_date, j.end_date,
        j.pay_type, j.work_mode, j.work_state, j.time_zone
     FROM job j
     LEFT JOIN job_title t ON t.id = j.job_title_id
     LEFT JOIN person m ON m.id = j.manager_id";

fn row_to_job(r: &rusqlite::Row<'_>, today: &str) -> rusqlite::Result<Job> {
    let end: Option<String> = r.get(10)?;
    Ok(Job {
        id: r.get(0)?,
        person_id: r.get(1)?,
        company_id: r.get(2)?,
        location_id: r.get(3)?,
        job_title_id: r.get(4)?,
        job_title: r.get(5)?,
        title_archived: r.get::<_, i64>(6)? != 0,
        manager_id: r.get(7)?,
        manager_name: r.get(8)?,
        start_date: r.get(9)?,
        current: end.as_deref().is_none_or(|e| e >= today),
        end_date: end,
        pay_type: if r.get::<_, String>(11)? == "salary" {
            PayType::Salary
        } else {
            PayType::Hourly
        },
        remote: match (r.get::<_, String>(12)?.as_str(), r.get(13)?, r.get(14)?) {
            ("remote", Some(state), Some(time_zone)) => Some(Remote { state, time_zone }),
            _ => None,
        },
    })
}

fn jobs_of(conn: &Connection, person_id: Option<i64>, today: &str) -> CoreResult<Vec<Job>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{JOB_SELECT} WHERE ?1 IS NULL OR j.person_id = ?1
         ORDER BY j.person_id, (j.end_date IS NOT NULL AND j.end_date < ?2), j.start_date DESC, j.id"
    ))?;
    let rows = stmt.query_map(rusqlite::params![person_id, today], |r| {
        row_to_job(r, today)
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn job(conn: &Connection, id: i64, today: &str) -> CoreResult<Job> {
    conn.query_row(&format!("{JOB_SELECT} WHERE j.id = ?1"), [id], |r| {
        row_to_job(r, today)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("job {id}")))
}

struct Row {
    id: i64,
    display_name: String,
    work_email: Option<String>,
    work_phone: Option<String>,
    principal: Option<String>,
    personal: Personal,
    picture_file_id: Option<i64>,
}

const PERSON_SELECT: &str = "SELECT id, display_name, work_email, work_phone, principal,
        legal_name, emergency_name, emergency_phone, picture_file_id FROM person";

fn row_to_person(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        display_name: r.get(1)?,
        work_email: r.get(2)?,
        work_phone: r.get(3)?,
        principal: r.get(4)?,
        personal: Personal {
            legal_name: r.get(5)?,
            emergency_name: r.get(6)?,
            emergency_phone: r.get(7)?,
        },
        picture_file_id: r.get(8)?,
    })
}

fn person_row(conn: &Connection, id: i64) -> CoreResult<Row> {
    conn.query_row(
        &format!("{PERSON_SELECT} WHERE id = ?1"),
        [id],
        row_to_person,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("person {id}")))
}

/// Builds what the caller may see of a person, or `None` if nothing.
fn view(reach: &mut Reach<'_>, ctx: &Ctx, row: Row, jobs: Vec<Job>) -> CoreResult<Option<Person>> {
    let me = row.principal.as_deref() == Some(ctx.actor.as_str());
    let mut visible = Vec::new();
    let (mut personal_ok, mut manage_ok) = (me, false);
    // Personal fields follow where the person works now; a former employer's HR
    // keeps them only while the person works nowhere else here (#204).
    let any_current = jobs.iter().any(|j| j.current);
    let any_jobs = !jobs.is_empty();
    for j in jobs {
        let place = j.place();
        if j.current && reach.allows(cap::PEOPLE_MANAGE, place)? {
            manage_ok = true;
        }
        if (j.current || !any_current) && reach.allows(cap::PEOPLE_PERSONAL_READ, place)? {
            personal_ok = true;
        }
        if me || reach.allows(cap::PEOPLE_READ, place)? {
            visible.push(j);
        }
    }
    if visible.is_empty() && !me && (any_jobs || !reach.sees_member(&row, ctx)?) {
        return Ok(None);
    }
    if !any_jobs && !manage_ok {
        manage_ok = reach.reaches_member(&row, ctx, cap::PEOPLE_MANAGE)?;
    }
    Ok(Some(Person {
        id: row.id,
        display_name: row.display_name,
        work_email: row.work_email,
        work_phone: row.work_phone,
        principal: row.principal,
        jobs: visible,
        personal: personal_ok.then_some(row.personal),
        can_manage: manage_ok,
        picture_file_id: row.picture_file_id,
    }))
}

/// The directory: everyone with a job at a place the caller reaches with
/// `people.read`, optionally only at `place` (and below). Former staff are
/// included with `current: false` jobs; the screen hides them by default.
pub fn directory(conn: &Connection, ctx: &Ctx, place: Option<i64>) -> CoreResult<Vec<Person>> {
    let mut reach = Reach::new(conn, ctx)?;
    if let Some(p) = place {
        access::authorize(conn, ctx, cap::PEOPLE_READ, p)?;
    }
    let today = date_at(ctx.now_ns);
    let mut by_person: HashMap<i64, Vec<Job>> = HashMap::new();
    for j in jobs_of(conn, None, &today)? {
        by_person.entry(j.person_id).or_default().push(j);
    }
    let mut stmt =
        conn.prepare_cached(&format!("{PERSON_SELECT} ORDER BY lower(display_name), id"))?;
    let rows = stmt
        .query_map([], row_to_person)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for row in rows {
        let jobs = by_person.remove(&row.id).unwrap_or_default();
        let Some(mut p) = view(&mut reach, ctx, row, jobs)? else {
            continue;
        };
        if let Some(at) = place {
            p.jobs.retain(|j| {
                reach
                    .ancestors
                    .get(&j.place())
                    .is_some_and(|a| a.contains(&at))
            });
            if p.jobs.is_empty() {
                continue;
            }
        }
        // The list never carries personal fields; open the person for those.
        p.personal = None;
        out.push(p);
        if out.len() >= MAX_LIST {
            break;
        }
    }
    Ok(out)
}

/// Names the caller may read: display names of people in their directory, and
/// legal names where they read personal details. Ask hides only these, so a
/// hidden name never shows that someone the caller can't see is in the
/// business (#201).
pub fn readable_names(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<String>> {
    let mut reach = Reach::new(conn, ctx)?;
    let today = date_at(ctx.now_ns);
    let mut by_person: HashMap<i64, Vec<Job>> = HashMap::new();
    for j in jobs_of(conn, None, &today)? {
        by_person.entry(j.person_id).or_default().push(j);
    }
    let mut stmt = conn.prepare_cached(&format!("{PERSON_SELECT} ORDER BY id"))?;
    let rows = stmt
        .query_map([], row_to_person)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for row in rows {
        let jobs = by_person.remove(&row.id).unwrap_or_default();
        let Some(p) = view(&mut reach, ctx, row, jobs)? else {
            continue;
        };
        out.push(p.display_name);
        if let Some(legal) = p.personal.and_then(|x| x.legal_name) {
            out.push(legal);
        }
    }
    Ok(out)
}

/// One person, with personal fields for HR and the person themselves.
pub fn get_person(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Person> {
    let mut reach = Reach::new(conn, ctx)?;
    let row = person_row(conn, id)?;
    let jobs = jobs_of(conn, Some(id), &date_at(ctx.now_ns))?;
    view(&mut reach, ctx, row, jobs)?
        .ok_or_else(|| CoreError::Denied(format!("people.read for person {id}")))
}

fn prefs(conn: &Connection, principal: &str) -> CoreResult<Prefs> {
    Ok(conn
        .query_row(
            "SELECT language, theme, time_zone FROM user_pref WHERE principal = ?1",
            [principal],
            |r| {
                Ok(Prefs {
                    language: Language::from_key(&r.get::<_, String>(0)?),
                    theme: Theme::from_key(&r.get::<_, String>(1)?),
                    time_zone: r.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

fn my_id(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?)
}

/// The person linked to `principal` and their current jobs, for modules that
/// act on someone's own behalf (clock in, claims). `None` if not in the directory.
pub fn current_jobs_of(
    conn: &Connection,
    principal: &str,
    now_ns: u64,
) -> CoreResult<Option<(i64, String, Vec<Job>)>> {
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, display_name FROM person WHERE principal = ?1",
            [principal],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((id, name)) = row else {
        return Ok(None);
    };
    let jobs = jobs_of(conn, Some(id), &date_at(now_ns))?
        .into_iter()
        .filter(|j| j.current)
        .collect();
    Ok(Some((id, name, jobs)))
}

/// Display names by person id, for lists in other modules.
pub fn names(conn: &Connection) -> CoreResult<HashMap<i64, String>> {
    let mut stmt = conn.prepare_cached("SELECT id, display_name FROM person")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Anyone with access: their settings, and their directory record if they have one.
fn require_member(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    signed_in(ctx)?;
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    Ok(())
}

/// The caller's own profile ("Me").
pub fn my_profile(conn: &Connection, ctx: &Ctx) -> CoreResult<MyProfile> {
    require_member(conn, ctx)?;
    let person = match my_id(conn, ctx)? {
        Some(id) => Some(get_person(conn, ctx, id)?),
        None => None,
    };
    Ok(MyProfile {
        person,
        prefs: prefs(conn, &ctx.actor)?,
    })
}

// ---------------------------------------------------------------- writes

fn digest(row: &Row) -> String {
    format!(
        "{}|{:?}|{:?}|{:?}|{:?}",
        row.display_name, row.work_email, row.work_phone, row.principal, row.personal
    )
}

fn job_digest(j: &Job) -> String {
    let base = format!(
        "{}|{}|{:?}|{:?}|{:?}|{}|{:?}|{:?}",
        j.person_id,
        j.company_id,
        j.location_id,
        j.job_title_id,
        j.manager_id,
        j.start_date,
        j.end_date,
        j.pay_type
    );
    match &j.remote {
        Some(r) => format!("{base}|remote:{}:{}", r.state, r.time_zone),
        None => base,
    }
}

fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    node: i64,
    rec: String,
    before: Option<String>,
    after: String,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(node)
        .record(&rec)
        .after(after.as_bytes());
    if let Some(b) = &before {
        e = e.before(b.as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

/// Checks a job's place: a company, and optionally one of its locations or
/// offices, both open. Returns the place node.
pub(crate) fn check_place(
    conn: &Connection,
    company: i64,
    location: Option<i64>,
) -> CoreResult<i64> {
    let c = org::get(conn, company)?;
    if c.kind != org::NodeKind::LegalEntity {
        return Err(CoreError::Invalid("a job belongs to a company".into()));
    }
    if c.archived {
        return Err(CoreError::Invalid(format!("{} is archived", c.name)));
    }
    let Some(l) = location else {
        return Ok(company);
    };
    let n = org::get(conn, l)?;
    if !n.kind.is_unit() || n.legal_entity_id != Some(company) {
        return Err(CoreError::Invalid(format!(
            "{} is not a location of {}",
            n.name, c.name
        )));
    }
    if n.archived {
        return Err(CoreError::Invalid(format!("{} is archived", n.name)));
    }
    Ok(l)
}

fn check_title(conn: &Connection, id: Option<i64>, before: Option<i64>) -> CoreResult<()> {
    let Some(id) = id else { return Ok(()) };
    let archived: Option<bool> = conn
        .query_row("SELECT archived FROM job_title WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    match archived {
        None => Err(CoreError::NotFound(format!("job title {id}"))),
        // A job keeps an archived title it already had, but no new job gets one.
        Some(true) if before != Some(id) => Err(CoreError::Invalid(
            "that job title is archived; pick a current one".into(),
        )),
        _ => Ok(()),
    }
}

/// Adds a person with their first job, or changes a person's work details
/// (`first_job` ignored). Returns the person's id.
pub fn save_person(
    conn: &Connection,
    ctx: &Ctx,
    p: &PersonInput,
    first_job: Option<&JobInput>,
) -> CoreResult<i64> {
    signed_in(ctx)?;
    let name = display_name(&p.display_name)?;
    let work_email = email(&p.work_email)?;
    let work_phone = phone(&p.work_phone, "a work phone")?;
    let link = match &p.principal {
        Some(s) => Some(principal(s)?),
        None => None,
    };
    let pers = p.personal.as_ref().map(personal).transpose()?;
    match p.id {
        None => {
            let j = first_job
                .ok_or_else(|| CoreError::Invalid("a new person needs their first job".into()))?;
            let place = check_place(conn, j.company_id, j.location_id)?;
            access::authorize(conn, ctx, cap::PEOPLE_MANAGE, place)?;
            if let Some(Some(new)) = &link {
                check_link(conn, ctx, None, Some(new))?;
            }
            let pers = pers.unwrap_or_default();
            conn.execute(
                "INSERT INTO person (principal, display_name, work_email, work_phone, legal_name,
                     emergency_name, emergency_phone, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    link.flatten(),
                    name,
                    work_email,
                    work_phone,
                    pers.legal_name,
                    pers.emergency_name,
                    pers.emergency_phone,
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )
            .map_err(unique_principal)?;
            let id = conn.last_insert_rowid();
            event(
                conn,
                ctx,
                "people.person.save",
                place,
                format!("person:{id}"),
                None,
                digest(&person_row(conn, id)?),
            )?;
            save_job(
                conn,
                ctx,
                &JobInput {
                    id: None,
                    person_id: id,
                    ..j.clone()
                },
            )?;
            Ok(id)
        }
        Some(id) => {
            let before = person_row(conn, id)?;
            let place = manage_place(conn, ctx, id)?;
            if let Some(new) = &link {
                if *new != before.principal {
                    check_link(conn, ctx, before.principal.as_deref(), new.as_deref())?;
                }
            }
            let pers = pers.unwrap_or_else(|| before.personal.clone());
            conn.execute(
                "UPDATE person SET principal = ?1, display_name = ?2, work_email = ?3,
                     work_phone = ?4, legal_name = ?5, emergency_name = ?6, emergency_phone = ?7,
                     updated_by = ?8, updated_at_ns = ?9
                 WHERE id = ?10",
                rusqlite::params![
                    link.unwrap_or_else(|| before.principal.clone()),
                    name,
                    work_email,
                    work_phone,
                    pers.legal_name,
                    pers.emergency_name,
                    pers.emergency_phone,
                    &ctx.actor,
                    ctx.now_ns as i64,
                    id
                ],
            )
            .map_err(unique_principal)?;
            if work_email != before.work_email {
                email_changed(conn, ctx, &before, work_email.as_deref())?;
            }
            event(
                conn,
                ctx,
                "people.person.save",
                place,
                format!("person:{id}"),
                Some(digest(&before)),
                digest(&person_row(conn, id)?),
            )?;
            Ok(id)
        }
    }
}

/// Someone changed a person's work email (#203). Unless it was the person,
/// the weekly digest stops going to it until they save their profile on Me, and
/// the old address is told, so nobody can quietly redirect another person's
/// numbers to themselves.
fn email_changed(conn: &Connection, ctx: &Ctx, before: &Row, new: Option<&str>) -> CoreResult<()> {
    if before.principal.as_deref() == Some(ctx.actor.as_str()) {
        return Ok(());
    }
    conn.execute(
        "UPDATE person SET work_email_confirmed = 0 WHERE id = ?1",
        [before.id],
    )?;
    if let Some(old) = before.work_email.as_deref().filter(|e| !e.is_empty()) {
        // In the person's language (#274).
        let lang = before
            .principal
            .as_deref()
            .map(|p| crate::mail_text::lang_of(conn, p))
            .unwrap_or_default();
        let nothing = crate::mail_text::t(lang, "work_email.nothing", &[]);
        crate::email::enqueue(
            conn,
            ctx,
            "work_email_changed",
            old,
            &crate::mail_text::t(lang, "work_email.subject", &[]),
            &crate::mail_text::t(
                lang,
                "work_email.body",
                &[("email", new.unwrap_or(&nothing))],
            ),
            None,
        )?;
    }
    Ok(())
}

/// Who a person record signs in as decides who gets that person's own key for
/// their private details, so it is guarded (#192): only the owner changes or
/// clears an existing link, nobody else links a record to themselves, and every
/// link change by someone else than the owner is emailed to the owner.
fn check_link(
    conn: &Connection,
    ctx: &Ctx,
    before: Option<&str>,
    new: Option<&str>,
) -> CoreResult<()> {
    let owner = crate::ops::has_owner_powers(conn, ctx)?;
    if before.is_some() && !owner {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin changes who a person signs in as".into(),
        ));
    }
    if new == Some(ctx.actor.as_str()) && !owner {
        return Err(CoreError::Denied(
            "someone else links a person record to your sign-in".into(),
        ));
    }
    // Changing or clearing a link needs a fresh authenticator code (#723,
    // decision 0099); a person who lost their sign-in is moved with Move
    // sign-in instead. A record's first link is how HR connects a new person.
    if before.is_some() {
        crate::signin_move::require_code(conn, ctx)?;
    }
    crate::audit::record(
        conn,
        ctx,
        &crate::audit::Event::ok("person.signin_link")
            .before(before.unwrap_or_default().as_bytes())
            .after(new.unwrap_or_default().as_bytes()),
    )?;
    // The owner still hears when a Global Admin does it (0086).
    if !crate::ops::is_owner(conn, ctx)? {
        crate::email::notify_owner(
            conn,
            ctx,
            "A person record was linked to a sign-in",
            &format!(
                "{} linked a person record in the team directory to the sign-in {}. If you \
                 didn't expect this, unlink it on the person's page.",
                ctx.actor,
                new.unwrap_or("(none)")
            ),
        )?;
    }
    Ok(())
}

/// A place where the caller holds `people.manage` over one of the person's
/// current jobs, or `Denied`. Ended jobs don't count, so a former employer's HR
/// can't change the person (#192).
fn manage_place(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<i64> {
    let mut reach = Reach::new(conn, ctx)?;
    for j in jobs_of(conn, Some(person), &date_at(ctx.now_ns))? {
        if j.current && reach.allows(cap::PEOPLE_MANAGE, j.place())? {
            return Ok(j.place());
        }
    }
    Err(CoreError::Denied(format!(
        "people.manage for person {person}"
    )))
}

/// Adds or changes a job. The caller needs `people.manage` at the job's place,
/// and for a move, at the old place too. Returns the job id.
pub fn save_job(conn: &Connection, ctx: &Ctx, j: &JobInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    let today = date_at(ctx.now_ns);
    let place = check_place(conn, j.company_id, j.location_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, place)?;
    person_row(conn, j.person_id)?;
    let before = match j.id {
        Some(id) => {
            let b = job(conn, id, &today)?;
            if b.person_id != j.person_id {
                return Err(CoreError::Invalid("a job stays with its person".into()));
            }
            access::authorize(conn, ctx, cap::PEOPLE_MANAGE, b.place())?;
            Some(b)
        }
        None => None,
    };
    check_title(
        conn,
        j.job_title_id,
        before.as_ref().and_then(|b| b.job_title_id),
    )?;
    if let Some(m) = j.manager_id {
        if m == j.person_id {
            return Err(CoreError::Invalid("nobody manages themselves".into()));
        }
        person_row(conn, m).map_err(|_| CoreError::NotFound(format!("manager {m}")))?;
    }
    let start = date(&j.start_date)?;
    let end = j.end_date.as_deref().map(date).transpose()?;
    if end.as_deref().is_some_and(|e| e < start.as_str()) {
        return Err(CoreError::Invalid(
            "the last day is before the start date".into(),
        ));
    }
    let open = end.as_deref().is_none_or(|e| e >= today.as_str());
    if open {
        let clash: Option<i64> = conn
            .query_row(
                "SELECT id FROM job WHERE person_id = ?1 AND company_id = ?2
                     AND location_id IS ?3 AND (end_date IS NULL OR end_date >= ?4)
                     AND id IS NOT ?5",
                rusqlite::params![j.person_id, j.company_id, j.location_id, today, j.id],
                |r| r.get(0),
            )
            .optional()?;
        if clash.is_some() {
            return Err(CoreError::Invalid(
                "they already have a current job at that place".into(),
            ));
        }
    }
    let pay = match j.pay_type {
        PayType::Hourly => "hourly",
        PayType::Salary => "salary",
    };
    let remote = j
        .remote
        .as_ref()
        .map(|r| crate::work_style::check_remote(&r.state, r.time_zone.as_deref()))
        .transpose()?;
    let (mode, state, zone) = match &remote {
        Some((st, tz)) => ("remote", Some(st.as_str()), Some(tz.as_str())),
        None => ("onsite", None, None),
    };
    let p = rusqlite::params![
        j.person_id,
        j.company_id,
        j.location_id,
        j.job_title_id,
        j.manager_id,
        start,
        end,
        pay,
        &ctx.actor,
        ctx.now_ns as i64,
        mode,
        state,
        zone,
    ];
    let id = match j.id {
        None => {
            conn.execute(
                "INSERT INTO job (person_id, company_id, location_id, job_title_id, manager_id,
                     start_date, end_date, pay_type, updated_by, updated_at_ns,
                     work_mode, work_state, time_zone)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                p,
            )?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            conn.execute(
                "UPDATE job SET person_id = ?1, company_id = ?2, location_id = ?3,
                     job_title_id = ?4, manager_id = ?5, start_date = ?6, end_date = ?7,
                     pay_type = ?8, updated_by = ?9, updated_at_ns = ?10,
                     work_mode = ?12, work_state = ?13, time_zone = ?14
                 WHERE id = ?11",
                rusqlite::params![
                    j.person_id,
                    j.company_id,
                    j.location_id,
                    j.job_title_id,
                    j.manager_id,
                    start,
                    end,
                    pay,
                    &ctx.actor,
                    ctx.now_ns as i64,
                    id,
                    mode,
                    state,
                    zone
                ],
            )?;
            id
        }
    };
    event(
        conn,
        ctx,
        "people.job.save",
        place,
        format!("job:{id}"),
        before.as_ref().map(job_digest),
        job_digest(&job(conn, id, &today)?),
    )?;
    // New hires, moves and new titles get the training that matches (#625).
    crate::training::assign_person(conn, ctx, j.person_id)?;
    Ok(id)
}

/// The caller changes their own profile and settings.
pub fn update_my_profile(conn: &Connection, ctx: &Ctx, u: &SelfUpdate) -> CoreResult<()> {
    require_member(conn, ctx)?;
    if let Some(tz) = &u.prefs.time_zone {
        org::check_time_zone(tz)?;
    }
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    let before_prefs = prefs(conn, &ctx.actor)?;
    conn.execute(
        "INSERT INTO user_pref (principal, language, theme, time_zone, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (principal) DO UPDATE SET language = ?2, theme = ?3, time_zone = ?4,
             updated_at_ns = ?5",
        rusqlite::params![
            &ctx.actor,
            u.prefs.language.key(),
            u.prefs.theme.key(),
            u.prefs.time_zone,
            ctx.now_ns as i64
        ],
    )?;
    if before_prefs != u.prefs {
        event(
            conn,
            ctx,
            "people.prefs.update",
            root,
            format!("user_pref:{}", ctx.actor),
            Some(format!("{before_prefs:?}")),
            format!("{:?}", u.prefs),
        )?;
    }
    let Some(id) = my_id(conn, ctx)? else {
        return Ok(());
    };
    let before = person_row(conn, id)?;
    let name = match &u.display_name {
        Some(n) => display_name(n)?,
        None => before.display_name.clone(),
    };
    let work_phone = phone(&u.work_phone, "a work phone")?;
    let pers = match &u.personal {
        Some(p) => personal(p)?,
        None => before.personal.clone(),
    };
    conn.execute(
        "UPDATE person SET display_name = ?1, work_phone = ?2, legal_name = ?3,
             emergency_name = ?4, emergency_phone = ?5, updated_by = ?6, updated_at_ns = ?7,
             work_email_confirmed = 1
         WHERE id = ?8",
        rusqlite::params![
            name,
            work_phone,
            pers.legal_name,
            pers.emergency_name,
            pers.emergency_phone,
            &ctx.actor,
            ctx.now_ns as i64,
            id
        ],
    )?;
    let after = person_row(conn, id)?;
    if digest(&after) != digest(&before) {
        event(
            conn,
            ctx,
            "people.self.update",
            root,
            format!("person:{id}"),
            Some(digest(&before)),
            digest(&after),
        )?;
    }
    Ok(())
}

/// Someone with access but no directory record, like the owner, adds
/// themselves at first sign-in (#389): a name and work phone, and their
/// confirmed email (0042) as work email. No job; HR adds one if they work here.
pub fn join_directory(
    conn: &Connection,
    ctx: &Ctx,
    name: &str,
    work_phone: &Option<String>,
) -> CoreResult<i64> {
    require_member(conn, ctx)?;
    if my_id(conn, ctx)?.is_some() {
        return Err(CoreError::Invalid(
            "you are already in the directory".into(),
        ));
    }
    let name = display_name(name)?;
    let work_phone = phone(work_phone, "a work phone")?;
    let work_email = crate::email_confirm::confirmed_email(conn, &ctx.actor)?;
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    conn.execute(
        "INSERT INTO person (principal, display_name, work_email, work_phone, updated_by,
             updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?1, ?5)",
        rusqlite::params![&ctx.actor, name, work_email, work_phone, ctx.now_ns as i64],
    )
    .map_err(unique_principal)?;
    let id = conn.last_insert_rowid();
    event(
        conn,
        ctx,
        "people.self.join",
        root,
        format!("person:{id}"),
        None,
        digest(&person_row(conn, id)?),
    )?;
    Ok(id)
}

/// The caller sets or removes their own profile picture (#389): an image they
/// uploaded and finished storing. `None` goes back to initials.
pub fn set_my_picture(conn: &Connection, ctx: &Ctx, file_id: Option<i64>) -> CoreResult<()> {
    require_member(conn, ctx)?;
    let id = my_id(conn, ctx)?.ok_or_else(|| {
        CoreError::Invalid("add yourself to the directory before adding a picture".into())
    })?;
    if let Some(f) = file_id {
        let file = crate::files::get(conn, f)?;
        if file.owner != ctx.actor {
            return Err(CoreError::Denied("use a picture you uploaded".into()));
        }
        if !file.stored {
            return Err(CoreError::Invalid(
                "that picture hasn't finished uploading".into(),
            ));
        }
        if !crate::files::IMAGE_TYPES.contains(&file.mime.as_str()) || file.size > MAX_PICTURE_BYTES
        {
            return Err(CoreError::Invalid(format!(
                "a picture is a JPEG, PNG or WebP of {} KB or less",
                MAX_PICTURE_BYTES / 1024
            )));
        }
    }
    let before = person_row(conn, id)?.picture_file_id;
    if before == file_id {
        return Ok(());
    }
    conn.execute(
        "UPDATE person SET picture_file_id = ?1, updated_by = ?2, updated_at_ns = ?3 WHERE id = ?4",
        rusqlite::params![file_id, &ctx.actor, ctx.now_ns as i64, id],
    )?;
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    event(
        conn,
        ctx,
        "people.self.picture",
        root,
        format!("person:{id}"),
        Some(format!("{before:?}")),
        format!("{file_id:?}"),
    )
}

/// May the caller open this file as someone's profile picture? `None` when it
/// is nobody's picture. A picture follows its person: whoever sees them in the
/// directory sees it, and nobody else (#389).
pub fn picture_readable(conn: &Connection, ctx: &Ctx, file_id: i64) -> CoreResult<Option<bool>> {
    let owners: Vec<i64> = conn
        .prepare_cached("SELECT id FROM person WHERE picture_file_id = ?1")?
        .query_map([file_id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if owners.is_empty() {
        return Ok(None);
    }
    for id in owners {
        match get_person(conn, ctx, id) {
            Ok(_) => return Ok(Some(true)),
            Err(CoreError::Denied(_)) | Err(CoreError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(Some(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::{self, JobTitle};
    use crate::fixture::{
        ctx, give, sample, Sample, ACCOUNTANT, ADMIN, HR, MANAGER, NOW, OWNER, STAFF, STRANGER,
    };

    const STAFF_P: &str = "aaaaa-bbbbb";

    /// Sets up an authenticator for `who`, fresh at `NOW` (changing a link
    /// needs a code, #723).
    fn codes(s: &Sample, who: &str) {
        let secret = [5u8; crate::mfa::SECRET_LEN];
        let code = format!("{:06}", crate::mfa::hotp(&secret, NOW / 1_000_000_000 / 30));
        crate::mfa::enroll(&s.conn, &ctx(who), &secret, &code).unwrap();
    }

    fn title(s: &Sample, name: &str) -> i64 {
        catalogs::save_job_title(
            &s.conn,
            &ctx(OWNER),
            &JobTitle {
                id: None,
                name: name.into(),
                pay_type: PayType::Hourly,
                pay_min_cents: None,
                pay_max_cents: None,
                billable: false,
                bill_rate_cents: None,
                cost_rate_cents: None,
                default_role: Role::Staff,
                archived: false,
            },
        )
        .unwrap()
    }

    fn job_at(company: i64, location: Option<i64>) -> JobInput {
        JobInput {
            id: None,
            person_id: 0,
            company_id: company,
            location_id: location,
            job_title_id: None,
            manager_id: None,
            start_date: "2026-01-05".into(),
            end_date: None,
            pay_type: PayType::Hourly,
            remote: None,
        }
    }

    fn add(s: &Sample, by: &str, name: &str, job: JobInput) -> CoreResult<i64> {
        save_person(
            &s.conn,
            &ctx(by),
            &PersonInput {
                id: None,
                display_name: name.into(),
                work_email: Some(format!("{}@example.com", name.to_lowercase())),
                work_phone: None,
                principal: None,
                personal: Some(Personal {
                    legal_name: Some(format!("{name} Legal")),
                    emergency_name: Some("Someone".into()),
                    emergency_phone: Some("+1 555 0100".into()),
                }),
            },
            Some(&job),
        )
    }

    fn names(list: &[Person]) -> Vec<&str> {
        list.iter().map(|p| p.display_name.as_str()).collect()
    }

    #[test]
    fn date_at_gives_the_utc_day() {
        assert_eq!(date_at(0), "1970-01-01");
        assert_eq!(date_at(1_797_000_000_000_000_000), "2026-12-11");
    }

    #[test]
    fn hr_adds_people_and_managers_see_their_location_only() {
        let s = sample();
        add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        add(&s, HR, "Bao", job_at(s.company_a, Some(s.location_2))).unwrap();
        add(&s, HR, "Cam", job_at(s.company_a, None)).unwrap();
        // HR works for Company A only.
        assert!(matches!(
            add(&s, HR, "Dee", job_at(s.company_b, Some(s.location_3))),
            Err(CoreError::Denied(_))
        ));
        add(&s, OWNER, "Dee", job_at(s.company_b, Some(s.location_3))).unwrap();

        let hr = directory(&s.conn, &ctx(HR), None).unwrap();
        assert_eq!(names(&hr), ["Ann", "Bao", "Cam"]);
        assert!(hr.iter().all(|p| p.personal.is_none() && p.can_manage));

        let mgr = directory(&s.conn, &ctx(MANAGER), None).unwrap();
        assert_eq!(names(&mgr), ["Ann"]);
        assert!(!mgr[0].can_manage);

        let admin = directory(&s.conn, &ctx(ADMIN), None).unwrap();
        assert_eq!(names(&admin), ["Ann", "Bao", "Cam", "Dee"]);
        // A Global Admin manages everyone, like the owner (0088).
        assert!(admin.iter().all(|p| p.can_manage));

        // Staff have no directory.
        assert!(directory(&s.conn, &ctx(STAFF), None).unwrap().is_empty());
        // Filter by place.
        let at = directory(&s.conn, &ctx(HR), Some(s.location_2)).unwrap();
        assert_eq!(names(&at), ["Bao"]);
        assert!(matches!(
            directory(&s.conn, &ctx(MANAGER), Some(s.location_2)),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn personal_fields_are_for_hr_and_the_person_only() {
        let s = sample();
        let id = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        assert!(get_person(&s.conn, &ctx(HR), id)
            .unwrap()
            .personal
            .is_some());
        assert!(get_person(&s.conn, &ctx(OWNER), id)
            .unwrap()
            .personal
            .is_some());
        assert!(get_person(&s.conn, &ctx(MANAGER), id)
            .unwrap()
            .personal
            .is_none());
        assert!(get_person(&s.conn, &ctx(ADMIN), id)
            .unwrap()
            .personal
            .is_some());
        assert!(matches!(
            get_person(&s.conn, &ctx(STRANGER), id),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn a_person_at_two_locations_shows_each_manager_their_own_job() {
        let s = sample();
        let id = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        save_job(
            &s.conn,
            &ctx(HR),
            &JobInput {
                person_id: id,
                ..job_at(s.company_a, Some(s.location_2))
            },
        )
        .unwrap();
        assert_eq!(get_person(&s.conn, &ctx(HR), id).unwrap().jobs.len(), 2);
        let seen = get_person(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(seen.jobs.len(), 1);
        assert_eq!(seen.jobs[0].location_id, Some(s.location_1));
        // Not twice at the same place.
        assert!(matches!(
            save_job(
                &s.conn,
                &ctx(HR),
                &JobInput {
                    person_id: id,
                    ..job_at(s.company_a, Some(s.location_2))
                },
            ),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn hr_at_a_former_job_cannot_change_the_person() {
        let s = sample();
        let ann = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        let jid = get_person(&s.conn, &ctx(HR), ann).unwrap().jobs[0].id;
        save_job(
            &s.conn,
            &ctx(HR),
            &JobInput {
                id: Some(jid),
                person_id: ann,
                start_date: "2025-01-01".into(),
                end_date: Some("2025-12-31".into()),
                ..job_at(s.company_a, Some(s.location_1))
            },
        )
        .unwrap();
        // With only an ended job here, HR here no longer changes Ann (#192).
        let in_2026 = Ctx {
            actor: HR.into(),
            now_ns: 1_780_000_000_000_000_000,
        };
        let r = save_person(
            &s.conn,
            &in_2026,
            &PersonInput {
                id: Some(ann),
                display_name: "Ann".into(),
                work_email: Some("me@example.com".into()),
                work_phone: None,
                principal: None,
                personal: None,
            },
            None,
        );
        assert!(matches!(r, Err(CoreError::Denied(_))), "{r:?}");
    }

    #[test]
    fn jobs_check_place_title_manager_and_dates() {
        let s = sample();
        let boss = add(&s, HR, "Boss", job_at(s.company_a, None)).unwrap();
        let ann = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        let tech = title(&s, "Nail tech");
        let mut j = JobInput {
            person_id: ann,
            job_title_id: Some(tech),
            manager_id: Some(boss),
            ..job_at(s.company_a, Some(s.location_2))
        };
        let jid = save_job(&s.conn, &ctx(HR), &j).unwrap();
        let got = get_person(&s.conn, &ctx(HR), ann).unwrap();
        let saved = got.jobs.iter().find(|x| x.id == jid).unwrap();
        assert_eq!(saved.job_title.as_deref(), Some("Nail tech"));
        assert_eq!(saved.manager_name.as_deref(), Some("Boss"));

        // A location of another company.
        let bad = JobInput {
            location_id: Some(s.location_3),
            ..j.clone()
        };
        assert!(matches!(
            save_job(&s.conn, &ctx(OWNER), &bad),
            Err(CoreError::Invalid(_))
        ));
        // Managing yourself, a last day before the start.
        let selfm = JobInput {
            manager_id: Some(ann),
            ..j.clone()
        };
        assert!(save_job(&s.conn, &ctx(HR), &selfm).is_err());
        let back = JobInput {
            id: Some(jid),
            end_date: Some("2025-12-31".into()),
            ..j.clone()
        };
        assert!(matches!(
            save_job(&s.conn, &ctx(HR), &back),
            Err(CoreError::Invalid(_))
        ));

        // An archived title stays on its job but goes on no new one.
        catalogs::set_archived(
            &s.conn,
            &ctx(OWNER),
            catalogs::Catalog::JobTitle,
            tech,
            true,
        )
        .unwrap();
        j.id = Some(jid);
        j.end_date = Some("2026-06-30".into());
        save_job(&s.conn, &ctx(HR), &j).unwrap();
        let ended = get_person(&s.conn, &ctx(HR), ann).unwrap();
        let e = ended.jobs.iter().find(|x| x.id == jid).unwrap();
        assert!(e.title_archived);
        assert_eq!(e.end_date.as_deref(), Some("2026-06-30"));
        let fresh = JobInput {
            id: None,
            end_date: None,
            person_id: boss,
            manager_id: None,
            ..j.clone()
        };
        assert!(matches!(
            save_job(&s.conn, &ctx(HR), &fresh),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn staff_see_and_edit_only_their_own_profile() {
        let s = sample();
        give(
            &s.conn,
            MANAGER,
            STAFF_P,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        let id = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        let other = add(&s, HR, "Bao", job_at(s.company_a, Some(s.location_1))).unwrap();
        save_person(
            &s.conn,
            &ctx(HR),
            &PersonInput {
                id: Some(id),
                display_name: "Ann".into(),
                work_email: Some("ann@example.com".into()),
                work_phone: None,
                principal: Some(STAFF_P.into()),
                personal: None,
            },
            None,
        )
        .unwrap();
        // The link keeps personal fields as they were.
        let me = my_profile(&s.conn, &ctx(STAFF_P)).unwrap();
        let p = me.person.unwrap();
        assert_eq!(p.id, id);
        assert_eq!(p.personal.unwrap().legal_name.as_deref(), Some("Ann Legal"));
        assert_eq!(me.prefs, Prefs::default());
        // Not someone else.
        assert!(get_person(&s.conn, &ctx(STAFF_P), other).is_err());
        assert!(save_person(
            &s.conn,
            &ctx(STAFF_P),
            &PersonInput {
                id: Some(other),
                display_name: "X".into(),
                work_email: None,
                work_phone: None,
                principal: None,
                personal: None,
            },
            None,
        )
        .is_err());

        let up = SelfUpdate {
            display_name: Some("Annie".into()),
            work_phone: Some("(555) 010-0200".into()),
            personal: Some(Personal {
                legal_name: Some("Ann Legal".into()),
                emergency_name: Some("Mom".into()),
                emergency_phone: Some("555 0300".into()),
            }),
            prefs: Prefs {
                language: Language::Vietnamese,
                theme: Theme::Dark,
                time_zone: Some("America/New_York".into()),
            },
        };
        update_my_profile(&s.conn, &ctx(STAFF_P), &up).unwrap();
        let me = my_profile(&s.conn, &ctx(STAFF_P)).unwrap();
        assert_eq!(me.prefs, up.prefs);
        let p = me.person.unwrap();
        assert_eq!(p.display_name, "Annie");
        assert_eq!(p.work_email.as_deref(), Some("ann@example.com"));
        assert_eq!(p.personal.unwrap().emergency_name.as_deref(), Some("Mom"));

        let bad_tz = SelfUpdate {
            prefs: Prefs {
                time_zone: Some("Mars/Base".into()),
                ..Prefs::default()
            },
            ..up.clone()
        };
        assert!(update_my_profile(&s.conn, &ctx(STAFF_P), &bad_tz).is_err());
        // The owner, not in the directory, still keeps settings.
        update_my_profile(&s.conn, &ctx(OWNER), &up).unwrap();
        assert!(my_profile(&s.conn, &ctx(OWNER)).unwrap().person.is_none());
        // Strangers have no profile here.
        assert!(my_profile(&s.conn, &ctx(STRANGER)).is_err());
    }

    #[test]
    fn an_email_changed_by_someone_else_waits_for_the_person() {
        let s = sample();
        let a = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        let save = |email: &str| {
            save_person(
                &s.conn,
                &ctx(HR),
                &PersonInput {
                    id: Some(a),
                    display_name: "Ann".into(),
                    work_email: Some(email.into()),
                    work_phone: None,
                    principal: None,
                    personal: None,
                },
                None,
            )
            .unwrap()
        };
        save("ann@example.com");
        save("someone-else@example.com");
        let (confirmed, told): (i64, i64) = s
            .conn
            .query_row(
                "SELECT (SELECT work_email_confirmed FROM person WHERE id = ?1),
                        (SELECT count(*) FROM email_outbox WHERE kind = 'work_email_changed'
                             AND to_addr = 'ann@example.com')",
                [a],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((confirmed, told), (0, 1), "#203");
    }

    #[test]
    fn principals_link_once_and_are_checked() {
        let s = sample();
        let a = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        let b = add(&s, HR, "Bao", job_at(s.company_a, Some(s.location_1))).unwrap();
        let link_as = |who: &str, id: i64, p: &str| {
            save_person(
                &s.conn,
                &ctx(who),
                &PersonInput {
                    id: Some(id),
                    display_name: "Name".into(),
                    work_email: None,
                    work_phone: None,
                    principal: Some(p.into()),
                    personal: None,
                },
                None,
            )
        };
        let link = |id: i64, p: &str| link_as(HR, id, p);
        link(a, STAFF_P).unwrap();
        assert!(matches!(link(b, STAFF_P), Err(CoreError::Invalid(_))));
        assert!(matches!(
            link(b, "Not A Principal"),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(link(b, "2vxsx-fae"), Err(CoreError::Invalid(_))));
        // Only the owner changes or clears a link, and nobody else links a
        // record to themselves (#192).
        assert!(matches!(link(a, ""), Err(CoreError::Denied(_))));
        assert!(matches!(link(a, "2vxsx-fae"), Err(CoreError::Invalid(_))));
        assert!(matches!(
            check_link(&s.conn, &ctx(HR), None, Some(HR)),
            Err(CoreError::Denied(_))
        ));
        // Changing or clearing a link needs the owner's fresh code (#723).
        assert!(matches!(
            link_as(OWNER, a, ""),
            Err(CoreError::Denied(m)) if m.starts_with(crate::mfa::SETUP_REQUIRED)
        ));
        codes(&s, OWNER);
        link_as(OWNER, a, "").unwrap();
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action = 'person.signin_link' AND actor = ?1",
                [OWNER],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1, "the change is audited");
        assert!(get_person(&s.conn, &ctx(HR), a)
            .unwrap()
            .principal
            .is_none());
    }

    #[test]
    fn changes_are_audited_and_inputs_checked() {
        let s = sample();
        let before: i64 = s
            .conn
            .query_row("SELECT count(*) FROM audit_event", [], |r| r.get(0))
            .unwrap();
        let id = add(&s, HR, "Ann", job_at(s.company_a, Some(s.location_1))).unwrap();
        let after: i64 = s
            .conn
            .query_row("SELECT count(*) FROM audit_event", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after - before, 2, "person and job");
        assert!(id > 0);
        assert!(add(&s, HR, "", job_at(s.company_a, None)).is_err());
        let bad_email = save_person(
            &s.conn,
            &ctx(HR),
            &PersonInput {
                id: None,
                display_name: "Eve".into(),
                work_email: Some("not-an-email".into()),
                work_phone: None,
                principal: None,
                personal: None,
            },
            Some(&job_at(s.company_a, None)),
        );
        assert!(matches!(bad_email, Err(CoreError::Invalid(_))));
        // A new person needs a job.
        assert!(save_person(
            &s.conn,
            &ctx(HR),
            &PersonInput {
                id: None,
                display_name: "Eve".into(),
                work_email: None,
                work_phone: None,
                principal: None,
                personal: None,
            },
            None,
        )
        .is_err());
    }

    fn stored_picture(s: &Sample, who: &str, node: i64, mime: &str, size: u64, seed: u8) -> i64 {
        use crate::files::{self, Kind, UploadRequest};
        let req = UploadRequest {
            node_id: node,
            kind: Kind::Document,
            name: "me.jpg".into(),
            mime: mime.into(),
            size,
            sha256: vec![seed; 32],
        };
        let t = files::request_upload(&s.conn, &ctx(who), &req, [seed; 32]).unwrap();
        files::stored(&s.conn, &ctx("files-canister"), t.file_id, &req.sha256).unwrap();
        t.file_id
    }

    #[test]
    fn people_without_a_job_join_the_directory_and_add_a_picture() {
        let s = sample();
        // The owner has access but no directory record until they add themselves.
        assert!(my_profile(&s.conn, &ctx(OWNER)).unwrap().person.is_none());
        let owner =
            join_directory(&s.conn, &ctx(OWNER), "Thong", &Some("555 0100".into())).unwrap();
        assert!(matches!(
            join_directory(&s.conn, &ctx(OWNER), "Again", &None),
            Err(CoreError::Invalid(_))
        ));
        assert!(join_directory(&s.conn, &ctx(STRANGER), "Nobody", &None).is_err());
        let me = my_profile(&s.conn, &ctx(OWNER)).unwrap().person.unwrap();
        assert_eq!((me.id, me.display_name.as_str()), (owner, "Thong"));
        assert!(me.jobs.is_empty());
        // Seen by people who read the directory where the owner has access only.
        assert!(get_person(&s.conn, &ctx(ADMIN), owner).is_ok());
        assert!(get_person(&s.conn, &ctx(MANAGER), owner).is_err());
        assert!(get_person(&s.conn, &ctx(STAFF), owner).is_err());
        // With no job yet, whoever manages people where they have access may
        // give them one (#731): the owner themselves and the Global Admin.
        assert!(get_person(&s.conn, &ctx(OWNER), owner).unwrap().can_manage);
        assert!(get_person(&s.conn, &ctx(ADMIN), owner).unwrap().can_manage);

        // Staff join too; their manager sees them, the accountant doesn't.
        let staff = join_directory(&s.conn, &ctx(STAFF), "Ann", &None).unwrap();
        assert!(get_person(&s.conn, &ctx(MANAGER), staff).is_ok());
        assert!(get_person(&s.conn, &ctx(ACCOUNTANT), staff).is_err());

        let pic = stored_picture(&s, STAFF, s.location_1, "image/jpeg", 50_000, 7);
        // Only one's own stored image of a sensible size.
        let others = stored_picture(&s, MANAGER, s.location_1, "image/jpeg", 50_000, 8);
        assert!(matches!(
            set_my_picture(&s.conn, &ctx(STAFF), Some(others)),
            Err(CoreError::Denied(_))
        ));
        let pdf = stored_picture(&s, STAFF, s.location_1, "application/pdf", 50_000, 9);
        assert!(set_my_picture(&s.conn, &ctx(STAFF), Some(pdf)).is_err());
        let big = stored_picture(&s, STAFF, s.location_1, "image/jpeg", 300_000, 10);
        assert!(set_my_picture(&s.conn, &ctx(STAFF), Some(big)).is_err());
        let events = audit::count(&s.conn).unwrap();
        set_my_picture(&s.conn, &ctx(STAFF), Some(pic)).unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), events + 1);
        assert_eq!(
            get_person(&s.conn, &ctx(MANAGER), staff)
                .unwrap()
                .picture_file_id,
            Some(pic)
        );

        // The picture follows the person: the accountant reads receipts there,
        // but can't see Ann, so can't open her picture.
        let f = crate::files::get(&s.conn, pic).unwrap();
        let may = |who: &str| crate::files::may_read(&s.conn, &ctx(who), &f).unwrap();
        assert!(may(STAFF) && may(MANAGER) && may(ADMIN));
        assert!(!may(ACCOUNTANT) && !may(STRANGER));

        // Showing a face on every page load isn't audited (#482); other files still are.
        let fetch = |who: &str, id: i64, seed: u8| {
            let t = crate::files::request_download(&s.conn, &ctx(who), id, [seed; 32]).unwrap();
            crate::files::redeem(
                &s.conn,
                &ctx("files-canister"),
                &t.ticket,
                who,
                crate::files::Purpose::Download,
            )
            .unwrap();
        };
        let events = audit::count(&s.conn).unwrap();
        fetch(MANAGER, pic, 21);
        fetch(STAFF, pic, 22);
        assert_eq!(audit::count(&s.conn).unwrap(), events);
        fetch(MANAGER, others, 23);
        assert_eq!(audit::count(&s.conn).unwrap(), events + 2);

        // Removing it goes back to initials.
        set_my_picture(&s.conn, &ctx(STAFF), None).unwrap();
        assert_eq!(
            get_person(&s.conn, &ctx(STAFF), staff)
                .unwrap()
                .picture_file_id,
            None
        );
    }
}
