//! Shift requests and open shifts (#595, mockup boards 97, 99 and 100, decision
//! 0077).
//!
//! - **Open shifts:** someone with `time.manage` at a place posts a shift nobody
//!   has yet; people who work there see it and can ask for it.
//! - **Ask:** a person asks for a shift at one of their places, any day and time
//!   or an open shift. Each approver at the place gets a task.
//! - **Decide:** someone with `time.manage` at the place (never the person)
//!   approves it, which puts a published shift on the schedule, or sends it back
//!   with a note. Approving an open shift closes the other requests for it.
//! - **Remind:** the person can remind the approvers once every 12 hours. The
//!   hourly run reminds them after 24 hours, tells the owner after 2 business
//!   days, and lets a request expire 24 hours before its shift.
//!
//! Hours only: nothing here reads pay.

use crate::access::{self, cap};
use crate::schedule::{self, ShiftInput};
use crate::{audit, localtime, owners, people, push, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const NS_PER_MIN: u64 = 60 * 1_000_000_000;
const NS_PER_HOUR: u64 = 60 * NS_PER_MIN;
const NS_PER_DAY: u64 = 24 * NS_PER_HOUR;
/// A request closes this long before its shift starts.
pub const CLOSE_BEFORE_NS: u64 = 24 * NS_PER_HOUR;
/// The person can remind the approvers this often.
pub const REMIND_EVERY_NS: u64 = 12 * NS_PER_HOUR;
/// The hourly run reminds the approvers after this long.
pub const AUTO_REMIND_NS: u64 = 24 * NS_PER_HOUR;
/// The owner is told after this many business days.
pub const OWNER_AFTER_BUSINESS_DAYS: i64 = 2;
/// Requests one person can have waiting.
pub const MAX_PENDING: i64 = 10;
/// Open shifts one place can have ahead.
const MAX_OPEN_AHEAD: i64 = 500;
/// How far ahead a request or open shift may be.
const MAX_AHEAD_NS: u64 = 120 * NS_PER_DAY;
const MAX_NOTE: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Approved,
    SentBack,
    Cancelled,
    Expired,
    /// Someone else got the open shift.
    Filled,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::SentBack => "sent_back",
            Status::Cancelled => "cancelled",
            Status::Expired => "expired",
            Status::Filled => "filled",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "approved" => Status::Approved,
            "sent_back" => Status::SentBack,
            "cancelled" => Status::Cancelled,
            "expired" => Status::Expired,
            "filled" => Status::Filled,
            _ => Status::Pending,
        }
    }
}

/// A shift as asked for or posted: the place's local day and minutes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotInput {
    pub place_id: i64,
    pub day: String,
    pub start_min: u32,
    pub end_min: u32,
    pub note: Option<String>,
}

/// What a person asks for: an open shift, or a slot of their own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AskInput {
    Open {
        open_shift_id: i64,
        note: Option<String>,
    },
    Slot(SlotInput),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenShift {
    pub id: i64,
    pub place_id: i64,
    pub place_name: String,
    pub day: String,
    pub start_min: u32,
    pub end_min: u32,
    pub start_ns: u64,
    pub end_ns: u64,
    pub note: Option<String>,
    /// People waiting for it.
    pub asked: u32,
    /// The caller has a request waiting for it.
    pub asked_by_me: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub place_id: i64,
    pub place_name: String,
    pub open_shift_id: Option<i64>,
    pub day: String,
    pub start_min: u32,
    pub end_min: u32,
    pub start_ns: u64,
    pub end_ns: u64,
    pub note: Option<String>,
    pub status: Status,
    pub answer: Option<String>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
    pub reminded_at_ns: Option<u64>,
    /// When the person can remind again (`None`: now, or not waiting).
    pub remind_from_ns: Option<u64>,
    /// Names of the people it waits on (pending only).
    pub waiting_on: Vec<String>,
    /// The person's scheduled minutes that week (Monday first, all places),
    /// without this request.
    pub week_min: u32,
    /// Another shift of theirs overlaps it.
    pub clash: bool,
    /// Outside when they said they can work (approvers, #597); a warning only.
    pub outside_availability: bool,
}

