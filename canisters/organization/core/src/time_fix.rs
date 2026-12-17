//! Forgotten punches (#459, mockup board 58; the owner approved them in the
//! project thread on 2026-12-15).
//!
//! - **Undo:** for one minute after a clock-in or clock-out, the person takes it
//!   back as if it never happened. It doesn't count toward the day's punches.
//! - **Fix my time:** a person asks for new times on one of their entries, or for
//!   a shift they didn't clock at all, with a reason. Someone with `time.manage`
//!   at the place approves it (the times change then) or sends it back.
//! - **Busy days:** a day with more clock-ins and outs than the place allows
//!   (default 6) is flagged for the manager. Nothing is ever blocked.
//! - **Rules:** Owners and Global Admins (`org.manage`) set the numbers for a
//!   place and the places below it; the automatic clock-out limit (#460) and the
//!   on-time grace for Team hours (#535) live here too.

use crate::access::{self, cap};
use crate::localtime;
use crate::people;
use crate::time;
use crate::{audit, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;

const NS_PER_SEC: u64 = 1_000_000_000;
const NS_PER_HOUR: u64 = 3_600 * NS_PER_SEC;
const NS_PER_DAY: u64 = 24 * NS_PER_HOUR;
/// How long after a tap Undo works.
pub const UNDO_NS: u64 = 60 * NS_PER_SEC;
/// Open fixes one person can have waiting.
pub const MAX_PENDING: i64 = 10;
/// Longest shift a fix may add or set: 24 hours.
pub const MAX_SHIFT_NS: u64 = 24 * NS_PER_HOUR;
const MAX_REASON: usize = 300;

/// The rules a place follows. Defaults: 12 hours, 6 punches, 7 days, 5 minutes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub auto_out_hours: u32,
    pub busy_punches: u32,
    pub fix_days: u32,
    /// Minutes after a shift's start that still count as on time (#535).
    pub late_grace_min: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            auto_out_hours: 12,
            busy_punches: 6,
            fix_days: 7,
            late_grace_min: 5,
        }
    }
}

/// A place's own setting; `None` follows the place above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuleSetting {
    pub auto_out_hours: Option<u32>,
    pub busy_punches: Option<u32>,
    pub fix_days: Option<u32>,
    pub late_grace_min: Option<u32>,
}

/// The rules at a place: each number from the nearest place that sets it.
pub fn rules_at(conn: &Connection, place: i64) -> CoreResult<Rules> {
    let mut r = RuleSetting::default();
    for node in access::ancestors(conn, place)? {
        if let Some(s) = own_setting(conn, node)? {
            r.auto_out_hours = r.auto_out_hours.or(s.auto_out_hours);
            r.busy_punches = r.busy_punches.or(s.busy_punches);
            r.fix_days = r.fix_days.or(s.fix_days);
            r.late_grace_min = r.late_grace_min.or(s.late_grace_min);
        }
    }
    let d = Rules::default();
    Ok(Rules {
        auto_out_hours: r.auto_out_hours.unwrap_or(d.auto_out_hours),
        busy_punches: r.busy_punches.unwrap_or(d.busy_punches),
        fix_days: r.fix_days.unwrap_or(d.fix_days),
        late_grace_min: r.late_grace_min.unwrap_or(d.late_grace_min),
    })
}

fn own_setting(conn: &Connection, node: i64) -> CoreResult<Option<RuleSetting>> {
    Ok(conn
        .query_row(
            "SELECT auto_out_hours, busy_punches, fix_days, late_grace_min FROM clock_rule
             WHERE node_id = ?1",
            [node],
            |r| {
                Ok(RuleSetting {
                    auto_out_hours: r.get(0)?,
                    busy_punches: r.get(1)?,
                    fix_days: r.get(2)?,
                    late_grace_min: r.get(3)?,
                })
            },
        )
        .optional()?)
}

