//! Weekly timesheets and approval (#82; design doc "Suggested approval limits",
//! mockup board 2).
//!
//! A person submits a week of their clock entries (Monday to Sunday in each
//! place's time zone, by the day the work started). Each place they worked at
//! gets a sheet for its manager. Overtime is time over 40 hours in the person's
//! whole week; a week with more than 10 hours of overtime goes to the owner
//! instead of the manager. Nobody approves their own time.
//!
//! A submitted or approved sheet locks its entries: a manager's fix is refused
//! until the sheet is sent back or reopened (audited). Approved, unbilled time is
//! what invoices fill from (#86).

use crate::access::{self, cap, Grant};
use crate::{audit, localtime, people, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};

pub const WEEK_MINUTES: i64 = 40 * 60;
/// More overtime than this in a week needs the owner.
pub const OWNER_OVERTIME_MINUTES: i64 = 10 * 60;
pub const MAX_NOTE_LEN: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Submitted,
    Approved,
    SentBack,
}

impl Status {
    fn key(self) -> &'static str {
        match self {
            Status::Submitted => "submitted",
            Status::Approved => "approved",
            Status::SentBack => "sent_back",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "approved" => Status::Approved,
            "sent_back" => Status::SentBack,
            _ => Status::Submitted,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub place_id: i64,
    pub week_start: String,
    pub status: Status,
    pub minutes: i64,
    pub overtime_minutes: i64,
    pub needs_owner: bool,
    pub note: Option<String>,
    pub decided_by: Option<String>,
}

/// A sheet with the entries it covers, for approval cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetDetail {
    pub sheet: Sheet,
    pub entries: Vec<crate::time::Entry>,
}

/// The caller's week: their entries by place, and what they have submitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Week {
    pub week_start: String,
    pub minutes: i64,
    pub overtime_minutes: i64,
    pub entries: Vec<crate::time::Entry>,
    pub sheets: Vec<Sheet>,
}

/// One approved, unbilled stretch of work, for invoices (#86).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillableEntry {
    pub entry_id: i64,
    pub person_id: i64,
    pub person_name: String,
    /// The local date the work started, YYYY-MM-DD.
    pub date: String,
    pub minutes: i64,
    pub client_id: Option<i64>,
    pub project: Option<String>,
    pub job_title_id: Option<i64>,
    pub bill_rate_cents: Option<i64>,
}

// ---------------------------------------------------------------- helpers

/// Each place's time zone, and remote jobs' own zones (0055): a remote job's
/// days and weeks are cut in the zone the person works in.
struct Zones {
    places: HashMap<i64, String>,
    remote: HashMap<(i64, i64), String>,
}

impl Zones {
    fn of(&self, person: i64, place: i64) -> &str {
        crate::work_style::zone_of(&self.remote, &self.places, person, place)
    }
}

fn zones(conn: &Connection) -> CoreResult<Zones> {
    let mut stmt = conn.prepare_cached("SELECT id, time_zone FROM node")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(Zones {
        places: rows.collect::<Result<_, _>>()?,
        remote: crate::work_style::remote_zones(conn)?,
    })
}

fn monday(week_start: &str) -> CoreResult<i64> {
    let bad = || CoreError::Invalid(format!("{week_start} is not a Monday (YYYY-MM-DD)"));
    crate::ledger::period_of(week_start).map_err(|_| bad())?;
    let day = localtime::day_number(week_start).ok_or_else(bad)?;
    if localtime::weekday(day) != 0 {
        return Err(bad());
    }
    Ok(day)
}

fn minutes(e: &crate::time::Entry) -> i64 {
    e.ended_at_ns
        .map(|end| ((end - e.started_at_ns) / 60_000_000_000) as i64)
        .unwrap_or(0)
}

/// The week (Monday) an entry belongs to, in its place's time zone (or its
/// remote job's).
fn week_of(e: &crate::time::Entry, zones: &Zones) -> String {
    let tz = zones.of(e.person_id, e.place_id);
    localtime::week_start(e.started_at_ns, tz)
}