// ---------------------------------------------------------------- helpers

fn note_text(n: Option<&str>) -> Option<String> {
    n.map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().take(MAX_NOTE).collect())
}

/// The instants of a local slot at a place, checked.
fn instants(
    conn: &Connection,
    place: i64,
    day: &str,
    start: u32,
    end: u32,
) -> CoreResult<(u64, u64)> {
    if start > 1439 || end > 1439 {
        return Err(CoreError::Invalid("a time is 00:00 to 23:59".into()));
    }
    let length = if end > start {
        end - start
    } else {
        end + 1440 - start
    };
    if length > schedule::MAX_SHIFT_MIN {
        return Err(CoreError::Invalid("a shift is at most 16 hours".into()));
    }
    schedule::monday(day)?;
    let tz = schedule::zone(conn, place)?;
    let s = localtime::local_ns(day, start, &tz)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    let e = localtime::local_ns(day, start + length, &tz)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    Ok((s, e))
}

pub(crate) fn hm(min: u32) -> String {
    let h = (min / 60) % 24;
    let m = min % 60;
    let h12 = if h.is_multiple_of(12) { 12 } else { h % 12 };
    format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" })
}

fn slot_text(day: &str, start: u32, end: u32) -> String {
    format!("{day}, {} to {}", hm(start), hm(end))
}

fn clash(conn: &Connection, person: i64, start: u64, end: u64) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM shift WHERE person_id = ?1 AND start_ns < ?3 AND end_ns > ?2)",
        rusqlite::params![person, start as i64, end as i64],
        |r| r.get(0),
    )?)
}

/// The person's scheduled minutes in the week (Monday first) holding `day`.
fn week_minutes(conn: &Connection, person: i64, day: &str) -> CoreResult<u32> {
    let week = schedule::monday(day)?;
    let end = localtime::add_days(&week, 6).unwrap_or_default();
    let ns: i64 = conn.query_row(
        "SELECT coalesce(sum(end_ns - start_ns), 0) FROM shift
         WHERE person_id = ?1 AND day >= ?2 AND day <= ?3",
        rusqlite::params![person, week, end],
        |r| r.get(0),
    )?;
    Ok((ns as u64 / NS_PER_MIN) as u32)
}

/// Display names of the people it waits on; someone without a team record shows
/// as "the owner" or "a manager".
pub(crate) fn names_of(
    conn: &Connection,
    now_ns: u64,
    principals: &[String],
) -> CoreResult<Vec<String>> {
    let owners = owners::owner_principals(conn, now_ns)?;
    let mut out = Vec::new();
    for p in principals {
        let n: Option<String> = conn
            .query_row(
                "SELECT display_name FROM person WHERE principal = ?1",
                [p],
                |r| r.get(0),
            )
            .optional()?;
        let n = n.unwrap_or_else(|| {
            if owners.contains(p) {
                "the owner".into()
            } else {
                "a manager".into()
            }
        });
        if !out.contains(&n) {
            out.push(n);
        }
    }
    Ok(out)
}

/// People who can decide a request at the place, other than its person.
fn approvers(conn: &Connection, ctx: &Ctx, place: i64, person: i64) -> CoreResult<Vec<String>> {
    let theirs = schedule::principal_of(conn, person)?;
    Ok(crate::time_fix::managers(conn, ctx, place)?
        .into_iter()
        .filter(|p| Some(p) != theirs.as_ref())
        .collect())
}