/// Every place's own setting, for the settings screen. Anyone with a role.
pub fn rule_settings(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<(i64, RuleSetting)>> {
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied("needs a role in this business".into()));
    }
    let mut stmt = conn.prepare_cached(
        "SELECT node_id, auto_out_hours, busy_punches, fix_days, late_grace_min FROM clock_rule
         ORDER BY node_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            RuleSetting {
                auto_out_hours: r.get(1)?,
                busy_punches: r.get(2)?,
                fix_days: r.get(3)?,
                late_grace_min: r.get(4)?,
            },
        ))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Sets a place's rules (Owner or Global Admin there). All `None` removes the
/// place's own setting. Audited.
pub fn set_rules(conn: &Connection, ctx: &Ctx, node: i64, s: &RuleSetting) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, node)?;
    let check = |v: Option<u32>, lo: u32, hi: u32, what: &str| match v {
        Some(n) if !(lo..=hi).contains(&n) => {
            Err(CoreError::Invalid(format!("{what} is {lo} to {hi}")))
        }
        _ => Ok(()),
    };
    check(s.auto_out_hours, 4, 24, "the automatic clock-out")?;
    check(s.busy_punches, 2, 50, "the busy-day number")?;
    check(s.fix_days, 1, 31, "how far back fixes go")?;
    check(s.late_grace_min, 0, 60, "the on-time grace")?;
    let before = own_setting(conn, node)?;
    if *s == RuleSetting::default() {
        conn.execute("DELETE FROM clock_rule WHERE node_id = ?1", [node])?;
    } else {
        conn.execute(
            "INSERT INTO clock_rule (node_id, auto_out_hours, busy_punches, fix_days, updated_by,
                 updated_at_ns, late_grace_min)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (node_id) DO UPDATE SET auto_out_hours = ?2, busy_punches = ?3,
                 fix_days = ?4, updated_by = ?5, updated_at_ns = ?6, late_grace_min = ?7",
            rusqlite::params![
                node,
                s.auto_out_hours,
                s.busy_punches,
                s.fix_days,
                &ctx.actor,
                ctx.now_ns as i64,
                s.late_grace_min
            ],
        )?;
    }
    let text = |s: &RuleSetting| format!("{:?}", s);
    let mut e = audit::Event::ok("time.clock_rules")
        .node(node)
        .record(&format!("node:{node}"))
        .after(text(s).as_bytes());
    if let Some(b) = before {
        e = e.before(text(&b).as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

// ---------------------------------------------------------------- undo

/// What Undo took back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undone {
    ClockIn,
    ClockOut,
}

/// Takes back the caller's clock-in or clock-out from the last minute.
pub fn undo(conn: &Connection, ctx: &Ctx) -> CoreResult<Undone> {
    let person = time::caller_person(conn, ctx)?;
    let last: Option<(i64, i64, Option<i64>, String)> = conn
        .query_row(
            "SELECT id, started_at_ns, ended_at_ns, updated_by FROM time_entry
             WHERE person_id = ?1 ORDER BY coalesce(ended_at_ns, started_at_ns) DESC LIMIT 1",
            [person],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let too_late = || CoreError::Invalid("Undo works for one minute after a tap".into());
    let (id, started, ended, by) = last.ok_or_else(too_late)?;
    if by != ctx.actor {
        return Err(too_late());
    }
    let before = time::entry(conn, id, ctx.now_ns)?;
    match ended {
        Some(e) if ctx.now_ns.saturating_sub(e as u64) <= UNDO_NS => {
            if crate::timesheet::locked(conn, person, before.place_id, started as u64)? {
                return Err(too_late());
            }
            conn.execute(
                "UPDATE time_entry SET ended_at_ns = NULL, cash_tips_cents = 0, updated_at_ns = ?2
                 WHERE id = ?1",
                rusqlite::params![id, ctx.now_ns as i64],
            )?;
            let after = time::entry(conn, id, ctx.now_ns)?;
            time::event(conn, ctx, "time.undo_clock_out", Some(&before), &after)?;
            Ok(Undone::ClockOut)
        }
        None if ctx.now_ns.saturating_sub(started as u64) <= UNDO_NS && !before.offline => {
            let fixes: i64 = conn.query_row(
                "SELECT count(*) FROM time_fix WHERE entry_id = ?1",
                [id],
                |r| r.get(0),
            )?;
            if fixes > 0 {
                return Err(too_late());
            }
            conn.execute("DELETE FROM clock_photo WHERE entry_id = ?1", [id])?;
            conn.execute("DELETE FROM time_entry WHERE id = ?1", [id])?;
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("time.undo_clock_in")
                    .node(before.place_id)
                    .record(&format!("time_entry:{id}"))
                    .before(time::digest(&before).as_bytes()),
            )?;
            Ok(Undone::ClockIn)
        }
        _ => Err(too_late()),
    }
}

// ---------------------------------------------------------------- fixes

/// What a person asks to change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixInput {
    /// One of their entries, or `None` for a shift they didn't clock.
    pub entry_id: Option<i64>,
    /// For a shift they didn't clock: which job.
    pub job_id: Option<i64>,
    pub start_ns: Option<u64>,
    pub end_ns: Option<u64>,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Approved,
    SentBack,
    Cancelled,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Approved => "approved",
            Status::SentBack => "sent_back",
            Status::Cancelled => "cancelled",
        }
    }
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
pub struct Fix {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub place_id: i64,
    pub entry_id: Option<i64>,
    /// The entry's times when the fix was asked for.
    pub was_start_ns: Option<u64>,
    pub was_end_ns: Option<u64>,
    pub start_ns: Option<u64>,
    pub end_ns: Option<u64>,
    pub reason: String,
    pub status: Status,
    pub note: Option<String>,
    pub created_at_ns: u64,
}

