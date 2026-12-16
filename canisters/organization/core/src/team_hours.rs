//! Team hours (#535; decision 0068; mockup board 61): each person's hours for
//! today, this week or the year so far, against their published shifts, with
//! the on-time rate, no-shows, overtime and days off. One read behind the Time
//! screen's Team hours tab, its endpoint, the dashboard widget and the Ask
//! tool (decision 0037).
//!
//! - **Worked:** clocked time inside the range; an open entry counts to now.
//! - **Overtime:** over 40 hours in a week (Monday to Sunday at the
//!   organization's time zone), per person.
//! - **On time:** the first clock-in for a published shift (from 2 hours before
//!   its start to its end) is no later than the place's grace after the start
//!   (default 5 minutes, set with the clock rules). A shift that ended with no
//!   clock-in is a no-show; one under way with no clock-in past the grace is
//!   "not in yet". People without published shifts have no on-time rate.
//! - **Days off:** approved time off overlapping the range.
//!
//! Who sees what: `time.read` (location managers, HR, the owner and admins)
//! sees everyone at the places they reach; anyone else sees only their own row.
//! Reads are aggregated in SQL so a year for 100 people stays cheap.

use crate::access::{self, cap};
use crate::{audit, localtime, org, time_fix, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};

const NS_PER_MIN: u64 = 60_000_000_000;
const NS_PER_DAY: u64 = 24 * 60 * NS_PER_MIN;
const NS_PER_WEEK: u64 = 7 * NS_PER_DAY;
/// Longest range: a year and a day or two, for "this year".
pub const MAX_RANGE_NS: u64 = 367 * NS_PER_DAY;
/// Overtime: over 40 hours in a week.
pub const WEEK_MINUTES: u64 = 40 * 60;
/// Entries crossing into the range started at most this long before it.
const LOOK_BACK_NS: u64 = 2 * NS_PER_DAY;
/// A clock-in this long before a shift's start still belongs to it.
const EARLY_NS: u64 = 2 * 60 * NS_PER_MIN;
/// 1970-01-01 was a Thursday: add 3 days so weeks start on Monday.
const MONDAY_SHIFT_NS: u64 = 3 * NS_PER_DAY;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub person_id: i64,
    pub person_name: String,
    /// Where they worked or were scheduled most in the range.
    pub place_id: Option<i64>,
    /// Worked inside the range; an open entry counts to now.
    pub minutes: u64,
    /// Published shifts starting in the range, the future ones included.
    pub scheduled_minutes: u64,
    /// Over 40 hours in each Monday-to-Sunday week.
    pub overtime_minutes: u64,
    /// Minutes worked in the week holding the range's end (for "near overtime").
    pub last_week_minutes: u64,
    /// Started shifts that had a clock-in by the grace.
    pub on_time: u32,
    pub late: u32,
    pub no_shows: u32,
    /// Under way, past the grace, no clock-in yet.
    pub not_in_yet: u32,
    /// The first clock-in inside the range.
    pub first_in_ns: Option<u64>,
    /// The last clock-out inside the range, when not clocked in now.
    pub last_out_ns: Option<u64>,
    pub clocked_in_now: bool,
    /// Still open 16 hours after clock-in.
    pub missed_clock_outs: u32,
    /// Days of approved time off in the range.
    pub time_off_days: u32,
}

