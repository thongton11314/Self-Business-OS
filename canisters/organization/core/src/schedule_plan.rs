//! Planning the week (#598, mockup boards 97, 98 and 99, decision 0077).
//!
//! - **Add shifts:** for a person or as open shifts, several weekdays at once,
//!   with an unpaid break, a note, and an optional weekly repeat until a date.
//!   Checks (availability, time off, other shifts, 40 hours, the place's usual
//!   need) are warnings; a clash with another shift or a closed day refuses.
//! - **Confirm:** after publishing, each person confirms their week or says
//!   what's wrong (the planners get a task). Planners see who confirmed and can
//!   remind the rest, once every 12 hours per person.
//! - **Rules per place** (`org.manage`): staff can ask for open shifts, for any
//!   day and time, swaps need a manager's OK, when requests close, when the
//!   approver is reminded, a weekly reminder to publish next week, the usual
//!   need per weekday and closed days.
//!
//! Hours only: nothing here reads pay.

use crate::access::{self, cap};
use crate::schedule::{self, ShiftInput};
use crate::{audit, localtime, push, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const NS_PER_MIN: u64 = 60 * 1_000_000_000;
const NS_PER_HOUR: u64 = 60 * NS_PER_MIN;
/// Planners can remind one person to confirm a week this often.
pub const NUDGE_EVERY_NS: u64 = 12 * NS_PER_HOUR;
/// A week past this many scheduled minutes is flagged.
pub const WEEK_LIMIT_MIN: u32 = 40 * 60;
/// The longest repeat, in weeks.
const MAX_WEEKS: i64 = 26;
const MAX_NOTE: usize = 300;
const MAX_CLOSED_NAME: usize = 60;

// ---------------------------------------------------------------- rules

/// A place's rules; a place that never changed them has the defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rules {
    pub open_requests: bool,
    pub any_requests: bool,
    pub swaps_need_ok: bool,
    pub close_hours: u32,
    pub remind_after_hours: u32,
    /// Weekday (0 = Monday) and minute to remind the planners to publish next
    /// week, in the place's time zone.
    pub publish_by: Option<(u32, u32)>,
    /// People usually on the floor, Monday first; 0 when not set.
    pub usual_need: [u32; 7],
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            open_requests: true,
            any_requests: true,
            swaps_need_ok: true,
            close_hours: 24,
            remind_after_hours: 24,
            publish_by: None,
            usual_need: [0; 7],
        }
    }
}

impl Rules {
    pub fn close_before_ns(&self) -> u64 {
        u64::from(self.close_hours) * NS_PER_HOUR
    }
    pub fn remind_after_ns(&self) -> u64 {
        u64::from(self.remind_after_hours) * NS_PER_HOUR
    }
}

/// The rules and closed days as the planner sees them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceRules {
    pub rules: Rules,
    /// Closed days from today on: (YYYY-MM-DD, name).
    pub closed: Vec<(String, String)>,
    /// The caller can change them (`org.manage`).
    pub can_change: bool,
}