const SELECT: &str = "SELECT r.id, r.person_id, p.display_name, r.place_id, n.name,
        r.open_shift_id, r.day, r.start_min, r.end_min, r.start_ns, r.end_ns, r.note, r.status,
        r.answer, r.created_at_ns, r.decided_at_ns, r.reminded_at_ns
     FROM shift_request r JOIN person p ON p.id = r.person_id JOIN node n ON n.id = r.place_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Request> {
    let ns = |i: usize| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(i)?.map(|v| v as u64))
    };
    Ok(Request {
        id: r.get(0)?,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        place_id: r.get(3)?,
        place_name: r.get(4)?,
        open_shift_id: r.get(5)?,
        day: r.get(6)?,
        start_min: r.get(7)?,
        end_min: r.get(8)?,
        start_ns: r.get::<_, i64>(9)? as u64,
        end_ns: r.get::<_, i64>(10)? as u64,
        note: r.get(11)?,
        status: Status::from_key(&r.get::<_, String>(12)?),
        answer: r.get(13)?,
        created_at_ns: r.get::<_, i64>(14)? as u64,
        decided_at_ns: ns(15)?,
        reminded_at_ns: ns(16)?,
        remind_from_ns: None,
        waiting_on: Vec::new(),
        week_min: 0,
        clash: false,
        outside_availability: false,
    })
}

