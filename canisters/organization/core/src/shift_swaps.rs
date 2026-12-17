//! Shift swaps and give-aways (#596, mockup boards 97 and 100, decision 0077).
//!
//! - **Ask:** a person offers one of their published shifts: a swap for a
//!   coworker's shift, a give-away to a named coworker, or a give-away to anyone
//!   at the place ("Can't make it"), which posts it as an open shift.
//! - **Accept:** a named coworker accepts or declines from their Tasks. A decline
//!   tells the person, who can pick someone else.
//! - **Approve:** then it waits on whoever manages time at the place, never one of
//!   the two people, with the same Remind and timers as shift requests (#595).
//!   Approving moves the shifts in one step; "Offer to someone else" posts the
//!   person's shift as an open shift instead. A taker's request for that open
//!   shift is approved as a shift request, which takes the shift off the giver.
//! - **Out of date:** a shift changed or removed while waiting closes the swap.
//!
//! Hours only: the overtime check shows hours, never pay.

use crate::access::{self, cap};
use crate::schedule;
use crate::shift_requests::{self as sr, hm, names_of};
use crate::{audit, localtime, owners, people, push, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const NS_PER_MIN: u64 = 60 * 1_000_000_000;
const NS_PER_DAY: u64 = 24 * 60 * NS_PER_MIN;
/// A week past this many scheduled minutes is overtime.
pub const WEEK_LIMIT_MIN: u32 = 40 * 60;
const MAX_NOTE: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Swap,
    GiveAway,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Waiting on the coworker.
    Asking,
    Declined,
    /// The coworker said yes; waiting on the approvers.
    Pending,
    /// Posted as an open shift; waiting for a taker.
    Offered,
    Approved,
    SentBack,
    Cancelled,
    OutOfDate,
    Expired,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Asking => "asking",
            Status::Declined => "declined",
            Status::Pending => "pending",
            Status::Offered => "offered",
            Status::Approved => "approved",
            Status::SentBack => "sent_back",
            Status::Cancelled => "cancelled",
            Status::OutOfDate => "out_of_date",
            Status::Expired => "expired",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "declined" => Status::Declined,
            "pending" => Status::Pending,
            "offered" => Status::Offered,
            "approved" => Status::Approved,
            "sent_back" => Status::SentBack,
            "cancelled" => Status::Cancelled,
            "out_of_date" => Status::OutOfDate,
            "expired" => Status::Expired,
            _ => Status::Asking,
        }
    }
    fn open(self) -> bool {
        matches!(self, Status::Asking | Status::Pending | Status::Offered)
    }
}

/// Who gets the person's shift.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Trade for this coworker's shift.
    Swap { their_shift_id: i64 },
    /// Give it to this coworker.
    GiveTo { person_id: i64 },
    /// Give it to anyone at the place: posted as an open shift.
    Anyone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub shift_id: i64,
    pub offer: Offer,
    pub note: Option<String>,
}

/// What an approver does with a swap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Approve,
    SendBack(String),
    /// Post the person's shift as an open shift instead.
    OfferToOthers,
}

/// How an answer or decision ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// A shift changed or was removed while it waited; the swap is closed.
    OutOfDate,
}

/// A shift as it was when the swap was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub shift_id: i64,
    pub day: String,
    pub start_min: u32,
    pub end_min: u32,
    pub start_ns: u64,
    pub end_ns: u64,
}

impl Slot {
    fn minutes(&self) -> u32 {
        ((self.end_ns - self.start_ns) / NS_PER_MIN) as u32
    }
    fn text(&self) -> String {
        format!(
            "{}, {} to {}",
            self.day,
            hm(self.start_min),
            hm(self.end_min)
        )
    }
}

/// One person's week if the swap is approved (approvers only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub person_id: i64,
    pub name: String,
    /// Scheduled minutes in the week of the shift they get, after the swap.
    pub week_min: u32,
    /// Minutes past 40 hours (0 when none).
    pub overtime_min: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swap {
    pub id: i64,
    pub kind: Kind,
    pub place_id: i64,
    pub place_name: String,
    pub from_person: i64,
    pub from_name: String,
    pub from: Slot,
    /// `None`: given to anyone.
    pub to_person: Option<i64>,
    pub to_name: Option<String>,
    /// The coworker's shift in a swap.
    pub to: Option<Slot>,
    pub open_shift_id: Option<i64>,
    pub note: Option<String>,
    pub status: Status,
    pub answer: Option<String>,
    pub accepted_at_ns: Option<u64>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
    pub reminded_at_ns: Option<u64>,
    /// When the person can remind again (`None`: now, or not waiting).
    pub remind_from_ns: Option<u64>,
    /// Who it waits on (waiting on approvers only).
    pub waiting_on: Vec<String>,
    /// The people who get a shift, with their week after it (approvers only).
    pub sides: Vec<Side>,
}

/// The caller's swaps: those they asked, and those asking them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mine {
    pub asked: Vec<Swap>,
    pub to_answer: Vec<Swap>,
}

/// A coworker the caller can offer a shift to, with their shifts to swap for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coworker {
    pub person_id: i64,
    pub name: String,
    pub shifts: Vec<Slot>,
}