const FIX_SELECT: &str = "SELECT f.id, f.person_id, p.display_name, f.place_id, f.entry_id,
        e.started_at_ns, e.ended_at_ns, f.start_ns, f.end_ns, f.reason, f.status, f.note,
        f.created_at_ns
     FROM time_fix f JOIN person p ON p.id = f.person_id
     LEFT JOIN time_entry e ON e.id = f.entry_id";

fn fix_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Fix> {
    let ns = |i: usize| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(i)?.map(|v| v as u64))
    };
    Ok(Fix {
        id: r.get(0)?,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        place_id: r.get(3)?,
        entry_id: r.get(4)?,
        was_start_ns: ns(5)?,
        was_end_ns: ns(6)?,
        start_ns: ns(7)?,
        end_ns: ns(8)?,
        reason: r.get(9)?,
        status: Status::from_key(&r.get::<_, String>(10)?),
        note: r.get(11)?,
        created_at_ns: r.get::<_, i64>(12)? as u64,
    })
}

fn fix(conn: &Connection, id: i64) -> CoreResult<Fix> {
    conn.query_row(&format!("{FIX_SELECT} WHERE f.id = ?1"), [id], fix_row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("time fix {id}")))
}

fn reason_text(r: &str, what: &str) -> CoreResult<String> {
    let r = r.trim();
    if r.is_empty() {
        return Err(CoreError::Invalid(format!("say {what}")));
    }
    Ok(r.chars().take(MAX_REASON).collect())
}