fn get(conn: &Connection, id: i64) -> CoreResult<Request> {
    conn.query_row(&format!("{SELECT} WHERE r.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("shift request {id}")))
}

fn record(id: i64) -> String {
    format!("shift_request:{id}")
}

/// The approvers' tasks carry their own record so Needs you opens the
/// Schedule's Requests panel, where they answer, not the person's Shifts tab.
fn review_record(id: i64) -> String {
    format!("shift_review:{id}")
}

/// Takes a request's tasks off everyone's list: the approvers' and the person's.
fn finish_tasks(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    tasks::finish_record(conn, ctx, &record(id))?;
    tasks::finish_record(conn, ctx, &review_record(id))?;
    Ok(())
}

fn event(conn: &Connection, ctx: &Ctx, action: &str, place: i64, rec: &str) -> CoreResult<()> {
    audit::record(conn, ctx, &audit::Event::ok(action).node(place).record(rec)).map(|_| ())
}

/// Tells the approvers about a request: a task each, and their phones.
fn tell_approvers(conn: &Connection, ctx: &Ctx, r: &Request, title: &str) -> CoreResult<u32> {
    let mut n = 0;
    for who in approvers(conn, ctx, r.place_id, r.person_id)? {
        tasks::assign(
            conn,
            ctx,
            &who,
            title,
            &review_record(r.id),
            Some(r.place_id),
            None,
        )?;
        push::notify(
            conn,
            ctx.now_ns,
            &who,
            title,
            "Open Business OS to answer.",
            "/time?tab=schedule",
        )?;
        n += 1;
    }
    Ok(n)
}

fn tell_person(conn: &Connection, ctx: &Ctx, r: &Request, title: &str) -> CoreResult<()> {
    if let Some(who) = schedule::principal_of(conn, r.person_id)? {
        tasks::assign(
            conn,
            ctx,
            &who,
            title,
            &record(r.id),
            Some(r.place_id),
            None,
        )?;
        push::notify(
            conn,
            ctx.now_ns,
            &who,
            title,
            "Open Business OS to see your shifts.",
            "/time?tab=shifts",
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------- open shifts

const OPEN_SELECT: &str = "SELECT o.id, o.place_id, n.name, o.day, o.start_min, o.end_min,
        o.start_ns, o.end_ns, o.note,
        (SELECT count(*) FROM shift_request r WHERE r.open_shift_id = o.id AND r.status = 'pending')
     FROM open_shift o JOIN node n ON n.id = o.place_id";

fn open_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<OpenShift> {
    Ok(OpenShift {
        id: r.get(0)?,
        place_id: r.get(1)?,
        place_name: r.get(2)?,
        day: r.get(3)?,
        start_min: r.get(4)?,
        end_min: r.get(5)?,
        start_ns: r.get::<_, i64>(6)? as u64,
        end_ns: r.get::<_, i64>(7)? as u64,
        note: r.get(8)?,
        asked: r.get(9)?,
        asked_by_me: false,
    })
}

/// Posts an open shift at a place (`time.manage` there). Returns its id.
pub fn post_open(conn: &Connection, ctx: &Ctx, input: &SlotInput) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, input.place_id)?;
    let day = input.day.trim();
    let (start, end) = instants(conn, input.place_id, day, input.start_min, input.end_min)?;
    if start <= ctx.now_ns {
        return Err(CoreError::Invalid("an open shift is in the future".into()));
    }
    if start > ctx.now_ns + MAX_AHEAD_NS {
        return Err(CoreError::Invalid(
            "an open shift is at most 120 days ahead".into(),
        ));
    }
    let ahead: i64 = conn.query_row(
        "SELECT count(*) FROM open_shift WHERE place_id = ?1 AND removed = 0 AND start_ns > ?2",
        rusqlite::params![input.place_id, ctx.now_ns as i64],
        |r| r.get(0),
    )?;
    if ahead >= MAX_OPEN_AHEAD {
        return Err(CoreError::Invalid(
            "this place has as many open shifts as it can".into(),
        ));
    }
    conn.execute(
        "INSERT INTO open_shift (place_id, day, start_min, end_min, start_ns, end_ns, note,
             created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            input.place_id,
            day,
            input.start_min,
            input.end_min,
            start as i64,
            end as i64,
            note_text(input.note.as_deref()),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    // People who asked for alerts and can work then hear about it (#597).
    let place_name: String = conn.query_row(
        "SELECT name FROM node WHERE id = ?1",
        [input.place_id],
        |r| r.get(0),
    )?;
    crate::availability::alert_open(
        conn,
        ctx,
        input.place_id,
        &place_name,
        day,
        input.start_min,
        input.end_min,
    )?;
    event(
        conn,
        ctx,
        "schedule.open_shift_post",
        input.place_id,
        &format!("open_shift:{id}"),
    )?;
    Ok(id)
}

/// Takes an open shift down; waiting requests for it are closed and the people
/// told.
pub fn remove_open(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let o = conn
        .query_row(
            &format!("{OPEN_SELECT} WHERE o.id = ?1 AND o.removed = 0"),
            [id],
            open_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("open shift {id}")))?;
    access::authorize(conn, ctx, cap::TIME_MANAGE, o.place_id)?;
    withdraw_open(conn, ctx, id, "The open shift was taken down")?;
    // A give-away it came from closes; the shift stays with its person (#596).
    crate::shift_swaps::open_removed(conn, ctx, id)?;
    event(
        conn,
        ctx,
        "schedule.open_shift_remove",
        o.place_id,
        &format!("open_shift:{id}"),
    )
}

/// Takes an open shift down without a permission check (callers check) and
/// closes the requests waiting for it.
pub(crate) fn withdraw_open(conn: &Connection, ctx: &Ctx, id: i64, why: &str) -> CoreResult<()> {
    conn.execute("UPDATE open_shift SET removed = 1 WHERE id = ?1", [id])?;
    close_others(conn, ctx, id, None, why)
}

/// Open shifts ahead at a place, for its planners (`time.manage`).
pub fn open_at(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<Vec<OpenShift>> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{OPEN_SELECT} WHERE o.place_id = ?1 AND o.removed = 0 AND o.filled_shift_id IS NULL
           AND o.end_ns > ?2 ORDER BY o.start_ns LIMIT 200"
    ))?;
    let out = stmt
        .query_map(rusqlite::params![place, ctx.now_ns as i64], open_row)?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// Open shifts the caller could ask for: at their current places, not yet
/// closed for requests.
pub fn open_for_me(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<OpenShift>> {
    let Some((person, _, jobs)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Vec::new());
    };
    let mut places: Vec<i64> = jobs.iter().map(|j| j.place()).collect();
    places.sort_unstable();
    places.dedup();
    let mut out = Vec::new();
    let mut stmt = conn.prepare_cached(&format!(
        "{OPEN_SELECT} WHERE o.place_id = ?1 AND o.removed = 0 AND o.filled_shift_id IS NULL
           AND o.start_ns > ?2 ORDER BY o.start_ns LIMIT 50"
    ))?;
    for place in places {
        let rules = crate::schedule_plan::rules_of(conn, place)?;
        if !rules.open_requests {
            continue;
        }
        let close = ctx.now_ns.saturating_add(rules.close_before_ns()) as i64;
        for o in stmt.query_map(rusqlite::params![place, close], open_row)? {
            let mut o = o?;
            o.asked_by_me = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM shift_request WHERE open_shift_id = ?1
                     AND person_id = ?2 AND status = 'pending')",
                rusqlite::params![o.id, person],
                |r| r.get(0),
            )?;
            out.push(o);
        }
    }
    out.sort_by_key(|o| o.start_ns);
    Ok(out)
}