impl Row {
    /// Out of 100, or `None` without started shifts.
    pub fn on_time_pct(&self) -> Option<u32> {
        let n = self.on_time + self.late + self.no_shows;
        (n > 0).then(|| (self.on_time * 100 + n / 2) / n)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamHours {
    pub from_ns: u64,
    pub to_ns: u64,
    /// By name.
    pub rows: Vec<Row>,
    /// The caller sees only their own row (no `time.read`).
    pub own_only: bool,
}

fn check_range(from_ns: u64, to_ns: u64) -> CoreResult<()> {
    if to_ns <= from_ns || to_ns - from_ns > MAX_RANGE_NS {
        return Err(CoreError::Invalid("pick a range of up to a year".into()));
    }
    Ok(())
}

/// Who the caller may see: `time.read` at the place, or themselves.
struct Seer {
    grants: Vec<access::Grant>,
    me: Option<i64>,
    place: Option<i64>,
    ancestors: HashMap<i64, Vec<i64>>,
    reads: HashMap<i64, bool>,
}

impl Seer {
    fn new(conn: &Connection, ctx: &Ctx, place: Option<i64>) -> CoreResult<Self> {
        if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
            return Err(CoreError::Denied("needs a signed-in user".into()));
        }
        let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
        if grants.is_empty() {
            return Err(CoreError::Denied(
                "needs access to this organization".into(),
            ));
        }
        let me = conn
            .query_row(
                "SELECT id FROM person WHERE principal = ?1",
                [&ctx.actor],
                |r| r.get(0),
            )
            .optional()?;
        Ok(Seer {
            grants,
            me,
            place,
            ancestors: HashMap::new(),
            reads: HashMap::new(),
        })
    }

    fn own_only(&self) -> bool {
        !self
            .grants
            .iter()
            .any(|g| access::grants_allow(std::slice::from_ref(g), cap::TIME_READ, &[g.node_id]))
    }

    /// Whether `person`'s time at `place_id` is in view.
    fn sees(&mut self, conn: &Connection, person: i64, place_id: i64) -> CoreResult<bool> {
        if !self.ancestors.contains_key(&place_id) {
            let a = access::ancestors(conn, place_id)?;
            let reads = access::grants_allow(&self.grants, cap::TIME_READ, &a);
            self.reads.insert(place_id, reads);
            self.ancestors.insert(place_id, a);
        }
        let in_place = self
            .place
            .is_none_or(|p| self.ancestors[&place_id].contains(&p));
        Ok(in_place && (self.reads[&place_id] || Some(person) == self.me))
    }
}

#[derive(Default)]
struct Acc {
    name: String,
    by_place: HashMap<i64, u64>,
    weeks: BTreeMap<u64, u64>,
    row: Row,
}

/// Team hours at `place` and below (or everywhere the caller reaches) for
/// `from_ns` to `to_ns`, up to a year.
pub fn team_hours(
    conn: &Connection,
    ctx: &Ctx,
    place: Option<i64>,
    from_ns: u64,
    to_ns: u64,
) -> CoreResult<TeamHours> {
    check_range(from_ns, to_ns)?;
    let mut seer = Seer::new(conn, ctx, place)?;
    let now = ctx.now_ns;
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    let tz = org::get(conn, root)?.time_zone;
    // Weeks run Monday to Sunday at the organization's time zone.
    let offset_ns = localtime::offset_secs(&tz, (from_ns / 1_000_000_000) as i64) * 1_000_000_000;
    let week_shift = MONDAY_SHIFT_NS as i64 + offset_ns;
    let week_of = |ns: u64| ((ns as i64 + week_shift).max(0) as u64) / NS_PER_WEEK;
    let mut people: BTreeMap<i64, Acc> = BTreeMap::new();

    // Worked minutes per person, place and week, in one aggregate.
    let mut stmt = conn.prepare_cached(
        "SELECT e.person_id, p.display_name, e.place_id,
                (max(e.started_at_ns, ?1) + ?5) / ?6 AS wk,
                sum(min(coalesce(e.ended_at_ns, max(?4, e.started_at_ns)), ?2)
                    - max(e.started_at_ns, ?1)),
                min(CASE WHEN e.started_at_ns >= ?1 THEN e.started_at_ns END),
                max(CASE WHEN e.ended_at_ns <= ?2 THEN e.ended_at_ns END),
                sum(e.ended_at_ns IS NULL AND ?4 - e.started_at_ns < ?7),
                sum(e.ended_at_ns IS NULL AND ?4 - e.started_at_ns >= ?7)
         FROM time_entry e JOIN person p ON p.id = e.person_id
         WHERE e.started_at_ns < ?2 AND e.started_at_ns >= ?3
           AND (e.ended_at_ns IS NULL OR e.ended_at_ns > ?1)
         GROUP BY e.person_id, e.place_id, wk",
    )?;
    let worked = stmt
        .query_map(
            rusqlite::params![
                from_ns as i64,
                to_ns as i64,
                from_ns.saturating_sub(LOOK_BACK_NS) as i64,
                now as i64,
                week_shift,
                NS_PER_WEEK as i64,
                crate::time::FORGOTTEN_AFTER_NS as i64,
            ],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    for (person, name, place_id, wk, ns, first, last, open, forgotten) in worked {
        if !seer.sees(conn, person, place_id)? {
            continue;
        }
        let a = people.entry(person).or_default();
        a.name = name;
        let ns = ns.unwrap_or(0).max(0) as u64;
        *a.by_place.entry(place_id).or_default() += ns;
        *a.weeks.entry(wk.max(0) as u64).or_default() += ns;
        let r = &mut a.row;
        if let Some(f) = first {
            let f = f as u64;
            r.first_in_ns = Some(r.first_in_ns.map_or(f, |x| x.min(f)));
        }
        if let Some(l) = last {
            let l = l as u64;
            r.last_out_ns = Some(r.last_out_ns.map_or(l, |x| x.max(l)));
        }
        r.clocked_in_now |= open > 0;
        r.missed_clock_outs += forgotten.max(0) as u32;
    }

    // Published shifts: scheduled minutes and how each started one went.
    let mut graces: HashMap<i64, u64> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT s.person_id, p.display_name, s.place_id, s.start_ns, s.end_ns,
                (SELECT min(e.started_at_ns) FROM time_entry e
                  WHERE e.person_id = s.person_id AND e.started_at_ns >= s.start_ns - ?3
                    AND e.started_at_ns < s.end_ns)
         FROM shift s JOIN person p ON p.id = s.person_id
         WHERE s.published = 1 AND s.start_ns >= ?1 AND s.start_ns < ?2",
    )?;
    let shifts = stmt
        .query_map(
            rusqlite::params![from_ns as i64, to_ns as i64, EARLY_NS as i64],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)? as u64,
                    r.get::<_, i64>(4)? as u64,
                    r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    for (person, name, place_id, start, end, first_in) in shifts {
        if !seer.sees(conn, person, place_id)? {
            continue;
        }
        let grace = match graces.get(&place_id) {
            Some(g) => *g,
            None => {
                let g = time_fix::rules_at(conn, place_id)?.late_grace_min as u64 * NS_PER_MIN;
                graces.insert(place_id, g);
                g
            }
        };
        let a = people.entry(person).or_default();
        a.name = name;
        let r = &mut a.row;
        r.scheduled_minutes += (end - start) / NS_PER_MIN;
        if a.by_place.is_empty() || !a.by_place.contains_key(&place_id) {
            a.by_place.entry(place_id).or_default();
        }
        match first_in {
            Some(t) if t <= start + grace => r.on_time += 1,
            Some(_) => r.late += 1,
            None if end <= now => r.no_shows += 1,
            None if now > start + grace => r.not_in_yet += 1,
            None => {}
        }
    }

    // Approved days off overlapping the range, by the organization's dates.
    let first_day = localtime::local_date(from_ns, &tz);
    let last_day = localtime::local_date(to_ns - 1, &tz);
    if !people.is_empty() {
        let mut stmt = conn.prepare_cached(
            "SELECT person_id, max(first_day, ?1), min(last_day, ?2) FROM time_off_request
             WHERE status = 'approved' AND first_day <= ?2 AND last_day >= ?1",
        )?;
        let off = stmt
            .query_map([&first_day, &last_day], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (person, a, b) in off {
            if let Some(acc) = people.get_mut(&person) {
                if let (Some(x), Some(y)) = (localtime::day_number(&a), localtime::day_number(&b)) {
                    acc.row.time_off_days += (y - x + 1).max(0) as u32;
                }
            }
        }
    }

    let last_wk = week_of(to_ns.saturating_sub(1).max(from_ns));
    let mut rows: Vec<Row> = people
        .into_iter()
        .map(|(person_id, a)| {
            let mut r = a.row;
            r.person_id = person_id;
            r.person_name = a.name;
            r.minutes = a.weeks.values().sum::<u64>() / NS_PER_MIN;
            r.overtime_minutes = a
                .weeks
                .values()
                .map(|ns| (ns / NS_PER_MIN).saturating_sub(WEEK_MINUTES))
                .sum();
            r.last_week_minutes = a.weeks.get(&last_wk).copied().unwrap_or(0) / NS_PER_MIN;
            r.place_id = a
                .by_place
                .iter()
                .max_by_key(|(id, ns)| (**ns, -**id))
                .map(|(id, _)| *id);
            if r.clocked_in_now {
                r.last_out_ns = None;
            }
            r
        })
        .collect();
    rows.sort_by(|a, b| {
        a.person_name
            .to_lowercase()
            .cmp(&b.person_name.to_lowercase())
            .then(a.person_id.cmp(&b.person_id))
    });
    Ok(TeamHours {
        from_ns,
        to_ns,
        rows,
        own_only: seer.own_only(),
    })
}

fn hours(m: u64) -> String {
    format!("{}.{:02}", m / 60, (m % 60) * 100 / 60)
}

/// The same rows as a CSV file. Audited, since it leaves the app.
pub fn team_hours_csv(
    conn: &Connection,
    ctx: &Ctx,
    place: Option<i64>,
    from_ns: u64,
    to_ns: u64,
) -> CoreResult<String> {
    let t = team_hours(conn, ctx, place, from_ns, to_ns)?;
    let cell = crate::payroll::text_cell;
    let mut names: HashMap<i64, String> = HashMap::new();
    let mut out = String::from(
        "Person,Place,Hours,Scheduled,Overtime,On time %,Late,No-shows,Missed clock-outs,Days off\r\n",
    );
    for r in &t.rows {
        let place_name = match r.place_id {
            Some(p) => match names.get(&p) {
                Some(n) => n.clone(),
                None => {
                    let n = org::get(conn, p)?.name;
                    names.insert(p, n.clone());
                    n
                }
            },
            None => String::new(),
        };
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{}\r\n",
            cell(&r.person_name),
            cell(&place_name),
            hours(r.minutes),
            hours(r.scheduled_minutes),
            hours(r.overtime_minutes),
            r.on_time_pct().map(|p| p.to_string()).unwrap_or_default(),
            r.late,
            r.no_shows,
            r.missed_clock_outs,
            r.time_off_days
        ));
    }
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.team_hours.export")
            .node(place.unwrap_or(root))
            .record(&format!("team_hours:{from_ns}:{to_ns}")),
    )?;
    Ok(out)
}