fn need_text(n: &[u32; 7]) -> String {
    n.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn need_of(t: &str) -> [u32; 7] {
    let mut out = [0; 7];
    for (i, v) in t.split(',').take(7).enumerate() {
        out[i] = v.trim().parse().unwrap_or(0);
    }
    out
}

/// A place's rules without a permission check (used by requests and timers).
pub fn rules_of(conn: &Connection, place: i64) -> CoreResult<Rules> {
    Ok(conn
        .query_row(
            "SELECT open_requests, any_requests, swaps_need_ok, close_hours, remind_after_hours,
                    publish_by_dow, publish_by_min, usual_need
             FROM schedule_rule WHERE place_id = ?1",
            [place],
            |r| {
                let dow: Option<u32> = r.get(5)?;
                let min: Option<u32> = r.get(6)?;
                Ok(Rules {
                    open_requests: r.get::<_, i64>(0)? != 0,
                    any_requests: r.get::<_, i64>(1)? != 0,
                    swaps_need_ok: r.get::<_, i64>(2)? != 0,
                    close_hours: r.get(3)?,
                    remind_after_hours: r.get(4)?,
                    publish_by: dow.zip(min),
                    usual_need: need_of(&r.get::<_, String>(7)?),
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// The name of the place's closed day, if `day` is one.
pub fn closed_on(conn: &Connection, place: i64, day: &str) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT name FROM place_closed_day WHERE place_id = ?1 AND day = ?2",
            rusqlite::params![place, day],
            |r| r.get(0),
        )
        .optional()?)
}

pub(crate) fn closed_between(
    conn: &Connection,
    place: i64,
    from: &str,
    to: &str,
) -> CoreResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT day, name FROM place_closed_day WHERE place_id = ?1 AND day >= ?2 AND day <= ?3
         ORDER BY day LIMIT 400",
    )?;
    let out = stmt
        .query_map(rusqlite::params![place, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

fn today(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<String> {
    Ok(localtime::local_date(
        ctx.now_ns,
        &schedule::zone(conn, place)?,
    ))
}

/// The rules for a place's planners (`time.manage` there).
pub fn rules(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<PlaceRules> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let from = today(conn, ctx, place)?;
    let to = localtime::add_days(&from, 400).unwrap_or_default();
    Ok(PlaceRules {
        rules: rules_of(conn, place)?,
        closed: closed_between(conn, place, &from, &to)?,
        can_change: access::authorize(conn, ctx, cap::ORG_MANAGE, place).is_ok(),
    })
}

/// Sets a place's rules and its closed days from today on (`org.manage`:
/// Owners and Global Admins). Closed days already past stay as they were.
pub fn set_rules(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    rules: &Rules,
    closed: &[(String, String)],
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, place)?;
    if !(1..=168).contains(&rules.close_hours) || !(1..=168).contains(&rules.remind_after_hours) {
        return Err(CoreError::Invalid("hours are 1 to 168".into()));
    }
    if let Some((d, m)) = rules.publish_by {
        if d > 6 || m > 1439 {
            return Err(CoreError::Invalid("a day is Monday to Sunday".into()));
        }
    }
    if rules.usual_need.iter().any(|n| *n > 500) || closed.len() > 100 {
        return Err(CoreError::Invalid("too many".into()));
    }
    let from = today(conn, ctx, place)?;
    for (day, name) in closed {
        schedule::monday(day)?;
        if day.as_str() < from.as_str() {
            return Err(CoreError::Invalid(format!("{day} has already passed")));
        }
        if name.trim().is_empty() || name.chars().count() > MAX_CLOSED_NAME {
            return Err(CoreError::Invalid("name each closed day".into()));
        }
    }
    conn.execute(
        "INSERT INTO schedule_rule (place_id, open_requests, any_requests, swaps_need_ok,
             close_hours, remind_after_hours, publish_by_dow, publish_by_min, usual_need,
             updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (place_id) DO UPDATE SET open_requests = ?2, any_requests = ?3,
             swaps_need_ok = ?4, close_hours = ?5, remind_after_hours = ?6, publish_by_dow = ?7,
             publish_by_min = ?8, usual_need = ?9, updated_by = ?10, updated_at_ns = ?11",
        rusqlite::params![
            place,
            rules.open_requests,
            rules.any_requests,
            rules.swaps_need_ok,
            rules.close_hours,
            rules.remind_after_hours,
            rules.publish_by.map(|(d, _)| d),
            rules.publish_by.map(|(_, m)| m),
            need_text(&rules.usual_need),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    conn.execute(
        "DELETE FROM place_closed_day WHERE place_id = ?1 AND day >= ?2",
        rusqlite::params![place, from],
    )?;
    for (day, name) in closed {
        conn.execute(
            "INSERT OR REPLACE INTO place_closed_day (place_id, day, name) VALUES (?1, ?2, ?3)",
            rusqlite::params![place, day, name.trim()],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("schedule.rules")
            .node(place)
            .record(&format!("schedule:{place}"))
            .after(
                format!(
                    "{}|{}|{}|{}|{}|{:?}|{}|{}",
                    rules.open_requests,
                    rules.any_requests,
                    rules.swaps_need_ok,
                    rules.close_hours,
                    rules.remind_after_hours,
                    rules.publish_by,
                    need_text(&rules.usual_need),
                    closed.len()
                )
                .as_bytes(),
            ),
    )
    .map(|_| ())
}

// ---------------------------------------------------------------- adding

/// Shifts to add: for a person, or open shifts when `person_id` is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddInput {
    pub place_id: i64,
    pub person_id: Option<i64>,
    /// Any day in the first week.
    pub week_of: String,
    /// 0 = Monday ... 6 = Sunday.
    pub weekdays: Vec<u32>,
    pub start_min: u32,
    pub end_min: u32,
    pub break_min: u32,
    /// Repeat every week up to and including this day.
    pub until: Option<String>,
    pub note: Option<String>,
}

/// What adding would do; everything but `clashes` and `closed` is a warning.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    /// The days a shift would be added on.
    pub days: Vec<String>,
    pub weeks: u32,
    /// The repeat stops at the person's last day.
    pub stops_after: Option<String>,
    pub outside_availability: Vec<String>,
    pub time_off: Vec<String>,
    /// The person already has a shift then (refused).
    pub clashes: Vec<String>,
    /// The place is closed (refused).
    pub closed: Vec<String>,
    /// The person's busiest week with these, in paid minutes.
    pub week_min: u32,
    /// Mondays of weeks over 40 hours.
    pub over_40: Vec<String>,
    /// Days already at or past the usual need: (day, people on, usual need).
    pub crowded: Vec<(String, u32, u32)>,
}

fn length(start: u32, end: u32) -> u32 {
    if end > start {
        end - start
    } else {
        end + 1440 - start
    }
}

/// The days the input covers, in order, before any check.
fn days_of(input: &AddInput) -> CoreResult<(Vec<String>, u32)> {
    let first = schedule::monday(input.week_of.trim())?;
    let mut weekdays = input.weekdays.clone();
    weekdays.sort_unstable();
    weekdays.dedup();
    if weekdays.is_empty() || weekdays.iter().any(|d| *d > 6) {
        return Err(CoreError::Invalid("pick at least one day".into()));
    }
    let weeks = match input.until.as_deref().map(str::trim) {
        None | Some("") => 1,
        Some(until) => {
            let a = localtime::day_number(&first).unwrap_or(0);
            let b = localtime::day_number(until)
                .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
            if b < a {
                return Err(CoreError::Invalid("repeat until a later day".into()));
            }
            let w = (b - a) / 7 + 1;
            if w > MAX_WEEKS {
                return Err(CoreError::Invalid("repeat for at most 26 weeks".into()));
            }
            w
        }
    };
    let until = input
        .until
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty());
    let mut out = Vec::new();
    for w in 0..weeks {
        for d in &weekdays {
            let day = localtime::add_days(&first, w * 7 + i64::from(*d)).unwrap_or_default();
            if until.is_none_or(|u| day.as_str() <= u) {
                out.push(day);
            }
        }
    }
    Ok((out, weeks as u32))
}

/// Has a job at the place on that exact day.
fn works_on(conn: &Connection, person: i64, place: i64, day: &str) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM job WHERE person_id = ?1
             AND coalesce(location_id, company_id) = ?2 AND start_date <= ?3
             AND (end_date IS NULL OR end_date >= ?3))",
        rusqlite::params![person, place, day],
        |r| r.get(0),
    )?)
}

fn on_time_off(conn: &Connection, person: i64, day: &str) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM time_off_request WHERE person_id = ?1
             AND status IN ('waiting', 'approved') AND first_day <= ?2 AND last_day >= ?2)",
        rusqlite::params![person, day],
        |r| r.get(0),
    )?)
}