// ---------------------------------------------------------------- helpers

fn note_text(n: Option<&str>) -> Option<String> {
    n.map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| n.chars().take(MAX_NOTE).collect())
}

fn record(id: i64) -> String {
    format!("shift_swap:{id}")
}

fn review_record(id: i64) -> String {
    format!("shift_swap_review:{id}")
}

fn finish_tasks(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    tasks::finish_record(conn, ctx, &record(id))?;
    tasks::finish_record(conn, ctx, &review_record(id))?;
    Ok(())
}

fn event(conn: &Connection, ctx: &Ctx, action: &str, place: i64, id: i64) -> CoreResult<()> {
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action).node(place).record(&record(id)),
    )
    .map(|_| ())
}

fn slot_of(s: &schedule::Shift) -> Slot {
    Slot {
        shift_id: s.id,
        day: s.day.clone(),
        start_min: s.start_min,
        end_min: s.end_min,
        start_ns: s.start_ns,
        end_ns: s.end_ns,
    }
}

/// The shift as it is now, if it still matches the copy.
fn still(conn: &Connection, slot: &Slot, person: i64) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM shift WHERE id = ?1 AND person_id = ?2 AND published = 1
             AND start_ns = ?3 AND end_ns = ?4)",
        rusqlite::params![
            slot.shift_id,
            person,
            slot.start_ns as i64,
            slot.end_ns as i64
        ],
        |r| r.get(0),
    )?)
}

/// Another shift of the person overlaps, leaving out the one they give up.
fn overlaps(conn: &Connection, person: i64, slot: &Slot, except: Option<i64>) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM shift WHERE person_id = ?1 AND id != ?2
             AND start_ns < ?4 AND end_ns > ?3)",
        rusqlite::params![
            person,
            except.unwrap_or(0),
            slot.start_ns as i64,
            slot.end_ns as i64
        ],
        |r| r.get(0),
    )?)
}

fn works_at(conn: &Connection, person: i64, place: i64, day: &str) -> CoreResult<bool> {
    Ok(schedule::people_at(conn, place, day)?
        .iter()
        .any(|(id, _)| *id == person))
}

fn name_of(conn: &Connection, person: i64) -> CoreResult<String> {
    Ok(conn.query_row(
        "SELECT display_name FROM person WHERE id = ?1",
        [person],
        |r| r.get(0),
    )?)
}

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

/// A person's week after getting `gets` and giving up `gives`.
fn side(conn: &Connection, person: i64, gets: &Slot, gives: Option<&Slot>) -> CoreResult<Side> {
    let mut week = week_minutes(conn, person, &gets.day)? + gets.minutes();
    if let Some(g) = gives {
        if schedule::monday(&g.day)? == schedule::monday(&gets.day)? {
            week = week.saturating_sub(g.minutes());
        }
    }
    Ok(Side {
        person_id: person,
        name: name_of(conn, person)?,
        week_min: week,
        overtime_min: week.saturating_sub(WEEK_LIMIT_MIN),
    })
}

/// A sheet already sent in or approved for the shift's week.
fn locked(conn: &Connection, person: i64, place: i64, slot: &Slot) -> CoreResult<bool> {
    crate::timesheet::locked(conn, person, place, slot.start_ns)
}

/// People who can approve at the place: never one of the two people.
fn approvers(conn: &Connection, ctx: &Ctx, w: &Swap) -> CoreResult<Vec<String>> {
    let mut theirs = vec![schedule::principal_of(conn, w.from_person)?];
    if let Some(p) = w.to_person {
        theirs.push(schedule::principal_of(conn, p)?);
    }
    Ok(crate::time_fix::managers(conn, ctx, w.place_id)?
        .into_iter()
        .filter(|p| !theirs.iter().any(|t| t.as_ref() == Some(p)))
        .collect())
}