// ---------------------------------------------------------------- asking

/// The caller asks for a shift. Returns the request id.
pub fn ask(conn: &Connection, ctx: &Ctx, input: &AskInput) -> CoreResult<i64> {
    let (person, name, _) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .ok_or_else(|| CoreError::Denied("you are not on the team list yet".into()))?;
    let (place, open, day, start_min, end_min, note) = match input {
        AskInput::Open {
            open_shift_id,
            note,
        } => {
            let o = conn
                .query_row(
                    &format!(
                        "{OPEN_SELECT} WHERE o.id = ?1 AND o.removed = 0
                           AND o.filled_shift_id IS NULL"
                    ),
                    [open_shift_id],
                    open_row,
                )
                .optional()?
                .ok_or_else(|| CoreError::NotFound("that open shift is gone".into()))?;
            (
                o.place_id,
                Some(o.id),
                o.day,
                o.start_min,
                o.end_min,
                note.clone(),
            )
        }
        AskInput::Slot(s) => (
            s.place_id,
            None,
            s.day.trim().to_string(),
            s.start_min,
            s.end_min,
            s.note.clone(),
        ),
    };
    let (start, end) = instants(conn, place, &day, start_min, end_min)?;
    if !schedule::people_at(conn, place, &day)?
        .iter()
        .any(|(id, _)| *id == person)
    {
        return Err(CoreError::Denied(
            "you can ask only at a place where you work".into(),
        ));
    }
    let rules = crate::schedule_plan::rules_of(conn, place)?;
    if open.is_some() && !rules.open_requests {
        return Err(CoreError::Denied(
            "this place doesn't take requests for open shifts; ask your manager".into(),
        ));
    }
    if open.is_none() && !rules.any_requests {
        return Err(CoreError::Denied(
            "at this place you can ask only for open shifts".into(),
        ));
    }
    if start < ctx.now_ns.saturating_add(rules.close_before_ns()) {
        return Err(CoreError::Invalid(format!(
            "requests close {} hours before the shift; ask your manager directly",
            rules.close_hours
        )));
    }
    if start > ctx.now_ns + MAX_AHEAD_NS {
        return Err(CoreError::Invalid(
            "you can ask up to 120 days ahead".into(),
        ));
    }
    if clash(conn, person, start, end)? {
        return Err(CoreError::Invalid(
            "you already have a shift at that time".into(),
        ));
    }
    let (pending, same): (i64, i64) = conn.query_row(
        "SELECT count(*), coalesce(sum(start_ns < ?3 AND end_ns > ?2), 0) FROM shift_request
         WHERE person_id = ?1 AND status = 'pending'",
        rusqlite::params![person, start as i64, end as i64],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if same > 0 {
        return Err(CoreError::Invalid("you already asked for that time".into()));
    }
    if pending >= MAX_PENDING {
        return Err(CoreError::Invalid(
            "you have 10 requests waiting; wait for an answer first".into(),
        ));
    }
    conn.execute(
        "INSERT INTO shift_request (person_id, place_id, open_shift_id, day, start_min, end_min,
             start_ns, end_ns, note, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![
            person,
            place,
            open,
            day,
            start_min,
            end_min,
            start as i64,
            end as i64,
            note_text(note.as_deref()),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    event(conn, ctx, "schedule.shift_request", place, &record(id))?;
    let r = get(conn, id)?;
    let what = if open.is_some() {
        "the open shift"
    } else {
        "a shift"
    };
    tell_approvers(
        conn,
        ctx,
        &r,
        &format!(
            "{name} asks for {what} on {}",
            slot_text(&day, start_min, end_min)
        ),
    )?;
    Ok(id)
}

/// Fills in who a waiting request waits on and when the person can remind.
fn with_waiting(conn: &Connection, ctx: &Ctx, mut r: Request) -> CoreResult<Request> {
    if r.status == Status::Pending {
        r.waiting_on = names_of(
            conn,
            ctx.now_ns,
            &approvers(conn, ctx, r.place_id, r.person_id)?,
        )?;
        r.remind_from_ns = r
            .reminded_at_ns
            .map(|t| t + REMIND_EVERY_NS)
            .filter(|t| *t > ctx.now_ns);
    }
    Ok(r)
}

/// The caller's requests: waiting ones, and the rest from the last 30 days.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Request>> {
    let Some((person, _, _)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE r.person_id = ?1 AND (r.status = 'pending' OR r.created_at_ns >= ?2)
         ORDER BY r.status != 'pending', r.start_ns LIMIT 50"
    ))?;
    let rows: Vec<Request> = stmt
        .query_map(
            rusqlite::params![person, ctx.now_ns.saturating_sub(30 * NS_PER_DAY) as i64],
            row,
        )?
        .collect::<Result<_, _>>()?;
    rows.into_iter()
        .map(|r| with_waiting(conn, ctx, r))
        .collect()
}

/// Requests waiting on the caller: at places where they manage time, never
/// their own. With the person's week so far and any clash.
pub fn to_approve(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Request>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let me = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(p, _, _)| p);
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE r.status = 'pending' ORDER BY r.created_at_ns LIMIT 200"
    ))?;
    let all: Vec<Request> = stmt.query_map([], row)?.collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for mut r in all {
        if Some(r.person_id) == me
            || !access::grants_allow(
                &grants,
                cap::TIME_MANAGE,
                &access::ancestors(conn, r.place_id)?,
            )
        {
            continue;
        }
        r.week_min = week_minutes(conn, r.person_id, &r.day)?;
        r.clash = clash(conn, r.person_id, r.start_ns, r.end_ns)?;
        r.outside_availability =
            crate::availability::fits(conn, r.person_id, &r.day, r.start_min, r.end_min)?
                == Some(false);
        out.push(r);
    }
    Ok(out)
}