/// Paid minutes the person is scheduled in the week (Monday first).
fn week_paid(conn: &Connection, person: i64, monday: &str) -> CoreResult<u32> {
    let end = localtime::add_days(monday, 6).unwrap_or_default();
    let ns: i64 = conn.query_row(
        "SELECT coalesce(sum(end_ns - start_ns - break_min * 60000000000), 0) FROM shift
         WHERE person_id = ?1 AND day >= ?2 AND day <= ?3",
        rusqlite::params![person, monday, end],
        |r| r.get(0),
    )?;
    Ok((ns.max(0) as u64 / NS_PER_MIN) as u32)
}

fn people_on(conn: &Connection, place: i64, day: &str) -> CoreResult<u32> {
    Ok(conn.query_row(
        "SELECT count(DISTINCT person_id) FROM shift WHERE place_id = ?1 AND day = ?2",
        rusqlite::params![place, day],
        |r| r.get(0),
    )?)
}

fn instants(
    conn: &Connection,
    place: i64,
    day: &str,
    start: u32,
    end: u32,
) -> CoreResult<(u64, u64)> {
    let tz = schedule::zone(conn, place)?;
    let s = localtime::local_ns(day, start, &tz)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    let e = localtime::local_ns(day, start + length(start, end), &tz)
        .ok_or_else(|| CoreError::Invalid("a date is YYYY-MM-DD".into()))?;
    Ok((s, e))
}