/// A person's entries whose local week starts on `week_start`. Searches a day
/// either side of the UTC week so every US zone is covered.
fn person_week(
    conn: &Connection,
    person: i64,
    week_start: &str,
    now_ns: u64,
) -> CoreResult<Vec<crate::time::Entry>> {
    let day = monday(week_start)?;
    let from = ((day - 1) * 86_400) as u64 * 1_000_000_000;
    let to = ((day + 9) * 86_400) as u64 * 1_000_000_000;
    let z = zones(conn)?;
    Ok(crate::time::entries_of(conn, person, from, to, now_ns)?
        .into_iter()
        .filter(|e| week_of(e, &z) == week_start)
        .collect())
}

const SELECT: &str = "SELECT s.id, s.person_id, p.display_name, s.place_id, s.week_start, s.status,
        s.minutes, s.overtime_minutes, s.needs_owner, s.note, s.decided_by
     FROM timesheet s JOIN person p ON p.id = s.person_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Sheet> {
    Ok(Sheet {
        id: r.get(0)?,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        place_id: r.get(3)?,
        week_start: r.get(4)?,
        status: Status::from_key(&r.get::<_, String>(5)?),
        minutes: r.get(6)?,
        overtime_minutes: r.get(7)?,
        needs_owner: r.get::<_, i64>(8)? != 0,
        note: r.get(9)?,
        decided_by: r.get(10)?,
    })
}

fn sheet(conn: &Connection, id: i64) -> CoreResult<Sheet> {
    conn.query_row(&format!("{SELECT} WHERE s.id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("timesheet {id}")))
}

fn digest(s: &Sheet) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{:?}",
        s.person_id,
        s.place_id,
        s.week_start,
        s.status.key(),
        s.minutes,
        s.overtime_minutes,
        s.note
    )
}

fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    before: Option<&Sheet>,
    after: &Sheet,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(after.place_id)
        .record(&format!("timesheet:{}", after.id))
        .after(digest(after).as_bytes());
    if let Some(b) = before {
        e = e.before(digest(b).as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

fn note(n: &str) -> CoreResult<Option<String>> {
    let n = n.trim();
    if n.chars().count() > MAX_NOTE_LEN || n.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "a note is up to {MAX_NOTE_LEN} characters"
        )));
    }
    Ok((!n.is_empty()).then(|| n.to_string()))
}

fn me(conn: &Connection, ctx: &Ctx) -> CoreResult<i64> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .map(|(id, _, _)| id)
        .ok_or_else(|| {
            CoreError::Invalid("you are not in the team directory yet; ask HR to add you".into())
        })
}

/// Is an entry locked by a submitted or approved sheet? Used before any change
/// to clock times.
pub fn locked(conn: &Connection, person: i64, place: i64, started_at_ns: u64) -> CoreResult<bool> {
    let tz = crate::work_style::zone_for(conn, person, place)?;
    let week = localtime::week_start(started_at_ns, &tz);
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM timesheet WHERE person_id = ?1 AND place_id = ?2 AND week_start = ?3",
            rusqlite::params![person, place, week],
            |r| r.get(0),
        )
        .optional()?;
    Ok(matches!(status.as_deref(), Some("submitted" | "approved")))
}

/// New time in a week already submitted or approved sends that sheet back, so
/// the totals a manager approves always match the clock.
pub(crate) fn new_time(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    place: i64,
    at_ns: u64,
) -> CoreResult<()> {
    let tz = crate::work_style::zone_for(conn, person, place)?;
    let week = localtime::week_start(at_ns, &tz);
    let before: Option<Sheet> = conn
        .query_row(
            &format!("{SELECT} WHERE s.person_id = ?1 AND s.place_id = ?2 AND s.week_start = ?3"),
            rusqlite::params![person, place, week],
            row,
        )
        .optional()?;
    let Some(before) = before.filter(|b| b.status != Status::SentBack) else {
        return Ok(());
    };
    conn.execute(
        "UPDATE timesheet SET status = 'sent_back',
             note = 'New time was added after it was submitted; submit the week again',
             decided_by = NULL, decided_at_ns = NULL
         WHERE id = ?1",
        [before.id],
    )?;
    let after = sheet(conn, before.id)?;
    event(conn, ctx, "timesheet.new_time", Some(&before), &after)
}

