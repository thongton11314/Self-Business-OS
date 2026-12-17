//! When each person can work (#597, mockup board 101, decision 0077).
//!
//! - Each person keeps one availability: for each weekday any time, can't work
//!   or hours (past midnight allowed), their most hours a week, and whether they
//!   want open-shift alerts. It applies at every place they work.
//! - **Change:** the person asks for a change from a date (today or later). It
//!   waits on whoever manages time at their places (never the person), with
//!   Remind every 12 hours, an automatic reminder after 24 hours and the owner
//!   told after 2 business days, like shift requests (#595). The version in
//!   force stays until the new one starts.
//! - **Set directly:** someone who manages time at one of their places sets it
//!   for them; it is approved at once and audited.
//! - **Use:** the planner shows "Can't work" days, a shift request outside it
//!   carries a warning, and open shifts that fit alert people who asked for
//!   alerts. Outside availability is a warning, never a refusal.
//!
//! The note is shown only to the person and their approvers.

use crate::access::{self, cap};
use crate::shift_requests::{
    hm, names_of, AUTO_REMIND_NS, OWNER_AFTER_BUSINESS_DAYS, REMIND_EVERY_NS,
};
use crate::{audit, localtime, owners, people, push, schedule, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const MAX_NOTE: usize = 500;
/// How far ahead a change may start.
const MAX_AHEAD_DAYS: i64 = 365;

/// One weekday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Day {
    /// No limit that day.
    Any,
    /// Can't work that day.
    Off,
    /// From and to, local minutes; an end at or before the start runs past
    /// midnight.
    Hours { start_min: u32, end_min: u32 },
}