/// Wages, payroll taxes and benefits in the books (as on Home and Insights).
const LABOR_FROM: &str = "6000";
const LABOR_TO: &str = "6030";
/// Below this many people at a place, labor cost would show someone's pay.
pub const MIN_PEOPLE_FOR_LABOR: u32 = 3;

/// Labor cost against sales at one place, or the total (`place_id` none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaborShare {
    pub place_id: Option<i64>,
    /// Posted sales (revenue accounts) in the range.
    pub sales_cents: i64,
    /// Posted wages, payroll taxes and benefits (6000 to 6029); none when
    /// fewer than `MIN_PEOPLE_FOR_LABOR` people worked there.
    pub labor_cents: Option<i64>,
    /// People who clocked time there in the range.
    pub people: u32,
}

impl LaborShare {
    /// Labor as a whole percent of sales; none without sales or when hidden.
    pub fn pct(&self) -> Option<u32> {
        let labor = self.labor_cents?;
        if self.sales_cents <= 0 {
            return None;
        }
        Some(
            ((labor.max(0) as i128 * 100 + self.sales_cents as i128 / 2) / self.sales_cents as i128)
                as u32,
        )
    }
}

/// Labor cost as a share of sales per place and in total (#547), from the
/// posted books between the local days holding `from_ns` and `to_ns`. Needs
/// `ledger.read` (the owner and finance roles); places come from the caller's
/// grants and `place`. A place where fewer than 3 people worked shows sales
/// only, so nobody's pay can be worked out.
pub fn labor_share(
    conn: &Connection,
    ctx: &Ctx,
    place: Option<i64>,
    from_ns: u64,
    to_ns: u64,
) -> CoreResult<(Vec<LaborShare>, LaborShare)> {
    check_range(from_ns, to_ns)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if !grants
        .iter()
        .any(|g| access::grants_allow(std::slice::from_ref(g), cap::LEDGER_READ, &[g.node_id]))
    {
        return Err(CoreError::Denied(
            "labor cost needs access to the books".into(),
        ));
    }
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    let tz = org::get(conn, root)?.time_zone;
    let first = localtime::local_date(from_ns, &tz);
    let last = localtime::local_date(to_ns - 1, &tz);
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT l.unit_id,
             coalesce(sum(CASE WHEN a.account_type = 'revenue' THEN l.credit_cents - l.debit_cents END), 0),
             coalesce(sum(CASE WHEN a.account_type = 'expense' AND a.code >= '{LABOR_FROM}' AND a.code < '{LABOR_TO}'
                          THEN l.debit_cents - l.credit_cents END), 0)
         FROM journal_line l JOIN journal j ON j.id = l.journal_id JOIN account a ON a.id = l.account_id
         WHERE j.status = 'posted' AND j.entry_date BETWEEN ?1 AND ?2
           AND a.account_type IN ('revenue', 'expense')
         GROUP BY l.unit_id"
    ))?;
    let money = stmt
        .query_map([&first, &last], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut stmt = conn.prepare_cached(
        "SELECT place_id, count(DISTINCT person_id) FROM time_entry
         WHERE started_at_ns < ?2 AND (ended_at_ns IS NULL OR ended_at_ns > ?1)
         GROUP BY place_id",
    )?;
    let people: HashMap<i64, u32> = stmt
        .query_map([from_ns as i64, to_ns as i64], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)? as u32))
        })?
        .collect::<Result<_, _>>()?;
    let mut rows = Vec::new();
    let mut total = LaborShare::default();
    let mut total_labor = 0i64;
    let mut counted = std::collections::HashSet::new();
    for (unit, sales, labor) in money {
        let a = access::ancestors(conn, unit)?;
        if !access::grants_allow(&grants, cap::LEDGER_READ, &a)
            || place.is_some_and(|p| !a.contains(&p))
        {
            continue;
        }
        let n = people.get(&unit).copied().unwrap_or(0);
        total.sales_cents += sales;
        total_labor += labor;
        total.people += n;
        counted.insert(unit);
        if sales == 0 && labor == 0 {
            continue;
        }
        rows.push(LaborShare {
            place_id: Some(unit),
            sales_cents: sales,
            labor_cents: (n >= MIN_PEOPLE_FOR_LABOR).then_some(labor),
            people: n,
        });
    }
    // People with time at places that posted nothing still count to the total.
    for (unit, n) in &people {
        if counted.contains(unit) {
            continue;
        }
        let a = access::ancestors(conn, *unit)?;
        if access::grants_allow(&grants, cap::LEDGER_READ, &a)
            && place.is_none_or(|p| a.contains(&p))
        {
            total.people += n;
        }
    }
    total.labor_cents = (total.people >= MIN_PEOPLE_FOR_LABOR).then_some(total_labor);
    Ok((rows, total))
}

#[cfg(test)]
mod tests;
