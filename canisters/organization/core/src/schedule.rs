//! Work schedules and shift reminders (#461, mockup board 59, decision 0059).
//!
//! - **Plan:** someone with `time.manage` at a place sets shifts for the people
//!   who work there, week by week (Monday first), copies last week and publishes.
//!   A changed shift goes back to draft until it is published again.
//! - **See:** each person sees their published shifts on Today.
//! - **Remind:** 10 minutes before a published shift starts, if the person isn't
//!   clocked in, they get one task (and an email if they have a work email); 5
//!   minutes after it ends, if they are still clocked in, they get one more.
//! - A schedule is a plan only: hours and pay still come from the clock.
//!
//! Phone notifications with the app closed (web push) wait for the owner's
//! decision on the signing key; reminders go as tasks and email until then.

use crate::access::{self, cap};
use crate::localtime;
use crate::people;
use crate::time;
use crate::{audit, email, push, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const NS_PER_MIN: u64 = 60 * 1_000_000_000;
/// The "your shift starts soon" reminder goes out at most this long before.
pub const START_REMINDER_NS: u64 = 10 * NS_PER_MIN;
/// The "still clocked in?" reminder goes out this long after the shift ends.
pub const END_REMINDER_NS: u64 = 5 * NS_PER_MIN;
/// A reminder that would be later than this is skipped (the timer was down).
const LATE_NS: u64 = 60 * NS_PER_MIN;
/// The longest shift.
pub const MAX_SHIFT_MIN: u32 = 16 * 60;
/// Shifts one place plans in one week, as a guard on the table's size.
const MAX_WEEK_SHIFTS: i64 = 2_000;

/// One shift as entered: `day` is the local date it starts; minutes after local
/// midnight. An end at or before the start runs past midnight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShiftInput {
    pub id: Option<i64>,
    pub place_id: i64,
    pub person_id: i64,
    pub day: String,
    pub start_min: u32,
    pub end_min: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shift {
    pub id: i64,
    pub place_id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub day: String,
    pub start_min: u32,
    pub end_min: u32,
    pub start_ns: u64,
    pub end_ns: u64,
    pub published: bool,
    /// Unpaid break in minutes (#598).
    pub break_min: u32,
    /// A note for the person (#598).
    pub note: Option<String>,
    /// When the person confirmed it, once published (#598).
    pub confirmed_at_ns: Option<u64>,
    /// What the person said is wrong with it (#598).
    pub problem: Option<String>,
    /// Filled in on the manager's week (#587): a required license that is
    /// missing, unchecked or expired on the shift's day. Warn only.
    pub license_warning: Option<String>,
}

/// A place's week: who works there and their shifts, drafts included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Week {
    pub place_id: i64,
    pub week_start: String,
    pub time_zone: String,
    pub people: Vec<(i64, String)>,
    pub shifts: Vec<Shift>,
    /// People whose required training is late or expired: titles, and whether
    /// any expired. Scheduling them asks the manager to confirm (#627); clock-in
    /// is never blocked.
    pub training: Vec<(i64, Vec<String>, bool)>,
    /// Days the place is closed this week: (YYYY-MM-DD, name) (#598).
    pub closed: Vec<(String, String)>,
    /// People usually on the floor, Monday first; 0 when not set (#598).
    pub usual_need: Vec<u32>,
}

/// The caller's own published shifts, and where their places are on the map
/// (for the opt-in "remind me when I get to work", checked on the phone only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mine {
    pub shifts: Vec<Shift>,
    pub pins: Vec<(i64, i64, i64)>,
    /// Per place the person works at: can they ask for open shifts, and for
    /// any day and time (the place's rules, #598).
    pub asks: Vec<(i64, bool, bool)>,
}

const SELECT: &str = "SELECT s.id, s.place_id, s.person_id, p.display_name, s.day, s.start_min,
        s.end_min, s.start_ns, s.end_ns, s.published, s.break_min, s.note, s.confirmed_at_ns,
        s.problem
     FROM shift s JOIN person p ON p.id = s.person_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Shift> {
    Ok(Shift {
        id: r.get(0)?,
        place_id: r.get(1)?,
        person_id: r.get(2)?,
        person_name: r.get(3)?,
        day: r.get(4)?,
        start_min: r.get(5)?,
        end_min: r.get(6)?,
        start_ns: r.get::<_, i64>(7)? as u64,
        end_ns: r.get::<_, i64>(8)? as u64,
        published: r.get::<_, i64>(9)? != 0,
        break_min: r.get(10)?,
        note: r.get(11)?,
        confirmed_at_ns: r.get::<_, Option<i64>>(12)?.map(|v| v as u64),
        problem: r.get(13)?,
        license_warning: None,
    })
}