// ---------------------------------------------------------------- the person

/// The caller's week: entries, totals and the sheets they submitted.
pub fn my_week(conn: &Connection, ctx: &Ctx, week_start: &str) -> CoreResult<Week> {
    let person = me(conn, ctx)?;
    let entries = person_week(conn, person, week_start, ctx.now_ns)?;
    let total: i64 = entries.iter().map(minutes).sum();
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE s.person_id = ?1 AND s.week_start = ?2 ORDER BY s.place_id"
    ))?;
    let sheets = stmt
        .query_map(rusqlite::params![person, week_start], row)?
        .collect::<Result<_, _>>()?;
    Ok(Week {
        week_start: week_start.to_string(),
        minutes: total,
        overtime_minutes: (total - WEEK_MINUTES).max(0),
        entries,
        sheets,
    })
}

/// Submits the caller's week: one sheet per place they worked at. A sheet sent
/// back is submitted again; an approved one stays as it is.
pub fn submit_week(conn: &Connection, ctx: &Ctx, week_start: &str) -> CoreResult<Vec<i64>> {
    let person = me(conn, ctx)?;
    let entries = person_week(conn, person, week_start, ctx.now_ns)?;
    if entries.is_empty() {
        return Err(CoreError::Invalid("there is no time in that week".into()));
    }
    if entries.iter().any(|e| e.ended_at_ns.is_none()) {
        return Err(CoreError::Invalid(
            "clock out before you submit the week".into(),
        ));
    }
    let total: i64 = entries.iter().map(minutes).sum();
    let overtime = (total - WEEK_MINUTES).max(0);
    let needs_owner = overtime > OWNER_OVERTIME_MINUTES;
    let mut by_place: BTreeMap<i64, i64> = BTreeMap::new();
    for e in &entries {
        *by_place.entry(e.place_id).or_default() += minutes(e);
    }
    let mut ids = Vec::new();
    for (place, mins) in by_place {
        let before: Option<Sheet> = conn
            .query_row(
                &format!(
                    "{SELECT} WHERE s.person_id = ?1 AND s.place_id = ?2 AND s.week_start = ?3"
                ),
                rusqlite::params![person, place, week_start],
                row,
            )
            .optional()?;
        if before
            .as_ref()
            .is_some_and(|b| b.status == Status::Approved)
        {
            ids.push(before.unwrap().id);
            continue;
        }
        conn.execute(
            "INSERT INTO timesheet (person_id, place_id, week_start, status, minutes,
                 overtime_minutes, needs_owner, submitted_by, submitted_at_ns)
             VALUES (?1, ?2, ?3, 'submitted', ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (person_id, place_id, week_start) DO UPDATE SET
                 status = 'submitted', minutes = ?4, overtime_minutes = ?5, needs_owner = ?6,
                 submitted_by = ?7, submitted_at_ns = ?8, decided_by = NULL,
                 decided_at_ns = NULL",
            rusqlite::params![
                person,
                place,
                week_start,
                mins,
                overtime,
                needs_owner,
                &ctx.actor,
                ctx.now_ns as i64
            ],
        )?;
        let id: i64 = conn.query_row(
            "SELECT id FROM timesheet WHERE person_id = ?1 AND place_id = ?2 AND week_start = ?3",
            rusqlite::params![person, place, week_start],
            |r| r.get(0),
        )?;
        event(
            conn,
            ctx,
            "timesheet.submit",
            before.as_ref(),
            &sheet(conn, id)?,
        )?;
        ids.push(id);
    }
    Ok(ids)
}

// ---------------------------------------------------------------- approvers

fn may_decide(grants: &[Grant], conn: &Connection, s: &Sheet) -> CoreResult<bool> {
    let anc = access::ancestors(conn, s.place_id)?;
    let c = if s.needs_owner {
        cap::TIME_APPROVE_OVERTIME
    } else {
        cap::TIME_APPROVE
    };
    Ok(access::grants_allow(grants, c, &anc))
}

fn own(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    Ok(people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .is_some_and(|(me, _, _)| me == person))
}