fn tell(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    place: i64,
    rec: &str,
    title: &str,
) -> CoreResult<()> {
    if let Some(who) = schedule::principal_of(conn, person)? {
        tasks::assign(conn, ctx, &who, title, rec, Some(place), None)?;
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

fn tell_approvers(conn: &Connection, ctx: &Ctx, w: &Swap, title: &str) -> CoreResult<u32> {
    let mut n = 0;
    for who in approvers(conn, ctx, w)? {
        tasks::assign(
            conn,
            ctx,
            &who,
            title,
            &review_record(w.id),
            Some(w.place_id),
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

/// What the approvers and the person read: "Hannah gives Lily the shift on …".
fn summary(w: &Swap) -> String {
    match (w.kind, &w.to) {
        (Kind::Swap, Some(to)) => format!(
            "{} and {} swap {} for {}",
            w.from_name,
            w.to_name.as_deref().unwrap_or("a coworker"),
            w.from.text(),
            to.text()
        ),
        _ => match &w.to_name {
            Some(n) => format!("{} gives {n} the shift on {}", w.from_name, w.from.text()),
            None => format!("{} gives away the shift on {}", w.from_name, w.from.text()),
        },
    }
}

const SELECT: &str = "SELECT w.id, w.kind, w.place_id, n.name, w.from_person, f.display_name,
        w.from_shift, w.from_day, w.from_start_min, w.from_end_min, w.from_start_ns, w.from_end_ns,
        w.to_person, t.display_name, w.to_shift, w.to_day, w.to_start_min, w.to_end_min,
        w.to_start_ns, w.to_end_ns, w.open_shift_id, w.note, w.status, w.answer,
        w.accepted_at_ns, w.created_at_ns, w.decided_at_ns, w.reminded_at_ns
     FROM shift_swap w JOIN node n ON n.id = w.place_id JOIN person f ON f.id = w.from_person
     LEFT JOIN person t ON t.id = w.to_person";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Swap> {
    let ns = |i: usize| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(i)?.map(|v| v as u64))
    };
    let to = match r.get::<_, Option<i64>>(14)? {
        Some(shift_id) => Some(Slot {
            shift_id,
            day: r.get(15)?,
            start_min: r.get(16)?,
            end_min: r.get(17)?,
            start_ns: r.get::<_, i64>(18)? as u64,
            end_ns: r.get::<_, i64>(19)? as u64,
        }),
        None => None,
    };
    Ok(Swap {
        id: r.get(0)?,
        kind: if r.get::<_, String>(1)? == "swap" {
            Kind::Swap
        } else {
            Kind::GiveAway
        },
        place_id: r.get(2)?,
        place_name: r.get(3)?,
        from_person: r.get(4)?,
        from_name: r.get(5)?,
        from: Slot {
            shift_id: r.get(6)?,
            day: r.get(7)?,
            start_min: r.get(8)?,
            end_min: r.get(9)?,
            start_ns: r.get::<_, i64>(10)? as u64,
            end_ns: r.get::<_, i64>(11)? as u64,
        },
        to_person: r.get(12)?,
        to_name: r.get(13)?,
        to,
        open_shift_id: r.get(20)?,
        note: r.get(21)?,
        status: Status::from_key(&r.get::<_, String>(22)?),
        answer: r.get(23)?,
        accepted_at_ns: ns(24)?,
        created_at_ns: r.get::<_, i64>(25)? as u64,
        decided_at_ns: ns(26)?,
        reminded_at_ns: ns(27)?,
        remind_from_ns: None,
        waiting_on: Vec::new(),
        sides: Vec::new(),
    })
}

fn get(conn: &Connection, id: i64) -> CoreResult<Swap> {
    conn.query_row(&format!("{SELECT} WHERE w.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("shift swap {id}")))
}

fn set_status(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    status: Status,
    answer: Option<&str>,
) -> CoreResult<()> {
    conn.execute(
        "UPDATE shift_swap SET status = ?2, answer = coalesce(?3, answer), decided_by = ?4,
             decided_at_ns = ?5 WHERE id = ?1",
        rusqlite::params![id, status.key(), answer, &ctx.actor, ctx.now_ns as i64],
    )?;
    Ok(())
}

/// Both shifts still as they were.
fn current(conn: &Connection, w: &Swap) -> CoreResult<bool> {
    if !still(conn, &w.from, w.from_person)? {
        return Ok(false);
    }
    match (&w.to, w.to_person) {
        (Some(to), Some(p)) => still(conn, to, p),
        _ => Ok(true),
    }
}

/// Closes a swap whose shifts changed and tells the people in it.
fn close_out_of_date(conn: &Connection, ctx: &Ctx, w: &Swap) -> CoreResult<Outcome> {
    set_status(conn, ctx, w.id, Status::OutOfDate, Some("Out of date"))?;
    finish_tasks(conn, ctx, w.id)?;
    if let Some(open) = w.open_shift_id {
        sr::withdraw_open(conn, ctx, open, "The shift changed")?;
    }
    let title = format!(
        "Your swap for {} is out of date: a shift changed",
        w.from.text()
    );
    tell(conn, ctx, w.from_person, w.place_id, &record(w.id), &title)?;
    if let Some(p) = w.to_person {
        if w.status == Status::Pending {
            tell(conn, ctx, p, w.place_id, &record(w.id), &title)?;
        }
    }
    event(
        conn,
        ctx,
        "schedule.shift_swap_out_of_date",
        w.place_id,
        w.id,
    )?;
    Ok(Outcome::OutOfDate)
}

/// Posts the person's shift as an open shift tied to the swap.
fn post_for_anyone(conn: &Connection, ctx: &Ctx, w: &Swap) -> CoreResult<i64> {
    conn.execute(
        "INSERT INTO open_shift (place_id, day, start_min, end_min, start_ns, end_ns, note,
             created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            w.place_id,
            w.from.day,
            w.from.start_min,
            w.from.end_min,
            w.from.start_ns as i64,
            w.from.end_ns as i64,
            format!("{} can't make it", w.from_name),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let open = conn.last_insert_rowid();
    conn.execute(
        "UPDATE shift_swap SET open_shift_id = ?2, status = 'offered' WHERE id = ?1",
        rusqlite::params![w.id, open],
    )?;
    crate::availability::alert_open(
        conn,
        ctx,
        w.place_id,
        &w.place_name,
        &w.from.day,
        w.from.start_min,
        w.from.end_min,
    )?;
    Ok(open)
}

// ---------------------------------------------------------------- asking

/// The caller offers one of their published shifts. Returns the swap id.
pub fn ask(conn: &Connection, ctx: &Ctx, input: &Input) -> CoreResult<i64> {
    let me = crate::time::caller_person(conn, ctx)?;
    let mine = schedule::get(conn, input.shift_id)
        .ok()
        .filter(|s| s.person_id == me && s.published)
        .ok_or_else(|| CoreError::NotFound("that shift isn't one of yours".into()))?;
    let place = mine.place_id;
    let from = slot_of(&mine);
    let rules = crate::schedule_plan::rules_of(conn, place)?;
    if from.start_ns < ctx.now_ns.saturating_add(rules.close_before_ns()) {
        return Err(CoreError::Invalid(format!(
            "swaps close {} hours before the shift; ask your manager directly",
            rules.close_hours
        )));
    }
    if locked(conn, me, place, &from)? {
        return Err(CoreError::Invalid(
            "that week's timesheet is already in; ask your manager".into(),
        ));
    }
    let busy: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM shift_swap WHERE status IN ('asking', 'pending', 'offered')
             AND (from_shift = ?1 OR to_shift = ?1))",
        [input.shift_id],
        |r| r.get(0),
    )?;
    if busy {
        return Err(CoreError::Invalid(
            "that shift already has a swap waiting".into(),
        ));
    }
    let waiting: i64 = conn.query_row(
        "SELECT count(*) FROM shift_swap WHERE from_person = ?1
             AND status IN ('asking', 'pending', 'offered')",
        [me],
        |r| r.get(0),
    )?;
    if waiting >= sr::MAX_PENDING {
        return Err(CoreError::Invalid(
            "you have 10 swaps waiting; wait for an answer first".into(),
        ));
    }
    let (kind, to_person, to) = match &input.offer {
        Offer::Anyone => (Kind::GiveAway, None, None),
        Offer::GiveTo { person_id } => (Kind::GiveAway, Some(*person_id), None),
        Offer::Swap { their_shift_id } => {
            let theirs = schedule::get(conn, *their_shift_id)
                .ok()
                .filter(|s| s.published && s.place_id == place)
                .ok_or_else(|| CoreError::NotFound("that shift isn't on the schedule".into()))?;
            (Kind::Swap, Some(theirs.person_id), Some(slot_of(&theirs)))
        }
    };
    if let Some(p) = to_person {
        if p == me {
            return Err(CoreError::Invalid("pick a coworker".into()));
        }
        if !works_at(conn, p, place, &from.day)? || !works_at(conn, me, place, &from.day)? {
            return Err(CoreError::Invalid(
                "you can swap only with someone who works at this place".into(),
            ));
        }
        if overlaps(conn, p, &from, to.as_ref().map(|t| t.shift_id))? {
            return Err(CoreError::Invalid(
                "they already have a shift at that time".into(),
            ));
        }
        if locked(conn, p, place, &from)? {
            return Err(CoreError::Invalid(
                "that week's timesheet is already in; ask your manager".into(),
            ));
        }
    }
    if let Some(t) = &to {
        if t.start_ns < ctx.now_ns.saturating_add(rules.close_before_ns()) {
            return Err(CoreError::Invalid(format!(
                "their shift starts within {} hours; pick another",
                rules.close_hours
            )));
        }
        if !works_at(conn, me, place, &t.day)? {
            return Err(CoreError::Invalid(
                "you don't work at this place that day".into(),
            ));
        }
        if overlaps(conn, me, t, Some(from.shift_id))? {
            return Err(CoreError::Invalid(
                "you already have a shift at that time".into(),
            ));
        }
        if locked(conn, me, place, t)? || locked(conn, to_person.unwrap_or(0), place, t)? {
            return Err(CoreError::Invalid(
                "that week's timesheet is already in; ask your manager".into(),
            ));
        }
        let busy: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM shift_swap WHERE status IN ('asking', 'pending', 'offered')
                 AND (from_shift = ?1 OR to_shift = ?1))",
            [t.shift_id],
            |r| r.get(0),
        )?;
        if busy {
            return Err(CoreError::Invalid(
                "their shift already has a swap waiting".into(),
            ));
        }
    }
    conn.execute(
        "INSERT INTO shift_swap (kind, place_id, from_person, from_shift, from_day, from_start_min,
             from_end_min, from_start_ns, from_end_ns, to_person, to_shift, to_day, to_start_min,
             to_end_min, to_start_ns, to_end_ns, note, status, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
             'asking', ?18, ?19)",
        rusqlite::params![
            if kind == Kind::Swap {
                "swap"
            } else {
                "give_away"
            },
            place,
            me,
            from.shift_id,
            from.day,
            from.start_min,
            from.end_min,
            from.start_ns as i64,
            from.end_ns as i64,
            to_person,
            to.as_ref().map(|t| t.shift_id),
            to.as_ref().map(|t| t.day.clone()),
            to.as_ref().map(|t| t.start_min),
            to.as_ref().map(|t| t.end_min),
            to.as_ref().map(|t| t.start_ns as i64),
            to.as_ref().map(|t| t.end_ns as i64),
            note_text(input.note.as_deref()),
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let w = get(conn, id)?;
    event(conn, ctx, "schedule.shift_swap_ask", place, id)?;
    match to_person {
        None => {
            post_for_anyone(conn, ctx, &w)?;
        }
        Some(p) => {
            let title = match &w.to {
                Some(t) => format!(
                    "{} asks to swap their shift on {} for yours on {}",
                    w.from_name,
                    w.from.text(),
                    t.text()
                ),
                None => format!(
                    "{} asks you to take their shift on {}",
                    w.from_name,
                    w.from.text()
                ),
            };
            tell(conn, ctx, p, place, &record(id), &title)?;
        }
    }
    Ok(id)
}

/// The named coworker accepts (it then waits on the approvers) or declines (the
/// person is told and can pick someone else).
pub fn answer(conn: &Connection, ctx: &Ctx, id: i64, accept: bool) -> CoreResult<Outcome> {
    let w = get(conn, id)?;
    let me = crate::time::caller_person(conn, ctx)?;
    if w.to_person != Some(me) {
        return Err(CoreError::NotFound(format!("shift swap {id}")));
    }
    if w.status != Status::Asking {
        return Err(CoreError::Invalid("that swap was already answered".into()));
    }
    if !current(conn, &w)? {
        return close_out_of_date(conn, ctx, &w);
    }
    tasks::finish_record(conn, ctx, &record(id))?;
    let me_name = w.to_name.clone().unwrap_or_default();
    if accept {
        if overlaps(conn, me, &w.from, w.to.as_ref().map(|t| t.shift_id))? {
            return Err(CoreError::Invalid(
                "you already have a shift at that time".into(),
            ));
        }
        conn.execute(
            "UPDATE shift_swap SET status = 'pending', accepted_at_ns = ?2 WHERE id = ?1",
            rusqlite::params![id, ctx.now_ns as i64],
        )?;
        event(conn, ctx, "schedule.shift_swap_accept", w.place_id, id)?;
        if !crate::schedule_plan::rules_of(conn, w.place_id)?.swaps_need_ok {
            return approve(conn, ctx, &w);
        }
        tell_approvers(
            conn,
            ctx,
            &w,
            &format!("{}; {me_name} said yes", summary(&w)),
        )?;
    } else {
        set_status(conn, ctx, id, Status::Declined, None)?;
        event(conn, ctx, "schedule.shift_swap_decline", w.place_id, id)?;
        tell(
            conn,
            ctx,
            w.from_person,
            w.place_id,
            &record(id),
            &format!(
                "{me_name} can't take your shift on {}; you can pick someone else",
                w.from.text()
            ),
        )?;
    }
    Ok(Outcome::Done)
}

/// Moves the shifts once nothing stands in the way (a manager's approval, or
/// the coworker's yes where the place's swaps don't need a manager).
fn approve(conn: &Connection, ctx: &Ctx, w: &Swap) -> CoreResult<Outcome> {
    let id = w.id;
    let to_person = w.to_person.unwrap_or_default();
    // Still allowed: both work there, no new overlap, no sheet in.
    if !works_at(conn, to_person, w.place_id, &w.from.day)?
        || w.to
            .as_ref()
            .map(|t| works_at(conn, w.from_person, w.place_id, &t.day))
            .transpose()?
            == Some(false)
    {
        return close_out_of_date(conn, ctx, w);
    }
    if overlaps(conn, to_person, &w.from, w.to.as_ref().map(|t| t.shift_id))?
        || w.to
            .as_ref()
            .map(|t| overlaps(conn, w.from_person, t, Some(w.from.shift_id)))
            .transpose()?
            == Some(true)
    {
        return Err(CoreError::Invalid(
            "someone now has another shift at that time".into(),
        ));
    }
    if locked(conn, to_person, w.place_id, &w.from)?
        || locked(conn, w.from_person, w.place_id, &w.from)?
    {
        return Err(CoreError::Invalid(
            "that week's timesheet is already in".into(),
        ));
    }
    move_shift(conn, ctx, w.from.shift_id, to_person)?;
    if let Some(t) = &w.to {
        move_shift(conn, ctx, t.shift_id, w.from_person)?;
    }
    set_status(conn, ctx, id, Status::Approved, None)?;
    finish_tasks(conn, ctx, id)?;
    event(conn, ctx, "schedule.shift_swap_approve", w.place_id, id)?;
    let title = format!("Approved: {}", summary(w));
    tell(conn, ctx, w.from_person, w.place_id, &record(id), &title)?;
    tell(conn, ctx, to_person, w.place_id, &record(id), &title)?;
    Ok(Outcome::Done)
}

/// An approver approves (the shifts move in one step), sends it back with a
/// note, or offers the person's shift to everyone at the place.
pub fn decide(conn: &Connection, ctx: &Ctx, id: i64, decision: &Decision) -> CoreResult<Outcome> {
    let w = get(conn, id)?;
    access::authorize(conn, ctx, cap::TIME_MANAGE, w.place_id)?;
    if let Some(me) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(p, _, _)| p) {
        if me == w.from_person || Some(me) == w.to_person {
            return Err(CoreError::Denied(
                "a swap you're in goes to another manager".into(),
            ));
        }
    }
    if w.status != Status::Pending {
        return Err(CoreError::Invalid("that swap was already answered".into()));
    }
    if !current(conn, &w)? {
        return close_out_of_date(conn, ctx, &w);
    }
    let to_person = w.to_person.unwrap_or_default();
    match decision {
        Decision::Approve => {
            let o = approve(conn, ctx, &w)?;
            if o != Outcome::Done {
                return Ok(o);
            }
        }
        Decision::SendBack(note) => {
            let note = note_text(Some(note))
                .ok_or_else(|| CoreError::Invalid("say why you're sending it back".into()))?;
            set_status(conn, ctx, id, Status::SentBack, Some(&note))?;
            finish_tasks(conn, ctx, id)?;
            event(conn, ctx, "schedule.shift_swap_send_back", w.place_id, id)?;
            let title = format!("Sent back: {}: {note}", summary(&w));
            tell(conn, ctx, w.from_person, w.place_id, &record(id), &title)?;
            tell(conn, ctx, to_person, w.place_id, &record(id), &title)?;
        }
        Decision::OfferToOthers => {
            finish_tasks(conn, ctx, id)?;
            post_for_anyone(conn, ctx, &w)?;
            conn.execute(
                "UPDATE shift_swap SET answer = 'Offered to everyone at the place' WHERE id = ?1",
                [id],
            )?;
            event(conn, ctx, "schedule.shift_swap_offer", w.place_id, id)?;
            tell(
                conn,
                ctx,
                w.from_person,
                w.place_id,
                &record(id),
                &format!(
                    "Your shift on {} is offered to everyone at {}; it stays yours until someone takes it",
                    w.from.text(),
                    w.place_name
                ),
            )?;
            tell(
                conn,
                ctx,
                to_person,
                w.place_id,
                &record(id),
                &format!(
                    "The swap with {} for {} went to everyone at {} instead",
                    w.from_name,
                    w.from.text(),
                    w.place_name
                ),
            )?;
        }
    }
    Ok(Outcome::Done)
}

/// Gives a published shift to another person; it stays published.
fn move_shift(conn: &Connection, ctx: &Ctx, shift: i64, to: i64) -> CoreResult<()> {
    conn.execute(
        "UPDATE shift SET person_id = ?2, published = 1, start_reminded = 0, end_reminded = 0,
             updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1",
        rusqlite::params![shift, to, &ctx.actor, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &format!("shift:{shift}"))?;
    Ok(())
}

/// Called when a taker's request for an open shift is approved: a swap that
/// posted it takes the shift off the giver, who is told.
pub(crate) fn open_filled(conn: &Connection, ctx: &Ctx, open: i64, taker: i64) -> CoreResult<()> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM shift_swap WHERE open_shift_id = ?1 AND status = 'offered'",
            [open],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = found else {
        return Ok(());
    };
    let w = get(conn, id)?;
    if still(conn, &w.from, w.from_person)? {
        conn.execute("DELETE FROM shift WHERE id = ?1", [w.from.shift_id])?;
        tasks::finish_record(conn, ctx, &format!("shift:{}", w.from.shift_id))?;
    }
    conn.execute(
        "UPDATE shift_swap SET status = 'approved', decided_by = ?2, decided_at_ns = ?3
         WHERE id = ?1",
        rusqlite::params![id, &ctx.actor, ctx.now_ns as i64],
    )?;
    finish_tasks(conn, ctx, id)?;
    event(conn, ctx, "schedule.shift_swap_taken", w.place_id, id)?;
    let taker = name_of(conn, taker)?;
    tell(
        conn,
        ctx,
        w.from_person,
        w.place_id,
        &record(id),
        &format!("{taker} takes your shift on {}", w.from.text()),
    )
}

/// Called when a manager takes down an open shift: a give-away that posted it
/// closes and the shift stays with its person, who is told.
pub(crate) fn open_removed(conn: &Connection, ctx: &Ctx, open: i64) -> CoreResult<()> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT id FROM shift_swap WHERE open_shift_id = ?1 AND status = 'offered'",
            [open],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = found else {
        return Ok(());
    };
    let w = get(conn, id)?;
    set_status(
        conn,
        ctx,
        id,
        Status::SentBack,
        Some("The open shift was taken down"),
    )?;
    finish_tasks(conn, ctx, id)?;
    event(conn, ctx, "schedule.shift_swap_send_back", w.place_id, id)?;
    tell(
        conn,
        ctx,
        w.from_person,
        w.place_id,
        &record(id),
        &format!(
            "Your shift on {} is no longer offered; it stays with you",
            w.from.text()
        ),
    )
}