/// Asks the caller's manager to fix their time. Returns the fix id.
pub fn request(conn: &Connection, ctx: &Ctx, input: &FixInput) -> CoreResult<i64> {
    let (person, name, jobs) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .ok_or_else(|| CoreError::Denied("you are not on the team list yet".into()))?;
    let reason = reason_text(&input.reason, "what happened")?;
    let (job_id, place, start, end) = match input.entry_id {
        Some(id) => {
            let e = time::entry(conn, id, ctx.now_ns)?;
            if e.person_id != person {
                return Err(CoreError::Denied("ask only about your own time".into()));
            }
            if input.start_ns.is_none() && input.end_ns.is_none() {
                return Err(CoreError::Invalid(
                    "set a new clock-in or clock-out time".into(),
                ));
            }
            (
                e.job_id,
                e.place_id,
                input.start_ns.unwrap_or(e.started_at_ns),
                input.end_ns.or(e.ended_at_ns),
            )
        }
        None => {
            let job = input
                .job_id
                .and_then(|j| jobs.iter().find(|x| x.id == j))
                .ok_or_else(|| CoreError::Invalid("pick the job this shift was for".into()))?;
            let start = input
                .start_ns
                .ok_or_else(|| CoreError::Invalid("set when the shift started".into()))?;
            if input.end_ns.is_none() && time::open_of(conn, person, ctx.now_ns)?.is_some() {
                return Err(CoreError::Invalid(
                    "you are clocked in now; set when the missed shift ended".into(),
                ));
            }
            (job.id, job.place(), start, input.end_ns)
        }
    };
    let rules = rules_at(conn, place)?;
    if start + rules.fix_days as u64 * NS_PER_DAY < ctx.now_ns {
        return Err(CoreError::Invalid(format!(
            "fixes go back {} days; ask your manager for older ones",
            rules.fix_days
        )));
    }
    check_times(ctx, start, end)?;
    let pending: i64 = conn.query_row(
        "SELECT count(*) FROM time_fix WHERE person_id = ?1 AND status = 'pending'",
        [person],
        |r| r.get(0),
    )?;
    if pending >= MAX_PENDING {
        return Err(CoreError::Invalid(
            "you have 10 fixes waiting; wait for your manager first".into(),
        ));
    }
    conn.execute(
        "INSERT INTO time_fix (person_id, job_id, place_id, entry_id, start_ns, end_ns, reason,
             created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            person,
            job_id,
            place,
            input.entry_id,
            input.start_ns.map(|v| v as i64).or(Some(start as i64)),
            end.map(|v| v as i64),
            reason,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.fix_request")
            .node(place)
            .record(&format!("time_fix:{id}")),
    )?;
    let tz = place_zone(conn, place)?;
    let title = format!(
        "{name} asks to fix their time on {}",
        localtime::local_date(start, &tz)
    );
    for who in managers(conn, ctx, place)? {
        tasks::assign(
            conn,
            ctx,
            &who,
            &title,
            &format!("time_fix:{id}"),
            Some(place),
            None,
        )?;
    }
    Ok(id)
}

fn check_times(ctx: &Ctx, start: u64, end: Option<u64>) -> CoreResult<()> {
    if start > ctx.now_ns || end.is_some_and(|e| e > ctx.now_ns) {
        return Err(CoreError::Invalid("times can't be in the future".into()));
    }
    if let Some(e) = end {
        if e <= start {
            return Err(CoreError::Invalid(
                "the clock-out is before the clock-in".into(),
            ));
        }
        if e - start > MAX_SHIFT_NS {
            return Err(CoreError::Invalid("a shift is at most 24 hours".into()));
        }
    }
    Ok(())
}

