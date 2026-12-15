//! Who worked when (#390; decision 0044; mockup board 48): each person's clock-in
//! to clock-out bars across a day or a week, with totals, overtime and flags for
//! missed clock-outs, edits and offline entries. One read behind the Time
//! screen's Timeline tab, its endpoint, the dashboard widget and the Ask tool
//! (decision 0037).
//!
//! Who sees what: `time.read` (location managers, HR, the owner and admins)
//! sees everyone at the places they reach; anyone else sees only their own row.
//! The CSV export is the same rows, with cells guarded against formulas, and
//! is audited.

use crate::access::{self, cap};
use crate::time::{self, Entry};
use crate::{audit, localtime, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};

const NS_PER_MIN: u64 = 60_000_000_000;
const NS_PER_DAY: u64 = 24 * 60 * NS_PER_MIN;
/// Longest range one timeline covers: 31 days.
pub const MAX_RANGE_NS: u64 = 31 * NS_PER_DAY;
/// Overtime: over 40 hours in a week.
pub const WEEK_MINUTES: u64 = 40 * 60;
/// Entries crossing into the range started at most this long before it.
const LOOK_BACK_NS: u64 = 2 * NS_PER_DAY;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bar {
    pub entry_id: i64,
    pub place_id: i64,
    pub started_at_ns: u64,
    /// `None` while still clocked in.
    pub ended_at_ns: Option<u64>,
    /// Still open 16 hours after clock-in.
    pub forgotten: bool,
    /// Sent later from a phone that was offline.
    pub offline: bool,
    /// Someone other than the person changed the times: their name.
    pub edited_by: Option<String>,
    /// How the clock-in was checked (#444).
    pub check: crate::clock_check::Kind,
    pub check_new_device: bool,
    pub check_reason: Option<String>,
    pub has_photo: bool,
    /// Clocked out automatically at the limit, not fixed yet (#460).
    pub auto_closed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub person_id: i64,
    pub person_name: String,
    /// Oldest first.
    pub bars: Vec<Bar>,
    /// Worked inside the range; an open entry counts to now.
    pub minutes: u64,
    /// Over 40 hours in each 7 days from the range's start.
    pub overtime_minutes: u64,
    /// Days with more clock-ins and outs than the place allows (#459):
    /// (local date, how many).
    pub busy_days: Vec<(String, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timeline {
    pub from_ns: u64,
    pub to_ns: u64,
    /// By name.
    pub rows: Vec<Row>,
    /// The caller sees only their own row (no `time.read`).
    pub own_only: bool,
}

fn check_range(from_ns: u64, to_ns: u64) -> CoreResult<()> {
    if to_ns <= from_ns || to_ns - from_ns > MAX_RANGE_NS {
        return Err(CoreError::Invalid("pick a range of up to 31 days".into()));
    }
    Ok(())
}

/// The part of [start, end) inside [from, to), in nanoseconds.
fn inside(start: u64, end: u64, from: u64, to: u64) -> u64 {
    end.min(to).saturating_sub(start.max(from))
}

/// The timeline at `place` and below (or everywhere the caller reaches), for
/// entries overlapping `from_ns` to `to_ns`.
pub fn timeline(
    conn: &Connection,
    ctx: &Ctx,
    place: Option<i64>,
    from_ns: u64,
    to_ns: u64,
) -> CoreResult<Timeline> {
    check_range(from_ns, to_ns)?;
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    let me: Option<i64> = conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    let mut ancestors: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut anc = |p: i64| -> CoreResult<Vec<i64>> {
        if let Some(a) = ancestors.get(&p) {
            return Ok(a.clone());
        }
        let a = access::ancestors(conn, p)?;
        ancestors.insert(p, a.clone());
        Ok(a)
    };
    let select = time::SELECT.replacen(
        "FROM time_entry",
        ", e.updated_by, p.principal FROM time_entry",
        1,
    );
    let mut stmt = conn.prepare_cached(&format!(
        "{select} WHERE e.started_at_ns < ?2 AND e.started_at_ns >= ?3
           AND (e.ended_at_ns IS NULL OR e.ended_at_ns > ?1)
         ORDER BY e.started_at_ns"
    ))?;
    let all = stmt
        .query_map(
            rusqlite::params![
                from_ns as i64,
                to_ns as i64,
                from_ns.saturating_sub(LOOK_BACK_NS) as i64
            ],
            |r| {
                Ok((
                    time::row(r, ctx.now_ns)?,
                    r.get::<_, String>(17)?,
                    r.get::<_, Option<String>>(18)?,
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let mut by_person: BTreeMap<i64, (String, Vec<Bar>)> = BTreeMap::new();
    let mut editors: HashMap<String, String> = HashMap::new();
    for (e, updated_by, principal) in all {
        let a = anc(e.place_id)?;
        let reads = access::grants_allow(&grants, cap::TIME_READ, &a);
        let in_place = place.is_none_or(|p| a.contains(&p));
        if !in_place || !(reads || Some(e.person_id) == me) {
            continue;
        }
        let edited_by = if principal.as_deref() == Some(updated_by.as_str()) {
            None
        } else {
            Some(editor_name(conn, &mut editors, &updated_by)?)
        };
        by_person
            .entry(e.person_id)
            .or_insert_with(|| (e.person_name.clone(), Vec::new()))
            .1
            .push(bar(&e, edited_by));
    }
    let own_only = !grants
        .iter()
        .any(|g| access::grants_allow(std::slice::from_ref(g), cap::TIME_READ, &[g.node_id]));
    let mut rows: Vec<Row> = by_person
        .into_iter()
        .map(|(person_id, (person_name, bars))| {
            let mut weeks: BTreeMap<u64, u64> = BTreeMap::new();
            for b in &bars {
                let end = b.ended_at_ns.unwrap_or(ctx.now_ns.max(b.started_at_ns));
                // Split by the 7-day weeks from the range's start.
                let mut w = from_ns;
                while w < to_ns {
                    let w_end = (w + 7 * NS_PER_DAY).min(to_ns);
                    *weeks.entry(w).or_default() += inside(b.started_at_ns, end, w, w_end);
                    w = w_end;
                }
            }
            let minutes = weeks.values().sum::<u64>() / NS_PER_MIN;
            let overtime_minutes = weeks
                .values()
                .map(|ns| (ns / NS_PER_MIN).saturating_sub(WEEK_MINUTES))
                .sum();
            Row {
                person_id,
                person_name,
                bars,
                minutes,
                overtime_minutes,
                busy_days: Vec::new(),
            }
        })
        .collect();
    for r in &mut rows {
        let shifts: Vec<_> = r
            .bars
            .iter()
            .map(|b| (b.place_id, b.started_at_ns, b.ended_at_ns))
            .collect();
        r.busy_days = crate::time_fix::busy_days(conn, &shifts)?;
    }
    rows.sort_by(|a, b| {
        a.person_name
            .to_lowercase()
            .cmp(&b.person_name.to_lowercase())
            .then(a.person_id.cmp(&b.person_id))
    });
    Ok(Timeline {
        from_ns,
        to_ns,
        rows,
        own_only,
    })
}

fn bar(e: &Entry, edited_by: Option<String>) -> Bar {
    Bar {
        entry_id: e.id,
        place_id: e.place_id,
        started_at_ns: e.started_at_ns,
        ended_at_ns: e.ended_at_ns,
        forgotten: e.forgotten,
        offline: e.offline,
        edited_by,
        check: e.check,
        check_new_device: e.check_new_device,
        check_reason: e.check_reason.clone(),
        has_photo: e.has_photo,
        auto_closed: e.auto_closed,
    }
}

fn editor_name(
    conn: &Connection,
    cache: &mut HashMap<String, String>,
    principal: &str,
) -> CoreResult<String> {
    if let Some(n) = cache.get(principal) {
        return Ok(n.clone());
    }
    let name: Option<String> = conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [principal],
            |r| r.get(0),
        )
        .optional()?;
    let name = name.unwrap_or_else(|| "a manager".into());
    cache.insert(principal.to_string(), name.clone());
    Ok(name)
}

/// "08:05" at a place's time zone.
fn clock(utc_ns: u64, tz: &str) -> String {
    let secs = (utc_ns / 1_000_000_000) as i64;
    let local = (secs + localtime::offset_secs(tz, secs)).rem_euclid(86_400);
    format!("{:02}:{:02}", local / 3600, (local % 3600) / 60)
}

/// The same rows as a CSV file, one line per bar, times at each place's own
/// time zone. Audited, since it leaves the app.
pub fn timeline_csv(
    conn: &Connection,
    ctx: &Ctx,
    place: Option<i64>,
    from_ns: u64,
    to_ns: u64,
) -> CoreResult<String> {
    let t = timeline(conn, ctx, place, from_ns, to_ns)?;
    let cell = crate::payroll::text_cell;
    let mut places: HashMap<i64, org::Node> = HashMap::new();
    let remote = crate::work_style::remote_zones(conn)?;
    let mut out = String::from("Person,Place,Date,Clock in,Clock out,Hours,Notes\r\n");
    for r in &t.rows {
        for b in &r.bars {
            let p = match places.entry(b.place_id) {
                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(org::get(conn, b.place_id)?)
                }
            };
            // A remote job's times show in the zone the person works in (0056).
            let tz = remote
                .get(&(r.person_id, b.place_id))
                .unwrap_or(&p.time_zone)
                .as_str();
            let end = b.ended_at_ns.unwrap_or(ctx.now_ns.max(b.started_at_ns));
            let minutes = (end - b.started_at_ns) / NS_PER_MIN;
            let mut notes = Vec::new();
            if b.ended_at_ns.is_none() {
                notes.push(if b.forgotten {
                    "missed clock-out".to_string()
                } else {
                    "still clocked in".to_string()
                });
            }
            if let Some(who) = &b.edited_by {
                notes.push(format!("edited by {who}"));
            }
            if b.offline {
                notes.push("sent offline".into());
            }
            out.push_str(&format!(
                "{},{},{},{},{},{}.{:02},{}\r\n",
                cell(&r.person_name),
                cell(&p.name),
                localtime::local_date(b.started_at_ns, tz),
                clock(b.started_at_ns, tz),
                b.ended_at_ns.map(|e| clock(e, tz)).unwrap_or_default(),
                minutes / 60,
                (minutes % 60) * 100 / 60,
                cell(&notes.join("; "))
            ));
        }
    }
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.timeline.export")
            .node(place.unwrap_or(root))
            .record(&format!("timeline:{from_ns}:{to_ns}")),
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests;
