//! Announcements: short news for staff that they confirm they read (#628,
//! decision 0081, board 114).
//!
//! An announcement has a title, a message, who it is for and a date it shows
//! until. Who it is for is any mix of companies, places and job titles (an
//! empty list means all of that kind); it matches everyone whose job is open
//! today, so someone hired after sending still sees it while it shows. Sending
//! gives each person one email (if they have a work email) and one phone
//! notification (if they turned them on); editing after sending never notifies
//! again. Each person taps "I've read it" once; senders see how many have.
//!
//! Who may send where ([`may_reach`]): the owner and Global Admin anywhere;
//! anyone holding `people.manage` (HR) within the companies or places it
//! covers; anyone holding `people.staffing` (a location manager) to their own
//! places only. The same audience rules will carry training programs (#625).

use crate::access::{self, cap};
use crate::{audit, email, localtime, mail_text, push, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeSet;

pub const MAX_TITLE: usize = 120;
pub const MAX_BODY: usize = 2000;
/// Companies, places and titles one announcement may name, each.
pub const MAX_TARGETS: usize = 50;
/// "Remind them" at most once a day per announcement.
pub const REMIND_GAP_NS: u64 = 24 * 3600 * 1_000_000_000;
/// How far ahead an announcement may show.
pub const MAX_SHOW_DAYS: i64 = 366;

/// Who it is for. Empty lists mean "all": no companies and no places is the
/// whole organization.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Audience {
    pub companies: Vec<i64>,
    pub places: Vec<i64>,
    pub job_titles: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// None for a new one.
    pub id: Option<i64>,
    pub title: String,
    pub body: String,
    pub ask_read: bool,
    pub notify: bool,
    /// The last day it shows on Today, YYYY-MM-DD in the organization's time zone.
    pub show_until: String,
    pub audience: Audience,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub ask_read: bool,
    pub notify: bool,
    pub show_until: String,
    pub audience: Audience,
    /// Plain words for who it is for, such as "Location 1 · Nail technician".
    pub audience_label: String,
    pub sent: bool,
    pub sent_at_ns: Option<u64>,
    pub created_by: String,
    /// People it reaches today.
    pub audience_count: u32,
    /// Of those, how many tapped "I've read it".
    pub read_count: u32,
    /// Remind is allowed now (sent, asks for reading, someone unread, not reminded in 24 h).
    pub can_remind: bool,
}

/// One announcement as the person it is for sees it on Today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mine {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub ask_read: bool,
    pub show_until: String,
    pub sent_at_ns: u64,
    pub read: bool,
}

pub(crate) fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied(
            "announcements need a signed-in user".into(),
        ));
    }
    Ok(())
}

pub(crate) fn today(conn: &Connection, ctx: &Ctx) -> CoreResult<String> {
    Ok(localtime::local_date(
        ctx.now_ns,
        &crate::home::org_time_zone(conn)?,
    ))
}

fn root(conn: &Connection) -> CoreResult<i64> {
    crate::org::root(conn)?.ok_or_else(|| CoreError::NotFound("no organization yet".into()))
}

/// Owner or Global Admin: both hold `org.manage` at the top.
pub(crate) fn anywhere(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    Ok(access::allows(conn, ctx, cap::ORG_MANAGE, root(conn)?))
}