/// People who can approve time fixes at the place, other than the caller.
pub(crate) fn managers(conn: &Connection, ctx: &Ctx, place: i64) -> CoreResult<Vec<String>> {
    let anc = access::ancestors(conn, place)?;
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT principal FROM access_grant
         WHERE revoked_at_ns IS NULL AND valid_from_ns <= ?1
           AND (valid_to_ns IS NULL OR valid_to_ns > ?1) AND principal != ?2
         ORDER BY principal",
    )?;
    let all: Vec<String> = stmt
        .query_map(rusqlite::params![ctx.now_ns as i64, &ctx.actor], |r| {
            r.get(0)
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for p in all {
        let grants = access::active_grants(conn, &p, ctx.now_ns)?;
        if access::grants_allow(&grants, cap::TIME_MANAGE, &anc) {
            out.push(p);
        }
    }
    Ok(out)
}

fn place_zone(conn: &Connection, place: i64) -> CoreResult<String> {
    Ok(
        conn.query_row("SELECT time_zone FROM node WHERE id = ?1", [place], |r| {
            r.get(0)
        })?,
    )
}

/// The caller's own fixes from the last 30 days, newest first.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Fix>> {
    let Some((person, _, _)) = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{FIX_SELECT} WHERE f.person_id = ?1 AND f.created_at_ns >= ?2
         ORDER BY f.created_at_ns DESC LIMIT 50"
    ))?;
    let rows = stmt.query_map(
        rusqlite::params![person, ctx.now_ns.saturating_sub(30 * NS_PER_DAY) as i64],
        fix_row,
    )?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Fixes waiting on the caller: pending, at places where they manage time,
/// never their own.
pub fn to_approve(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Fix>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let me = people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.map(|(p, _, _)| p);
    let mut stmt = conn.prepare_cached(&format!(
        "{FIX_SELECT} WHERE f.status = 'pending' ORDER BY f.created_at_ns LIMIT 200"
    ))?;
    let all: Vec<Fix> = stmt.query_map([], fix_row)?.collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for f in all {
        if Some(f.person_id) == me {
            continue;
        }
        if access::grants_allow(
            &grants,
            cap::TIME_MANAGE,
            &access::ancestors(conn, f.place_id)?,
        ) {
            out.push(f);
        }
    }
    Ok(out)
}

/// Approves a fix (the times change) or sends it back with a note.
pub fn decide(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    approve: bool,
    note: Option<&str>,
) -> CoreResult<()> {
    let f = fix(conn, id)?;
    access::authorize(conn, ctx, cap::TIME_MANAGE, f.place_id)?;
    if people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .is_some_and(|(me, _, _)| me == f.person_id)
    {
        return Err(CoreError::Denied(
            "your own time is fixed by your manager".into(),
        ));
    }
    if f.status != Status::Pending {
        return Err(CoreError::Invalid("that fix was already decided".into()));
    }
    let note = match note.map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => Some(n.chars().take(MAX_REASON).collect::<String>()),
        None if !approve => {
            return Err(CoreError::Invalid("say why you're sending it back".into()))
        }
        None => None,
    };
    if approve {
        let why = format!("{} asked: {}", f.person_name, f.reason);
        match f.entry_id {
            Some(entry) => {
                let e = time::entry(conn, entry, ctx.now_ns)?;
                time::fix_entry(
                    conn,
                    ctx,
                    entry,
                    f.start_ns.unwrap_or(e.started_at_ns),
                    f.end_ns.or(e.ended_at_ns),
                    &why,
                )?;
            }
            None => {
                let job: i64 =
                    conn.query_row("SELECT job_id FROM time_fix WHERE id = ?1", [id], |r| {
                        r.get(0)
                    })?;
                let start = f
                    .start_ns
                    .ok_or_else(|| CoreError::Invalid("the fix has no start".into()))?;
                time::add_missed(conn, ctx, f.person_id, job, start, f.end_ns, &why)?;
            }
        }
    }
    let status = if approve {
        Status::Approved
    } else {
        Status::SentBack
    };
    conn.execute(
        "UPDATE time_fix SET status = ?2, note = ?3, decided_by = ?4, decided_at_ns = ?5
         WHERE id = ?1",
        rusqlite::params![id, status.key(), note, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if approve {
            "time.fix_approve"
        } else {
            "time.fix_send_back"
        })
        .node(f.place_id)
        .record(&format!("time_fix:{id}")),
    )?;
    tasks::finish_record(conn, ctx, &format!("time_fix:{id}"))?;
    let who: Option<String> = conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [f.person_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if let Some(who) = who {
        let title = if approve {
            "Your time fix was approved".to_string()
        } else {
            format!("Your time fix was sent back: {}", note.unwrap_or_default())
        };
        tasks::assign(
            conn,
            ctx,
            &who,
            &title,
            &format!("time_fix:{id}"),
            Some(f.place_id),
            None,
        )?;
    }
    Ok(())
}