/// Submitted sheets the caller may decide, with their entries. An update call,
/// so the hours on the approval cards come back certified.
pub fn to_approve(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<SheetDetail>> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE s.status = 'submitted' ORDER BY s.week_start, s.id"
    ))?;
    let all = stmt.query_map([], row)?.collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for s in all {
        if may_decide(&grants, conn, &s)? && !own(conn, ctx, s.person_id)? {
            let entries = person_week(conn, s.person_id, &s.week_start, ctx.now_ns)?
                .into_iter()
                .filter(|e| e.place_id == s.place_id)
                .collect();
            out.push(SheetDetail { sheet: s, entries });
        }
    }
    Ok(out)
}

/// Sheets at a place (and below) for a week, for the manager's overview.
pub fn place_sheets(
    conn: &Connection,
    ctx: &Ctx,
    place: i64,
    week_start: &str,
) -> CoreResult<Vec<Sheet>> {
    monday(week_start)?;
    access::authorize(conn, ctx, cap::TIME_READ, place)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE s.week_start = ?1 ORDER BY p.display_name, s.id"
    ))?;
    let all = stmt
        .query_map([week_start], row)?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for s in all {
        let anc = access::ancestors(conn, s.place_id)?;
        if anc.contains(&place) && access::grants_allow(&grants, cap::TIME_READ, &anc) {
            out.push(s);
        }
    }
    Ok(out)
}

/// Approves a submitted sheet, or sends it back with a note.
pub fn decide(conn: &Connection, ctx: &Ctx, id: i64, approve: bool, text: &str) -> CoreResult<()> {
    let before = sheet(conn, id)?;
    if before.needs_owner {
        access::authorize(conn, ctx, cap::TIME_APPROVE_OVERTIME, before.place_id)?;
    } else {
        access::authorize(conn, ctx, cap::TIME_APPROVE, before.place_id)?;
    }
    if own(conn, ctx, before.person_id)? {
        return Err(CoreError::Denied(
            "your own timesheet is approved by someone else".into(),
        ));
    }
    if before.status != Status::Submitted {
        return Err(CoreError::Invalid(
            "that timesheet is not waiting for approval".into(),
        ));
    }
    let n = note(text)?;
    if !approve && n.is_none() {
        return Err(CoreError::Invalid(
            "say what to fix when you send a timesheet back".into(),
        ));
    }
    let status = if approve {
        Status::Approved
    } else {
        Status::SentBack
    };
    conn.execute(
        "UPDATE timesheet SET status = ?1, note = ?2, decided_by = ?3, decided_at_ns = ?4 WHERE id = ?5",
        rusqlite::params![status.key(), n, &ctx.actor, ctx.now_ns as i64, id],
    )?;
    let after = sheet(conn, id)?;
    event(
        conn,
        ctx,
        if approve {
            "timesheet.approve"
        } else {
            "timesheet.send_back"
        },
        Some(&before),
        &after,
    )
}

/// Reopens an approved sheet so its times can be fixed; the reason is kept and
/// audited. The approver's capability is needed, and none of its time may be
/// billed yet.
pub fn reopen(conn: &Connection, ctx: &Ctx, id: i64, reason: &str) -> CoreResult<()> {
    let before = sheet(conn, id)?;
    let c = if before.needs_owner {
        cap::TIME_APPROVE_OVERTIME
    } else {
        cap::TIME_APPROVE
    };
    access::authorize(conn, ctx, c, before.place_id)?;
    if before.status != Status::Approved {
        return Err(CoreError::Invalid(
            "only an approved timesheet is reopened".into(),
        ));
    }
    let r = note(reason)?.ok_or_else(|| CoreError::Invalid("say why it is reopened".into()))?;
    let billed = person_week(conn, before.person_id, &before.week_start, ctx.now_ns)?
        .iter()
        .filter(|e| e.place_id == before.place_id)
        .any(|e| crate::time::invoice_of(conn, e.id).ok().flatten().is_some());
    if billed {
        return Err(CoreError::Invalid(
            "some of this time is on an invoice; void the invoice first".into(),
        ));
    }
    conn.execute(
        "UPDATE timesheet SET status = 'sent_back', note = ?1, decided_by = ?2, decided_at_ns = ?3
         WHERE id = ?4",
        rusqlite::params![format!("Reopened: {r}"), &ctx.actor, ctx.now_ns as i64, id],
    )?;
    let after = sheet(conn, id)?;
    event(conn, ctx, "timesheet.reopen", Some(&before), &after)
}