/// The person takes back a swap that is still waiting; an open shift it posted
/// comes down.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let w = own_open(conn, ctx, id)?;
    set_status(conn, ctx, id, Status::Cancelled, None)?;
    finish_tasks(conn, ctx, id)?;
    if let (Status::Offered, Some(open)) = (w.status, w.open_shift_id) {
        sr::withdraw_open(conn, ctx, open, "The shift is no longer offered")?;
    }
    event(conn, ctx, "schedule.shift_swap_cancel", w.place_id, id)
}

fn own_open(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Swap> {
    let w = get(conn, id)?;
    if w.from_person != crate::time::caller_person(conn, ctx)? {
        return Err(CoreError::NotFound(format!("shift swap {id}")));
    }
    if !w.status.open() {
        return Err(CoreError::Invalid("that swap was already answered".into()));
    }
    Ok(w)
}

/// The person reminds the approvers (waiting on them only), at most once every
/// 12 hours. Returns how many people were reminded.
pub fn remind(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<u32> {
    let w = own_open(conn, ctx, id)?;
    if w.status != Status::Pending {
        return Err(CoreError::Invalid(
            "you can remind once your coworker said yes".into(),
        ));
    }
    if let Some(t) = w.reminded_at_ns {
        if ctx.now_ns < t + sr::REMIND_EVERY_NS {
            let tz = schedule::zone(conn, w.place_id)?;
            return Err(CoreError::Invalid(format!(
                "you can remind again at {}",
                localtime::local_time_hm(t + sr::REMIND_EVERY_NS, &tz)
            )));
        }
    }
    conn.execute(
        "UPDATE shift_swap SET reminded_at_ns = ?2 WHERE id = ?1",
        rusqlite::params![id, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &review_record(id))?;
    let n = tell_approvers(
        conn,
        ctx,
        &w,
        &format!("Reminder from {}: {}", w.from_name, summary(&w)),
    )?;
    event(conn, ctx, "schedule.shift_swap_remind", w.place_id, id)?;
    Ok(n)
}

// ---------------------------------------------------------------- lists

fn with_waiting(conn: &Connection, ctx: &Ctx, mut w: Swap) -> CoreResult<Swap> {
    if w.status == Status::Pending {
        w.waiting_on = names_of(conn, ctx.now_ns, &approvers(conn, ctx, &w)?)?;
        w.remind_from_ns = w
            .reminded_at_ns
            .map(|t| t + sr::REMIND_EVERY_NS)
            .filter(|t| *t > ctx.now_ns);
    }
    Ok(w)
}

/// The caller's swaps: those they asked (waiting, or from the last 30 days) and
/// those waiting on their answer.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Mine> {
    let Some((me, _, _)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Mine {
            asked: Vec::new(),
            to_answer: Vec::new(),
        });
    };
    let since = ctx.now_ns.saturating_sub(30 * NS_PER_DAY) as i64;
    let asked: Vec<Swap> = {
        let mut stmt = conn.prepare_cached(&format!(
            "{SELECT} WHERE w.from_person = ?1
               AND (w.status IN ('asking', 'pending', 'offered') OR w.created_at_ns >= ?2)
             ORDER BY w.status NOT IN ('asking', 'pending', 'offered'), w.from_start_ns LIMIT 50"
        ))?;
        let rows = stmt
            .query_map(rusqlite::params![me, since], row)?
            .collect::<Result<_, _>>()?;
        rows
    };
    let to_answer: Vec<Swap> = {
        let mut stmt = conn.prepare_cached(&format!(
            "{SELECT} WHERE w.to_person = ?1 AND w.status = 'asking'
             ORDER BY w.from_start_ns LIMIT 50"
        ))?;
        let rows = stmt.query_map([me], row)?.collect::<Result<_, _>>()?;
        rows
    };
    Ok(Mine {
        asked: asked
            .into_iter()
            .map(|w| with_waiting(conn, ctx, w))
            .collect::<CoreResult<_>>()?,
        to_answer,
    })
}

/// Swaps waiting on the caller: at places where they manage time, never one
/// they're in. With each receiving person's week after it.
pub fn to_approve(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Swap>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let me = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(p, _, _)| p);
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE w.status = 'pending' ORDER BY w.accepted_at_ns LIMIT 200"
    ))?;
    let all: Vec<Swap> = stmt.query_map([], row)?.collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for mut w in all {
        if me.is_some_and(|m| m == w.from_person || Some(m) == w.to_person)
            || !access::grants_allow(
                &grants,
                cap::TIME_MANAGE,
                &access::ancestors(conn, w.place_id)?,
            )
        {
            continue;
        }
        if let Some(p) = w.to_person {
            w.sides.push(side(conn, p, &w.from, w.to.as_ref())?);
        }
        if let Some(t) = &w.to {
            w.sides.push(side(conn, w.from_person, t, Some(&w.from))?);
        }
        out.push(w);
    }
    Ok(out)
}