fn node_kind(conn: &Connection, id: i64) -> CoreResult<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT kind, name FROM node WHERE id = ?1 AND status = 'active'",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// May the caller reach this audience? See the module notes.
pub fn may_reach(conn: &Connection, ctx: &Ctx, a: &Audience) -> CoreResult<bool> {
    if anywhere(conn, ctx)? {
        return Ok(true);
    }
    if !a.places.is_empty() {
        for p in &a.places {
            if !(access::allows(conn, ctx, cap::PEOPLE_MANAGE, *p)
                || access::allows(conn, ctx, cap::PEOPLE_STAFFING, *p))
            {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    if a.companies.is_empty() {
        return Ok(false);
    }
    Ok(a.companies
        .iter()
        .all(|c| access::allows(conn, ctx, cap::PEOPLE_MANAGE, *c)))
}

fn unique(v: &[i64]) -> Vec<i64> {
    v.iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(crate) fn clean_audience(conn: &Connection, a: &Audience) -> CoreResult<Audience> {
    let a = Audience {
        companies: unique(&a.companies),
        places: unique(&a.places),
        job_titles: unique(&a.job_titles),
    };
    if a.companies.len() > MAX_TARGETS
        || a.places.len() > MAX_TARGETS
        || a.job_titles.len() > MAX_TARGETS
    {
        return Err(CoreError::Invalid(format!(
            "pick at most {MAX_TARGETS} of each"
        )));
    }
    for c in &a.companies {
        if node_kind(conn, *c)?.map(|k| k.0) != Some("legal_entity".into()) {
            return Err(CoreError::Invalid(format!(
                "company {c} isn't an active company"
            )));
        }
    }
    for p in &a.places {
        if node_kind(conn, *p)?.map(|k| k.0) != Some("location".into()) {
            return Err(CoreError::Invalid(format!(
                "place {p} isn't an active place"
            )));
        }
    }
    for t in &a.job_titles {
        let ok: bool = conn
            .query_row(
                "SELECT count(*) FROM job_title WHERE id = ?1 AND archived = 0",
                [t],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)?;
        if !ok {
            return Err(CoreError::Invalid(format!("job title {t} isn't in use")));
        }
    }
    Ok(a)
}

fn load_audience(conn: &Connection, id: i64) -> CoreResult<Audience> {
    let mut a = Audience::default();
    let rows: Vec<(String, i64)> = conn
        .prepare_cached(
            "SELECT kind, ref_id FROM announcement_target WHERE announcement_id = ?1
             ORDER BY kind, ref_id",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (k, r) in rows {
        match k.as_str() {
            "company" => a.companies.push(r),
            "place" => a.places.push(r),
            _ => a.job_titles.push(r),
        }
    }
    Ok(a)
}

/// A person it reaches: (person id, principal, work email).
type Reached = (i64, Option<String>, Option<String>);
/// An open job: person, company, place, title, principal, work email.
type JobRow = (
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<String>,
);

/// Everyone whose job is open today and matches the audience, once each.
pub fn reached(conn: &Connection, a: &Audience, today: &str) -> CoreResult<Vec<Reached>> {
    let rows: Vec<JobRow> = conn
        .prepare_cached(
            "SELECT j.person_id, j.company_id, j.location_id, j.job_title_id, p.principal, p.work_email
             FROM job j JOIN person p ON p.id = j.person_id
             WHERE j.start_date <= ?1 AND (j.end_date IS NULL OR j.end_date >= ?1)
             ORDER BY j.person_id, j.id",
        )?
        .query_map([today], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out: Vec<Reached> = Vec::new();
    for (person, company, place, title, principal, mail) in rows {
        let company_ok = a.companies.is_empty() || a.companies.contains(&company);
        let place_ok = a.places.is_empty() || place.is_some_and(|p| a.places.contains(&p));
        let title_ok = a.job_titles.is_empty() || title.is_some_and(|t| a.job_titles.contains(&t));
        if company_ok && place_ok && title_ok && !out.iter().any(|o| o.0 == person) {
            out.push((person, principal, mail));
        }
    }
    Ok(out)
}

fn names(conn: &Connection, sql: &str, ids: &[i64]) -> CoreResult<Vec<String>> {
    ids.iter()
        .map(|i| {
            Ok(conn
                .query_row(sql, [i], |r| r.get::<_, String>(0))
                .optional()?
                .unwrap_or_else(|| format!("#{i}")))
        })
        .collect()
}

pub(crate) fn label(conn: &Connection, a: &Audience) -> CoreResult<String> {
    let mut parts = Vec::new();
    if a.places.is_empty() && a.companies.is_empty() {
        parts.push("Everyone".to_string());
    }
    if !a.companies.is_empty() {
        parts.push(names(conn, "SELECT name FROM node WHERE id = ?1", &a.companies)?.join(", "));
    }
    if !a.places.is_empty() {
        parts.push(names(conn, "SELECT name FROM node WHERE id = ?1", &a.places)?.join(", "));
    }
    if !a.job_titles.is_empty() {
        parts.push(
            names(
                conn,
                "SELECT name FROM job_title WHERE id = ?1",
                &a.job_titles,
            )?
            .join(", "),
        );
    }
    Ok(parts.join(" · "))
}

pub(crate) fn clean_text(s: &str, max: usize, what: &str) -> CoreResult<String> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > max {
        return Err(CoreError::Invalid(format!(
            "the {what} needs 1 to {max} characters"
        )));
    }
    Ok(t.to_string())
}

fn clean_date(conn: &Connection, ctx: &Ctx, d: &str) -> CoreResult<String> {
    let d = d.trim();
    let day = localtime::day_number(d)
        .ok_or_else(|| CoreError::Invalid("the show-until date must be YYYY-MM-DD".into()))?;
    let now = today(conn, ctx)?;
    let now_day = localtime::day_number(&now).unwrap_or(day);
    if day < now_day {
        return Err(CoreError::Invalid("the show-until date has passed".into()));
    }
    if day - now_day > MAX_SHOW_DAYS {
        return Err(CoreError::Invalid(format!(
            "show it for at most {MAX_SHOW_DAYS} days"
        )));
    }
    Ok(d.to_string())
}

struct Row {
    title: String,
    body: String,
    ask_read: bool,
    notify: bool,
    show_until: String,
    status: String,
    sent_at_ns: Option<i64>,
    reminded_at_ns: Option<i64>,
    created_by: String,
}

fn row(conn: &Connection, id: i64) -> CoreResult<Row> {
    conn.query_row(
        "SELECT title, body, ask_read, notify, show_until, status, sent_at_ns, reminded_at_ns, created_by
         FROM announcement WHERE id = ?1",
        [id],
        |r| {
            Ok(Row {
                title: r.get(0)?,
                body: r.get(1)?,
                ask_read: r.get::<_, i64>(2)? == 1,
                notify: r.get::<_, i64>(3)? == 1,
                show_until: r.get(4)?,
                status: r.get(5)?,
                sent_at_ns: r.get(6)?,
                reminded_at_ns: r.get(7)?,
                created_by: r.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("announcement {id}")))
}

/// The caller may manage an existing announcement: they reach its audience.
fn check_manage(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    action: &str,
) -> CoreResult<(Row, Audience)> {
    signed_in(ctx)?;
    let r = row(conn, id)?;
    let a = load_audience(conn, id)?;
    if !may_reach(conn, ctx, &a)? {
        audit::record(
            conn,
            ctx,
            &audit::Event::denied(action).record(&format!("announcement:{id}")),
        )
        .ok();
        return Err(CoreError::NotFound(format!("announcement {id}")));
    }
    Ok((r, a))
}

fn write_targets(conn: &Connection, id: i64, a: &Audience) -> CoreResult<()> {
    conn.execute(
        "DELETE FROM announcement_target WHERE announcement_id = ?1",
        [id],
    )?;
    for (kind, ids) in [
        ("company", &a.companies),
        ("place", &a.places),
        ("title", &a.job_titles),
    ] {
        for r in ids {
            conn.execute(
                "INSERT INTO announcement_target (announcement_id, kind, ref_id) VALUES (?1, ?2, ?3)",
                params![id, kind, r],
            )?;
        }
    }
    Ok(())
}

/// Saves a draft, or edits one already sent (no new notifications). Returns its id.
pub fn save(conn: &Connection, ctx: &Ctx, d: &Draft) -> CoreResult<i64> {
    signed_in(ctx)?;
    let title = clean_text(&d.title, MAX_TITLE, "title")?;
    if title.contains(['\r', '\n']) {
        return Err(CoreError::Invalid("the title must be one line".into()));
    }
    let body = clean_text(&d.body, MAX_BODY, "message")?;
    let show_until = clean_date(conn, ctx, &d.show_until)?;
    let audience = clean_audience(conn, &d.audience)?;
    if !may_reach(conn, ctx, &audience)? {
        audit::record(conn, ctx, &audit::Event::denied("announcement.save")).ok();
        return Err(CoreError::Denied(
            "you can send announcements only to places you manage".into(),
        ));
    }
    let id = match d.id {
        Some(id) => {
            check_manage(conn, ctx, id, "announcement.save")?;
            conn.execute(
                "UPDATE announcement SET title = ?2, body = ?3, ask_read = ?4, notify = ?5,
                     show_until = ?6, updated_by = ?7, updated_at_ns = ?8
                 WHERE id = ?1",
                params![
                    id,
                    title,
                    body,
                    d.ask_read as i64,
                    d.notify as i64,
                    show_until,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO announcement (title, body, ask_read, notify, show_until, status,
                     created_by, created_at_ns, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'draft', ?6, ?7, ?6, ?7)",
                params![
                    title,
                    body,
                    d.ask_read as i64,
                    d.notify as i64,
                    show_until,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    write_targets(conn, id, &audience)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("announcement.save").record(&format!("announcement:{id}")),
    )?;
    Ok(id)
}

/// How many people an audience reaches today, for "Send to 23 people".
pub fn preview(conn: &Connection, ctx: &Ctx, a: &Audience) -> CoreResult<u32> {
    signed_in(ctx)?;
    let a = clean_audience(conn, a)?;
    if !may_reach(conn, ctx, &a)? {
        return Err(CoreError::Denied(
            "you can send announcements only to places you manage".into(),
        ));
    }
    Ok(reached(conn, &a, &today(conn, ctx)?)?.len() as u32)
}

fn tell(
    conn: &Connection,
    ctx: &Ctx,
    who: &Reached,
    title: &str,
    reminder: bool,
) -> CoreResult<()> {
    // Only the title leaves the app (issue #628 security note); the message
    // itself is read on Today.
    let lang = who
        .1
        .as_deref()
        .map(|p| mail_text::lang_of(conn, p))
        .unwrap_or_default();
    let subject = if reminder {
        mail_text::t(lang, "announcement.reminder", &[("title", title)])
    } else {
        title.to_string()
    };
    if let Some(p) = &who.1 {
        push::notify(
            conn,
            ctx.now_ns,
            p,
            &subject,
            &mail_text::t(lang, "announcement.push", &[]),
            "/today",
        )?;
    }
    if let Some(addr) = &who.2 {
        let mail = mail_text::t(lang, "announcement.email", &[("title", title)]);
        // A bad address never stops the others.
        email::enqueue(conn, ctx, "announcement", addr, &subject, &mail, None).ok();
    }
    Ok(())
}

/// Sends a draft: it shows on Today for everyone it reaches, and each gets one
/// email and one phone notification when `notify` is on. Returns how many.
pub fn send(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<u32> {
    let (r, a) = check_manage(conn, ctx, id, "announcement.send")?;
    if r.status == "sent" {
        return Err(CoreError::Invalid("it was already sent".into()));
    }
    let today = today(conn, ctx)?;
    if r.show_until < today {
        return Err(CoreError::Invalid("the show-until date has passed".into()));
    }
    let people = reached(conn, &a, &today)?;
    if people.is_empty() {
        return Err(CoreError::Invalid("nobody matches who it's for".into()));
    }
    conn.execute(
        "UPDATE announcement SET status = 'sent', sent_by = ?2, sent_at_ns = ?3 WHERE id = ?1",
        params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    if r.notify {
        for p in &people {
            tell(conn, ctx, p, &r.title, false)?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("announcement.send")
            .record(&format!("announcement:{id}"))
            .after(format!("{}", people.len()).as_bytes()),
    )?;
    Ok(people.len() as u32)
}

fn read_ids(conn: &Connection, id: i64) -> CoreResult<BTreeSet<i64>> {
    Ok(conn
        .prepare_cached("SELECT person_id FROM announcement_read WHERE announcement_id = ?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// One more email and phone notification to each person it reaches who hasn't
/// tapped "I've read it". At most once a day. Returns how many.
pub fn remind(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<u32> {
    let (r, a) = check_manage(conn, ctx, id, "announcement.remind")?;
    if r.status != "sent" || !r.ask_read {
        return Err(CoreError::Invalid(
            "only sent announcements that ask for reading".into(),
        ));
    }
    if r.reminded_at_ns
        .is_some_and(|t| ctx.now_ns < t as u64 + REMIND_GAP_NS)
    {
        return Err(CoreError::Invalid(
            "they were reminded in the last 24 hours".into(),
        ));
    }
    let today = today(conn, ctx)?;
    if r.show_until < today {
        return Err(CoreError::Invalid("it no longer shows".into()));
    }
    let read = read_ids(conn, id)?;
    let unread: Vec<Reached> = reached(conn, &a, &today)?
        .into_iter()
        .filter(|p| !read.contains(&p.0))
        .collect();
    for p in &unread {
        tell(conn, ctx, p, &r.title, true)?;
    }
    conn.execute(
        "UPDATE announcement SET reminded_at_ns = ?2 WHERE id = ?1",
        params![id, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("announcement.remind")
            .record(&format!("announcement:{id}"))
            .after(format!("{}", unread.len()).as_bytes()),
    )?;
    Ok(unread.len() as u32)
}

/// Deletes a draft. Sent ones stay, with their read receipts.
pub fn delete_draft(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let (r, _) = check_manage(conn, ctx, id, "announcement.delete")?;
    if r.status != "draft" {
        return Err(CoreError::Invalid(
            "a sent announcement can't be deleted".into(),
        ));
    }
    conn.execute(
        "DELETE FROM announcement_target WHERE announcement_id = ?1",
        [id],
    )?;
    conn.execute("DELETE FROM announcement WHERE id = ?1", [id])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("announcement.delete").record(&format!("announcement:{id}")),
    )?;
    Ok(())
}

/// Announcements the caller may manage, newest first: drafts, then sent.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Announcement>> {
    signed_in(ctx)?;
    let today = today(conn, ctx)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM announcement ORDER BY status = 'sent', coalesce(sent_at_ns, created_at_ns) DESC, id DESC LIMIT 500",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        let a = load_audience(conn, id)?;
        if !may_reach(conn, ctx, &a)? {
            continue;
        }
        let r = row(conn, id)?;
        let people = reached(conn, &a, &today)?;
        let read = read_ids(conn, id)?;
        let read_count = people.iter().filter(|p| read.contains(&p.0)).count() as u32;
        let sent = r.status == "sent";
        let can_remind = sent
            && r.ask_read
            && r.show_until >= today
            && (read_count as usize) < people.len()
            && !r
                .reminded_at_ns
                .is_some_and(|t| ctx.now_ns < t as u64 + REMIND_GAP_NS);
        out.push(Announcement {
            id,
            audience_label: label(conn, &a)?,
            audience: a,
            title: r.title,
            body: r.body,
            ask_read: r.ask_read,
            notify: r.notify,
            show_until: r.show_until,
            sent,
            sent_at_ns: r.sent_at_ns.map(|t| t as u64),
            created_by: r.created_by,
            audience_count: people.len() as u32,
            read_count,
            can_remind,
        });
    }
    Ok(out)
}

pub(crate) fn my_person(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?)
}

/// Sent announcements showing today that reach the caller, newest first.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Mine>> {
    signed_in(ctx)?;
    let Some(me) = my_person(conn, ctx)? else {
        return Ok(Vec::new());
    };
    let today = today(conn, ctx)?;
    let rows: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT id, sent_at_ns FROM announcement
             WHERE status = 'sent' AND show_until >= ?1
             ORDER BY sent_at_ns DESC, id DESC LIMIT 100",
        )?
        .query_map([&today], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, sent) in rows {
        let a = load_audience(conn, id)?;
        if !reached(conn, &a, &today)?.iter().any(|p| p.0 == me) {
            continue;
        }
        let r = row(conn, id)?;
        out.push(Mine {
            id,
            title: r.title,
            body: r.body,
            ask_read: r.ask_read,
            show_until: r.show_until,
            sent_at_ns: sent as u64,
            read: read_ids(conn, id)?.contains(&me),
        });
    }
    Ok(out)
}

/// The caller taps "I've read it" (or "Got it"). Idempotent.
pub fn mark_read(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let Some(me) = my_person(conn, ctx)? else {
        return Err(CoreError::NotFound(format!("announcement {id}")));
    };
    if !mine(conn, ctx)?.iter().any(|m| m.id == id) {
        return Err(CoreError::NotFound(format!("announcement {id}")));
    }
    let n = conn.execute(
        "INSERT OR IGNORE INTO announcement_read (announcement_id, person_id, read_at_ns)
         VALUES (?1, ?2, ?3)",
        params![id, me, ctx.now_ns as i64],
    )?;
    if n > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("announcement.read").record(&format!("announcement:{id}")),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