// ---------------------------------------------------------------- invoices (#86)

/// Approved, unbilled time at a company between two local dates (inclusive),
/// optionally for one client. For accountants drafting invoices (`ledger.draft`).
pub fn approved_entries(
    conn: &Connection,
    ctx: &Ctx,
    company_id: i64,
    client_id: Option<i64>,
    from: &str,
    to: &str,
) -> CoreResult<Vec<BillableEntry>> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, company_id)?;
    let (f, t) = (
        localtime::day_number(from)
            .ok_or_else(|| CoreError::Invalid(format!("bad date {from}")))?,
        localtime::day_number(to).ok_or_else(|| CoreError::Invalid(format!("bad date {to}")))?,
    );
    if t < f || t - f > 400 {
        return Err(CoreError::Invalid("pick a period of up to 400 days".into()));
    }
    let z = zones(conn)?;
    let mut stmt = conn.prepare_cached(
        "SELECT e.id, e.person_id, p.display_name, e.place_id, e.started_at_ns, e.ended_at_ns,
                e.client_id, e.project, j.job_title_id, t.bill_rate_cents
         FROM time_entry e
         JOIN person p ON p.id = e.person_id
         JOIN job j ON j.id = e.job_id
         LEFT JOIN job_title t ON t.id = j.job_title_id
         WHERE j.company_id = ?1 AND e.invoice_id IS NULL AND e.ended_at_ns IS NOT NULL
           AND (?2 IS NULL OR e.client_id = ?2)
           AND e.started_at_ns >= ?3 AND e.started_at_ns < ?4
         ORDER BY e.started_at_ns",
    )?;
    let lo = ((f - 1) * 86_400) as u64 * 1_000_000_000;
    let hi = ((t + 2) * 86_400) as u64 * 1_000_000_000;
    let rows = stmt
        .query_map(
            rusqlite::params![company_id, client_id, lo as i64, hi as i64],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)? as u64,
                    r.get::<_, i64>(5)? as u64,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                    r.get::<_, Option<i64>>(8)?,
                    r.get::<_, Option<i64>>(9)?,
                ))
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (id, person, name, place, start, end, client, project, title, rate) in rows {
        let tz = z.of(person, place);
        let date = localtime::local_date(start, tz);
        let day = localtime::day_number(&date).unwrap_or(0);
        if day < f || day > t {
            continue;
        }
        let week = localtime::week_start(start, tz);
        let approved: Option<i64> = conn
            .query_row(
                "SELECT id FROM timesheet WHERE person_id = ?1 AND place_id = ?2
                     AND week_start = ?3 AND status = 'approved'",
                rusqlite::params![person, place, week],
                |r| r.get(0),
            )
            .optional()?;
        if approved.is_none() {
            continue;
        }
        out.push(BillableEntry {
            entry_id: id,
            person_id: person,
            person_name: name,
            date,
            minutes: ((end - start) / 60_000_000_000) as i64,
            client_id: client,
            project,
            job_title_id: title,
            bill_rate_cents: rate,
        });
    }
    Ok(out)
}

/// Marks time as billed on an invoice, in the invoice's transaction. Fails if
/// any entry is already billed or not approved, unbilled time at the company.
pub fn mark_billed(
    conn: &Connection,
    ctx: &Ctx,
    company_id: i64,
    entry_ids: &[i64],
    invoice_id: i64,
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, company_id)?;
    for &id in entry_ids {
        let n = conn.execute(
            "UPDATE time_entry SET invoice_id = ?1
             WHERE id = ?2 AND invoice_id IS NULL
               AND job_id IN (SELECT id FROM job WHERE company_id = ?3)",
            rusqlite::params![invoice_id, id, company_id],
        )?;
        if n == 0 {
            return Err(CoreError::Invalid(format!(
                "time entry {id} is already billed or not at this company"
            )));
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.bill")
            .node(company_id)
            .record(&format!("invoice:{invoice_id}"))
            .after(format!("{entry_ids:?}").as_bytes()),
    )
    .map(|_| ())
}

