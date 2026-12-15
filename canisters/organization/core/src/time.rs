//! Clock in and out (#81; design doc module 6, "Decisions from the experience
//! review"; decision 0014 cash tips; mockup board 5).
//!
//! A person clocks in for one of their current jobs, so the time lands at that
//! job's place. While clocked in they can tag the time to a client or project with
//! one tap; at clock-out they add cash tips. A tag is required at clock-out where
//! the admin asked for one: at a place, or for a job title anywhere.
//!
//! Who does what:
//! - The person: their own clock, tags, tips and note. Never anyone else's.
//! - `time.read` (location managers at their location, HR at their company):
//!   entries and who is clocked in, with clock-outs forgotten for 16 hours flagged.
//! - `time.manage` (location managers): fix someone else's times with a reason.
//! - `org.manage` (owner, admins): where tags are required.
//!
//! A phone that was offline sends its own clock; the entry keeps that time (no
//! earlier than 24 hours ago, never in the future) and is flagged.

use crate::access::{self, cap, Grant};
use crate::people::{self, Job};
use crate::{audit, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;

const NS_PER_MIN: u64 = 60_000_000_000;
const NS_PER_HOUR: u64 = 60 * NS_PER_MIN;
/// A clock-out still missing after this long goes to the manager.
pub const FORGOTTEN_AFTER_NS: u64 = 16 * NS_PER_HOUR;
/// Device clocks this far behind count as offline entries.
pub const OFFLINE_AFTER_NS: u64 = 2 * NS_PER_MIN;
/// The oldest device time an offline entry may carry.
pub const OFFLINE_MAX_AGE_NS: u64 = 24 * NS_PER_HOUR;
/// Clock-ins per person per hour, to slow scripted calls.
pub const MAX_CLOCK_INS_PER_HOUR: i64 = 12;
pub const MAX_PROJECT_LEN: usize = 80;
pub const MAX_NOTE_LEN: usize = 300;
/// Largest cash tips at one clock-out: $10,000.
pub const MAX_TIPS_CENTS: i64 = 1_000_000;
/// Longest period one list covers: 62 days.
pub const MAX_RANGE_NS: u64 = 62 * 24 * NS_PER_HOUR;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub job_id: i64,
    pub place_id: i64,
    pub started_at_ns: u64,
    pub ended_at_ns: Option<u64>,
    pub client_id: Option<i64>,
    pub project: Option<String>,
    pub cash_tips_cents: i64,
    pub offline: bool,
    pub note: Option<String>,
    /// Still open 16 hours after clock-in.
    pub forgotten: bool,
    /// How the clock-in was checked (#444).
    pub check: crate::clock_check::Kind,
    /// The first clock-in from a phone set up after an earlier one.
    pub check_new_device: bool,
    /// Why a clock-in at a checked place wasn't checked.
    pub check_reason: Option<String>,
    /// Clocked out automatically at the place's limit and not fixed yet (#460).
    pub auto_closed: bool,
    /// A clock-in photo is kept (for 30 days).
    pub has_photo: bool,
}

impl Entry {
    pub fn tagged(&self) -> bool {
        self.client_id.is_some() || self.project.is_some()
    }
}