impl Day {
    fn key(self) -> String {
        match self {
            Day::Any => "any".into(),
            Day::Off => "off".into(),
            Day::Hours { start_min, end_min } => format!("{start_min}-{end_min}"),
        }
    }
    fn from_key(k: &str) -> Day {
        match k {
            "off" => Day::Off,
            _ => k
                .split_once('-')
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
                .map(|(start_min, end_min)| Day::Hours { start_min, end_min })
                .unwrap_or(Day::Any),
        }
    }
    /// Whether a slot of local minutes on this weekday falls inside it.
    pub fn fits(self, start: u32, end: u32) -> bool {
        match self {
            Day::Any => true,
            Day::Off => false,
            Day::Hours { start_min, end_min } => {
                let we = if end_min <= start_min {
                    end_min + 1440
                } else {
                    end_min
                };
                let se = if end <= start { end + 1440 } else { end };
                start >= start_min && se <= we
            }
        }
    }
    fn text(self) -> String {
        match self {
            Day::Any => "any time".into(),
            Day::Off => "can't work".into(),
            Day::Hours { start_min, end_min } => format!("{} to {}", hm(start_min), hm(end_min)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Approved,
    SentBack,
    Cancelled,
}

impl Status {
    fn from_key(k: &str) -> Status {
        match k {
            "approved" => Status::Approved,
            "sent_back" => Status::SentBack,
            "cancelled" => Status::Cancelled,
            _ => Status::Pending,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub effective_from: String,
    /// Monday to Sunday.
    pub days: [Day; 7],
    pub max_week_min: Option<u32>,
    pub open_alerts: bool,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub effective_from: String,
    pub days: [Day; 7],
    pub max_week_min: Option<u32>,
    pub open_alerts: bool,
    pub note: Option<String>,
    pub status: Status,
    pub answer: Option<String>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
    pub reminded_at_ns: Option<u64>,
    /// When the person can remind again; none: now, or not waiting.
    pub remind_from_ns: Option<u64>,
    /// Who it waits on (waiting only).
    pub waiting_on: Vec<String>,
}

/// The caller's availability: what is in force today, approved changes still
/// to start, a change waiting, and the last one sent back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mine {
    pub in_force: Option<Version>,
    pub upcoming: Vec<Version>,
    pub pending: Option<Version>,
    pub sent_back: Option<Version>,
}

/// One person's availability for each day of a week, for the planner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonWeek {
    pub person_id: i64,
    pub person_name: String,
    /// Monday to Sunday; `None` when nothing is set for that day.
    pub days: [Option<Day>; 7],
    pub max_week_min: Option<u32>,
}

const SELECT: &str = "SELECT a.id, a.person_id, p.display_name, a.effective_from, a.days,
        a.max_week_min, a.open_alerts, a.note, a.status, a.answer, a.created_at_ns,
        a.decided_at_ns, a.reminded_at_ns
     FROM availability a JOIN person p ON p.id = a.person_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Version> {
    let ns = |i: usize| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(i)?.map(|v| v as u64))
    };
    let keys: String = r.get(4)?;
    let mut days = [Day::Any; 7];
    for (i, k) in keys.split(',').take(7).enumerate() {
        days[i] = Day::from_key(k);
    }
    Ok(Version {
        id: r.get(0)?,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        effective_from: r.get(3)?,
        days,
        max_week_min: r.get(5)?,
        open_alerts: r.get(6)?,
        note: r.get(7)?,
        status: Status::from_key(&r.get::<_, String>(8)?),
        answer: r.get(9)?,
        created_at_ns: r.get::<_, i64>(10)? as u64,
        decided_at_ns: ns(11)?,
        reminded_at_ns: ns(12)?,
        remind_from_ns: None,
        waiting_on: Vec::new(),
    })
}

fn get(conn: &Connection, id: i64) -> CoreResult<Version> {
    conn.query_row(&format!("{SELECT} WHERE a.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("availability {id}")))
}

fn record(id: i64) -> String {
    format!("availability:{id}")
}

fn review_record(id: i64) -> String {
    format!("availability_review:{id}")
}

fn finish_tasks(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    tasks::finish_record(conn, ctx, &record(id))?;
    tasks::finish_record(conn, ctx, &review_record(id))?;
    Ok(())
}

fn today(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    Ok(localtime::local_date(
        now_ns,
        &crate::home::org_time_zone(conn)?,
    ))
}

/// The places a person works at today (location, or company with none).
fn places_of(conn: &Connection, person: i64, day: &str) -> CoreResult<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT coalesce(location_id, company_id) FROM job
         WHERE person_id = ?1 AND start_date <= ?2 AND (end_date IS NULL OR end_date >= ?2)
         ORDER BY 1",
    )?;
    let out = stmt
        .query_map(rusqlite::params![person, day], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// Whether the caller manages time at one of the person's places.
fn manages(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    for place in places_of(conn, person, &today(conn, ctx.now_ns)?)? {
        if access::grants_allow(&grants, cap::TIME_MANAGE, &access::ancestors(conn, place)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// People who can decide a change for the person, other than the person.
fn approvers(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<Vec<String>> {
    let theirs = schedule::principal_of(conn, person)?;
    let mut out: Vec<String> = Vec::new();
    for place in places_of(conn, person, &today(conn, ctx.now_ns)?)? {
        for p in crate::time_fix::managers(conn, ctx, place)? {
            if Some(&p) != theirs.as_ref() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

fn event(conn: &Connection, ctx: &Ctx, action: &str, person: i64, id: i64) -> CoreResult<()> {
    let mut e = audit::Event::ok(action).record(&record(id));
    if let Some(place) = places_of(conn, person, &today(conn, ctx.now_ns)?)?.first() {
        e = e.node(*place);
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

fn tell_approvers(conn: &Connection, ctx: &Ctx, v: &Version, title: &str) -> CoreResult<u32> {
    let mut n = 0;
    for who in approvers(conn, ctx, v.person_id)? {
        tasks::assign(conn, ctx, &who, title, &review_record(v.id), None, None)?;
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

fn tell_person(conn: &Connection, ctx: &Ctx, v: &Version, title: &str) -> CoreResult<()> {
    if let Some(who) = schedule::principal_of(conn, v.person_id)? {
        if who != ctx.actor {
            tasks::assign(conn, ctx, &who, title, &record(v.id), None, None)?;
            push::notify(
                conn,
                ctx.now_ns,
                &who,
                title,
                "Open Business OS to see it.",
                "/time?tab=shifts",
            )?;
        }
    }
    Ok(())
}

fn check(conn: &Connection, ctx: &Ctx, input: &Input) -> CoreResult<(String, Option<String>)> {
    let from = input.effective_from.trim();
    let n = localtime::day_number(from)
        .filter(|_| from.len() == 10)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    let today_n = localtime::day_number(&today(conn, ctx.now_ns)?).unwrap_or(n);
    if n < today_n {
        return Err(CoreError::Invalid("a change starts today or later".into()));
    }
    if n > today_n + MAX_AHEAD_DAYS {
        return Err(CoreError::Invalid("a change starts within a year".into()));
    }
    for d in input.days {
        if let Day::Hours { start_min, end_min } = d {
            if start_min > 1439 || end_min > 1439 {
                return Err(CoreError::Invalid("a time is 00:00 to 23:59".into()));
            }
            if start_min == end_min {
                return Err(CoreError::Invalid("from and to are different times".into()));
            }
        }
    }
    if input.max_week_min.is_some_and(|m| m > 7 * 24 * 60) {
        return Err(CoreError::Invalid("most hours a week is up to 168".into()));
    }
    let note = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().take(MAX_NOTE).collect());
    Ok((from.to_string(), note))
}

fn insert(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    input: &Input,
    approved: bool,
) -> CoreResult<i64> {
    let (from, note) = check(conn, ctx, input)?;
    let days: Vec<String> = input.days.iter().map(|d| d.key()).collect();
    conn.execute(
        "INSERT INTO availability (person_id, effective_from, days, max_week_min, open_alerts,
             note, status, created_by, created_at_ns, decided_by, decided_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        rusqlite::params![
            person,
            from,
            days.join(","),
            input.max_week_min,
            input.open_alerts,
            note,
            if approved { "approved" } else { "pending" },
            &ctx.actor,
            ctx.now_ns as i64,
            approved.then_some(&ctx.actor),
            approved.then_some(ctx.now_ns as i64),
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The person asks to change when they can work from a date. One change waits
/// at a time.
pub fn ask(conn: &Connection, ctx: &Ctx, input: &Input) -> CoreResult<i64> {
    let (person, name, _) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .ok_or_else(|| CoreError::Denied("you are not on the team list yet".into()))?;
    let waiting: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM availability WHERE person_id = ?1 AND status = 'pending')",
        [person],
        |r| r.get(0),
    )?;
    if waiting {
        return Err(CoreError::Invalid(
            "you already have a change waiting; cancel it to ask again".into(),
        ));
    }
    let id = insert(conn, ctx, person, input, false)?;
    let v = get(conn, id)?;
    tell_approvers(
        conn,
        ctx,
        &v,
        &format!(
            "{name} asks to change when they can work, from {}",
            v.effective_from
        ),
    )?;
    event(conn, ctx, "schedule.availability_ask", person, id)?;
    Ok(id)
}

/// Someone who manages time at one of the person's places sets their
/// availability directly; it is approved at once. Not for one's own.
pub fn set_for(conn: &Connection, ctx: &Ctx, person: i64, input: &Input) -> CoreResult<i64> {
    if schedule::principal_of(conn, person)?.as_deref() == Some(ctx.actor.as_str()) {
        return Err(CoreError::Denied(
            "ask for your own change; someone else approves it".into(),
        ));
    }
    if !manages(conn, ctx, person)? {
        return Err(CoreError::Denied(
            "you can set availability only for people at your places".into(),
        ));
    }
    let id = insert(conn, ctx, person, input, true)?;
    let v = get(conn, id)?;
    tell_person(
        conn,
        ctx,
        &v,
        &format!(
            "Your manager set when you can work, from {}",
            v.effective_from
        ),
    )?;
    event(conn, ctx, "schedule.availability_set", person, id)?;
    Ok(id)
}

/// The approved version in force for a person on a local day.
pub fn in_force(conn: &Connection, person: i64, day: &str) -> CoreResult<Option<Version>> {
    Ok(conn
        .query_row(
            &format!(
                "{SELECT} WHERE a.person_id = ?1 AND a.status = 'approved' AND a.effective_from <= ?2
                 ORDER BY a.effective_from DESC, a.id DESC LIMIT 1"
            ),
            rusqlite::params![person, day],
            row,
        )
        .optional()?)
}

/// Whether a slot on a local day fits the person's availability; `None` when
/// nothing is set ("Any time").
pub fn fits(
    conn: &Connection,
    person: i64,
    day: &str,
    start: u32,
    end: u32,
) -> CoreResult<Option<bool>> {
    let Some(v) = in_force(conn, person, day)? else {
        return Ok(None);
    };
    let wd = localtime::day_number(day)
        .map(localtime::weekday)
        .unwrap_or(0) as usize;
    Ok(Some(v.days[wd].fits(start, end)))
}

fn with_waiting(conn: &Connection, ctx: &Ctx, mut v: Version) -> CoreResult<Version> {
    if v.status == Status::Pending {
        v.waiting_on = names_of(conn, ctx.now_ns, &approvers(conn, ctx, v.person_id)?)?;
        v.remind_from_ns = v
            .reminded_at_ns
            .map(|t| t + REMIND_EVERY_NS)
            .filter(|t| *t > ctx.now_ns);
    }
    Ok(v)
}

/// The caller's own availability.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Mine> {
    let Some((person, _, _)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Mine::default());
    };
    let day = today(conn, ctx.now_ns)?;
    let mut out = Mine {
        in_force: in_force(conn, person, &day)?,
        ..Mine::default()
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE a.person_id = ?1 AND a.status = 'approved' AND a.effective_from > ?2
         ORDER BY a.effective_from, a.id LIMIT 10"
    ))?;
    out.upcoming = stmt
        .query_map(rusqlite::params![person, day], row)?
        .collect::<Result<_, _>>()?;
    let pending = conn
        .query_row(
            &format!("{SELECT} WHERE a.person_id = ?1 AND a.status = 'pending'"),
            [person],
            row,
        )
        .optional()?;
    out.pending = pending.map(|v| with_waiting(conn, ctx, v)).transpose()?;
    out.sent_back = conn
        .query_row(
            &format!(
                "{SELECT} WHERE a.person_id = ?1 AND a.status = 'sent_back' AND a.decided_at_ns >= ?2
                 ORDER BY a.decided_at_ns DESC LIMIT 1"
            ),
            rusqlite::params![person, ctx.now_ns.saturating_sub(30 * 24 * 3600 * 1_000_000_000) as i64],
            row,
        )
        .optional()?;
    Ok(out)
}

/// Changes waiting on the caller: people at places where they manage time,
/// never their own.
pub fn to_approve(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Version>> {
    let me = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(p, _, _)| p);
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE a.status = 'pending' ORDER BY a.created_at_ns LIMIT 200"
    ))?;
    let all: Vec<Version> = stmt.query_map([], row)?.collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for v in all {
        if Some(v.person_id) != me && manages(conn, ctx, v.person_id)? {
            out.push(v);
        }
    }
    Ok(out)
}

/// Approves a waiting change, or sends it back with a note.
pub fn decide(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    approve: bool,
    note: Option<&str>,
) -> CoreResult<()> {
    let v = get(conn, id)?;
    if schedule::principal_of(conn, v.person_id)?.as_deref() == Some(ctx.actor.as_str()) {
        return Err(CoreError::Denied(
            "someone else approves your own change".into(),
        ));
    }
    if !manages(conn, ctx, v.person_id)? {
        return Err(CoreError::Denied("you can't answer this change".into()));
    }
    if v.status != Status::Pending {
        return Err(CoreError::Invalid(
            "this change was already answered".into(),
        ));
    }
    let note = note.map(str::trim).filter(|n| !n.is_empty());
    if !approve && note.is_none() {
        return Err(CoreError::Invalid("say why when you send it back".into()));
    }
    conn.execute(
        "UPDATE availability SET status = ?2, answer = ?3, decided_by = ?4, decided_at_ns = ?5
         WHERE id = ?1",
        rusqlite::params![
            id,
            if approve { "approved" } else { "sent_back" },
            note.map(|n| n.chars().take(MAX_NOTE).collect::<String>()),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    finish_tasks(conn, ctx, id)?;
    let title = if approve {
        format!(
            "Your change to when you can work starts {}",
            v.effective_from
        )
    } else {
        format!(
            "Your change to when you can work was sent back: {}",
            note.unwrap_or_default()
        )
    };
    tell_person(conn, ctx, &v, &title)?;
    event(
        conn,
        ctx,
        if approve {
            "schedule.availability_approve"
        } else {
            "schedule.availability_send_back"
        },
        v.person_id,
        id,
    )?;
    Ok(())
}

fn own_pending(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Version> {
    let v = get(conn, id)?;
    let mine = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(p, _, _)| p);
    if mine != Some(v.person_id) {
        return Err(CoreError::NotFound(format!("availability {id}")));
    }
    if v.status != Status::Pending {
        return Err(CoreError::Invalid(
            "this change was already answered".into(),
        ));
    }
    Ok(v)
}

/// The person withdraws their waiting change.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let v = own_pending(conn, ctx, id)?;
    conn.execute(
        "UPDATE availability SET status = 'cancelled', decided_at_ns = ?2 WHERE id = ?1",
        rusqlite::params![id, ctx.now_ns as i64],
    )?;
    finish_tasks(conn, ctx, id)?;
    event(conn, ctx, "schedule.availability_cancel", v.person_id, id)
}

/// The person reminds their approvers, at most every 12 hours.
pub fn remind(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<u32> {
    let v = own_pending(conn, ctx, id)?;
    if let Some(t) = v.reminded_at_ns {
        if ctx.now_ns < t + REMIND_EVERY_NS {
            let tz = crate::home::org_time_zone(conn)?;
            return Err(CoreError::Invalid(format!(
                "you can remind again at {}",
                localtime::local_time_hm(t + REMIND_EVERY_NS, &tz)
            )));
        }
    }
    conn.execute(
        "UPDATE availability SET reminded_at_ns = ?2 WHERE id = ?1",
        rusqlite::params![id, ctx.now_ns as i64],
    )?;
    finish_tasks(conn, ctx, id)?;
    let n = tell_approvers(
        conn,
        ctx,
        &v,
        &format!(
            "Reminder from {}: they asked to change when they can work, from {}",
            v.person_name, v.effective_from
        ),
    )?;
    event(conn, ctx, "schedule.availability_remind", v.person_id, id)?;
    Ok(n)
}

/// Availability for the people at a place, for each day of the week holding
/// `date`. Only people with something set are listed.
pub fn at_place(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    date: &str,
) -> CoreResult<Vec<PersonWeek>> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let week = schedule::monday(date)?;
    let mut out = Vec::new();
    for (person, name) in schedule::people_at(conn, place, &week)? {
        let mut days = [None; 7];
        let mut max = None;
        for (i, d) in days.iter_mut().enumerate() {
            let day = localtime::add_days(&week, i as i64).unwrap_or_default();
            if let Some(v) = in_force(conn, person, &day)? {
                *d = Some(v.days[i]);
                max = v.max_week_min;
            }
        }
        if days.iter().any(Option::is_some) {
            out.push(PersonWeek {
                person_id: person,
                person_name: name,
                days,
                max_week_min: max,
            });
        }
    }
    Ok(out)
}

/// Alerts the people at a place who asked for open-shift alerts and whose
/// availability fits the slot. One notification each.
pub(crate) fn alert_open(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    place_name: &str,
    day: &str,
    start: u32,
    end: u32,
) -> CoreResult<u32> {
    let mut n = 0;
    for (person, _) in schedule::people_at(conn, place, day)? {
        let Some(v) = in_force(conn, person, day)? else {
            continue;
        };
        let wd = localtime::day_number(day)
            .map(localtime::weekday)
            .unwrap_or(0) as usize;
        if !v.open_alerts || !v.days[wd].fits(start, end) {
            continue;
        }
        if let Some(who) = schedule::principal_of(conn, person)? {
            if who != ctx.actor {
                push::notify(
                    conn,
                    ctx.now_ns,
                    &who,
                    &format!(
                        "Open shift at {place_name}: {day}, {} to {}",
                        hm(start),
                        hm(end)
                    ),
                    "It fits when you said you can work. Open Business OS to ask for it.",
                    "/time?tab=shifts",
                )?;
                n += 1;
            }
        }
    }
    Ok(n)
}

/// A week of days as words, for Ask: "Mon any time, Tue can't work, ...".
pub fn days_text(days: &[Day; 7]) -> String {
    const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    NAMES
        .iter()
        .zip(days)
        .map(|(n, d)| format!("{n} {}", d.text()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The hourly run: reminds the approvers once after 24 hours and tells the
/// owners once after 2 business days. Returns how many it reminded and told.
pub fn tick(conn: &Connection, now_ns: u64) -> CoreResult<(u32, u32)> {
    let ctx = Ctx::system(now_ns);
    let ids: Vec<(i64, bool, bool)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, auto_reminded, owner_told FROM availability
             WHERE status = 'pending' ORDER BY id LIMIT 1000",
        )?;
        let rows = stmt
            .query_map([], |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?)))?
            .collect::<Result<_, _>>()?;
        rows
    };
    let tz = crate::home::org_time_zone(conn)?;
    let today = localtime::day_number(&localtime::local_date(now_ns, &tz)).unwrap_or(0);
    let (mut reminded, mut told) = (0, 0);
    for (id, auto_reminded, owner_told) in ids {
        let v = get(conn, id)?;
        if !auto_reminded && now_ns >= v.created_at_ns + AUTO_REMIND_NS {
            conn.execute(
                "UPDATE availability SET auto_reminded = 1 WHERE id = ?1",
                [id],
            )?;
            tell_approvers(
                conn,
                &ctx,
                &v,
                &format!(
                    "{} is still waiting for an answer on when they can work, from {}",
                    v.person_name, v.effective_from
                ),
            )?;
            reminded += 1;
        }
        let asked =
            localtime::day_number(&localtime::local_date(v.created_at_ns, &tz)).unwrap_or(today);
        if !owner_told && today >= tasks::add_business_days(asked, OWNER_AFTER_BUSINESS_DAYS) {
            conn.execute("UPDATE availability SET owner_told = 1 WHERE id = ?1", [id])?;
            let title = format!(
                "{}'s change to when they can work has waited 2 business days",
                v.person_name
            );
            let theirs = schedule::principal_of(conn, v.person_id)?;
            for who in owners::owner_principals(conn, now_ns)? {
                if Some(&who) != theirs.as_ref() {
                    tasks::assign(conn, &ctx, &who, &title, &review_record(id), None, None)?;
                }
            }
            told += 1;
        }
    }
    Ok((reminded, told))
}

#[cfg(test)]
mod tests;