/// What adding these shifts would do, for the dialog's Checks (`time.manage`).
pub fn check(conn: &Connection, ctx: &Ctx, input: &AddInput) -> CoreResult<Checks> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, input.place_id)?;
    if input.start_min > 1439 || input.end_min > 1439 {
        return Err(CoreError::Invalid("a time is 00:00 to 23:59".into()));
    }
    let len = length(input.start_min, input.end_min);
    if len > schedule::MAX_SHIFT_MIN {
        return Err(CoreError::Invalid("a shift is at most 16 hours".into()));
    }
    if input.break_min > 240 || input.break_min >= len {
        return Err(CoreError::Invalid(
            "the break is shorter than the shift".into(),
        ));
    }
    let (all, weeks) = days_of(input)?;
    let rules = rules_of(conn, input.place_id)?;
    let mut c = Checks {
        weeks,
        ..Checks::default()
    };
    let paid = len - input.break_min;
    let mut per_week: Vec<(String, u32)> = Vec::new();
    for day in all {
        if let Some(p) = input.person_id {
            if !works_on(conn, p, input.place_id, &day)? {
                // Past their last day (or before they start): the repeat stops.
                if c.stops_after.is_none() && !c.days.is_empty() {
                    c.stops_after = c.days.last().cloned();
                }
                continue;
            }
        }
        if closed_on(conn, input.place_id, &day)?.is_some() {
            c.closed.push(day.clone());
        }
        let wd = localtime::day_number(&day).map_or(0, localtime::weekday) as usize;
        let need = rules.usual_need[wd];
        let on = people_on(conn, input.place_id, &day)?;
        if need > 0 && on >= need {
            c.crowded.push((day.clone(), on, need));
        }
        if let Some(p) = input.person_id {
            let (s, e) = instants(conn, input.place_id, &day, input.start_min, input.end_min)?;
            let clash: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM shift WHERE person_id = ?1 AND start_ns < ?3
                     AND end_ns > ?2)",
                rusqlite::params![p, s as i64, e as i64],
                |r| r.get(0),
            )?;
            if clash {
                c.clashes.push(day.clone());
            }
            if on_time_off(conn, p, &day)? {
                c.time_off.push(day.clone());
            }
            if crate::availability::fits(conn, p, &day, input.start_min, input.end_min)?
                == Some(false)
            {
                c.outside_availability.push(day.clone());
            }
            let monday = schedule::monday(&day)?;
            match per_week.iter_mut().find(|(m, _)| *m == monday) {
                Some((_, m)) => *m += paid,
                None => {
                    let base = week_paid(conn, p, &monday)?;
                    per_week.push((monday, base + paid));
                }
            }
        }
        c.days.push(day);
    }
    for (monday, min) in per_week {
        c.week_min = c.week_min.max(min);
        if min > WEEK_LIMIT_MIN {
            c.over_40.push(monday);
        }
    }
    Ok(c)
}

fn note_text(n: Option<&str>) -> Option<String> {
    n.map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().take(MAX_NOTE).collect())
}