/// Frees the time on a voided invoice so it can be billed again.
pub fn unmark_billed(
    conn: &Connection,
    ctx: &Ctx,
    company_id: i64,
    invoice_id: i64,
) -> CoreResult<usize> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, company_id)?;
    let n = conn.execute(
        "UPDATE time_entry SET invoice_id = NULL
         WHERE invoice_id = ?1 AND job_id IN (SELECT id FROM job WHERE company_id = ?2)",
        rusqlite::params![invoice_id, company_id],
    )?;
    if n > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("time.unbill")
                .node(company_id)
                .record(&format!("invoice:{invoice_id}")),
        )?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::PayType;
    use crate::fixture::{give, sample, Sample, ACCOUNTANT, ADMIN, HR, MANAGER, OWNER, STAFF};
    use crate::people::{JobInput, PersonInput};
    use crate::time::{self, ClockOut};

    const ANN: &str = "aaaaa-aaaaa";
    /// A location manager who is also in the team directory.
    const MAI: &str = "ccccc-ccccc";
    const HOUR: u64 = 3_600_000_000_000;
    /// Monday 2026-12-07, 00:00 in Chicago (06:00 UTC).
    const MON: u64 = (20_794 * 86_400 + 6 * 3_600) * 1_000_000_000;
    const WEEK: &str = "2026-12-07";
    /// The Friday after, when sheets are submitted and decided.
    const FRI: u64 = MON + 4 * 24 * HOUR + 20 * HOUR;

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    fn person(s: &Sample, name: &str, principal: &str, loc: i64) -> i64 {
        people::save_person(
            &s.conn,
            &at(HR, FRI),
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
    }

    /// Ann (staff) and Mai (manager) are both in the directory at Location 1.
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
        person(&s, "Ann", ANN, s.location_1);
        give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        person(&s, "Mai", MAI, s.location_1);
        s
    }

    fn job(s: &Sample, who: &str) -> i64 {
        time::my_time(&s.conn, &at(who, FRI), FRI - 24 * HOUR, FRI)
            .unwrap()
            .places[0]
            .job_id
    }

    /// Works `hours` from `start`.
    fn work(s: &Sample, who: &str, start: u64, hours: u64) {
        let j = job(s, who);
        time::clock_in(&s.conn, &at(who, start), j, None).unwrap();
        time::clock_out(
            &s.conn,
            &at(who, start + hours * HOUR),
            &ClockOut::default(),
        )
        .unwrap();
    }

    #[test]
    fn a_remote_job_counts_its_week_in_its_own_time_zone() {
        let s = setup();
        let ann = people::directory(&s.conn, &at(HR, FRI), None)
            .unwrap()
            .into_iter()
            .find(|p| p.display_name == "Ann")
            .unwrap();
        let j = ann.jobs[0].clone();
        people::save_job(
            &s.conn,
            &at(HR, MON),
            &JobInput {
                id: Some(j.id),
                person_id: ann.id,
                company_id: j.company_id,
                location_id: j.location_id,
                job_title_id: None,
                manager_id: None,
                start_date: j.start_date.clone(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: Some(people::RemoteInput {
                    state: "WA".into(),
                    time_zone: None,
                }),
            },
        )
        .unwrap();
        // Sunday 2026-12-13 at 11 PM in Seattle is Monday 1 AM in Chicago, the
        // place's zone: the remote job keeps it in the week of Dec 7.
        let sun_11pm_pacific = MON + 7 * 24 * HOUR + HOUR;
        work(&s, ANN, sun_11pm_pacific, 2);
        let week = person_week(&s.conn, ann.id, WEEK, sun_11pm_pacific + 3 * HOUR).unwrap();
        assert_eq!(week.len(), 1);
        assert!(
            person_week(&s.conn, ann.id, "2026-12-14", sun_11pm_pacific + 3 * HOUR)
                .unwrap()
                .is_empty()
        );
        assert!(!locked(&s.conn, ann.id, s.location_1, sun_11pm_pacific).unwrap());
    }

    #[test]
    fn the_week_is_monday_in_the_place_time_zone() {
        assert_eq!(localtime::week_start(MON, "America/Chicago"), WEEK);
        assert_eq!(
            localtime::week_start(MON - 1, "America/Chicago"),
            "2026-11-30"
        );
        assert!(matches!(monday("2026-12-08"), Err(CoreError::Invalid(_))));
        // Clocks fall back on Sunday 2026-11-01: 23:00 that night (05:00 UTC
        // Monday) still belongs to the week of Oct 26, and 00:30 Monday to the next.
        let sun_11pm = (20_759 * 86_400 + 5 * 3_600) * 1_000_000_000;
        assert_eq!(
            localtime::week_start(sun_11pm, "America/Chicago"),
            "2026-10-26"
        );
        let mon_0030 = sun_11pm + 90 * 60 * 1_000_000_000;
        assert_eq!(
            localtime::week_start(mon_0030, "America/Chicago"),
            "2026-11-02"
        );
    }

    #[test]
    fn a_normal_week_goes_to_the_manager_and_locks_its_time() {
        let s = setup();
        for d in 0..5 {
            work(&s, ANN, MON + d * 24 * HOUR + 8 * HOUR, 8);
        }
        let week = my_week(&s.conn, &at(ANN, FRI), WEEK).unwrap();
        assert_eq!((week.minutes, week.overtime_minutes), (40 * 60, 0));
        let ids = submit_week(&s.conn, &at(ANN, FRI), WEEK).unwrap();
        assert_eq!(ids.len(), 1);
        let queue = to_approve(&s.conn, &at(MAI, FRI)).unwrap();
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].entries.len(), 5);
        assert!(!queue[0].sheet.needs_owner);
        // Staff can't approve; the manager can.
        assert!(matches!(
            decide(&s.conn, &at(STAFF, FRI), ids[0], true, ""),
            Err(CoreError::Denied(_))
        ));
        // A submitted week's time is locked.
        let e = week.entries[0].clone();
        assert!(matches!(
            time::fix_entry(
                &s.conn,
                &at(MAI, FRI),
                e.id,
                e.started_at_ns,
                e.ended_at_ns.map(|t| t - HOUR),
                "late"
            ),
            Err(CoreError::Invalid(_))
        ));
        decide(&s.conn, &at(MAI, FRI), ids[0], true, "").unwrap();
        assert_eq!(sheet(&s.conn, ids[0]).unwrap().status, Status::Approved);
        assert!(to_approve(&s.conn, &at(MAI, FRI)).unwrap().is_empty());
        // Reopening needs a reason and unlocks the time.
        assert!(matches!(
            reopen(&s.conn, &at(MAI, FRI), ids[0], " "),
            Err(CoreError::Invalid(_))
        ));
        reopen(&s.conn, &at(MAI, FRI), ids[0], "Wrong clock-out on Monday").unwrap();
        time::fix_entry(
            &s.conn,
            &at(MAI, FRI),
            e.id,
            e.started_at_ns,
            e.ended_at_ns.map(|t| t - HOUR),
            "late",
        )
        .unwrap();
    }

    #[test]
    fn a_manager_approving_their_own_timesheet_is_denied() {
        let s = setup();
        work(&s, MAI, MON + 8 * HOUR, 8);
        let ids = submit_week(&s.conn, &at(MAI, FRI), WEEK).unwrap();
        assert!(to_approve(&s.conn, &at(MAI, FRI)).unwrap().is_empty());
        assert!(matches!(
            decide(&s.conn, &at(MAI, FRI), ids[0], true, ""),
            Err(CoreError::Denied(_))
        ));
        // The owner approves it instead.
        decide(&s.conn, &at(OWNER, FRI), ids[0], true, "").unwrap();
    }

    #[test]
    fn fifty_two_hours_in_a_week_goes_to_the_owner() {
        let s = setup();
        for d in 0..4 {
            work(&s, ANN, MON + d * 24 * HOUR + 6 * HOUR, 13);
        }
        let ids = submit_week(&s.conn, &at(ANN, FRI), WEEK).unwrap();
        let sh = sheet(&s.conn, ids[0]).unwrap();
        assert_eq!(
            (sh.minutes, sh.overtime_minutes, sh.needs_owner),
            (52 * 60, 12 * 60, true)
        );
        assert!(to_approve(&s.conn, &at(MAI, FRI)).unwrap().is_empty());
        assert!(matches!(
            decide(&s.conn, &at(MAI, FRI), ids[0], true, ""),
            Err(CoreError::Denied(_))
        ));
        assert_eq!(to_approve(&s.conn, &at(OWNER, FRI)).unwrap().len(), 1);
        decide(&s.conn, &at(OWNER, FRI), ids[0], true, "").unwrap();
    }

    #[test]
    fn sending_back_needs_a_note_and_new_time_reopens_a_submitted_week() {
        let s = setup();
        work(&s, ANN, MON + 8 * HOUR, 8);
        // An open entry blocks submitting.
        let j = job(&s, ANN);
        time::clock_in(&s.conn, &at(ANN, MON + 24 * HOUR), j, None).unwrap();
        assert!(matches!(
            submit_week(&s.conn, &at(ANN, MON + 25 * HOUR), WEEK),
            Err(CoreError::Invalid(_))
        ));
        time::clock_out(&s.conn, &at(ANN, MON + 30 * HOUR), &ClockOut::default()).unwrap();
        let ids = submit_week(&s.conn, &at(ANN, MON + 31 * HOUR), WEEK).unwrap();
        assert!(matches!(
            decide(&s.conn, &at(MAI, FRI), ids[0], false, ""),
            Err(CoreError::Invalid(_))
        ));
        decide(&s.conn, &at(MAI, FRI), ids[0], false, "Tuesday looks short").unwrap();
        let ids = submit_week(&s.conn, &at(ANN, FRI), WEEK).unwrap();
        assert_eq!(sheet(&s.conn, ids[0]).unwrap().status, Status::Submitted);
        // Clocking in again that week sends the sheet back for resubmission.
        work(&s, ANN, FRI + HOUR, 2);
        let sh = sheet(&s.conn, ids[0]).unwrap();
        assert_eq!(sh.status, Status::SentBack);
        assert!(submit_week(&s.conn, &at(ANN, FRI + 4 * HOUR), WEEK).is_ok());
        assert_eq!(sheet(&s.conn, ids[0]).unwrap().minutes, 16 * 60);
    }

    #[test]
    fn only_approved_unbilled_time_is_billable_and_billing_is_once() {
        let s = setup();
        work(&s, ANN, MON + 8 * HOUR, 8);
        let ids = submit_week(&s.conn, &at(ANN, FRI), WEEK).unwrap();
        let acct = at(ACCOUNTANT, FRI);
        let none = approved_entries(&s.conn, &acct, s.company_a, None, WEEK, "2026-12-13").unwrap();
        assert!(none.is_empty());
        decide(&s.conn, &at(MAI, FRI), ids[0], true, "").unwrap();
        let bill = approved_entries(&s.conn, &acct, s.company_a, None, WEEK, "2026-12-13").unwrap();
        assert_eq!(bill.len(), 1);
        assert_eq!((bill[0].date.as_str(), bill[0].minutes), (WEEK, 480));
        // Staff can't see what is billable.
        assert!(approved_entries(&s.conn, &at(ANN, FRI), s.company_a, None, WEEK, WEEK).is_err());
        mark_billed(&s.conn, &acct, s.company_a, &[bill[0].entry_id], 7).unwrap();
        assert!(matches!(
            mark_billed(&s.conn, &acct, s.company_a, &[bill[0].entry_id], 8),
            Err(CoreError::Invalid(_))
        ));
        assert!(
            approved_entries(&s.conn, &acct, s.company_a, None, WEEK, WEEK)
                .unwrap()
                .is_empty()
        );
        // Billed time can't be reopened until the invoice is voided.
        assert!(reopen(&s.conn, &at(MAI, FRI), ids[0], "fix").is_err());
        assert_eq!(unmark_billed(&s.conn, &acct, s.company_a, 7).unwrap(), 1);
        assert_eq!(
            approved_entries(&s.conn, &acct, s.company_a, None, WEEK, WEEK)
                .unwrap()
                .len(),
            1
        );
    }
}