/// Closes the other waiting requests for an open shift.
fn close_others(
    conn: &Connection,
    ctx: &Ctx,
    open: i64,
    except: Option<i64>,
    why: &str,
) -> CoreResult<()> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE r.open_shift_id = ?1 AND r.status = 'pending' AND r.id != ?2"
    ))?;
    let others: Vec<Request> = stmt
        .query_map(rusqlite::params![open, except.unwrap_or(0)], row)?
        .collect::<Result<_, _>>()?;
    for o in others {
        conn.execute(
            "UPDATE shift_request SET status = 'filled', answer = ?2, decided_by = ?3,
                 decided_at_ns = ?4 WHERE id = ?1",
            rusqlite::params![o.id, why, &ctx.actor, ctx.now_ns as i64],
        )?;
        finish_tasks(conn, ctx, o.id)?;
        tell_person(
            conn,
            ctx,
            &o,
            &format!("{why}: {}", slot_text(&o.day, o.start_min, o.end_min)),
        )?;
        event(
            conn,
            ctx,
            "schedule.shift_request_filled",
            o.place_id,
            &record(o.id),
        )?;
    }
    Ok(())
}

/// Approves a request (a published shift is added and the person told) or
/// sends it back with a note.
pub fn decide(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    approve: bool,
    note: Option<&str>,
) -> CoreResult<()> {
    let r = get(conn, id)?;
    access::authorize(conn, ctx, cap::TIME_MANAGE, r.place_id)?;
    if people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .is_some_and(|(me, _, _)| me == r.person_id)
    {
        return Err(CoreError::Denied(
            "your own requests go to another manager".into(),
        ));
    }
    if r.status != Status::Pending {
        return Err(CoreError::Invalid(
            "that request was already answered".into(),
        ));
    }
    let note = note_text(note);
    if !approve && note.is_none() {
        return Err(CoreError::Invalid("say why you're sending it back".into()));
    }
    let mut shift_id = None;
    if approve {
        let sid = schedule::save(
            conn,
            ctx,
            &ShiftInput {
                id: None,
                place_id: r.place_id,
                person_id: r.person_id,
                day: r.day.clone(),
                start_min: r.start_min,
                end_min: r.end_min,
            },
        )?;
        conn.execute("UPDATE shift SET published = 1 WHERE id = ?1", [sid])?;
        shift_id = Some(sid);
        if let Some(open) = r.open_shift_id {
            conn.execute(
                "UPDATE open_shift SET filled_shift_id = ?2 WHERE id = ?1",
                rusqlite::params![open, sid],
            )?;
            close_others(conn, ctx, open, Some(id), "Someone else got the open shift")?;
            // A give-away posted it: the giver no longer has the shift (#596).
            crate::shift_swaps::open_filled(conn, ctx, open, r.person_id)?;
        }
    }
    let status = if approve {
        Status::Approved
    } else {
        Status::SentBack
    };
    conn.execute(
        "UPDATE shift_request SET status = ?2, answer = ?3, shift_id = ?4, decided_by = ?5,
             decided_at_ns = ?6 WHERE id = ?1",
        rusqlite::params![
            id,
            status.key(),
            note,
            shift_id,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    event(
        conn,
        ctx,
        if approve {
            "schedule.shift_request_approve"
        } else {
            "schedule.shift_request_send_back"
        },
        r.place_id,
        &record(id),
    )?;
    finish_tasks(conn, ctx, id)?;
    let slot = slot_text(&r.day, r.start_min, r.end_min);
    let title = if approve {
        format!("You got the shift on {slot}")
    } else {
        format!(
            "Your shift request for {slot} was sent back: {}",
            note.unwrap_or_default()
        )
    };
    tell_person(conn, ctx, &r, &title)
}

/// The person takes back a request that is still waiting.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let r = own_pending(conn, ctx, id)?;
    conn.execute(
        "UPDATE shift_request SET status = 'cancelled', decided_by = ?2, decided_at_ns = ?3
         WHERE id = ?1",
        rusqlite::params![id, &ctx.actor, ctx.now_ns as i64],
    )?;
    finish_tasks(conn, ctx, id)?;
    event(
        conn,
        ctx,
        "schedule.shift_request_cancel",
        r.place_id,
        &record(id),
    )
}

fn own_pending(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Request> {
    let r = get(conn, id)?;
    let me = crate::time::caller_person(conn, ctx)?;
    if r.person_id != me {
        return Err(CoreError::NotFound(format!("shift request {id}")));
    }
    if r.status != Status::Pending {
        return Err(CoreError::Invalid(
            "that request was already answered".into(),
        ));
    }
    Ok(r)
}

/// The person reminds the approvers, at most once every 12 hours. Returns how
/// many people were reminded.
pub fn remind(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<u32> {
    let r = own_pending(conn, ctx, id)?;
    if let Some(t) = r.reminded_at_ns {
        if ctx.now_ns < t + REMIND_EVERY_NS {
            let tz = schedule::zone(conn, r.place_id)?;
            return Err(CoreError::Invalid(format!(
                "you can remind again at {}",
                localtime::local_time_hm(t + REMIND_EVERY_NS, &tz)
            )));
        }
    }
    conn.execute(
        "UPDATE shift_request SET reminded_at_ns = ?2 WHERE id = ?1",
        rusqlite::params![id, ctx.now_ns as i64],
    )?;
    finish_tasks(conn, ctx, id)?;
    let n = tell_approvers(
        conn,
        ctx,
        &r,
        &format!(
            "Reminder from {}: they asked for the shift on {}",
            r.person_name,
            slot_text(&r.day, r.start_min, r.end_min)
        ),
    )?;
    event(
        conn,
        ctx,
        "schedule.shift_request_remind",
        r.place_id,
        &record(id),
    )?;
    Ok(n)
}

/// What one hourly run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tick {
    pub expired: u32,
    pub reminded: u32,
    pub owner_told: u32,
}

/// The hourly run: expires requests 24 hours before their shift, reminds the
/// approvers once after 24 hours and tells the owners once after 2 business
/// days.
pub fn tick(conn: &Connection, now_ns: u64) -> CoreResult<Tick> {
    let ctx = Ctx::system(now_ns);
    let mut done = Tick::default();
    let flags: Vec<(i64, bool, bool)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, auto_reminded, owner_told FROM shift_request
             WHERE status = 'pending' ORDER BY id LIMIT 1000",
        )?;
        let rows = stmt
            .query_map([], |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?)))?
            .collect::<Result<_, _>>()?;
        rows
    };
    let mut pending = Vec::with_capacity(flags.len());
    for (id, a, o) in flags {
        pending.push((get(conn, id)?, a, o));
    }
    let tz = crate::home::org_time_zone(conn)?;
    let today = localtime::day_number(&localtime::local_date(now_ns, &tz)).unwrap_or(0);
    for (r, auto_reminded, owner_told) in pending {
        let slot = slot_text(&r.day, r.start_min, r.end_min);
        let rules = crate::schedule_plan::rules_of(conn, r.place_id)?;
        if r.start_ns < now_ns.saturating_add(rules.close_before_ns()) {
            conn.execute(
                "UPDATE shift_request SET status = 'expired', decided_at_ns = ?2 WHERE id = ?1",
                rusqlite::params![r.id, now_ns as i64],
            )?;
            finish_tasks(conn, &ctx, r.id)?;
            tell_person(
                conn,
                &ctx,
                &r,
                &format!(
                    "Nobody answered your request for {slot} in time; ask your manager directly"
                ),
            )?;
            event(
                conn,
                &ctx,
                "schedule.shift_request_expire",
                r.place_id,
                &record(r.id),
            )?;
            done.expired += 1;
            continue;
        }
        if !auto_reminded && now_ns >= r.created_at_ns + rules.remind_after_ns() {
            conn.execute(
                "UPDATE shift_request SET auto_reminded = 1 WHERE id = ?1",
                [r.id],
            )?;
            tell_approvers(
                conn,
                &ctx,
                &r,
                &format!("{} is still waiting for an answer on {slot}", r.person_name),
            )?;
            done.reminded += 1;
        }
        let asked =
            localtime::day_number(&localtime::local_date(r.created_at_ns, &tz)).unwrap_or(today);
        if !owner_told && today >= tasks::add_business_days(asked, OWNER_AFTER_BUSINESS_DAYS) {
            conn.execute(
                "UPDATE shift_request SET owner_told = 1 WHERE id = ?1",
                [r.id],
            )?;
            let title = format!(
                "{}'s shift request for {slot} has waited 2 business days at {}",
                r.person_name, r.place_name
            );
            let theirs = schedule::principal_of(conn, r.person_id)?;
            for who in owners::owner_principals(conn, now_ns)? {
                if Some(&who) != theirs.as_ref() {
                    tasks::assign(
                        conn,
                        &ctx,
                        &who,
                        &title,
                        &record(r.id),
                        Some(r.place_id),
                        None,
                    )?;
                }
            }
            done.owner_told += 1;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests;