/// Adds the shifts as drafts (or open shifts), refusing the whole batch if any
/// day clashes with another shift or the place is closed; `publish` publishes
/// the weeks they fall in. Returns the new shift or open shift ids.
pub fn add(conn: &Connection, ctx: &Ctx, input: &AddInput, publish: bool) -> CoreResult<Vec<i64>> {
    let c = check(conn, ctx, input)?;
    if !c.closed.is_empty() {
        return Err(CoreError::Invalid(format!(
            "the place is closed on {}",
            c.closed.join(", ")
        )));
    }
    if !c.clashes.is_empty() {
        return Err(CoreError::Invalid(format!(
            "they already have a shift on {}",
            c.clashes.join(", ")
        )));
    }
    if c.days.is_empty() {
        return Err(CoreError::Invalid(
            "no days left: they don't work here then".into(),
        ));
    }
    let note = note_text(input.note.as_deref());
    let mut ids = Vec::new();
    let mut repeat: Option<i64> = None;
    for day in &c.days {
        match input.person_id {
            None => {
                let id = crate::shift_requests::post_open(
                    conn,
                    ctx,
                    &crate::shift_requests::SlotInput {
                        place_id: input.place_id,
                        day: day.clone(),
                        start_min: input.start_min,
                        end_min: input.end_min,
                        note: note.clone(),
                    },
                )?;
                ids.push(id);
            }
            Some(p) => {
                let id = schedule::save(
                    conn,
                    ctx,
                    &ShiftInput {
                        id: None,
                        place_id: input.place_id,
                        person_id: p,
                        day: day.clone(),
                        start_min: input.start_min,
                        end_min: input.end_min,
                    },
                )?;
                let rid = *repeat.get_or_insert(id);
                conn.execute(
                    "UPDATE shift SET break_min = ?2, note = ?3, repeat_id = ?4 WHERE id = ?1",
                    rusqlite::params![
                        id,
                        input.break_min,
                        note,
                        if c.days.len() > 1 { Some(rid) } else { None }
                    ],
                )?;
                ids.push(id);
            }
        }
    }
    if publish && input.person_id.is_some() {
        let mut weeks: Vec<String> = Vec::new();
        for d in &c.days {
            let m = schedule::monday(d)?;
            if !weeks.contains(&m) {
                weeks.push(m);
            }
        }
        for w in weeks {
            schedule::publish(conn, ctx, input.place_id, &w)?;
        }
    }
    Ok(ids)
}

// ---------------------------------------------------------------- confirming