/// The person takes back a fix that is still waiting.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let f = fix(conn, id)?;
    let me = time::caller_person(conn, ctx)?;
    if f.person_id != me {
        return Err(CoreError::Denied("that fix isn't yours".into()));
    }
    if f.status != Status::Pending {
        return Err(CoreError::Invalid("that fix was already decided".into()));
    }
    conn.execute(
        "UPDATE time_fix SET status = 'cancelled', decided_by = ?2, decided_at_ns = ?3
         WHERE id = ?1",
        rusqlite::params![id, &ctx.actor, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &format!("time_fix:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.fix_cancel")
            .node(f.place_id)
            .record(&format!("time_fix:{id}")),
    )
    .map(|_| ())
}

// ---------------------------------------------------------------- busy days

/// Days on which a person clocked in and out more than the place allows:
/// (local date, punches). Each clock-in and each clock-out counts once.
/// `shifts` are (place, clock-in, clock-out).
pub fn busy_days(
    conn: &Connection,
    shifts: &[(i64, u64, Option<u64>)],
) -> CoreResult<Vec<(String, u32)>> {
    let mut by_day: BTreeMap<(String, i64), u32> = BTreeMap::new();
    let mut zones: BTreeMap<i64, (String, u32)> = BTreeMap::new();
    for &(place, start, end) in shifts {
        if let std::collections::btree_map::Entry::Vacant(v) = zones.entry(place) {
            v.insert((
                place_zone(conn, place)?,
                rules_at(conn, place)?.busy_punches,
            ));
        }
        let tz = &zones[&place].0;
        *by_day
            .entry((localtime::local_date(start, tz), place))
            .or_default() += 1;
        if let Some(end) = end {
            *by_day
                .entry((localtime::local_date(end, tz), place))
                .or_default() += 1;
        }
    }
    let mut days: BTreeMap<String, u32> = BTreeMap::new();
    for ((day, place), n) in by_day {
        if n > zones[&place].1 {
            let d = days.entry(day).or_default();
            *d = (*d).max(n);
        }
    }
    Ok(days.into_iter().collect())
}

/// After a clock-in or clock-out: the first punch past the place's number on a
/// day tells the managers there, once. Never blocks.
pub(crate) fn after_punch(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    place: i64,
    at_ns: u64,
) -> CoreResult<()> {
    let tz = place_zone(conn, place)?;
    let day = localtime::local_date(at_ns, &tz);
    let from = at_ns.saturating_sub(2 * NS_PER_DAY) as i64;
    let mut stmt = conn.prepare_cached(
        "SELECT started_at_ns, ended_at_ns FROM time_entry
         WHERE person_id = ?1 AND place_id = ?2 AND (started_at_ns >= ?3 OR ended_at_ns >= ?3)",
    )?;
    let mut n = 0u32;
    for row in stmt.query_map(rusqlite::params![person, place, from], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
    })? {
        let (s, e) = row?;
        if localtime::local_date(s as u64, &tz) == day {
            n += 1;
        }
        if e.is_some_and(|e| localtime::local_date(e as u64, &tz) == day) {
            n += 1;
        }
    }
    if n != rules_at(conn, place)?.busy_punches + 1 {
        return Ok(());
    }
    let name: String = conn.query_row(
        "SELECT display_name FROM person WHERE id = ?1",
        [person],
        |r| r.get(0),
    )?;
    let title = format!("{name} clocked in and out more than usual on {day}: take a look");
    for who in managers(conn, ctx, place)? {
        tasks::assign(
            conn,
            ctx,
            &who,
            &title,
            &format!("busy_day:{person}"),
            Some(place),
            None,
        )?;
    }
    Ok(())
}