pub(crate) fn get(conn: &Connection, id: i64) -> CoreResult<Shift> {
    conn.query_row(&format!("{SELECT} WHERE s.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound("no such shift".into()))
}

pub(crate) fn zone(conn: &Connection, place: i64) -> CoreResult<String> {
    conn.query_row("SELECT time_zone FROM node WHERE id = ?1", [place], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound("no such place".into()))
}

/// The Monday of the week `date` falls in.
pub(crate) fn monday(date: &str) -> CoreResult<String> {
    let day = localtime::day_number(date)
        .filter(|&d| localtime::add_days(date, 0).as_deref() == Some(date) && d >= 0)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    Ok(localtime::add_days(date, -localtime::weekday(day)).unwrap_or_else(|| date.into()))
}

/// People with a job at the place on `day` (YYYY-MM-DD).
pub(crate) fn people_at(
    conn: &Connection,
    place: i64,
    day: &str,
) -> CoreResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT p.id, p.display_name FROM job j JOIN person p ON p.id = j.person_id
         WHERE coalesce(j.location_id, j.company_id) = ?1 AND j.start_date <= ?3
           AND (j.end_date IS NULL OR j.end_date >= ?2)
         ORDER BY p.display_name, p.id",
    )?;
    let end = localtime::add_days(day, 6).unwrap_or_else(|| day.into());
    let out = stmt
        .query_map(rusqlite::params![place, day, end], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

fn digest(s: &Shift) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}",
        s.place_id, s.person_id, s.day, s.start_min, s.end_min, s.published
    )
}

fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    place: i64,
    record: &str,
    before: Option<&Shift>,
    after: &str,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(place)
        .record(record)
        .after(after.as_bytes());
    if let Some(b) = before {
        e = e.before(digest(b).as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

/// Adds or changes a shift, as the manager's screen does: a required license
/// that is missing or expired on the day asks the manager to confirm first
/// (#587, warn only).
pub fn save_checked(
    conn: &Connection,
    ctx: &Ctx,
    input: &ShiftInput,
    confirm_license: bool,
) -> CoreResult<i64> {
    if !confirm_license {
        access::authorize(conn, ctx, cap::TIME_MANAGE, input.place_id)?;
        if let Some(w) = crate::licenses::schedule_warning(conn, input.person_id, input.day.trim())?
        {
            return Err(CoreError::Invalid(format!(
                "license: {w}. Confirm to schedule them anyway."
            )));
        }
    }
    save(conn, ctx, input)
}

/// Adds or changes a shift. It is a draft until the week is published.
pub fn save(conn: &Connection, ctx: &Ctx, input: &ShiftInput) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, input.place_id)?;
    let before = match input.id {
        Some(id) => {
            let b = get(conn, id)?;
            access::authorize(conn, ctx, cap::TIME_MANAGE, b.place_id)?;
            Some(b)
        }
        None => None,
    };
    if input.start_min > 1439 || input.end_min > 1439 {
        return Err(CoreError::Invalid("a time is 00:00 to 23:59".into()));
    }
    let length = if input.end_min > input.start_min {
        input.end_min - input.start_min
    } else {
        input.end_min + 1440 - input.start_min
    };
    if length > MAX_SHIFT_MIN {
        return Err(CoreError::Invalid("a shift is at most 16 hours".into()));
    }
    let day = input.day.trim();
    monday(day)?;
    let tz = zone(conn, input.place_id)?;
    let start = localtime::local_ns(day, input.start_min, &tz)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    let end = localtime::local_ns(day, input.start_min + length, &tz)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    if !people_at(conn, input.place_id, day)?
        .iter()
        .any(|(id, _)| *id == input.person_id)
    {
        return Err(CoreError::Invalid(
            "this person doesn't work at this place that week".into(),
        ));
    }
    if let Some(name) = crate::schedule_plan::closed_on(conn, input.place_id, day)? {
        return Err(CoreError::Invalid(format!(
            "the place is closed on {day} ({name})"
        )));
    }
    let overlap: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM shift WHERE person_id = ?1 AND id != ?2
             AND start_ns < ?4 AND end_ns > ?3)",
        rusqlite::params![
            input.person_id,
            input.id.unwrap_or(0),
            start as i64,
            end as i64
        ],
        |r| r.get(0),
    )?;
    if overlap {
        return Err(CoreError::Invalid(
            "this person already has a shift at that time".into(),
        ));
    }
    let week = monday(day)?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM shift WHERE place_id = ?1 AND day >= ?2 AND day <= ?3",
        rusqlite::params![
            input.place_id,
            week,
            localtime::add_days(&week, 6).unwrap_or_default()
        ],
        |r| r.get(0),
    )?;
    if input.id.is_none() && count >= MAX_WEEK_SHIFTS {
        return Err(CoreError::Invalid(
            "this week has as many shifts as one place can plan".into(),
        ));
    }
    let id = match input.id {
        Some(id) => {
            conn.execute(
                "UPDATE shift SET place_id = ?1, person_id = ?2, day = ?3, start_min = ?4,
                     end_min = ?5, start_ns = ?6, end_ns = ?7, published = 0,
                     start_reminded = 0, end_reminded = 0, updated_by = ?8, updated_at_ns = ?9
                 WHERE id = ?10",
                rusqlite::params![
                    input.place_id,
                    input.person_id,
                    day,
                    input.start_min,
                    input.end_min,
                    start as i64,
                    end as i64,
                    &ctx.actor,
                    ctx.now_ns as i64,
                    id
                ],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO shift (place_id, person_id, day, start_min, end_min, start_ns,
                     end_ns, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![
                    input.place_id,
                    input.person_id,
                    day,
                    input.start_min,
                    input.end_min,
                    start as i64,
                    end as i64,
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    let after = get(conn, id)?;
    event(
        conn,
        ctx,
        "schedule.save_shift",
        after.place_id,
        &format!("shift:{id}"),
        before.as_ref(),
        &digest(&after),
    )?;
    Ok(id)
}

/// Takes a shift off the schedule. A published one tells the person.
pub fn remove(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let s = get(conn, id)?;
    access::authorize(conn, ctx, cap::TIME_MANAGE, s.place_id)?;
    conn.execute("DELETE FROM shift WHERE id = ?1", [id])?;
    tasks::finish_record(conn, ctx, &format!("shift:{id}"))?;
    if s.published && s.end_ns > ctx.now_ns {
        if let Some(who) = principal_of(conn, s.person_id)? {
            let tz = zone(conn, s.place_id)?;
            tasks::assign(
                conn,
                ctx,
                &who,
                &format!(
                    "Your shift on {} at {} was taken off the schedule",
                    s.day,
                    localtime::local_time_hm(s.start_ns, &tz)
                ),
                &format!("schedule:{}", s.place_id),
                Some(s.place_id),
                None,
            )?;
        }
    }
    event(
        conn,
        ctx,
        "schedule.remove_shift",
        s.place_id,
        &format!("shift:{id}"),
        Some(&s),
        "removed",
    )
}

pub(crate) fn principal_of(conn: &Connection, person: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [person],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

pub(crate) fn shifts_in(conn: &Connection, place: i64, week: &str) -> CoreResult<Vec<Shift>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE s.place_id = ?1 AND s.day >= ?2 AND s.day <= ?3
         ORDER BY s.start_ns, p.display_name"
    ))?;
    let end = localtime::add_days(week, 6).unwrap_or_default();
    let out = stmt
        .query_map(rusqlite::params![place, week, end], row)?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// The week starting on the Monday of `date`, for planning.
pub fn week(conn: &Connection, ctx: &Ctx, place: i64, date: &str) -> CoreResult<Week> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let week = monday(date)?;
    Ok(Week {
        place_id: place,
        time_zone: zone(conn, place)?,
        people: people_at(conn, place, &week)?,
        shifts: shifts_in(conn, place, &week)?
            .into_iter()
            .map(|mut s| {
                s.license_warning = crate::licenses::schedule_warning(conn, s.person_id, &s.day)?;
                Ok(s)
            })
            .collect::<CoreResult<Vec<_>>>()?,
        training: crate::training::progress::overdue_at(conn, ctx, place)?,
        closed: crate::schedule_plan::closed_between(
            conn,
            place,
            &week,
            &localtime::add_days(&week, 6).unwrap_or_default(),
        )?,
        usual_need: crate::schedule_plan::rules_of(conn, place)?
            .usual_need
            .to_vec(),
        week_start: week,
    })
}

/// Copies the week before into this one as drafts, for people still at the
/// place, skipping any that would overlap a shift already there.
pub fn copy_last_week(conn: &Connection, ctx: &Ctx, place: i64, date: &str) -> CoreResult<u32> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let week = monday(date)?;
    let last = localtime::add_days(&week, -7).unwrap_or_default();
    let mut n = 0;
    for s in shifts_in(conn, place, &last)? {
        let day = localtime::add_days(&s.day, 7).unwrap_or_default();
        let input = ShiftInput {
            id: None,
            place_id: place,
            person_id: s.person_id,
            day,
            start_min: s.start_min,
            end_min: s.end_min,
        };
        match save(conn, ctx, &input) {
            Ok(id) => {
                conn.execute(
                    "UPDATE shift SET break_min = ?2, note = ?3 WHERE id = ?1",
                    rusqlite::params![id, s.break_min, s.note],
                )?;
                n += 1;
            }
            Err(CoreError::Invalid(_)) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Publishes the week's drafts and tells each person whose shifts changed.
pub fn publish(conn: &Connection, ctx: &Ctx, place: i64, date: &str) -> CoreResult<u32> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let week = monday(date)?;
    let drafts: Vec<Shift> = shifts_in(conn, place, &week)?
        .into_iter()
        .filter(|s| !s.published)
        .collect();
    if drafts.is_empty() {
        return Ok(0);
    }
    conn.execute(
        "UPDATE shift SET confirmed_at_ns = CASE WHEN published = 0 THEN NULL ELSE confirmed_at_ns END,
             problem = CASE WHEN published = 0 THEN NULL ELSE problem END, published = 1
         WHERE place_id = ?1 AND day >= ?2 AND day <= ?3",
        rusqlite::params![
            place,
            week,
            localtime::add_days(&week, 6).unwrap_or_default()
        ],
    )?;
    let mut people: Vec<i64> = drafts.iter().map(|s| s.person_id).collect();
    people.sort_unstable();
    people.dedup();
    let place_name: String =
        conn.query_row("SELECT name FROM node WHERE id = ?1", [place], |r| r.get(0))?;
    for person in people {
        if let Some(who) = principal_of(conn, person)? {
            tasks::assign(
                conn,
                ctx,
                &who,
                &format!("Your schedule at {place_name} for the week of {week} is out"),
                &format!("schedule:{place}"),
                Some(place),
                None,
            )?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("schedule.publish")
            .node(place)
            .record(&format!("schedule:{place}"))
            .after(format!("{week}|{}", drafts.len()).as_bytes()),
    )?;
    Ok(drafts.len() as u32)
}

/// The caller's published shifts from today on (two weeks ahead), and where
/// their places are on the map.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Mine> {
    let Some((person, _, jobs)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Mine {
            shifts: Vec::new(),
            pins: Vec::new(),
            asks: Vec::new(),
        });
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE s.person_id = ?1 AND s.published = 1 AND s.end_ns > ?2
           AND s.start_ns < ?3
         ORDER BY s.start_ns LIMIT 50"
    ))?;
    let shifts = stmt
        .query_map(
            rusqlite::params![
                person,
                ctx.now_ns as i64,
                ctx.now_ns.saturating_add(15 * 24 * 60 * NS_PER_MIN) as i64
            ],
            row,
        )?
        .collect::<Result<_, _>>()?;
    let mut pins = Vec::new();
    for j in &jobs {
        let pin: Option<(i64, i64)> = conn
            .query_row(
                "SELECT lat_e6, lng_e6 FROM node_pin WHERE node_id = ?1",
                [j.place()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((lat, lng)) = pin {
            if !pins.iter().any(|(p, _, _)| *p == j.place()) {
                pins.push((j.place(), lat, lng));
            }
        }
    }
    let mut asks: Vec<(i64, bool, bool)> = Vec::new();
    for j in &jobs {
        if !asks.iter().any(|(p, _, _)| *p == j.place()) {
            let r = crate::schedule_plan::rules_of(conn, j.place())?;
            asks.push((j.place(), r.open_requests, r.any_requests));
        }
    }
    Ok(Mine { shifts, pins, asks })
}

/// The reminder run (every 5 minutes). Returns the emails queued.
pub fn remind(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let mut emails = 0;
    // Shifts starting in the next 10 minutes.
    let starting: Vec<Shift> = {
        let mut stmt = conn.prepare_cached(&format!(
            "{SELECT} WHERE s.published = 1 AND s.start_reminded = 0
               AND s.start_ns > ?1 AND s.start_ns <= ?2"
        ))?;
        let rows = stmt
            .query_map(
                rusqlite::params![
                    now_ns as i64,
                    now_ns.saturating_add(START_REMINDER_NS) as i64
                ],
                row,
            )?
            .collect::<Result<_, _>>()?;
        rows
    };
    for s in starting {
        conn.execute("UPDATE shift SET start_reminded = 1 WHERE id = ?1", [s.id])?;
        if time::open_of(conn, s.person_id, now_ns)?.is_some() {
            continue;
        }
        let tz = zone(conn, s.place_id)?;
        let place: String =
            conn.query_row("SELECT name FROM node WHERE id = ?1", [s.place_id], |r| {
                r.get(0)
            })?;
        let title = format!(
            "Your shift at {place} starts at {}: clock in when you get there",
            localtime::local_time_hm(s.start_ns, &tz)
        );
        emails += tell(conn, &ctx, &s, &title)?;
    }
    // Shifts that ended 5 minutes ago, with the person still clocked in.
    let ended: Vec<Shift> = {
        let mut stmt = conn.prepare_cached(&format!(
            "{SELECT} WHERE s.published = 1 AND s.end_reminded = 0
               AND s.end_ns <= ?1 AND s.end_ns > ?2"
        ))?;
        let rows = stmt
            .query_map(
                rusqlite::params![
                    now_ns.saturating_sub(END_REMINDER_NS) as i64,
                    now_ns.saturating_sub(END_REMINDER_NS + LATE_NS) as i64
                ],
                row,
            )?
            .collect::<Result<_, _>>()?;
        rows
    };
    for s in ended {
        conn.execute("UPDATE shift SET end_reminded = 1 WHERE id = ?1", [s.id])?;
        tasks::finish_record(conn, &ctx, &format!("shift:{}", s.id))?;
        let open = time::open_of(conn, s.person_id, now_ns)?;
        if !open.is_some_and(|e| e.started_at_ns < s.end_ns) {
            continue;
        }
        let tz = zone(conn, s.place_id)?;
        let title = format!(
            "Your shift ended at {}: clock out if you're done",
            localtime::local_time_hm(s.end_ns, &tz)
        );
        emails += tell(conn, &ctx, &s, &title)?;
    }
    Ok(emails)
}

/// A task for the person, and an email when they have a work email.
fn tell(conn: &Connection, ctx: &Ctx, s: &Shift, title: &str) -> CoreResult<u32> {
    let Some(who) = principal_of(conn, s.person_id)? else {
        return Ok(0);
    };
    tasks::finish_record(conn, ctx, &format!("shift:{}", s.id))?;
    tasks::assign(
        conn,
        ctx,
        &who,
        title,
        &format!("shift:{}", s.id),
        Some(s.place_id),
        None,
    )?;
    // Phones that turned notifications on (#487).
    push::notify(
        conn,
        ctx.now_ns,
        &who,
        title,
        "Open Business OS to clock in or out.",
        "/today",
    )?;
    let addr: Option<String> = conn
        .query_row(
            "SELECT work_email FROM person WHERE id = ?1",
            [s.person_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    match addr {
        Some(a) => {
            let text = format!("{title}.\n\nOpen Business OS to clock in or out.\n");
            match email::enqueue(conn, ctx, "shift_reminder", &a, title, &text, None) {
                Ok(_) => Ok(1),
                // A bad address never stops the other reminders.
                Err(CoreError::Invalid(_)) => Ok(0),
                Err(e) => Err(e),
            }
        }
        None => Ok(0),
    }
}

#[cfg(test)]
mod tests;