/// The person confirms their published shifts in the week of `date`, or says
/// what's wrong (the planners at each place get a task). Returns how many
/// shifts it covered.
pub fn confirm_week(
    conn: &Connection,
    ctx: &Ctx,
    date: &str,
    ok: bool,
    note: Option<&str>,
) -> CoreResult<u32> {
    let me = crate::time::caller_person(conn, ctx)?;
    let monday = schedule::monday(date)?;
    let end = localtime::add_days(&monday, 6).unwrap_or_default();
    let mut stmt = conn.prepare_cached(
        "SELECT id, place_id FROM shift WHERE person_id = ?1 AND published = 1
           AND day >= ?2 AND day <= ?3",
    )?;
    let shifts: Vec<(i64, i64)> = stmt
        .query_map(rusqlite::params![me, monday, end], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    if shifts.is_empty() {
        return Err(CoreError::Invalid(
            "you have no published shifts that week".into(),
        ));
    }
    let note = note_text(note);
    if !ok && note.is_none() {
        return Err(CoreError::Invalid("say what's wrong".into()));
    }
    for (id, _) in &shifts {
        if ok {
            conn.execute(
                "UPDATE shift SET confirmed_at_ns = ?2, problem = NULL WHERE id = ?1",
                rusqlite::params![id, ctx.now_ns as i64],
            )?;
        } else {
            conn.execute(
                "UPDATE shift SET confirmed_at_ns = NULL, problem = ?2 WHERE id = ?1",
                rusqlite::params![id, note],
            )?;
        }
    }
    let mut places: Vec<i64> = shifts.iter().map(|(_, p)| *p).collect();
    places.sort_unstable();
    places.dedup();
    let name: String =
        conn.query_row("SELECT display_name FROM person WHERE id = ?1", [me], |r| {
            r.get(0)
        })?;
    for place in places {
        if let Some(rec) = confirm_record(conn, place, me, &monday)? {
            tasks::finish_record(conn, ctx, &rec)?;
        }
        if !ok {
            let title = format!(
                "{name} says something's wrong with their week of {monday}: {}",
                note.as_deref().unwrap_or_default()
            );
            for who in crate::time_fix::managers(conn, ctx, place)? {
                tasks::assign(
                    conn,
                    ctx,
                    &who,
                    &title,
                    &format!("schedule_review:{place}"),
                    Some(place),
                    None,
                )?;
                push::notify(
                    conn,
                    ctx.now_ns,
                    &who,
                    &title,
                    "Open Business OS to fix the schedule.",
                    "/time?tab=schedule",
                )?;
            }
        }
        audit::record(
            conn,
            ctx,
            &audit::Event::ok(if ok {
                "schedule.confirm"
            } else {
                "schedule.confirm_problem"
            })
            .node(place)
            .record(&format!("schedule:{place}"))
            .after(monday.as_bytes()),
        )?;
    }
    Ok(shifts.len() as u32)
}

/// The task record of a planner's "please confirm" nudge, once there was one.
fn confirm_record(
    conn: &Connection,
    place: i64,
    person: i64,
    monday: &str,
) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT rowid FROM schedule_confirm_nudge
             WHERE place_id = ?1 AND person_id = ?2 AND week_start = ?3",
            rusqlite::params![place, person, monday],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .map(|id| format!("schedule_confirm:{id}")))
}

/// One person with published shifts at the place that week who hasn't
/// confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub person_id: i64,
    pub name: String,
    /// What they said is wrong, if anything.
    pub problem: Option<String>,
    /// When the planners can remind them again (`None`: now).
    pub remind_from_ns: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmations {
    pub week_start: String,
    /// People with published shifts at the place that week.
    pub people: u32,
    pub confirmed: u32,
    pub waiting: Vec<Waiting>,
}

