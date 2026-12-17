//! Pay periods and the payroll dashboard (#259; decision 0031, mockup board 25,
//! step 1 "Review and approve").
//!
//! A company pays on a schedule: weekly, every two weeks, twice a month (1st to
//! 15th and 16th to month end) or monthly. A period shows, per person and place,
//! the approved hours split into regular time and overtime, and cash tips. Time
//! counts in the period of the local day the work started, like timesheets.
//! Overtime is time over 40 hours in the person's whole week at the company
//! (Monday to Sunday), so a week that crosses two periods is split by entry, in
//! clock order.
//!
//! Only time on approved timesheets counts. A week that is not submitted, waits
//! for a manager, was sent back or is still clocked in shows as "waiting". The
//! owner approves the period once nothing waits, or leaves those people out;
//! left-out time, and any change to time in an earlier approved period, shows in
//! the next open period as "carried forward". Approving snapshots the lines, so
//! the export (#260) and the import (#261) work from what was approved.
//!
//! Pay rates, taxes and bank details stay with the payroll provider: nothing
//! here holds money other than tips the person already declared.

use crate::access::{self, cap};
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Overtime starts after 40 hours in a person's week.
pub const WEEK_MINUTES: i64 = crate::timesheet::WEEK_MINUTES;
/// How far back a period looks for changes to earlier approved periods.
pub const CARRY_LOOKBACK_DAYS: i64 = 120;
/// Most people one approval may leave out.
pub const MAX_LEAVE_OUT: usize = 500;
/// Periods listed on the overview.
pub const LIST_LIMIT: i64 = 26;

const NS_PER_DAY: i64 = 86_400 * 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleKind {
    Weekly,
    Biweekly,
    Semimonthly,
    Monthly,
}