/// A place the caller can clock in at: one of their current jobs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockPlace {
    pub job_id: i64,
    pub place_id: i64,
    pub job_title: Option<String>,
    /// A tag is required at clock-out for this job.
    pub tag_required: bool,
    /// What this place asks for at clock-in (#444).
    pub check: crate::clock_check::Mode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MyTime {
    /// `false` until HR adds the caller to the directory and links their sign-in.
    pub in_directory: bool,
    pub places: Vec<ClockPlace>,
    pub open: Option<Entry>,
    /// The credential ids of the caller's clock-in passkeys (#444).
    pub passkeys: Vec<Vec<u8>>,
    /// The caller's entries that started in the asked range, newest first.
    pub recent: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tag {
    pub client_id: Option<i64>,
    pub project: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClockOut {
    pub tag: Tag,
    pub cash_tips_cents: i64,
    pub note: Option<String>,
    /// The phone's clock when it was offline.
    pub device_time_ns: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleScope {
    Place,
    JobTitle,
}

impl RuleScope {
    fn key(self) -> &'static str {
        match self {
            RuleScope::Place => "place",
            RuleScope::JobTitle => "job_title",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagRule {
    pub scope: RuleScope,
    pub scope_id: i64,
}

// ---------------------------------------------------------------- helpers

fn text(v: &Option<String>, max: usize, what: &str) -> CoreResult<Option<String>> {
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

/// A tagged client must belong to the entry's company (#204).
fn check_client(conn: &Connection, job_id: i64, t: &Tag) -> CoreResult<()> {
    let Some(c) = t.client_id else {
        return Ok(());
    };
    let ok: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM client c JOIN job j ON j.company_id = c.legal_entity_id
                        WHERE c.id = ?1 AND j.id = ?2)",
        (c, job_id),
        |r| r.get(0),
    )?;
    if ok {
        Ok(())
    } else {
        Err(CoreError::NotFound("client".into()))
    }
}

fn clean_tag(t: &Tag) -> CoreResult<Tag> {
    if t.client_id.is_some_and(|c| c <= 0) {
        return Err(CoreError::NotFound("client".into()));
    }
    Ok(Tag {
        client_id: t.client_id,
        project: text(&t.project, MAX_PROJECT_LEN, "a project")?,
    })
}

/// The caller as a person with current jobs that have started.
fn me(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<(i64, String, Vec<Job>)>> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    let today = people::date_at(ctx.now_ns);
    Ok(
        people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(id, name, jobs)| {
            let started = jobs
                .into_iter()
                .filter(|j| j.start_date.as_str() <= today.as_str())
                .collect();
            (id, name, started)
        }),
    )
}

fn me_required(conn: &Connection, ctx: &Ctx) -> CoreResult<(i64, String, Vec<Job>)> {
    me(conn, ctx)?.ok_or_else(|| {
        CoreError::Invalid("you are not in the team directory yet; ask HR to add you".into())
    })
}

/// The caller's person id, for checks tied to them (#444).
pub(crate) fn caller_person(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    Ok(me_required(conn, ctx)?.0)
}

fn tag_required(conn: &Connection, job: &Job) -> CoreResult<bool> {
    let n: i64 = conn.query_row(
        "SELECT count(*) FROM time_tag_rule
         WHERE (scope = 'place' AND scope_id = ?1) OR (scope = 'job_title' AND scope_id = ?2)",
        rusqlite::params![job.place(), job.job_title_id],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

pub(crate) const SELECT: &str = "SELECT e.id, e.person_id, p.display_name, e.job_id, e.place_id,
        e.started_at_ns, e.ended_at_ns, e.client_id, e.project, e.cash_tips_cents, e.offline,
        e.note, e.check_kind, e.check_new_device, e.check_reason,
        EXISTS (SELECT 1 FROM clock_photo cp WHERE cp.entry_id = e.id), e.auto_closed
     FROM time_entry e JOIN person p ON p.id = e.person_id";

pub(crate) fn row(r: &rusqlite::Row<'_>, now_ns: u64) -> rusqlite::Result<Entry> {
    let started = r.get::<_, i64>(5)? as u64;
    let ended = r.get::<_, Option<i64>>(6)?.map(|v| v as u64);
    Ok(Entry {
        id: r.get(0)?,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        job_id: r.get(3)?,
        place_id: r.get(4)?,
        started_at_ns: started,
        ended_at_ns: ended,
        client_id: r.get(7)?,
        project: r.get(8)?,
        cash_tips_cents: r.get(9)?,
        offline: r.get::<_, i64>(10)? != 0,
        note: r.get(11)?,
        forgotten: ended.is_none() && now_ns.saturating_sub(started) >= FORGOTTEN_AFTER_NS,
        check: crate::clock_check::Kind::from_key(&r.get::<_, String>(12)?),
        check_new_device: r.get::<_, i64>(13)? != 0,
        check_reason: r.get(14)?,
        has_photo: r.get::<_, i64>(15)? != 0,
        auto_closed: r.get::<_, i64>(16)? != 0,
    })
}

pub(crate) fn entry(conn: &Connection, id: i64, now_ns: u64) -> CoreResult<Entry> {
    conn.query_row(&format!("{SELECT} WHERE e.id = ?1"), [id], |r| {
        row(r, now_ns)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("time entry {id}")))
}

/// A person's entries that started between `from_ns` and `to_ns`, oldest first.
pub(crate) fn entries_of(
    conn: &Connection,
    person: i64,
    from_ns: u64,
    to_ns: u64,
    now_ns: u64,
) -> CoreResult<Vec<Entry>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE e.person_id = ?1 AND e.started_at_ns >= ?2 AND e.started_at_ns < ?3
         ORDER BY e.started_at_ns"
    ))?;
    let rows = stmt.query_map(
        rusqlite::params![person, from_ns as i64, to_ns as i64],
        |r| row(r, now_ns),
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The invoice an entry is billed on, if any.
pub(crate) fn invoice_of(conn: &Connection, id: i64) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT invoice_id FROM time_entry WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

pub(crate) fn open_of(conn: &Connection, person: i64, now_ns: u64) -> CoreResult<Option<Entry>> {
    Ok(conn
        .query_row(
            &format!("{SELECT} WHERE e.person_id = ?1 AND e.ended_at_ns IS NULL"),
            [person],
            |r| row(r, now_ns),
        )
        .optional()?)
}

pub(crate) fn digest(e: &Entry) -> String {
    format!(
        "{}|{}|{}|{:?}|{:?}|{:?}|{}|{}|{:?}",
        e.person_id,
        e.place_id,
        e.started_at_ns,
        e.ended_at_ns,
        e.client_id,
        e.project,
        e.cash_tips_cents,
        e.offline,
        e.note
    ) + &match e.check {
        crate::clock_check::Kind::None => String::new(),
        k => format!("|{}|{}|{:?}", k.key(), e.check_new_device, e.check_reason),
    }
}

pub(crate) fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    before: Option<&Entry>,
    after: &Entry,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(after.place_id)
        .record(&format!("time_entry:{}", after.id))
        .after(digest(after).as_bytes());
    if let Some(b) = before {
        e = e.before(digest(b).as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

/// The time to record: now, or the offline phone's clock (flagged).
fn when(ctx: &Ctx, device: Option<u64>) -> CoreResult<(u64, bool)> {
    match device {
        Some(d) if d + OFFLINE_AFTER_NS < ctx.now_ns => {
            if ctx.now_ns - d > OFFLINE_MAX_AGE_NS {
                return Err(CoreError::Invalid(
                    "an offline clock time is at most 24 hours old; ask your manager to fix it"
                        .into(),
                ));
            }
            Ok((d, true))
        }
        _ => Ok((ctx.now_ns, false)),
    }
}

fn check_range(from_ns: u64, to_ns: u64) -> CoreResult<()> {
    if to_ns <= from_ns || to_ns - from_ns > MAX_RANGE_NS {
        return Err(CoreError::Invalid("pick a period of up to 62 days".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------- the person

/// The caller's clock: where they can clock in, whether they are clocked in,
/// and their entries that started between `from_ns` and `to_ns`.
pub fn my_time(conn: &Connection, ctx: &Ctx, from_ns: u64, to_ns: u64) -> CoreResult<MyTime> {
    check_range(from_ns, to_ns)?;
    let Some((person, _, jobs)) = me(conn, ctx)? else {
        return Ok(MyTime {
            in_directory: false,
            places: Vec::new(),
            open: None,
            passkeys: Vec::new(),
            recent: Vec::new(),
        });
    };
    let mut places = Vec::new();
    for j in &jobs {
        places.push(ClockPlace {
            job_id: j.id,
            place_id: j.place(),
            job_title: j.job_title.clone(),
            tag_required: tag_required(conn, j)?,
            check: crate::clock_check::mode_at(conn, j.place())?,
        });
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE e.person_id = ?1 AND e.started_at_ns >= ?2 AND e.started_at_ns < ?3
         ORDER BY e.started_at_ns DESC"
    ))?;
    let recent = stmt
        .query_map(
            rusqlite::params![person, from_ns as i64, to_ns as i64],
            |r| row(r, ctx.now_ns),
        )?
        .collect::<Result<_, _>>()?;
    Ok(MyTime {
        in_directory: true,
        places,
        open: open_of(conn, person, ctx.now_ns)?,
        passkeys: crate::clock_check::passkeys_of(conn, person)?,
        recent,
    })
}

/// Clocks the caller in for one of their current jobs. Returns the entry id.
/// At a place that checks clock-ins this is marked "not checked" (#444).
pub fn clock_in(
    conn: &Connection,
    ctx: &Ctx,
    job_id: i64,
    device_time_ns: Option<u64>,
) -> CoreResult<i64> {
    clock_in_checked(conn, ctx, job_id, device_time_ns, None, &[])
}

/// Clocks the caller in with the place's check (#444): a passkey answer, a photo,
/// or the reason it was skipped. A missed check never blocks; it is recorded.
/// `origins` are this install's app addresses (empty on a local replica).
pub fn clock_in_checked(
    conn: &Connection,
    ctx: &Ctx,
    job_id: i64,
    device_time_ns: Option<u64>,
    proof: Option<&crate::clock_check::Proof>,
    origins: &[String],
) -> CoreResult<i64> {
    let (person, _, jobs) = me_required(conn, ctx)?;
    let job = jobs
        .iter()
        .find(|j| j.id == job_id)
        .ok_or_else(|| CoreError::Denied(format!("job {job_id} is not one of yours")))?;
    if open_of(conn, person, ctx.now_ns)?.is_some() {
        return Err(CoreError::Invalid(
            "you are already clocked in; clock out first".into(),
        ));
    }
    let recent: i64 = conn.query_row(
        "SELECT count(*) FROM time_entry WHERE person_id = ?1 AND created_by = ?2
             AND updated_at_ns >= ?3 AND started_at_ns >= ?3",
        rusqlite::params![
            person,
            &ctx.actor,
            ctx.now_ns.saturating_sub(NS_PER_HOUR) as i64
        ],
        |r| r.get(0),
    )?;
    if recent >= MAX_CLOCK_INS_PER_HOUR {
        return Err(CoreError::Invalid(
            "too many clock-ins this hour; try again later".into(),
        ));
    }
    let (at, offline) = when(ctx, device_time_ns)?;
    let last_end: Option<i64> = conn.query_row(
        "SELECT max(ended_at_ns) FROM time_entry WHERE person_id = ?1",
        [person],
        |r| r.get(0),
    )?;
    if last_end.is_some_and(|e| at < e as u64) {
        return Err(CoreError::Invalid(
            "that clock-in is before your last clock-out".into(),
        ));
    }
    conn.execute(
        "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, offline,
             created_by, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
        rusqlite::params![
            person,
            job.id,
            job.place(),
            at as i64,
            offline,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let check =
        crate::clock_check::outcome(conn, ctx, person, job.place(), offline, proof, origins)?;
    crate::clock_check::record(conn, ctx, id, &check)?;
    crate::timesheet::new_time(conn, ctx, person, job.place(), at)?;
    crate::time_fix::after_punch(conn, ctx, person, job.place(), at)?;
    event(
        conn,
        ctx,
        "time.clock_in",
        None,
        &entry(conn, id, ctx.now_ns)?,
    )?;
    Ok(id)
}

/// Tags the caller's open entry to a client or project (one tap).
pub fn tag(conn: &Connection, ctx: &Ctx, t: &Tag) -> CoreResult<()> {
    let (person, _, _) = me_required(conn, ctx)?;
    let before = open_of(conn, person, ctx.now_ns)?
        .ok_or_else(|| CoreError::Invalid("you are not clocked in".into()))?;
    let t = clean_tag(t)?;
    check_client(conn, before.job_id, &t)?;
    conn.execute(
        "UPDATE time_entry SET client_id = ?1, project = ?2, updated_by = ?3, updated_at_ns = ?4
         WHERE id = ?5",
        rusqlite::params![
            t.client_id,
            t.project,
            &ctx.actor,
            ctx.now_ns as i64,
            before.id
        ],
    )?;
    let after = entry(conn, before.id, ctx.now_ns)?;
    event(conn, ctx, "time.tag", Some(&before), &after)
}

/// Clocks the caller out, with a tag where one is required and their cash tips.
pub fn clock_out(conn: &Connection, ctx: &Ctx, c: &ClockOut) -> CoreResult<()> {
    let (person, _, jobs) = me_required(conn, ctx)?;
    let before = open_of(conn, person, ctx.now_ns)?
        .ok_or_else(|| CoreError::Invalid("you are not clocked in".into()))?;
    let t = clean_tag(&c.tag)?;
    check_client(conn, before.job_id, &t)?;
    let tag = if t.client_id.is_none() && t.project.is_none() {
        Tag {
            client_id: before.client_id,
            project: before.project.clone(),
        }
    } else {
        t
    };
    let untagged = tag.client_id.is_none() && tag.project.is_none();
    if untagged {
        // The job may have ended since clock-in; its rules still apply.
        let job = match jobs.iter().find(|j| j.id == before.job_id) {
            Some(j) => j.clone(),
            None => job_of(conn, before.job_id)?,
        };
        if tag_required(conn, &job)? {
            return Err(CoreError::Invalid(
                "tag this time to a client or project before you clock out".into(),
            ));
        }
    }
    if !(0..=MAX_TIPS_CENTS).contains(&c.cash_tips_cents) {
        return Err(CoreError::Invalid("cash tips are $0 to $10,000".into()));
    }
    let note = text(&c.note, MAX_NOTE_LEN, "a note")?;
    let (at, offline) = when(ctx, c.device_time_ns)?;
    if at <= before.started_at_ns {
        return Err(CoreError::Invalid(
            "the clock-out is before the clock-in".into(),
        ));
    }
    conn.execute(
        "UPDATE time_entry SET ended_at_ns = ?1, client_id = ?2, project = ?3,
             cash_tips_cents = ?4, note = ?5, offline = (offline OR ?6), updated_by = ?7,
             updated_at_ns = ?8
         WHERE id = ?9",
        rusqlite::params![
            at as i64,
            tag.client_id,
            tag.project,
            c.cash_tips_cents,
            note,
            offline,
            &ctx.actor,
            ctx.now_ns as i64,
            before.id
        ],
    )?;
    let after = entry(conn, before.id, ctx.now_ns)?;
    crate::time_fix::after_punch(conn, ctx, before.person_id, before.place_id, at)?;
    event(conn, ctx, "time.clock_out", Some(&before), &after)
}

fn job_of(conn: &Connection, job_id: i64) -> CoreResult<Job> {
    let (company, location, title): (i64, Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT company_id, location_id, job_title_id FROM job WHERE id = ?1",
            [job_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("job {job_id}")))?;
    Ok(Job {
        id: job_id,
        person_id: 0,
        company_id: company,
        location_id: location,
        job_title_id: title,
        job_title: None,
        title_archived: false,
        manager_id: None,
        manager_name: None,
        start_date: String::new(),
        end_date: None,
        pay_type: crate::catalogs::PayType::Hourly,
        current: false,
        remote: None,
    })
}

// ---------------------------------------------------------------- managers

struct Reach<'c> {
    conn: &'c Connection,
    grants: Vec<Grant>,
    ancestors: HashMap<i64, Vec<i64>>,
}

impl<'c> Reach<'c> {
    fn new(conn: &'c Connection, ctx: &Ctx) -> CoreResult<Self> {
        if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
            return Err(CoreError::Denied("needs a signed-in user".into()));
        }
        Ok(Reach {
            conn,
            grants: access::active_grants(conn, &ctx.actor, ctx.now_ns)?,
            ancestors: HashMap::new(),
        })
    }
    fn allows(&mut self, c: access::Cap, place: i64) -> CoreResult<bool> {
        if !self.ancestors.contains_key(&place) {
            let a = access::ancestors(self.conn, place)?;
            self.ancestors.insert(place, a);
        }
        Ok(access::grants_allow(
            &self.grants,
            c,
            &self.ancestors[&place],
        ))
    }
    fn under(&self, place: i64, at: i64) -> bool {
        self.ancestors.get(&place).is_some_and(|a| a.contains(&at))
    }
}

/// Everyone clocked in now at the places the caller reaches with `time.read`,
/// longest first; forgotten clock-outs (16 hours) are flagged.
pub fn clocked_in(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Entry>> {
    let mut reach = Reach::new(conn, ctx)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE e.ended_at_ns IS NULL ORDER BY e.started_at_ns"
    ))?;
    let all = stmt
        .query_map([], |r| row(r, ctx.now_ns))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for e in all {
        if reach.allows(cap::TIME_READ, e.place_id)? {
            out.push(e);
        }
    }
    Ok(out)
}

/// Entries at `place` and below that started between `from_ns` and `to_ns`.
pub fn place_entries(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    from_ns: u64,
    to_ns: u64,
) -> CoreResult<Vec<Entry>> {
    check_range(from_ns, to_ns)?;
    access::authorize(conn, ctx, cap::TIME_READ, place)?;
    let mut reach = Reach::new(conn, ctx)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE e.started_at_ns >= ?1 AND e.started_at_ns < ?2
         ORDER BY e.started_at_ns DESC"
    ))?;
    let all = stmt
        .query_map(rusqlite::params![from_ns as i64, to_ns as i64], |r| {
            row(r, ctx.now_ns)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for e in all {
        if reach.allows(cap::TIME_READ, e.place_id)? && reach.under(e.place_id, place) {
            out.push(e);
        }
    }
    Ok(out)
}

/// A manager fixes someone's times (a forgotten clock-out, a wrong start). Not
/// their own: that goes to their manager. The reason is kept with the entry.
pub fn fix_entry(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    started_at_ns: u64,
    ended_at_ns: Option<u64>,
    reason: &str,
) -> CoreResult<()> {
    let before = entry(conn, id, ctx.now_ns)?;
    access::authorize(conn, ctx, cap::TIME_MANAGE, before.place_id)?;
    if people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .is_some_and(|(me, _, _)| me == before.person_id)
    {
        return Err(CoreError::Denied(
            "your own time is fixed by your manager".into(),
        ));
    }
    let reason = text(&Some(reason.to_string()), MAX_NOTE_LEN, "a reason")?
        .ok_or_else(|| CoreError::Invalid("say why the time changed".into()))?;
    if crate::timesheet::locked(
        conn,
        before.person_id,
        before.place_id,
        before.started_at_ns,
    )? || crate::timesheet::locked(conn, before.person_id, before.place_id, started_at_ns)?
    {
        return Err(CoreError::Invalid(
            "that week's timesheet is submitted or approved; send it back or reopen it first"
                .into(),
        ));
    }
    if invoice_of(conn, id)?.is_some() {
        return Err(CoreError::Invalid("that time is on an invoice".into()));
    }
    if started_at_ns > ctx.now_ns || ended_at_ns.is_some_and(|e| e > ctx.now_ns) {
        return Err(CoreError::Invalid("times can't be in the future".into()));
    }
    if ended_at_ns.is_some_and(|e| e <= started_at_ns) {
        return Err(CoreError::Invalid(
            "the clock-out is before the clock-in".into(),
        ));
    }
    let overlap: Option<i64> = conn
        .query_row(
            "SELECT id FROM time_entry WHERE person_id = ?1 AND id != ?2
                 AND started_at_ns < ?4 AND (ended_at_ns IS NULL OR ended_at_ns > ?3)",
            rusqlite::params![
                before.person_id,
                id,
                started_at_ns as i64,
                ended_at_ns.unwrap_or(u64::MAX >> 1) as i64
            ],
            |r| r.get(0),
        )
        .optional()?;
    if overlap.is_some() {
        return Err(CoreError::Invalid(
            "that overlaps another entry for the same person".into(),
        ));
    }
    let note = match &before.note {
        Some(n) => format!("{n} · Fixed: {reason}"),
        None => format!("Fixed: {reason}"),
    };
    let note: String = note.chars().take(MAX_NOTE_LEN).collect();
    conn.execute(
        "UPDATE time_entry SET started_at_ns = ?1, ended_at_ns = ?2, note = ?3, updated_by = ?4,
             updated_at_ns = ?5, auto_closed = 0
         WHERE id = ?6",
        rusqlite::params![
            started_at_ns as i64,
            ended_at_ns.map(|v| v as i64),
            note,
            &ctx.actor,
            ctx.now_ns as i64,
            id
        ],
    )?;
    let after = entry(conn, id, ctx.now_ns)?;
    event(conn, ctx, "time.fix", Some(&before), &after)
}

/// A manager adds a shift the person didn't clock, from an approved fix (#459):
/// the same checks as fixing an entry (not your own, no overlap, the week not
/// locked). `end` None leaves it open, when the person is still at work.
pub(crate) fn add_missed(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    job_id: i64,
    start: u64,
    end: Option<u64>,
    reason: &str,
) -> CoreResult<i64> {
    let job = job_of(conn, job_id)?;
    let owner: i64 = conn.query_row("SELECT person_id FROM job WHERE id = ?1", [job_id], |r| {
        r.get(0)
    })?;
    if owner != person {
        return Err(CoreError::Invalid("that job isn't theirs".into()));
    }
    access::authorize(conn, ctx, cap::TIME_MANAGE, job.place())?;
    if people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.is_some_and(|(me, _, _)| me == person)
    {
        return Err(CoreError::Denied(
            "your own time is fixed by your manager".into(),
        ));
    }
    if start > ctx.now_ns || end.is_some_and(|e| e > ctx.now_ns) {
        return Err(CoreError::Invalid("times can't be in the future".into()));
    }
    if end.is_some_and(|e| e <= start) {
        return Err(CoreError::Invalid(
            "the clock-out is before the clock-in".into(),
        ));
    }
    if end.is_none() && open_of(conn, person, ctx.now_ns)?.is_some() {
        return Err(CoreError::Invalid("they are clocked in already".into()));
    }
    if crate::timesheet::locked(conn, person, job.place(), start)? {
        return Err(CoreError::Invalid(
            "that week's timesheet is submitted or approved; send it back or reopen it first"
                .into(),
        ));
    }
    let overlap: Option<i64> = conn
        .query_row(
            "SELECT id FROM time_entry WHERE person_id = ?1
                 AND started_at_ns < ?3 AND (ended_at_ns IS NULL OR ended_at_ns > ?2)",
            rusqlite::params![person, start as i64, end.unwrap_or(u64::MAX >> 1) as i64],
            |r| r.get(0),
        )
        .optional()?;
    if overlap.is_some() {
        return Err(CoreError::Invalid(
            "that overlaps another entry for the same person".into(),
        ));
    }
    let note: String = format!("Added: {reason}")
        .chars()
        .take(MAX_NOTE_LEN)
        .collect();
    conn.execute(
        "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, ended_at_ns, note,
             offline, created_by, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?7, ?8)",
        rusqlite::params![
            person,
            job.id,
            job.place(),
            start as i64,
            end.map(|v| v as i64),
            note,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    crate::timesheet::new_time(conn, ctx, person, job.place(), start)?;
    event(
        conn,
        ctx,
        "time.add_missed",
        None,
        &entry(conn, id, ctx.now_ns)?,
    )?;
    Ok(id)
}

// ---------------------------------------------------------------- tag rules

/// Where tags are required. Anyone with access may read them.
pub fn tag_rules(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<TagRule>> {
    me(conn, ctx)?;
    let mut stmt =
        conn.prepare_cached("SELECT scope, scope_id FROM time_tag_rule ORDER BY scope, scope_id")?;
    let rows = stmt.query_map([], |r| {
        let s: String = r.get(0)?;
        Ok(TagRule {
            scope: if s == "place" {
                RuleScope::Place
            } else {
                RuleScope::JobTitle
            },
            scope_id: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Requires (or stops requiring) a tag at a place or for a job title. Owner and
/// admins: `org.manage` at the place, or at the organization for titles.
pub fn set_tag_rule(
    conn: &Connection,
    ctx: &Ctx,
    rule: &TagRule,
    required: bool,
) -> CoreResult<()> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    let node = match rule.scope {
        RuleScope::Place => {
            let n = org::get(conn, rule.scope_id)?;
            if n.kind == org::NodeKind::Organization {
                return Err(CoreError::Invalid("pick a company or location".into()));
            }
            n.id
        }
        RuleScope::JobTitle => {
            let found: Option<i64> = conn
                .query_row(
                    "SELECT id FROM job_title WHERE id = ?1",
                    [rule.scope_id],
                    |r| r.get(0),
                )
                .optional()?;
            found.ok_or_else(|| CoreError::NotFound(format!("job title {}", rule.scope_id)))?;
            root
        }
    };
    access::authorize(conn, ctx, cap::ORG_MANAGE, node)?;
    let changed = if required {
        conn.execute(
            "INSERT OR IGNORE INTO time_tag_rule (scope, scope_id, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                rule.scope.key(),
                rule.scope_id,
                &ctx.actor,
                ctx.now_ns as i64
            ],
        )?
    } else {
        conn.execute(
            "DELETE FROM time_tag_rule WHERE scope = ?1 AND scope_id = ?2",
            rusqlite::params![rule.scope.key(), rule.scope_id],
        )?
    };
    if changed > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok(if required {
                "time.tag_rule.add"
            } else {
                "time.tag_rule.remove"
            })
            .node(node)
            .record(&format!(
                "time_tag_rule:{}:{}",
                rule.scope.key(),
                rule.scope_id
            )),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::PayType;
    use crate::fixture::{give, sample, Sample, ADMIN, HR, MANAGER, OWNER, STAFF};
    use crate::people::{JobInput, PersonInput};

    const ANN: &str = "aaaaa-aaaaa";
    const BAO: &str = "bbbbb-bbbbb";
    const HOUR: u64 = NS_PER_HOUR;
    /// 2026-12-11, so jobs that started in 2026 are under way.
    const NOW: u64 = 1_797_000_000_000_000_000;

    const FROM: u64 = NOW - 48 * HOUR;

    fn ctx(actor: &str) -> Ctx {
        at(actor, NOW)
    }

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    /// Ann works at Location 1 and Location 2; Bao at Location 1.
    fn setup() -> (Sample, i64, i64) {
        let s = sample();
        for p in [ANN, BAO] {
            give(
                &s.conn,
                MANAGER,
                p,
                Role::Staff,
                s.location_1,
                Mode::Operate,
            );
        }
        let add = |name: &str, principal: &str, loc: i64| {
            people::save_person(
                &s.conn,
                &ctx(HR),
                &PersonInput {
                    id: None,
                    display_name: name.into(),
                    work_email: None,
                    work_phone: None,
                    principal: Some(principal.into()),
                    personal: None,
                },
                Some(&JobInput {
                    id: None,
                    person_id: 0,
                    company_id: s.company_a,
                    location_id: Some(loc),
                    job_title_id: None,
                    manager_id: None,
                    start_date: "2026-01-05".into(),
                    end_date: None,
                    pay_type: PayType::Hourly,
                    remote: None,
                }),
            )
            .unwrap()
        };
        let ann = add("Ann", ANN, s.location_1);
        let bao = add("Bao", BAO, s.location_1);
        let j2 = people::save_job(
            &s.conn,
            &ctx(HR),
            &JobInput {
                id: None,
                person_id: ann,
                company_id: s.company_a,
                location_id: Some(s.location_2),
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: None,
            },
        )
        .unwrap();
        let _ = bao;
        (s, ann, j2)
    }

    fn first_job(s: &Sample, who: &str) -> i64 {
        my_time(&s.conn, &ctx(who), FROM, NOW + HOUR)
            .unwrap()
            .places[0]
            .job_id
    }

    #[test]
    fn clock_in_twice_is_refused_and_clock_out_closes_it() {
        let (s, _, _) = setup();
        let j = first_job(&s, ANN);
        clock_in(&s.conn, &ctx(ANN), j, None).unwrap();
        assert!(matches!(
            clock_in(&s.conn, &ctx(ANN), j, None),
            Err(CoreError::Invalid(_))
        ));
        clock_out(
            &s.conn,
            &at(ANN, NOW + 8 * HOUR),
            &ClockOut {
                cash_tips_cents: 4_500,
                ..ClockOut::default()
            },
        )
        .unwrap();
        let mine = my_time(&s.conn, &at(ANN, NOW + 8 * HOUR), FROM, NOW + 9 * HOUR).unwrap();
        assert!(mine.open.is_none());
        assert_eq!(mine.recent.len(), 1);
        assert_eq!(mine.recent[0].ended_at_ns, Some(NOW + 8 * HOUR));
        assert_eq!(mine.recent[0].cash_tips_cents, 4_500);
        // Someone else's job, or no directory record.
        let bao_job = first_job(&s, BAO);
        assert!(matches!(
            clock_in(&s.conn, &at(ANN, NOW + 9 * HOUR), bao_job, None),
            Err(CoreError::Denied(_))
        ));
        assert!(clock_in(&s.conn, &ctx(STAFF), j, None).is_err());
        assert!(
            !my_time(&s.conn, &ctx(STAFF), FROM, NOW + HOUR)
                .unwrap()
                .in_directory
        );
    }

    #[test]
    fn a_place_or_title_can_require_a_tag_at_clock_out() {
        let (s, _, _) = setup();
        let j = first_job(&s, ANN);
        set_tag_rule(
            &s.conn,
            &ctx(ADMIN),
            &TagRule {
                scope: RuleScope::Place,
                scope_id: s.location_1,
            },
            true,
        )
        .unwrap();
        assert!(set_tag_rule(
            &s.conn,
            &ctx(MANAGER),
            &TagRule {
                scope: RuleScope::Place,
                scope_id: s.location_1,
            },
            true,
        )
        .is_err());
        let mine = my_time(&s.conn, &ctx(ANN), FROM, NOW + HOUR).unwrap();
        let p1 = mine
            .places
            .iter()
            .find(|p| p.place_id == s.location_1)
            .unwrap();
        assert!(p1.tag_required);
        clock_in(&s.conn, &ctx(ANN), p1.job_id, None).unwrap();
        let later = at(ANN, NOW + HOUR);
        assert!(matches!(
            clock_out(&s.conn, &later, &ClockOut::default()),
            Err(CoreError::Invalid(m)) if m.contains("tag")
        ));
        // One tap while clocked in satisfies it.
        tag(
            &s.conn,
            &later,
            &Tag {
                client_id: None,
                project: Some("Wedding party".into()),
            },
        )
        .unwrap();
        clock_out(&s.conn, &later, &ClockOut::default()).unwrap();
        let _ = j;
    }

    #[test]
    fn forgotten_clock_outs_show_to_the_manager_after_16_hours() {
        let (s, _, j2) = setup();
        let j1 = first_job(&s, BAO);
        clock_in(&s.conn, &ctx(BAO), j1, None).unwrap();
        clock_in(&s.conn, &ctx(ANN), j2, None).unwrap();
        // The location 1 manager sees Bao only (Ann is at Location 2).
        let now = clocked_in(&s.conn, &at(MANAGER, NOW + 15 * HOUR)).unwrap();
        assert_eq!(now.len(), 1);
        assert!(!now[0].forgotten);
        let late = clocked_in(&s.conn, &at(MANAGER, NOW + 16 * HOUR)).unwrap();
        assert!(late[0].forgotten);
        // HR sees the whole company; staff see nobody else.
        assert_eq!(clocked_in(&s.conn, &ctx(HR)).unwrap().len(), 2);
        assert!(clocked_in(&s.conn, &ctx(STAFF)).unwrap().is_empty());

        // The manager fixes the clock-out with a reason; it is audited.
        let id = late[0].id;
        assert!(fix_entry(
            &s.conn,
            &at(MANAGER, NOW + 16 * HOUR),
            id,
            NOW,
            Some(NOW + 8 * HOUR),
            ""
        )
        .is_err());
        fix_entry(
            &s.conn,
            &at(MANAGER, NOW + 16 * HOUR),
            id,
            NOW,
            Some(NOW + 8 * HOUR),
            "Forgot to clock out",
        )
        .unwrap();
        let e = entry(&s.conn, id, NOW + 16 * HOUR).unwrap();
        assert_eq!(e.ended_at_ns, Some(NOW + 8 * HOUR));
        assert_eq!(e.note.as_deref(), Some("Fixed: Forgot to clock out"));
        // Not at a place they don't manage.
        let ann_open = clocked_in(&s.conn, &at(HR, NOW + 16 * HOUR))
            .unwrap()
            .into_iter()
            .find(|e| e.place_id == s.location_2)
            .unwrap();
        assert!(matches!(
            fix_entry(
                &s.conn,
                &at(MANAGER, NOW + 16 * HOUR),
                ann_open.id,
                NOW,
                Some(NOW + HOUR),
                "x"
            ),
            Err(CoreError::Denied(_))
        ));
        // Lists by place.
        let list = place_entries(
            &s.conn,
            &at(MANAGER, NOW + 16 * HOUR),
            s.location_1,
            FROM,
            NOW + 17 * HOUR,
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert!(place_entries(&s.conn, &ctx(MANAGER), s.location_2, FROM, NOW + HOUR).is_err());
        let _ = OWNER;
    }

    #[test]
    fn offline_times_are_kept_flagged_and_bounded() {
        let (s, _, _) = setup();
        let j = first_job(&s, ANN);
        let now = NOW + 30 * HOUR;
        clock_in(&s.conn, &at(ANN, now), j, Some(now - 3 * HOUR)).unwrap();
        let open = my_time(&s.conn, &at(ANN, now), FROM, now + HOUR)
            .unwrap()
            .open
            .unwrap();
        assert!(open.offline);
        assert_eq!(open.started_at_ns, now - 3 * HOUR);
        // A small clock skew is not offline.
        clock_out(
            &s.conn,
            &at(ANN, now),
            &ClockOut {
                device_time_ns: Some(now - 60_000_000_000),
                ..ClockOut::default()
            },
        )
        .unwrap();
        // Too old, or before the last clock-out.
        assert!(clock_in(&s.conn, &at(ANN, now + 30 * HOUR), j, Some(now)).is_err());
        assert!(clock_in(&s.conn, &at(ANN, now + HOUR), j, Some(now - 2 * HOUR)).is_err());
    }

    #[test]
    fn clock_ins_are_rate_limited_and_tips_checked() {
        let (s, _, _) = setup();
        let j = first_job(&s, ANN);
        let mut t = NOW;
        for _ in 0..MAX_CLOCK_INS_PER_HOUR {
            clock_in(&s.conn, &at(ANN, t), j, None).unwrap();
            clock_out(&s.conn, &at(ANN, t + 1_000), &ClockOut::default()).unwrap();
            t += 2_000;
        }
        assert!(matches!(
            clock_in(&s.conn, &at(ANN, t), j, None),
            Err(CoreError::Invalid(m)) if m.contains("too many")
        ));
        clock_in(&s.conn, &at(ANN, t + HOUR), j, None).unwrap();
        assert!(clock_out(
            &s.conn,
            &at(ANN, t + 2 * HOUR),
            &ClockOut {
                cash_tips_cents: -1,
                ..ClockOut::default()
            }
        )
        .is_err());
    }
}