/// Who confirmed their published shifts at the place in the week of `date`.
pub fn confirmations(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    date: &str,
) -> CoreResult<Confirmations> {
    access::authorize(conn, ctx, cap::TIME_MANAGE, place)?;
    let monday = schedule::monday(date)?;
    let end = localtime::add_days(&monday, 6).unwrap_or_default();
    let mut stmt = conn.prepare_cached(
        "SELECT s.person_id, p.display_name, min(s.confirmed_at_ns IS NOT NULL), max(s.problem)
         FROM shift s JOIN person p ON p.id = s.person_id
         WHERE s.place_id = ?1 AND s.published = 1 AND s.day >= ?2 AND s.day <= ?3
         GROUP BY s.person_id ORDER BY p.display_name LIMIT 500",
    )?;
    let rows: Vec<(i64, String, bool, Option<String>)> = stmt
        .query_map(rusqlite::params![place, monday, end], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Confirmations {
        week_start: monday.clone(),
        people: rows.len() as u32,
        confirmed: 0,
        waiting: Vec::new(),
    };
    for (person, name, confirmed, problem) in rows {
        if confirmed {
            out.confirmed += 1;
            continue;
        }
        let last: Option<i64> = conn
            .query_row(
                "SELECT reminded_at_ns FROM schedule_confirm_nudge
                 WHERE place_id = ?1 AND person_id = ?2 AND week_start = ?3",
                rusqlite::params![place, person, monday],
                |r| r.get(0),
            )
            .optional()?;
        out.waiting.push(Waiting {
            person_id: person,
            name,
            problem,
            remind_from_ns: last
                .map(|t| t as u64 + NUDGE_EVERY_NS)
                .filter(|t| *t > ctx.now_ns),
        });
    }
    Ok(out)
}

/// A planner reminds one person to confirm the week, at most once every 12
/// hours.
pub fn remind_to_confirm(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    date: &str,
    person: i64,
) -> CoreResult<()> {
    let c = confirmations(conn, ctx, place, date)?;
    let w = c
        .waiting
        .iter()
        .find(|w| w.person_id == person)
        .ok_or_else(|| CoreError::Invalid("they have nothing to confirm that week".into()))?;
    if let Some(t) = w.remind_from_ns {
        let tz = schedule::zone(conn, place)?;
        return Err(CoreError::Invalid(format!(
            "you can remind them again at {}",
            localtime::local_time_hm(t, &tz)
        )));
    }
    conn.execute(
        "INSERT INTO schedule_confirm_nudge (place_id, person_id, week_start, reminded_at_ns)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (place_id, person_id, week_start) DO UPDATE SET reminded_at_ns = ?4",
        rusqlite::params![place, person, c.week_start, ctx.now_ns as i64],
    )?;
    if let Some(who) = schedule::principal_of(conn, person)? {
        let title = format!(
            "Please confirm your shifts for the week of {}",
            c.week_start
        );
        let rec = confirm_record(conn, place, person, &c.week_start)?.unwrap_or_default();
        tasks::finish_record(conn, ctx, &rec)?;
        tasks::assign(conn, ctx, &who, &title, &rec, Some(place), None)?;
        push::notify(
            conn,
            ctx.now_ns,
            &who,
            &title,
            "Open Business OS to confirm.",
            "/time?tab=shifts",
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("schedule.confirm_remind")
            .node(place)
            .record(&format!("schedule:{place}"))
            .after(format!("{person}|{}", c.week_start).as_bytes()),
    )
    .map(|_| ())
}

// ---------------------------------------------------------------- timer

/// Minutes after local midnight now, at the place.
fn local_minute(now_ns: u64, tz: &str) -> u32 {
    let secs = (now_ns / 1_000_000_000) as i64;
    let local = secs + localtime::offset_secs(tz, secs);
    (local.rem_euclid(86_400) / 60) as u32
}

/// The hourly run: once a week, after each place's "publish by" time, the
/// planners get one task if next week still has changes not published.
/// Returns how many places were reminded.
pub fn tick(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let places: Vec<(i64, u32, u32, Option<String>)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT place_id, publish_by_dow, publish_by_min, publish_told_week FROM schedule_rule
             WHERE publish_by_dow IS NOT NULL AND publish_by_min IS NOT NULL LIMIT 1000",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        rows
    };
    let mut n = 0;
    for (place, dow, min, told) in places {
        let tz = schedule::zone(conn, place)?;
        let today = localtime::local_date(now_ns, &tz);
        let monday = schedule::monday(&today)?;
        let wd = localtime::day_number(&today).map_or(0, localtime::weekday) as u32;
        let due = wd > dow || (wd == dow && local_minute(now_ns, &tz) >= min);
        if !due || told.as_deref() == Some(monday.as_str()) {
            continue;
        }
        conn.execute(
            "UPDATE schedule_rule SET publish_told_week = ?2 WHERE place_id = ?1",
            rusqlite::params![place, monday],
        )?;
        let next = localtime::add_days(&monday, 7).unwrap_or_default();
        let end = localtime::add_days(&next, 6).unwrap_or_default();
        let drafts: i64 = conn.query_row(
            "SELECT count(*) FROM shift WHERE place_id = ?1 AND published = 0
               AND day >= ?2 AND day <= ?3",
            rusqlite::params![place, next, end],
            |r| r.get(0),
        )?;
        if drafts == 0 {
            continue;
        }
        let name: String =
            conn.query_row("SELECT name FROM node WHERE id = ?1", [place], |r| r.get(0))?;
        let title = format!(
            "Publish next week's schedule at {name}: {drafts} change{} not published",
            if drafts == 1 { "" } else { "s" }
        );
        for who in crate::time_fix::managers(conn, &ctx, place)? {
            tasks::assign(
                conn,
                &ctx,
                &who,
                &title,
                &format!("schedule_review:{place}"),
                Some(place),
                None,
            )?;
        }
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests;