/// Coworkers the caller can offer one of their shifts to, with each one's
/// published shifts that week at the place (to swap for).
pub fn options(conn: &Connection, ctx: &Ctx, shift_id: i64) -> CoreResult<Vec<Coworker>> {
    let me = crate::time::caller_person(conn, ctx)?;
    let mine = schedule::get(conn, shift_id)
        .ok()
        .filter(|s| s.person_id == me)
        .ok_or_else(|| CoreError::NotFound("that shift isn't one of yours".into()))?;
    let week = schedule::monday(&mine.day)?;
    let end = localtime::add_days(&week, 6).unwrap_or_default();
    let rules = crate::schedule_plan::rules_of(conn, mine.place_id)?;
    let close = ctx.now_ns.saturating_add(rules.close_before_ns()) as i64;
    let mut stmt = conn.prepare_cached(
        "SELECT id, day, start_min, end_min, start_ns, end_ns FROM shift
         WHERE person_id = ?1 AND place_id = ?2 AND published = 1 AND day >= ?3 AND day <= ?4
           AND start_ns > ?5 ORDER BY start_ns LIMIT 14",
    )?;
    let mut out = Vec::new();
    for (person, name) in schedule::people_at(conn, mine.place_id, &mine.day)? {
        if person == me {
            continue;
        }
        let shifts = stmt
            .query_map(
                rusqlite::params![person, mine.place_id, week, end, close],
                |r| {
                    Ok(Slot {
                        shift_id: r.get(0)?,
                        day: r.get(1)?,
                        start_min: r.get(2)?,
                        end_min: r.get(3)?,
                        start_ns: r.get::<_, i64>(4)? as u64,
                        end_ns: r.get::<_, i64>(5)? as u64,
                    })
                },
            )?
            .collect::<Result<_, _>>()?;
        out.push(Coworker {
            person_id: person,
            name,
            shifts,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- timers

/// What one hourly run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tick {
    pub expired: u32,
    pub reminded: u32,
    pub owner_told: u32,
}

/// The hourly run: closes open swaps 24 hours before the first shift (an offered
/// shift nobody took stays with its person, who is told), reminds the approvers
/// once after 24 hours and tells the owners once after 2 business days.
pub fn tick(conn: &Connection, now_ns: u64) -> CoreResult<Tick> {
    let ctx = Ctx::system(now_ns);
    let mut done = Tick::default();
    let flags: Vec<(i64, bool, bool)> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, auto_reminded, owner_told FROM shift_swap
             WHERE status IN ('asking', 'pending', 'offered') ORDER BY id LIMIT 1000",
        )?;
        let rows = stmt
            .query_map([], |q| Ok((q.get(0)?, q.get(1)?, q.get(2)?)))?
            .collect::<Result<_, _>>()?;
        rows
    };
    let tz = crate::home::org_time_zone(conn)?;
    let today = localtime::day_number(&localtime::local_date(now_ns, &tz)).unwrap_or(0);
    for (id, auto_reminded, owner_told) in flags {
        let w = get(conn, id)?;
        let first =
            w.to.as_ref()
                .map_or(w.from.start_ns, |t| t.start_ns.min(w.from.start_ns));
        let rules = crate::schedule_plan::rules_of(conn, w.place_id)?;
        if first < now_ns.saturating_add(rules.close_before_ns()) {
            set_status(conn, &ctx, id, Status::Expired, None)?;
            finish_tasks(conn, &ctx, id)?;
            if let Some(open) = w.open_shift_id {
                sr::withdraw_open(conn, &ctx, open, "Nobody took the shift in time")?;
            }
            let title = if w.status == Status::Offered {
                format!(
                    "Nobody took your shift on {}; it stays with you",
                    w.from.text()
                )
            } else {
                format!(
                    "Your swap for {} wasn't answered in time; it stays with you",
                    w.from.text()
                )
            };
            tell(conn, &ctx, w.from_person, w.place_id, &record(id), &title)?;
            event(conn, &ctx, "schedule.shift_swap_expire", w.place_id, id)?;
            done.expired += 1;
            continue;
        }
        if w.status != Status::Pending {
            continue;
        }
        let since = w.accepted_at_ns.unwrap_or(w.created_at_ns);
        if !auto_reminded && now_ns >= since + rules.remind_after_ns() {
            conn.execute(
                "UPDATE shift_swap SET auto_reminded = 1 WHERE id = ?1",
                [id],
            )?;
            tell_approvers(
                conn,
                &ctx,
                &w,
                &format!("Still waiting for an answer: {}", summary(&w)),
            )?;
            done.reminded += 1;
        }
        let asked = localtime::day_number(&localtime::local_date(since, &tz)).unwrap_or(today);
        if !owner_told && today >= tasks::add_business_days(asked, sr::OWNER_AFTER_BUSINESS_DAYS) {
            conn.execute("UPDATE shift_swap SET owner_told = 1 WHERE id = ?1", [id])?;
            let title = format!(
                "A swap has waited 2 business days at {}: {}",
                w.place_name,
                summary(&w)
            );
            let skip = [
                schedule::principal_of(conn, w.from_person)?,
                match w.to_person {
                    Some(p) => schedule::principal_of(conn, p)?,
                    None => None,
                },
            ];
            for who in owners::owner_principals(conn, now_ns)? {
                if !skip.iter().any(|s| s.as_ref() == Some(&who)) {
                    tasks::assign(
                        conn,
                        &ctx,
                        &who,
                        &title,
                        &review_record(id),
                        Some(w.place_id),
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