impl ScheduleKind {
    pub fn key(self) -> &'static str {
        match self {
            ScheduleKind::Weekly => "weekly",
            ScheduleKind::Biweekly => "biweekly",
            ScheduleKind::Semimonthly => "semimonthly",
            ScheduleKind::Monthly => "monthly",
        }
    }
    fn from_key(k: &str) -> CoreResult<Self> {
        Ok(match k {
            "weekly" => ScheduleKind::Weekly,
            "biweekly" => ScheduleKind::Biweekly,
            "semimonthly" => ScheduleKind::Semimonthly,
            "monthly" => ScheduleKind::Monthly,
            _ => return Err(CoreError::Db(format!("bad pay schedule {k}"))),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub kind: ScheduleKind,
    /// The first day of any one period, for weekly and every two weeks.
    pub anchor_date: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodStatus {
    Approved,
    Exported,
}

impl PeriodStatus {
    pub fn key(self) -> &'static str {
        match self {
            PeriodStatus::Approved => "approved",
            PeriodStatus::Exported => "exported",
        }
    }
    fn from_key(k: &str) -> Self {
        if k == "exported" {
            PeriodStatus::Exported
        } else {
            PeriodStatus::Approved
        }
    }
}

/// What one person is paid for at one place, from one period's time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub person_id: i64,
    pub person_name: String,
    pub place_id: i64,
    pub place_name: String,
    /// The first day of the period the time was worked in. The period itself
    /// for its own time; an earlier one for carried-forward changes.
    pub worked_in: String,
    pub regular_minutes: i64,
    pub overtime_minutes: i64,
    pub tips_cents: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitReason {
    /// No timesheet for the week yet.
    NotSubmitted,
    /// Submitted; waits for the manager or the owner.
    Submitted,
    SentBack,
    /// Still clocked in.
    ClockedIn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub person_id: i64,
    pub person_name: String,
    pub place_id: i64,
    pub place_name: String,
    /// The Monday of the week.
    pub week_start: String,
    pub reason: WaitReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dashboard {
    pub company_id: i64,
    pub start: String,
    pub end: String,
    /// None while the period is open.
    pub status: Option<PeriodStatus>,
    pub approved_by: Option<String>,
    pub approved_at_ns: Option<u64>,
    /// This period's own approved time.
    pub lines: Vec<Line>,
    /// Changes to earlier approved periods, and time left out of them.
    pub carried: Vec<Line>,
    /// Open periods only: time that is not approved yet.
    pub waiting: Vec<Waiting>,
    /// True once the period's last day has passed in the company's time zone.
    pub ended: bool,
    /// Paid time off entered for the period (#275).
    pub time_off: Vec<TimeOff>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodSummary {
    pub id: i64,
    pub start: String,
    pub end: String,
    pub status: PeriodStatus,
    pub approved_by: String,
    pub approved_at_ns: u64,
    pub people: i64,
    pub regular_minutes: i64,
    pub overtime_minutes: i64,
    pub tips_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overview {
    pub schedule: Option<Schedule>,
    /// The first period not approved yet whose last day has passed, or the
    /// current one when every finished period is approved.
    pub next_start: Option<String>,
    /// Approved periods, newest first.
    pub periods: Vec<PeriodSummary>,
}

// ---------------------------------------------------------------- helpers

fn require_company(conn: &Connection, id: i64) -> CoreResult<String> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT kind, time_zone FROM node WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((k, _)) if k != "legal_entity" => {
            Err(CoreError::Invalid("pay periods belong to a company".into()))
        }
        Some((_, tz)) => Ok(tz),
        None => Err(CoreError::NotFound(format!("company {id}"))),
    }
}

fn day(date: &str) -> CoreResult<i64> {
    let bad = || CoreError::Invalid(format!("{date} is not a date (YYYY-MM-DD)"));
    if date.len() != 10 {
        return Err(bad());
    }
    let d = localtime::day_number(date).ok_or_else(bad)?;
    // Round-trip so 2026-02-31 is refused.
    if localtime::add_days(date, 0).as_deref() != Some(date) {
        return Err(bad());
    }
    Ok(d)
}

fn date_of(day: i64) -> String {
    let (y, m, d) = localtime::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn month_end(y: i64, m: u32) -> i64 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    localtime::days_from_civil(ny, nm, 1) - 1
}

/// The period (first day, last day) that contains `d`.
fn period_containing(s: &Schedule, d: i64) -> CoreResult<(i64, i64)> {
    let step = |len: i64| -> CoreResult<(i64, i64)> {
        let anchor = day(s
            .anchor_date
            .as_deref()
            .ok_or_else(|| CoreError::Db("pay schedule without a first day".into()))?)?;
        let start = anchor + (d - anchor).div_euclid(len) * len;
        Ok((start, start + len - 1))
    };
    match s.kind {
        ScheduleKind::Weekly => step(7),
        ScheduleKind::Biweekly => step(14),
        ScheduleKind::Semimonthly => {
            let (y, m, dd) = localtime::civil_from_days(d);
            if dd <= 15 {
                let first = localtime::days_from_civil(y, m, 1);
                Ok((first, first + 14))
            } else {
                Ok((localtime::days_from_civil(y, m, 16), month_end(y, m)))
            }
        }
        ScheduleKind::Monthly => {
            let (y, m, _) = localtime::civil_from_days(d);
            Ok((localtime::days_from_civil(y, m, 1), month_end(y, m)))
        }
    }
}

/// The period that starts on `start`, or an error naming the right start.
fn period_at(s: &Schedule, start: &str) -> CoreResult<(i64, i64)> {
    let d = day(start)?;
    let (a, b) = period_containing(s, d)?;
    if a != d {
        return Err(CoreError::Invalid(format!(
            "pay periods start on {}, not {start}",
            date_of(a)
        )));
    }
    Ok((a, b))
}

fn load_schedule(conn: &Connection, company: i64) -> CoreResult<Option<Schedule>> {
    let row: Option<(String, Option<String>)> = conn
        .query_row(
            "SELECT kind, anchor_date FROM pay_schedule WHERE company_id = ?1",
            [company],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(k, a)| {
        Ok(Schedule {
            kind: ScheduleKind::from_key(&k)?,
            anchor_date: a,
        })
    })
    .transpose()
}

fn schedule_or_err(conn: &Connection, company: i64) -> CoreResult<Schedule> {
    load_schedule(conn, company)?
        .ok_or_else(|| CoreError::Invalid("set the pay schedule first".into()))
}

fn today(tz: &str, now_ns: u64) -> i64 {
    localtime::day_number(&localtime::local_date(now_ns, tz)).unwrap_or(0)
}

struct Names {
    people: HashMap<i64, String>,
    places: HashMap<i64, (String, String)>,
}

impl Names {
    fn load(conn: &Connection) -> CoreResult<Self> {
        let mut stmt = conn.prepare_cached("SELECT id, name, time_zone FROM node")?;
        let places = stmt
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
            .collect::<Result<_, _>>()?;
        let mut stmt = conn.prepare_cached("SELECT id, display_name FROM person")?;
        let people = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        Ok(Names { people, places })
    }
    fn person(&self, id: i64) -> String {
        self.people.get(&id).cloned().unwrap_or_default()
    }
    fn place(&self, id: i64) -> String {
        self.places
            .get(&id)
            .map(|p| p.0.clone())
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Totals {
    regular: i64,
    overtime: i64,
    tips: i64,
}

impl Totals {
    fn is_zero(&self) -> bool {
        self.regular == 0 && self.overtime == 0 && self.tips == 0
    }
}

/// (person, place) → totals.
type Sums = BTreeMap<(i64, i64), Totals>;

struct Live {
    sums: Sums,
    /// (person, place, week) → reason.
    waiting: BTreeMap<(i64, i64, String), WaitReason>,
}

/// Approved time per person and place for local days `from..=to`, with
/// overtime split in clock order over each person's whole week.
fn live(conn: &Connection, names: &Names, company: i64, from: i64, to: i64) -> CoreResult<Live> {
    // Whole weeks around the period, a day either side for time zones.
    let lo = (from - 8) * NS_PER_DAY;
    let hi = (to + 9) * NS_PER_DAY;
    let mut stmt = conn.prepare_cached(
        "SELECT e.person_id, e.place_id, e.started_at_ns, e.ended_at_ns, e.cash_tips_cents
         FROM time_entry e JOIN job j ON j.id = e.job_id
         WHERE j.company_id = ?1 AND e.started_at_ns >= ?2 AND e.started_at_ns < ?3
         ORDER BY e.person_id, e.started_at_ns, e.id",
    )?;
    let rows = stmt
        .query_map(params![company, lo, hi], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)? as u64,
                r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                r.get::<_, i64>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut sheets: HashMap<(i64, i64, String), Option<String>> = HashMap::new();
    let mut sheet = |person: i64, place: i64, week: &str| -> CoreResult<Option<String>> {
        let key = (person, place, week.to_string());
        if let Some(s) = sheets.get(&key) {
            return Ok(s.clone());
        }
        let s: Option<String> = conn
            .query_row(
                "SELECT status FROM timesheet
                 WHERE person_id = ?1 AND place_id = ?2 AND week_start = ?3",
                params![person, place, week],
                |r| r.get(0),
            )
            .optional()?;
        sheets.insert(key, s.clone());
        Ok(s)
    };

    // Remote jobs count their days and weeks in their own zone (0056).
    let remote = crate::work_style::remote_zones(conn)?;
    let zone_names: HashMap<i64, String> = names
        .places
        .iter()
        .map(|(id, (_, tz))| (*id, tz.clone()))
        .collect();
    // Minutes already worked in each person's week, in clock order.
    let mut worked: HashMap<(i64, String), i64> = HashMap::new();
    let mut out = Live {
        sums: BTreeMap::new(),
        waiting: BTreeMap::new(),
    };
    for (person, place, start, end, tips) in rows {
        let tz = crate::work_style::zone_of(&remote, &zone_names, person, place);
        let week = localtime::week_start(start, tz);
        let d = localtime::day_number(&localtime::local_date(start, tz)).unwrap_or(0);
        let inside = d >= from && d <= to;
        let Some(end) = end else {
            if inside {
                out.waiting
                    .insert((person, place, week), WaitReason::ClockedIn);
            }
            continue;
        };
        let mins = ((end.saturating_sub(start)) / 60_000_000_000) as i64;
        let before = worked.entry((person, week.clone())).or_insert(0);
        let regular = mins.min((WEEK_MINUTES - *before).max(0));
        *before += mins;
        if !inside {
            continue;
        }
        match sheet(person, place, &week)?.as_deref() {
            Some("approved") => {
                let t = out.sums.entry((person, place)).or_default();
                t.regular += regular;
                t.overtime += mins - regular;
                t.tips += tips;
            }
            other => {
                let reason = match other {
                    Some("submitted") => WaitReason::Submitted,
                    Some("sent_back") => WaitReason::SentBack,
                    _ => WaitReason::NotSubmitted,
                };
                out.waiting.entry((person, place, week)).or_insert(reason);
            }
        }
    }
    Ok(out)
}

struct Stored {
    id: i64,
    start: i64,
    end: i64,
    status: PeriodStatus,
    approved_by: String,
    approved_at_ns: u64,
}

fn stored(conn: &Connection, company: i64) -> CoreResult<Vec<Stored>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, start_date, end_date, status, approved_by, approved_at_ns
         FROM payroll_period WHERE company_id = ?1 ORDER BY start_date",
    )?;
    let rows = stmt
        .query_map([company], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)? as u64,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(id, s, e, st, by, at)| {
            Ok(Stored {
                id,
                start: day(&s)?,
                end: day(&e)?,
                status: PeriodStatus::from_key(&st),
                approved_by: by,
                approved_at_ns: at,
            })
        })
        .collect()
}

/// What has been paid so far for time worked in period `origin`.
fn paid(conn: &Connection, origin: i64) -> CoreResult<Sums> {
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, place_id, SUM(regular_minutes), SUM(overtime_minutes),
                SUM(tips_cents)
         FROM payroll_line WHERE origin_period_id = ?1 GROUP BY person_id, place_id",
    )?;
    let rows = stmt
        .query_map([origin], |r| {
            Ok((
                (r.get::<_, i64>(0)?, r.get::<_, i64>(1)?),
                Totals {
                    regular: r.get(2)?,
                    overtime: r.get(3)?,
                    tips: r.get(4)?,
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Changes to approved periods before `before` (within the look-back): live
/// totals minus what was paid. Keyed by origin period id.
fn carried(
    conn: &Connection,
    names: &Names,
    company: i64,
    periods: &[Stored],
    before: i64,
) -> CoreResult<Vec<(i64, Sums)>> {
    let mut out = Vec::new();
    for p in periods
        .iter()
        .filter(|p| p.start < before && p.end >= before - CARRY_LOOKBACK_DAYS)
    {
        let now = live(conn, names, company, p.start, p.end)?.sums;
        let was = paid(conn, p.id)?;
        let mut diff = Sums::new();
        let keys: HashSet<(i64, i64)> = now.keys().chain(was.keys()).copied().collect();
        for k in keys {
            let a = now.get(&k).copied().unwrap_or_default();
            let b = was.get(&k).copied().unwrap_or_default();
            let d = Totals {
                regular: a.regular - b.regular,
                overtime: a.overtime - b.overtime,
                tips: a.tips - b.tips,
            };
            if !d.is_zero() {
                diff.insert(k, d);
            }
        }
        if !diff.is_empty() {
            out.push((p.id, diff));
        }
    }
    Ok(out)
}

fn lines(names: &Names, sums: &Sums, worked_in: &str) -> Vec<Line> {
    sums.iter()
        .map(|(&(person, place), t)| Line {
            person_id: person,
            person_name: names.person(person),
            place_id: place,
            place_name: names.place(place),
            worked_in: worked_in.to_string(),
            regular_minutes: t.regular,
            overtime_minutes: t.overtime,
            tips_cents: t.tips,
        })
        .collect()
}

fn sort_lines(v: &mut [Line]) {
    v.sort_by(|a, b| {
        (&a.person_name, a.person_id, &a.place_name, &a.worked_in).cmp(&(
            &b.person_name,
            b.person_id,
            &b.place_name,
            &b.worked_in,
        ))
    });
}

fn stored_lines(
    conn: &Connection,
    names: &Names,
    period: &Stored,
) -> CoreResult<(Vec<Line>, Vec<Line>)> {
    let mut stmt = conn.prepare_cached(
        "SELECT l.person_id, l.place_id, o.start_date, l.origin_period_id,
                l.regular_minutes, l.overtime_minutes, l.tips_cents
         FROM payroll_line l JOIN payroll_period o ON o.id = l.origin_period_id
         WHERE l.period_id = ?1",
    )?;
    let rows = stmt
        .query_map([period.id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let (mut own, mut carried) = (Vec::new(), Vec::new());
    for (person, place, worked_in, origin, regular, overtime, tips) in rows {
        let l = Line {
            person_id: person,
            person_name: names.person(person),
            place_id: place,
            place_name: names.place(place),
            worked_in,
            regular_minutes: regular,
            overtime_minutes: overtime,
            tips_cents: tips,
        };
        if origin == period.id {
            own.push(l);
        } else {
            carried.push(l);
        }
    }
    sort_lines(&mut own);
    sort_lines(&mut carried);
    Ok((own, carried))
}

// ---------------------------------------------------------------- reads

/// The schedule and approved periods (`payroll.read`).
pub fn overview(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<Overview> {
    let tz = require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let schedule = load_schedule(conn, company)?;
    let periods = stored(conn, company)?;
    let next_start = match &schedule {
        None => None,
        Some(s) => {
            let t = today(&tz, ctx.now_ns);
            let (cur, _) = period_containing(s, t)?;
            let (last_finished, _) = period_containing(s, cur - 1)?;
            let after_last = match periods.last() {
                Some(p) => period_containing(s, p.end + 1)?.0,
                None => last_finished,
            };
            Some(date_of(after_last.min(cur)))
        }
    };
    let mut stmt = conn.prepare_cached(
        "SELECT COUNT(DISTINCT person_id), COALESCE(SUM(regular_minutes), 0),
                COALESCE(SUM(overtime_minutes), 0), COALESCE(SUM(tips_cents), 0)
         FROM payroll_line WHERE period_id = ?1",
    )?;
    let mut list = Vec::new();
    for p in periods.iter().rev().take(LIST_LIMIT as usize) {
        let (people, regular, overtime, tips) =
            stmt.query_row([p.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
        list.push(PeriodSummary {
            id: p.id,
            start: date_of(p.start),
            end: date_of(p.end),
            status: p.status,
            approved_by: p.approved_by.clone(),
            approved_at_ns: p.approved_at_ns,
            people,
            regular_minutes: regular,
            overtime_minutes: overtime,
            tips_cents: tips,
        });
    }
    Ok(Overview {
        schedule,
        next_start,
        periods: list,
    })
}

/// One period: its lines, carried-forward changes and what still waits
/// (`payroll.read`). An approved period shows what was approved.
pub fn dashboard(conn: &Connection, ctx: &Ctx, company: i64, start: &str) -> CoreResult<Dashboard> {
    let tz = require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let names = Names::load(conn)?;
    let periods = stored(conn, company)?;
    let d = day(start)?;
    if let Some(p) = periods.iter().find(|p| p.start == d) {
        let (lines, carried) = stored_lines(conn, &names, p)?;
        return Ok(Dashboard {
            company_id: company,
            start: date_of(p.start),
            end: date_of(p.end),
            status: Some(p.status),
            approved_by: Some(p.approved_by.clone()),
            approved_at_ns: Some(p.approved_at_ns),
            lines,
            carried,
            waiting: Vec::new(),
            ended: true,
            time_off: time_off_in(conn, &names, company, &date_of(p.start))?,
        });
    }
    let s = schedule_or_err(conn, company)?;
    let (from, to) = period_at(&s, start)?;
    let now = live(conn, &names, company, from, to)?;
    let mut own = lines(&names, &now.sums, &date_of(from));
    sort_lines(&mut own);
    let starts: HashMap<i64, i64> = periods.iter().map(|p| (p.id, p.start)).collect();
    let mut carry = Vec::new();
    for (origin, sums) in carried(conn, &names, company, &periods, from)? {
        carry.extend(lines(&names, &sums, &date_of(starts[&origin])));
    }
    sort_lines(&mut carry);
    let mut waiting: Vec<Waiting> = now
        .waiting
        .into_iter()
        .map(|((person, place, week), reason)| Waiting {
            person_id: person,
            person_name: names.person(person),
            place_id: place,
            place_name: names.place(place),
            week_start: week,
            reason,
        })
        .collect();
    waiting.sort_by(|a, b| {
        (&a.person_name, a.person_id, &a.week_start, &a.place_name).cmp(&(
            &b.person_name,
            b.person_id,
            &b.week_start,
            &b.place_name,
        ))
    });
    Ok(Dashboard {
        company_id: company,
        start: date_of(from),
        end: date_of(to),
        status: None,
        approved_by: None,
        approved_at_ns: None,
        lines: own,
        carried: carry,
        waiting,
        ended: today(&tz, ctx.now_ns) > to,
        time_off: time_off_in(conn, &names, company, &date_of(from))?,
    })
}

// ---------------------------------------------------------------- changes

/// Sets how often the company pays (`payroll.approve`). Periods already
/// approved stay as they are; new ones may not overlap them.
pub fn set_schedule(conn: &Connection, ctx: &Ctx, company: i64, s: &Schedule) -> CoreResult<()> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, company)?;
    let anchor = match s.kind {
        ScheduleKind::Weekly | ScheduleKind::Biweekly => {
            let a = s
                .anchor_date
                .as_deref()
                .ok_or_else(|| CoreError::Invalid("pick the first day of a pay period".into()))?;
            day(a)?;
            Some(a.to_string())
        }
        ScheduleKind::Semimonthly | ScheduleKind::Monthly => None,
    };
    let before = load_schedule(conn, company)?;
    conn.execute(
        "INSERT INTO pay_schedule (company_id, kind, anchor_date, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (company_id) DO UPDATE SET kind = excluded.kind,
             anchor_date = excluded.anchor_date, updated_by = excluded.updated_by,
             updated_at_ns = excluded.updated_at_ns",
        params![company, s.kind.key(), anchor, ctx.actor, ctx.now_ns as i64],
    )?;
    let digest = |s: &Option<Schedule>| match s {
        Some(s) => format!(
            "{}|{}",
            s.kind.key(),
            s.anchor_date.as_deref().unwrap_or("")
        ),
        None => String::new(),
    };
    let mut ev = audit::Event::ok("payroll.schedule").node(company).after(
        digest(&Some(Schedule {
            kind: s.kind,
            anchor_date: anchor.clone(),
        }))
        .as_bytes(),
    );
    if before.is_some() {
        ev = ev.before(digest(&before).as_bytes());
    }
    audit::record(conn, ctx, &ev)?;
    Ok(())
}

/// Approves a finished period (`payroll.approve`): snapshots its approved
/// time and the carried-forward changes. Refused while anything waits, unless
/// those people are left out; their time moves to a later period.
pub fn approve(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
    leave_out: &[i64],
) -> CoreResult<i64> {
    let tz = require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, company)?;
    if leave_out.len() > MAX_LEAVE_OUT {
        return Err(CoreError::Invalid("too many people left out".into()));
    }
    let s = schedule_or_err(conn, company)?;
    let (from, to) = period_at(&s, start)?;
    if today(&tz, ctx.now_ns) <= to {
        return Err(CoreError::Invalid(format!(
            "this period ends on {}; approve it after that day",
            date_of(to)
        )));
    }
    let periods = stored(conn, company)?;
    if let Some(p) = periods.iter().find(|p| p.start <= to && p.end >= from) {
        return Err(CoreError::Invalid(format!(
            "the period from {} to {} is already approved",
            date_of(p.start),
            date_of(p.end)
        )));
    }
    if periods.iter().any(|p| p.start > to) {
        return Err(CoreError::Invalid(
            "a later period is already approved; this time shows there as carried forward".into(),
        ));
    }
    let names = Names::load(conn)?;
    let left: HashSet<i64> = leave_out.iter().copied().collect();
    let now = live(conn, &names, company, from, to)?;
    let waiting: Vec<String> = now
        .waiting
        .keys()
        .filter(|(person, _, _)| !left.contains(person))
        .map(|(person, _, _)| names.person(*person))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if !waiting.is_empty() {
        return Err(CoreError::Invalid(format!(
            "time is not approved yet for {}; approve it or leave them out",
            waiting.join(", ")
        )));
    }
    let carry = carried(conn, &names, company, &periods, from)?;

    conn.execute(
        "INSERT INTO payroll_period
             (company_id, start_date, end_date, status, approved_by, approved_at_ns)
         VALUES (?1, ?2, ?3, 'approved', ?4, ?5)",
        params![
            company,
            date_of(from),
            date_of(to),
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let mut insert = conn.prepare_cached(
        "INSERT INTO payroll_line (period_id, person_id, place_id, origin_period_id,
             regular_minutes, overtime_minutes, tips_cents)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    let mut digest = String::new();
    let mut put = |origin: i64, sums: &Sums| -> CoreResult<()> {
        for (&(person, place), t) in sums {
            if left.contains(&person) || t.is_zero() {
                continue;
            }
            insert.execute(params![
                id, person, place, origin, t.regular, t.overtime, t.tips
            ])?;
            digest.push_str(&format!(
                "{origin}:{person}:{place}:{}:{}:{};",
                t.regular, t.overtime, t.tips
            ));
        }
        Ok(())
    };
    put(id, &now.sums)?;
    for (origin, sums) in &carry {
        put(*origin, sums)?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.approve")
            .node(company)
            .record(&format!("payroll_period:{id}"))
            .after(digest.as_bytes()),
    )?;
    Ok(id)
}

// ---------------------------------------------------------------- export (#260)

/// Longest provider employee ID.
pub const MAX_PROVIDER_ID: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Gusto's payroll CSV upload: one row per person.
    Gusto,
    /// Any provider: one row per person, place and pay type.
    Neutral,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportPerson {
    pub person_id: i64,
    pub person_name: String,
    pub provider_id: Option<String>,
    /// The state the file reports for them (decision 0056); `None` shows a
    /// warning on the export step.
    pub work_state: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportFile {
    pub file_name: String,
    pub content: String,
    pub rows: i64,
}

fn stored_period(conn: &Connection, company: i64, start: &str) -> CoreResult<Stored> {
    let d = day(start)?;
    stored(conn, company)?
        .into_iter()
        .find(|p| p.start == d)
        .ok_or_else(|| CoreError::Invalid("approve this period before exporting it".into()))
}

fn provider_id_map(conn: &Connection, company: i64) -> CoreResult<HashMap<i64, String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, provider_id FROM payroll_provider_id WHERE company_id = ?1",
    )?;
    let rows = stmt
        .query_map([company], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// A text cell: quoted when needed, and a leading = + - @ or tab made plain
/// text so a spreadsheet doesn't run it as a formula.
pub(crate) fn text_cell(v: &str) -> String {
    let mut v = v.to_string();
    if v.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        v.insert(0, '\'');
    }
    if v.contains([',', '"', '\n', '\r']) || v.starts_with(' ') || v.ends_with(' ') {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

/// Minutes as hours with two decimals: 2430 → "40.50".
fn hours_cell(minutes: i64) -> String {
    let sign = if minutes < 0 { "-" } else { "" };
    let m = minutes.unsigned_abs();
    // Round to the hundredth of an hour.
    let hundredths = (m * 100 + 30) / 60;
    format!("{sign}{}.{:02}", hundredths / 100, hundredths % 100)
}

fn cents_cell(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.unsigned_abs();
    format!("{sign}{}.{:02}", c / 100, c % 100)
}

/// "Ann Marie Tran" → ("Ann Marie", "Tran"); one word is a first name.
fn split_name(name: &str) -> (String, String) {
    let n = name.trim();
    match n.rsplit_once(' ') {
        Some((first, last)) => (first.trim().to_string(), last.to_string()),
        None => (n.to_string(), String::new()),
    }
}

/// People paid in an approved period, with their provider employee IDs
/// (`payroll.read`).
pub fn export_people(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
) -> CoreResult<Vec<ExportPerson>> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let p = stored_period(conn, company, start)?;
    let names = Names::load(conn)?;
    let ids = provider_id_map(conn, company)?;
    let (own, carried) = stored_lines(conn, &names, &p)?;
    let off = time_off_in(conn, &names, company, &date_of(p.start))?;
    let mut seen = HashSet::new();
    let mut out: Vec<ExportPerson> = own
        .iter()
        .chain(carried.iter())
        .map(|l| (l.person_id, &l.person_name))
        .chain(off.iter().map(|t| (t.person_id, &t.person_name)))
        .filter(|(id, _)| seen.insert(*id))
        .map(|(id, name)| ExportPerson {
            person_id: id,
            person_name: name.clone(),
            provider_id: ids.get(&id).cloned(),
            work_state: None,
        })
        .collect();
    for person in &mut out {
        person.work_state = crate::work_style::person_work_state(conn, person.person_id, company)?;
    }
    out.sort_by(|a, b| (&a.person_name, a.person_id).cmp(&(&b.person_name, b.person_id)));
    Ok(out)
}

/// Sets or clears a person's employee ID at the company's payroll provider
/// (`people.manage`).
pub fn set_provider_id(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    person: i64,
    provider_id: Option<&str>,
) -> CoreResult<()> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    let works: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM job WHERE person_id = ?1 AND company_id = ?2 LIMIT 1",
            params![person, company],
            |r| r.get(0),
        )
        .optional()?;
    if works.is_none() {
        return Err(CoreError::NotFound(format!(
            "person {person} at this company"
        )));
    }
    let value = match provider_id.map(str::trim) {
        None | Some("") => None,
        Some(v) => {
            if v.chars().count() > MAX_PROVIDER_ID || v.chars().any(char::is_control) {
                return Err(CoreError::Invalid(format!(
                    "a provider employee ID is up to {MAX_PROVIDER_ID} characters"
                )));
            }
            Some(v.to_string())
        }
    };
    // Nobody but the owner sets their own ID: it decides whose hours and pay
    // stubs are theirs (#294).
    let by_owner = crate::ops::has_owner_powers(conn, ctx)?;
    let own: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM person WHERE id = ?1 AND principal = ?2",
            params![person, ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    if own.is_some() && !by_owner {
        return Err(CoreError::Denied(
            "you can't change your own provider employee ID; ask the owner".into(),
        ));
    }
    if let Some(v) = &value {
        let holder: Option<i64> = conn
            .query_row(
                "SELECT person_id FROM payroll_provider_id
                 WHERE company_id = ?1 AND provider_id = ?2 AND person_id != ?3",
                params![company, v, person],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(other) = holder {
            return Err(CoreError::Invalid(format!(
                "{} already has the employee ID {v}",
                Names::load(conn)?.person(other)
            )));
        }
    }
    let before: Option<String> = conn
        .query_row(
            "SELECT provider_id FROM payroll_provider_id WHERE company_id = ?1 AND person_id = ?2",
            params![company, person],
            |r| r.get(0),
        )
        .optional()?;
    match &value {
        Some(v) => conn.execute(
            "INSERT INTO payroll_provider_id (company_id, person_id, provider_id, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (company_id, person_id) DO UPDATE SET provider_id = excluded.provider_id,
                 updated_by = excluded.updated_by, updated_at_ns = excluded.updated_at_ns",
            params![company, person, v, ctx.actor, ctx.now_ns as i64],
        )?,
        None => conn.execute(
            "DELETE FROM payroll_provider_id WHERE company_id = ?1 AND person_id = ?2",
            params![company, person],
        )?,
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.provider_id")
            .node(company)
            .record(&format!("person:{person}"))
            .after(value.as_deref().unwrap_or("").as_bytes()),
    )?;
    if !by_owner && before != value {
        crate::email::notify_owner(
            conn,
            ctx,
            "Payroll employee ID changed",
            &format!(
                "{} changed the payroll provider employee ID of {} from {} to {}. If you \
                 didn't expect this, check it in Payroll before the next export.",
                ctx.actor,
                Names::load(conn)?.person(person),
                before.as_deref().unwrap_or("none"),
                value.as_deref().unwrap_or("none")
            ),
        )?;
    }
    Ok(())
}

/// The approved period as a file for the payroll provider (`payroll.approve`).
/// Names, provider IDs, hours and tips only: no pay rates, tax IDs or bank
/// details. Refused while someone paid has no provider ID. Each download is
/// audited.
pub fn export(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
    layout: Layout,
) -> CoreResult<ExportFile> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, company)?;
    let p = stored_period(conn, company, start)?;
    let names = Names::load(conn)?;
    let ids = provider_id_map(conn, company)?;
    let (own, carried) = stored_lines(conn, &names, &p)?;
    let all: Vec<&Line> = own.iter().chain(carried.iter()).collect();
    let off = time_off_in(conn, &names, company, &date_of(p.start))?;
    let missing: std::collections::BTreeSet<String> = all
        .iter()
        .map(|l| (l.person_id, &l.person_name))
        .chain(off.iter().map(|t| (t.person_id, &t.person_name)))
        .filter(|(id, _)| !ids.contains_key(id))
        .map(|(_, name)| name.clone())
        .collect();
    if !missing.is_empty() {
        return Err(CoreError::Invalid(format!(
            "add the payroll provider's employee ID for {}",
            missing.into_iter().collect::<Vec<_>>().join(", ")
        )));
    }
    let (from, to) = (date_of(p.start), date_of(p.end));
    let mut out = String::new();
    let mut rows = 0i64;
    match layout {
        Layout::Gusto => {
            out.push_str("Last_name,First_name,Gusto_employee_id,Regular_hours,Overtime_hours,Double_overtime_hours,cash_tips,Vacation_hours,Sick_hours,Holiday_hours,work_state\r\n");
            let mut per: BTreeMap<(String, i64), (Totals, [i64; 3])> = BTreeMap::new();
            for l in &all {
                let (t, _) = per.entry((l.person_name.clone(), l.person_id)).or_default();
                t.regular += l.regular_minutes;
                t.overtime += l.overtime_minutes;
                t.tips += l.tips_cents;
            }
            for o in &off {
                let (_, k) = per.entry((o.person_name.clone(), o.person_id)).or_default();
                k[o.kind as usize] += o.minutes;
            }
            for ((name, person), (t, k)) in per {
                let (first, last) = split_name(&name);
                let state = crate::work_style::person_work_state(conn, person, company)?;
                out.push_str(&format!(
                    "{},{},{},{},{},0.00,{},{},{},{},{}\r\n",
                    text_cell(&last),
                    text_cell(&first),
                    text_cell(&ids[&person]),
                    hours_cell(t.regular),
                    hours_cell(t.overtime),
                    cents_cell(t.tips),
                    hours_cell(k[0]),
                    hours_cell(k[1]),
                    hours_cell(k[2]),
                    state.unwrap_or_default()
                ));
                rows += 1;
            }
        }
        Layout::Neutral => {
            out.push_str("provider_employee_id,name,location,pay_type,hours,amount,period_start,period_end,worked_in_period_start,work_state\r\n");
            for l in &all {
                let id = text_cell(&ids[&l.person_id]);
                let name = text_cell(&l.person_name);
                let place = text_cell(&l.place_name);
                let state = crate::work_style::work_state(conn, l.person_id, l.place_id)?
                    .unwrap_or_default();
                let mut row = |kind: &str, hours: String, amount: String| {
                    out.push_str(&format!(
                        "{id},{name},{place},{kind},{hours},{amount},{from},{to},{},{state}\r\n",
                        l.worked_in
                    ));
                    rows += 1;
                };
                if l.regular_minutes != 0 {
                    row("regular", hours_cell(l.regular_minutes), String::new());
                }
                if l.overtime_minutes != 0 {
                    row("overtime", hours_cell(l.overtime_minutes), String::new());
                }
                if l.tips_cents != 0 {
                    row("cash_tips", String::new(), cents_cell(l.tips_cents));
                }
            }
            // Time off has no place; the provider pays it at the person's job.
            let mut per: BTreeMap<(String, i64, TimeOffKind), i64> = BTreeMap::new();
            for o in &off {
                *per.entry((o.person_name.clone(), o.person_id, o.kind))
                    .or_default() += o.minutes;
            }
            for ((name, person, kind), minutes) in per {
                let state = crate::work_style::person_work_state(conn, person, company)?;
                out.push_str(&format!(
                    "{},{},,{},{},,{from},{to},{from},{}\r\n",
                    text_cell(&ids[&person]),
                    text_cell(&name),
                    kind.key(),
                    hours_cell(minutes),
                    state.unwrap_or_default()
                ));
                rows += 1;
            }
        }
    }
    let kind = match layout {
        Layout::Gusto => "gusto",
        Layout::Neutral => "payroll",
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.export")
            .node(company)
            .record(&format!("payroll_period:{}:{kind}", p.id))
            .after(out.as_bytes()),
    )?;
    Ok(ExportFile {
        file_name: format!("{kind}-{from}-to-{to}.csv"),
        content: out,
        rows,
    })
}

/// "I've submitted payroll": marks an approved period as sent to the provider
/// (`payroll.approve`).
pub fn mark_submitted(conn: &Connection, ctx: &Ctx, company: i64, start: &str) -> CoreResult<()> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, company)?;
    let p = stored_period(conn, company, start)?;
    if p.status == PeriodStatus::Exported {
        return Ok(());
    }
    conn.execute(
        "UPDATE payroll_period SET status = 'exported', exported_by = ?1, exported_at_ns = ?2
         WHERE id = ?3",
        params![ctx.actor, ctx.now_ns as i64, p.id],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.submitted")
            .node(company)
            .record(&format!("payroll_period:{}", p.id)),
    )?;
    Ok(())
}

// ---------------------------------------------------------------- time off (#275)

/// Most hours in one time off entry.
pub const MAX_TIME_OFF_MINUTES: i64 = 200 * 60;
/// Shortest entry: a quarter hour.
pub const MIN_TIME_OFF_MINUTES: i64 = 15;
/// Longest note.
pub const MAX_TIME_OFF_NOTE: usize = 200;
/// Most entries in one period.
pub const MAX_TIME_OFF_ENTRIES: i64 = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TimeOffKind {
    Vacation = 0,
    Sick = 1,
    Holiday = 2,
}

impl TimeOffKind {
    pub fn key(self) -> &'static str {
        match self {
            TimeOffKind::Vacation => "vacation",
            TimeOffKind::Sick => "sick",
            TimeOffKind::Holiday => "holiday",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "sick" => TimeOffKind::Sick,
            "holiday" => TimeOffKind::Holiday,
            _ => TimeOffKind::Vacation,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeOff {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub kind: TimeOffKind,
    pub minutes: i64,
    pub note: String,
    pub created_by: String,
    pub created_at_ns: u64,
}

fn time_off_in(
    conn: &Connection,
    names: &Names,
    company: i64,
    period_start: &str,
) -> CoreResult<Vec<TimeOff>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, person_id, kind, minutes, note, created_by, created_at_ns
         FROM payroll_time_off WHERE company_id = ?1 AND period_start = ?2 ORDER BY id",
    )?;
    let mut out = stmt
        .query_map(params![company, period_start], |r| {
            Ok(TimeOff {
                id: r.get(0)?,
                person_id: r.get(1)?,
                person_name: String::new(),
                kind: TimeOffKind::from_key(&r.get::<_, String>(2)?),
                minutes: r.get(3)?,
                note: r.get(4)?,
                created_by: r.get(5)?,
                created_at_ns: r.get::<_, i64>(6)? as u64,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for t in &mut out {
        t.person_name = names.person(t.person_id);
    }
    out.sort_by(|a, b| {
        (&a.person_name, a.person_id, a.id).cmp(&(&b.person_name, b.person_id, b.id))
    });
    Ok(out)
}

/// Owner (`payroll.approve`) or HR (`people.manage`) at the company.
fn authorize_time_off(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<()> {
    if access::allows(conn, ctx, cap::PAYROLL_APPROVE, company) {
        return Ok(());
    }
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company).map(|_| ())
}

/// The period must be a real, not yet approved one.
fn open_period(conn: &Connection, company: i64, start: &str) -> CoreResult<String> {
    let s = schedule_or_err(conn, company)?;
    let (from, _) = period_at(&s, start)?;
    if stored(conn, company)?.iter().any(|p| p.start == from) {
        return Err(CoreError::Invalid(
            "this period is approved; time off can't change now".into(),
        ));
    }
    Ok(date_of(from))
}

/// Adds paid time off for a person in an open period (`payroll.approve` or
/// `people.manage`). Hours are in minutes, a quarter hour to 200 hours.
#[allow(clippy::too_many_arguments)]
pub fn add_time_off(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
    person: i64,
    kind: TimeOffKind,
    minutes: i64,
    note: &str,
) -> CoreResult<i64> {
    require_company(conn, company)?;
    authorize_time_off(conn, ctx, company)?;
    let period = open_period(conn, company, start)?;
    if !(MIN_TIME_OFF_MINUTES..=MAX_TIME_OFF_MINUTES).contains(&minutes) {
        return Err(CoreError::Invalid(
            "time off is from a quarter hour to 200 hours".into(),
        ));
    }
    let note = note.trim();
    if note.chars().count() > MAX_TIME_OFF_NOTE || note.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "a note is up to {MAX_TIME_OFF_NOTE} characters on one line"
        )));
    }
    let works: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM job WHERE person_id = ?1 AND company_id = ?2 LIMIT 1",
            params![person, company],
            |r| r.get(0),
        )
        .optional()?;
    if works.is_none() {
        return Err(CoreError::NotFound(format!(
            "person {person} at this company"
        )));
    }
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM payroll_time_off WHERE company_id = ?1 AND period_start = ?2",
        params![company, period],
        |r| r.get(0),
    )?;
    if count >= MAX_TIME_OFF_ENTRIES {
        return Err(CoreError::Invalid(
            "too many time off entries in this period".into(),
        ));
    }
    conn.execute(
        "INSERT INTO payroll_time_off (company_id, period_start, person_id, kind, minutes, note, created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![company, period, person, kind.key(), minutes, note, ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.time_off")
            .node(company)
            .record(&format!("person:{person}"))
            .after(format!("{period}|{}|{minutes}", kind.key()).as_bytes()),
    )?;
    Ok(id)
}

/// Removes a time off entry from an open period (same access as adding).
pub fn remove_time_off(conn: &Connection, ctx: &Ctx, company: i64, id: i64) -> CoreResult<()> {
    require_company(conn, company)?;
    authorize_time_off(conn, ctx, company)?;
    let row: Option<(String, i64, String, i64)> = conn
        .query_row(
            "SELECT period_start, person_id, kind, minutes FROM payroll_time_off WHERE id = ?1 AND company_id = ?2",
            params![id, company],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (period, person, kind, minutes) =
        row.ok_or_else(|| CoreError::NotFound(format!("time off {id}")))?;
    open_period(conn, company, &period)?;
    conn.execute("DELETE FROM payroll_time_off WHERE id = ?1", [id])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.time_off_remove")
            .node(company)
            .record(&format!("person:{person}"))
            .before(format!("{period}|{kind}|{minutes}").as_bytes()),
    )?;
    Ok(())
}

/// Weekdays (Monday to Friday) from `first` to `last`, per pay period start.
/// Refuses if a period they fall in is approved, or there is no pay schedule.
pub(crate) fn weekdays_by_period(
    conn: &Connection,
    company: i64,
    first: &str,
    last: &str,
) -> CoreResult<Vec<(String, i64)>> {
    let s = schedule_or_err(conn, company)?;
    let approved: Vec<i64> = stored(conn, company)?
        .into_iter()
        .map(|p| p.start)
        .collect();
    let (a, b) = (day(first)?, day(last)?);
    let mut out: Vec<(String, i64)> = Vec::new();
    for d in a..=b {
        let (start_day, _) = period_containing(&s, d)?;
        let start = date_of(start_day);
        if approved.contains(&start_day) {
            return Err(CoreError::Invalid(format!(
                "the pay period starting {start} is approved; time off can't change now"
            )));
        }
        if localtime::weekday(d) >= 5 {
            continue;
        }
        match out.last_mut() {
            Some((p, n)) if *p == start => *n += 1,
            _ => out.push((start, 1)),
        }
    }
    Ok(out)
}

/// Adds approved paid time off from a staff request (#396): one entry per pay
/// period, weekdays times the hours per day. The caller already checked who may
/// approve; the entries name the request and the approver.
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_requested_time_off(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    person: i64,
    first: &str,
    last: &str,
    kind: TimeOffKind,
    minutes_per_day: i64,
    note: &str,
    request: i64,
) -> CoreResult<usize> {
    let periods = weekdays_by_period(conn, company, first, last)?;
    for (period, days) in &periods {
        let minutes = days * minutes_per_day;
        conn.execute(
            "INSERT INTO payroll_time_off (company_id, period_start, person_id, kind, minutes, note, created_by, created_at_ns, request_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![company, period, person, kind.key(), minutes, note, ctx.actor, ctx.now_ns as i64, request],
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("payroll.time_off")
                .node(company)
                .record(&format!("person:{person}"))
                .after(format!("{period}|{}|{minutes}|request:{request}", kind.key()).as_bytes()),
        )?;
    }
    Ok(periods.len())
}

// ---------------------------------------------------------------- pay details (#276, #277)

/// A sealed copy of a person's private details (pay among them), as HR saved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedCopy {
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    pub saved_at_ns: u64,
    /// The local day it was saved, in the company's time zone.
    pub saved_on: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPayDetails {
    pub person_id: i64,
    pub person_name: String,
    /// The pay type of the person's latest job at the company.
    pub pay_type: String,
    /// Copies in effect from the period's first day on, oldest first; the last
    /// one is current. Empty for readers without the HR key, or with nothing saved.
    pub copies: Vec<SealedCopy>,
    /// True when private details were saved during the period.
    pub changed_in_period: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobChangeKind {
    Started,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobChange {
    pub person_id: i64,
    pub person_name: String,
    pub kind: JobChangeKind,
    pub date: String,
    pub place_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayDetails {
    /// Whether the caller may open the copies (`people.personal.read`).
    pub can_open: bool,
    pub people: Vec<PersonPayDetails>,
    pub job_changes: Vec<JobChange>,
    /// Pay changes dated inside the period, with hours before and from the
    /// date (#589).
    pub rate_splits: Vec<crate::job_changes::RateSplit>,
}

/// Pay changes and sealed pay for the people in a period (`payroll.read`).
/// Ciphertext only, and only for callers with the HR key's access; each
/// person whose copies are returned is audited as a private details view.
pub fn pay_details(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
) -> CoreResult<PayDetails> {
    let tz = require_company(conn, company)?;
    let dash = dashboard(conn, ctx, company, start)?;
    let (from, to) = (day(&dash.start)?, day(&dash.end)?);
    let local = |ns: i64| localtime::local_date(ns as u64, &tz);
    let in_period = |d: &str| day(d).map(|n| n >= from && n <= to).unwrap_or(false);
    let names = Names::load(conn)?;
    let can_open = access::allows(conn, ctx, cap::PEOPLE_PERSONAL_READ, company);

    // Job starts and ends in the period.
    let mut job_changes = Vec::new();
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, start_date, end_date, location_id FROM job WHERE company_id = ?1",
    )?;
    let jobs = stmt
        .query_map([company], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (person, started, ended, place) in &jobs {
        let place_name = place.map(|p| names.place(p)).unwrap_or_default();
        if in_period(started) {
            job_changes.push(JobChange {
                person_id: *person,
                person_name: names.person(*person),
                kind: JobChangeKind::Started,
                date: started.clone(),
                place_name: place_name.clone(),
            });
        }
        if let Some(e) = ended.as_ref().filter(|e| in_period(e)) {
            job_changes.push(JobChange {
                person_id: *person,
                person_name: names.person(*person),
                kind: JobChangeKind::Ended,
                date: e.clone(),
                place_name,
            });
        }
    }
    job_changes.sort_by(|a, b| (&a.date, &a.person_name).cmp(&(&b.date, &b.person_name)));

    // Everyone paid in the period, or whose job started or ended in it.
    let mut ids: Vec<i64> = dash
        .lines
        .iter()
        .chain(dash.carried.iter())
        .map(|l| l.person_id)
        .chain(dash.time_off.iter().map(|t| t.person_id))
        .chain(job_changes.iter().map(|j| j.person_id))
        .collect();
    ids.sort_unstable();
    ids.dedup();

    let mut current = conn.prepare_cached(
        "SELECT hr_version, hr_ciphertext, updated_at_ns FROM person_sensitive WHERE person_id = ?1 AND company_id = ?2",
    )?;
    let mut older = conn.prepare_cached(
        "SELECT hr_version, hr_ciphertext, saved_at_ns, replaced_at_ns FROM person_sensitive_history
         WHERE person_id = ?1 AND company_id = ?2 ORDER BY replaced_at_ns, id",
    )?;
    let mut pay_type = conn.prepare_cached(
        "SELECT pay_type FROM job WHERE person_id = ?1 AND company_id = ?2 ORDER BY start_date DESC, id DESC LIMIT 1",
    )?;
    let mut people = Vec::new();
    for person in ids {
        let mut copies: Vec<SealedCopy> = Vec::new();
        for row in older.query_map(params![person, company], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })? {
            let (v, ct, saved, replaced) = row?;
            // Only copies still in effect on or after the period's first day.
            if day(&local(replaced)).map(|d| d < from).unwrap_or(true) {
                continue;
            }
            copies.push(SealedCopy {
                hr_version: v as u32,
                hr_ciphertext: ct,
                saved_at_ns: saved as u64,
                saved_on: local(saved),
            });
        }
        if let Some((v, ct, saved)) = current
            .query_row(params![person, company], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .optional()?
        {
            copies.push(SealedCopy {
                hr_version: v as u32,
                hr_ciphertext: ct,
                saved_at_ns: saved as u64,
                saved_on: local(saved),
            });
        }
        let changed_in_period = copies.iter().any(|c| in_period(&c.saved_on));
        if can_open && !copies.is_empty() {
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("people.sensitive_view")
                    .node(company)
                    .record(&format!("person:{person}")),
            )?;
        } else {
            copies.clear();
        }
        people.push(PersonPayDetails {
            person_id: person,
            person_name: names.person(person),
            pay_type: pay_type
                .query_row(params![person, company], |r| r.get(0))
                .optional()?
                .unwrap_or_else(|| "hourly".into()),
            copies,
            changed_in_period,
        });
    }
    people.sort_by(|a, b| (&a.person_name, a.person_id).cmp(&(&b.person_name, b.person_id)));
    Ok(PayDetails {
        can_open,
        people,
        job_changes,
        rate_splits: crate::job_changes::rate_splits(conn, company, &dash.start, &dash.end)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::PayType;
    use crate::fixture::{give, sample, Sample, ADMIN, HR, MANAGER, OWNER, STAFF};
    use crate::people::{self, JobInput, PersonInput};
    use crate::time::{self, ClockOut};
    use crate::timesheet;

    const ANN: &str = "aaaaa-aaaaa";
    const MAI: &str = "ccccc-ccccc";
    const HOUR: u64 = 3_600_000_000_000;
    /// Monday 2026-12-07, 00:00 in Chicago (06:00 UTC).
    const MON: u64 = (20_794 * 86_400 + 6 * 3_600) * 1_000_000_000;
    /// Tuesday after the week, when payroll is run.
    const TUE: u64 = MON + 8 * 24 * HOUR + 10 * HOUR;

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    fn setup() -> Sample {
        let s = sample();
        give(
            &s.conn,
            MANAGER,
            ANN,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        for (name, p) in [("Ann", ANN), ("Mai", MAI)] {
            people::save_person(
                &s.conn,
                &at(HR, MON),
                &PersonInput {
                    id: None,
                    display_name: name.into(),
                    work_email: None,
                    work_phone: None,
                    principal: Some(p.into()),
                    personal: None,
                },
                Some(&JobInput {
                    id: None,
                    person_id: 0,
                    company_id: s.company_a,
                    location_id: Some(s.location_1),
                    job_title_id: None,
                    manager_id: None,
                    start_date: "2026-01-05".into(),
                    end_date: None,
                    pay_type: PayType::Hourly,
                    remote: None,
                }),
            )
            .unwrap();
        }
        set_schedule(
            &s.conn,
            &at(OWNER, MON),
            s.company_a,
            &Schedule {
                kind: ScheduleKind::Weekly,
                anchor_date: Some("2026-11-02".into()),
            },
        )
        .unwrap();
        s
    }

    fn work(s: &Sample, who: &str, start: u64, hours: u64, tips: i64) {
        let j = time::my_time(&s.conn, &at(who, start), start - HOUR, start)
            .unwrap()
            .places[0]
            .job_id;
        time::clock_in(&s.conn, &at(who, start), j, None).unwrap();
        time::clock_out(
            &s.conn,
            &at(who, start + hours * HOUR),
            &ClockOut {
                cash_tips_cents: tips,
                ..ClockOut::default()
            },
        )
        .unwrap();
    }

    /// Ann works 9 hours Monday to Friday: 40 regular, 5 overtime.
    fn long_week(s: &Sample) {
        for d in 0..5 {
            work(s, ANN, MON + d * 24 * HOUR + 8 * HOUR, 9, 1_000);
        }
    }

    fn approve_sheet(s: &Sample) -> i64 {
        let ids = timesheet::submit_week(&s.conn, &at(ANN, TUE), "2026-12-07").unwrap();
        timesheet::decide(&s.conn, &at(MAI, TUE), ids[0], true, "").unwrap();
        ids[0]
    }

    #[test]
    fn a_period_waits_for_timesheets_then_snapshots_on_approval() {
        let s = setup();
        long_week(&s);
        let start = "2026-12-07";
        // Not over yet, and nothing approved.
        let dash = dashboard(&s.conn, &at(OWNER, MON + 50 * HOUR), s.company_a, start).unwrap();
        assert!(!dash.ended);
        assert!(matches!(
            approve(
                &s.conn,
                &at(OWNER, MON + 50 * HOUR),
                s.company_a,
                start,
                &[]
            ),
            Err(CoreError::Invalid(_))
        ));
        let dash = dashboard(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        assert!(dash.ended && dash.lines.is_empty());
        assert_eq!(dash.waiting.len(), 1);
        assert_eq!(dash.waiting[0].reason, WaitReason::NotSubmitted);
        assert!(matches!(
            approve(&s.conn, &at(OWNER, TUE), s.company_a, start, &[]),
            Err(CoreError::Invalid(_))
        ));
        // The start must be a period start.
        assert!(matches!(
            dashboard(&s.conn, &at(OWNER, TUE), s.company_a, "2026-12-08"),
            Err(CoreError::Invalid(_))
        ));

        approve_sheet(&s);
        let dash = dashboard(&s.conn, &at(HR, TUE), s.company_a, start).unwrap();
        assert!(dash.waiting.is_empty());
        assert_eq!(dash.lines.len(), 1);
        let l = &dash.lines[0];
        assert_eq!(
            (
                l.person_name.as_str(),
                l.regular_minutes,
                l.overtime_minutes,
                l.tips_cents
            ),
            ("Ann", 40 * 60, 5 * 60, 5_000)
        );
        // HR reads but can't approve; staff can't read.
        assert!(matches!(
            approve(&s.conn, &at(HR, TUE), s.company_a, start, &[]),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            dashboard(&s.conn, &at(STAFF, TUE), s.company_a, start),
            Err(CoreError::Denied(_))
        ));
        let id = approve(&s.conn, &at(OWNER, TUE), s.company_a, start, &[]).unwrap();
        assert!(matches!(
            approve(&s.conn, &at(OWNER, TUE), s.company_a, start, &[]),
            Err(CoreError::Invalid(_))
        ));
        let o = overview(&s.conn, &at(OWNER, TUE), s.company_a).unwrap();
        assert_eq!(o.periods.len(), 1);
        assert_eq!(o.periods[0].id, id);
        assert_eq!(o.periods[0].overtime_minutes, 300);
        assert_eq!(o.next_start.as_deref(), Some("2026-12-14"));
        let dash = dashboard(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        assert_eq!(dash.status, Some(PeriodStatus::Approved));
        assert_eq!(dash.lines[0].overtime_minutes, 300);
        let n: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'payroll.approve'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn changes_after_approval_carry_into_the_next_period() {
        let s = setup();
        long_week(&s);
        let sheet = approve_sheet(&s);
        approve(&s.conn, &at(OWNER, TUE), s.company_a, "2026-12-07", &[]).unwrap();
        // Friday's shift was an hour shorter: overtime drops by an hour.
        timesheet::reopen(&s.conn, &at(MAI, TUE), sheet, "Friday ended early").unwrap();
        let fri = MON + 4 * 24 * HOUR + 8 * HOUR;
        let e = timesheet::my_week(&s.conn, &at(ANN, TUE), "2026-12-07")
            .unwrap()
            .entries
            .into_iter()
            .find(|e| e.started_at_ns == fri)
            .unwrap();
        time::fix_entry(
            &s.conn,
            &at(MAI, TUE),
            e.id,
            fri,
            Some(fri + 8 * HOUR),
            "ended early",
        )
        .unwrap();
        approve_sheet(&s);
        let later = TUE + 7 * 24 * HOUR;
        let dash = dashboard(&s.conn, &at(OWNER, later), s.company_a, "2026-12-14").unwrap();
        assert!(dash.lines.is_empty());
        assert_eq!(dash.carried.len(), 1);
        let c = &dash.carried[0];
        assert_eq!(
            (
                c.worked_in.as_str(),
                c.regular_minutes,
                c.overtime_minutes,
                c.tips_cents
            ),
            ("2026-12-07", 0, -60, 0)
        );
        approve(&s.conn, &at(OWNER, later), s.company_a, "2026-12-14", &[]).unwrap();
        // Paid once: nothing carries into the period after.
        let dash = dashboard(
            &s.conn,
            &at(OWNER, later + 7 * 24 * HOUR),
            s.company_a,
            "2026-12-21",
        )
        .unwrap();
        assert!(dash.carried.is_empty());
        let done = dashboard(&s.conn, &at(OWNER, later), s.company_a, "2026-12-14").unwrap();
        assert_eq!(done.carried.len(), 1);
    }

    #[test]
    fn people_left_out_are_paid_later() {
        let s = setup();
        long_week(&s);
        let ann: i64 = s
            .conn
            .query_row(
                "SELECT id FROM person WHERE display_name = 'Ann'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        approve(&s.conn, &at(OWNER, TUE), s.company_a, "2026-12-07", &[ann]).unwrap();
        approve_sheet(&s);
        let later = TUE + 7 * 24 * HOUR;
        let dash = dashboard(&s.conn, &at(OWNER, later), s.company_a, "2026-12-14").unwrap();
        assert_eq!(dash.carried.len(), 1);
        assert_eq!(dash.carried[0].regular_minutes, 40 * 60);
        // An earlier period can't be approved after a later one.
        assert!(matches!(
            approve(&s.conn, &at(OWNER, later), s.company_a, "2026-11-30", &[]),
            Err(CoreError::Invalid(_))
        ));
    }

    fn d(s: &str) -> i64 {
        day(s).unwrap()
    }

    #[test]
    fn periods_follow_the_schedule() {
        let weekly = Schedule {
            kind: ScheduleKind::Weekly,
            anchor_date: Some("2026-11-02".into()),
        };
        assert_eq!(
            period_containing(&weekly, d("2026-12-13")).unwrap(),
            (d("2026-12-07"), d("2026-12-13"))
        );
        assert_eq!(
            period_containing(&weekly, d("2026-10-30")).unwrap(),
            (d("2026-10-26"), d("2026-11-01"))
        );
        let bi = Schedule {
            kind: ScheduleKind::Biweekly,
            anchor_date: Some("2026-11-02".into()),
        };
        assert_eq!(
            period_containing(&bi, d("2026-11-20")).unwrap(),
            (d("2026-11-16"), d("2026-11-29"))
        );
        let semi = Schedule {
            kind: ScheduleKind::Semimonthly,
            anchor_date: None,
        };
        assert_eq!(
            period_containing(&semi, d("2027-02-20")).unwrap(),
            (d("2027-02-16"), d("2027-02-28"))
        );
        assert_eq!(
            period_containing(&semi, d("2027-02-15")).unwrap(),
            (d("2027-02-01"), d("2027-02-15"))
        );
        let monthly = Schedule {
            kind: ScheduleKind::Monthly,
            anchor_date: None,
        };
        assert_eq!(
            period_containing(&monthly, d("2028-02-10")).unwrap(),
            (d("2028-02-01"), d("2028-02-29"))
        );
        assert!(period_at(&monthly, "2028-02-02").is_err());
        assert!(day("2026-02-31").is_err());
    }

    #[test]
    fn export_needs_provider_ids_and_guards_cells() {
        let s = setup();
        long_week(&s);
        approve_sheet(&s);
        let start = "2026-12-07";
        assert!(matches!(
            export(&s.conn, &at(OWNER, TUE), s.company_a, start, Layout::Gusto),
            Err(CoreError::Invalid(_))
        ));
        approve(&s.conn, &at(OWNER, TUE), s.company_a, start, &[]).unwrap();
        let people = export_people(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0].provider_id, None);
        // No remote job and no address: blank state, warned on the export step.
        assert_eq!(people[0].work_state, None);
        let err = export(&s.conn, &at(OWNER, TUE), s.company_a, start, Layout::Gusto);
        assert!(matches!(err, Err(CoreError::Invalid(m)) if m.contains("Ann")));
        // Staff can't set IDs; HR can. HR can't export.
        let ann = people[0].person_id;
        assert!(matches!(
            set_provider_id(&s.conn, &at(STAFF, TUE), s.company_a, ann, Some("1")),
            Err(CoreError::Denied(_))
        ));
        set_provider_id(&s.conn, &at(HR, TUE), s.company_a, ann, Some("=E-17,\"x\"")).unwrap();
        assert!(matches!(
            export(&s.conn, &at(HR, TUE), s.company_a, start, Layout::Gusto),
            Err(CoreError::Denied(_))
        ));
        let g = export(&s.conn, &at(OWNER, TUE), s.company_a, start, Layout::Gusto).unwrap();
        assert_eq!(
            g.content,
            "Last_name,First_name,Gusto_employee_id,Regular_hours,Overtime_hours,Double_overtime_hours,cash_tips,Vacation_hours,Sick_hours,Holiday_hours,work_state\r\n\
             ,Ann,\"'=E-17,\"\"x\"\"\",40.00,5.00,0.00,50.00,0.00,0.00,0.00,\r\n"
        );
        assert_eq!(g.file_name, "gusto-2026-12-07-to-2026-12-13.csv");
        set_provider_id(&s.conn, &at(HR, TUE), s.company_a, ann, Some("E17")).unwrap();
        let n = export(
            &s.conn,
            &at(OWNER, TUE),
            s.company_a,
            start,
            Layout::Neutral,
        )
        .unwrap();
        assert_eq!(n.rows, 3);
        assert!(n
            .content
            .contains("E17,Ann,Location 1,overtime,5.00,,2026-12-07,2026-12-13,2026-12-07,\r\n"));
        assert!(n.content.contains("E17,Ann,Location 1,cash_tips,,50.00,"));
        mark_submitted(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        let d = dashboard(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        assert_eq!(d.status, Some(PeriodStatus::Exported));
        let audits: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'payroll.export'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audits, 2);
    }

    #[test]
    fn time_off_is_added_before_approval_and_exported() {
        let s = setup();
        long_week(&s);
        approve_sheet(&s);
        let start = "2026-12-07";
        let people = people::directory(&s.conn, &at(HR, TUE), None).unwrap();
        let id_of = |n: &str| people.iter().find(|p| p.display_name == n).unwrap().id;
        let (ann, mai) = (id_of("Ann"), id_of("Mai"));
        // Staff and a location manager can't; HR and the owner can.
        for who in [STAFF, MAI] {
            assert!(matches!(
                add_time_off(
                    &s.conn,
                    &at(who, TUE),
                    s.company_a,
                    start,
                    ann,
                    TimeOffKind::Sick,
                    60,
                    ""
                ),
                Err(CoreError::Denied(_))
            ));
        }
        for bad in [0, 10, 200 * 60 + 1] {
            assert!(matches!(
                add_time_off(
                    &s.conn,
                    &at(HR, TUE),
                    s.company_a,
                    start,
                    ann,
                    TimeOffKind::Sick,
                    bad,
                    ""
                ),
                Err(CoreError::Invalid(_))
            ));
        }
        assert!(matches!(
            add_time_off(
                &s.conn,
                &at(HR, TUE),
                s.company_a,
                "2026-12-08",
                ann,
                TimeOffKind::Sick,
                60,
                ""
            ),
            Err(CoreError::Invalid(_))
        ));
        let vac = add_time_off(
            &s.conn,
            &at(HR, TUE),
            s.company_a,
            start,
            mai,
            TimeOffKind::Vacation,
            8 * 60,
            "Trip",
        )
        .unwrap();
        let gone = add_time_off(
            &s.conn,
            &at(OWNER, TUE),
            s.company_a,
            start,
            ann,
            TimeOffKind::Holiday,
            60,
            "",
        )
        .unwrap();
        add_time_off(
            &s.conn,
            &at(OWNER, TUE),
            s.company_a,
            start,
            ann,
            TimeOffKind::Sick,
            4 * 60,
            "",
        )
        .unwrap();
        remove_time_off(&s.conn, &at(OWNER, TUE), s.company_a, gone).unwrap();
        let d = dashboard(&s.conn, &at(HR, TUE), s.company_a, start).unwrap();
        assert_eq!(
            d.time_off
                .iter()
                .map(|t| (t.person_name.as_str(), t.kind, t.minutes))
                .collect::<Vec<_>>(),
            vec![
                ("Ann", TimeOffKind::Sick, 240),
                ("Mai", TimeOffKind::Vacation, 480)
            ]
        );

        approve(&s.conn, &at(OWNER, TUE), s.company_a, start, &[]).unwrap();
        // Locked once approved.
        assert!(matches!(
            add_time_off(
                &s.conn,
                &at(HR, TUE),
                s.company_a,
                start,
                ann,
                TimeOffKind::Sick,
                60,
                ""
            ),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            remove_time_off(&s.conn, &at(OWNER, TUE), s.company_a, vac),
            Err(CoreError::Invalid(_))
        ));
        assert_eq!(
            dashboard(&s.conn, &at(HR, TUE), s.company_a, start)
                .unwrap()
                .time_off
                .len(),
            2
        );
        // Mai has only time off, and still needs an ID and is exported.
        let listed = export_people(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        assert_eq!(listed.len(), 2);
        set_provider_id(&s.conn, &at(HR, TUE), s.company_a, ann, Some("E17")).unwrap();
        assert!(matches!(
            export(&s.conn, &at(OWNER, TUE), s.company_a, start, Layout::Gusto),
            Err(CoreError::Invalid(m)) if m.contains("Mai")
        ));
        // An ID another person holds is refused (#294).
        assert!(matches!(
            set_provider_id(&s.conn, &at(HR, TUE), s.company_a, mai, Some(" E17 ")),
            Err(CoreError::Invalid(m)) if m.contains("E17")
        ));
        let mails = |conn: &Connection| -> i64 {
            conn.query_row(
                "SELECT COUNT(*) FROM email_outbox WHERE subject = 'Payroll employee ID changed'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        s.conn
            .execute(
                "INSERT INTO notify_setting (key, value) VALUES ('owner_email', 'owner@example.com')",
                [],
            )
            .unwrap();
        let before = mails(&s.conn);
        set_provider_id(&s.conn, &at(HR, TUE), s.company_a, mai, Some("E18")).unwrap();
        assert_eq!(mails(&s.conn), before + 1, "the owner hears of HR's change");
        set_provider_id(&s.conn, &at(OWNER, TUE), s.company_a, mai, Some("E18")).unwrap();
        assert_eq!(
            mails(&s.conn),
            before + 1,
            "no email for the owner's own change"
        );
        // HR can't change their own ID; the owner can.
        s.conn
            .execute(
                "UPDATE person SET principal = ?1 WHERE id = ?2",
                params![HR, mai],
            )
            .unwrap();
        assert!(matches!(
            set_provider_id(&s.conn, &at(HR, TUE), s.company_a, mai, Some("E99")),
            Err(CoreError::Denied(_))
        ));
        set_provider_id(&s.conn, &at(OWNER, TUE), s.company_a, mai, Some("E18")).unwrap();
        let g = export(&s.conn, &at(OWNER, TUE), s.company_a, start, Layout::Gusto).unwrap();
        assert!(g
            .content
            .contains(",Ann,E17,40.00,5.00,0.00,50.00,0.00,4.00,0.00,\r\n"));
        assert!(g
            .content
            .contains(",Mai,E18,0.00,0.00,0.00,0.00,8.00,0.00,0.00,\r\n"));
        let n = export(
            &s.conn,
            &at(OWNER, TUE),
            s.company_a,
            start,
            Layout::Neutral,
        )
        .unwrap();
        assert!(n
            .content
            .contains("E18,Mai,,vacation,8.00,,2026-12-07,2026-12-13,2026-12-07,\r\n"));
        assert!(n.content.contains("E17,Ann,,sick,4.00,,"));
        let audits: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action LIKE 'payroll.time_off%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audits, 4);
    }

    #[test]
    fn pay_details_show_changes_in_the_period_to_hr_only() {
        let s = setup();
        long_week(&s);
        approve_sheet(&s);
        let start = "2026-12-07";
        let people = people::directory(&s.conn, &at(HR, TUE), None).unwrap();
        let ann = people.iter().find(|p| p.display_name == "Ann").unwrap().id;
        // Saved before the period, then changed on Wednesday of it.
        crate::sensitive::save(
            &s.conn,
            &at(HR, MON - 30 * 24 * HOUR),
            ann,
            s.company_a,
            1,
            b"old",
            b"o",
        )
        .unwrap();
        crate::sensitive::save(
            &s.conn,
            &at(HR, MON + 50 * HOUR),
            ann,
            s.company_a,
            1,
            b"new",
            b"n",
        )
        .unwrap();
        let d = pay_details(&s.conn, &at(OWNER, TUE), s.company_a, start).unwrap();
        assert!(d.can_open);
        assert_eq!(d.people.len(), 1);
        let p = &d.people[0];
        assert_eq!(
            (
                p.person_name.as_str(),
                p.pay_type.as_str(),
                p.changed_in_period
            ),
            ("Ann", "hourly", true)
        );
        assert_eq!(
            p.copies
                .iter()
                .map(|c| (c.hr_ciphertext.as_slice(), c.saved_on.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (b"old".as_slice(), "2026-11-07"),
                (b"new".as_slice(), "2026-12-09")
            ]
        );
        let views: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'people.sensitive_view'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(views, 1);
        assert!(matches!(
            pay_details(&s.conn, &at(STAFF, TUE), s.company_a, start),
            Err(CoreError::Denied(_))
        ));
        // Rotating the HR key drops earlier copies.
        crate::sensitive::rotate(&s.conn, &at(HR, TUE), s.company_a).unwrap();
        let d = pay_details(&s.conn, &at(HR, TUE), s.company_a, start).unwrap();
        assert_eq!(d.people[0].copies.len(), 1);
        assert!(d.people[0].changed_in_period);
    }

    #[test]
    fn cells_and_numbers() {
        assert_eq!(hours_cell(2430), "40.50");
        assert_eq!(hours_cell(-60), "-1.00");
        assert_eq!(hours_cell(1), "0.02");
        assert_eq!(cents_cell(-5), "-0.05");
        assert_eq!(text_cell("@SUM(A1)"), "'@SUM(A1)");
        assert_eq!(text_cell("Tran, Ann"), "\"Tran, Ann\"");
        assert_eq!(
            split_name("Ann Marie Tran"),
            ("Ann Marie".into(), "Tran".into())
        );
    }
}