/// How long before the limit the person is asked "Still working?".
pub const NUDGE_BEFORE_NS: u64 = 2 * NS_PER_HOUR;

/// What one hourly run did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoOut {
    pub nudged: u32,
    pub closed: u32,
}

/// The hourly run (#460): a shift open 2 hours short of its place's limit gets a
/// "Still working?" task, once; a shift open past the limit is clocked out at
/// the limit, flagged until someone fixes it, and the person and the managers
/// there are told. The time recorded is never more than the limit.
pub fn auto_close(conn: &Connection, now_ns: u64) -> CoreResult<AutoOut> {
    let ctx = Ctx::system(now_ns);
    let mut stmt = conn.prepare_cached(
        "SELECT e.id, e.person_id, e.place_id, e.started_at_ns, e.nudged_at_ns, p.principal,
                p.display_name
         FROM time_entry e JOIN person p ON p.id = e.person_id
         WHERE e.ended_at_ns IS NULL AND e.started_at_ns <= ?1
         ORDER BY e.id",
    )?;
    // Nothing is open less than the smallest limit (4 hours) minus the nudge.
    let oldest = now_ns.saturating_sub(2 * NS_PER_HOUR) as i64;
    let open = stmt
        .query_map([oldest], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)? as u64,
                r.get::<_, Option<i64>>(4)?.is_some(),
                r.get::<_, Option<String>>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut done = AutoOut::default();
    for (id, _person, place, started, nudged, principal, name) in open {
        let limit = u64::from(rules_at(conn, place)?.auto_out_hours) * NS_PER_HOUR;
        let end = started.saturating_add(limit);
        if now_ns >= end {
            let before = time::entry(conn, id, now_ns)?;
            conn.execute(
                "UPDATE time_entry SET ended_at_ns = ?1, auto_closed = 1, updated_by = ?2,
                     updated_at_ns = ?3
                 WHERE id = ?4 AND ended_at_ns IS NULL",
                rusqlite::params![end as i64, &ctx.actor, now_ns as i64, id],
            )?;
            let after = time::entry(conn, id, now_ns)?;
            time::event(conn, &ctx, "time.auto_clock_out", Some(&before), &after)?;
            tasks::finish_record(conn, &ctx, &format!("still_working:{id}"))?;
            let hours = limit / NS_PER_HOUR;
            if let Some(who) = &principal {
                tasks::assign(
                    conn,
                    &ctx,
                    who,
                    &format!("You were clocked out after {hours} hours: fix the time you left"),
                    &format!("auto_out:{id}"),
                    Some(place),
                    None,
                )?;
            }
            let title = format!("{name} was clocked out after {hours} hours: check the time");
            for who in managers(conn, &ctx, place)? {
                if Some(&who) != principal.as_ref() {
                    tasks::assign(
                        conn,
                        &ctx,
                        &who,
                        &title,
                        &format!("auto_out:{id}"),
                        Some(place),
                        None,
                    )?;
                }
            }
            done.closed += 1;
        } else if !nudged && now_ns.saturating_add(NUDGE_BEFORE_NS) >= end {
            conn.execute(
                "UPDATE time_entry SET nudged_at_ns = ?1 WHERE id = ?2",
                rusqlite::params![now_ns as i64, id],
            )?;
            if let Some(who) = &principal {
                let tz = place_zone(conn, place)?;
                let title = format!(
                    "Still working? You'll be clocked out at {} unless you clock out first",
                    localtime::local_time_hm(end, &tz)
                );
                tasks::assign(
                    conn,
                    &ctx,
                    who,
                    &title,
                    &format!("still_working:{id}"),
                    Some(place),
                    None,
                )?;
                // Phones that turned notifications on (#487).
                crate::push::notify(
                    conn,
                    now_ns,
                    who,
                    &title,
                    "Open Business OS to clock out or keep working.",
                    "/today",
                )?;
            }
            done.nudged += 1;
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests;
