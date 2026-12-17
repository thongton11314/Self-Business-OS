//! Tasks inbox (#104; design doc module 13, mockup board 2).
//!
//! One list per person of what waits for them:
//! - approvals, worked out live from the approval queues and the caller's
//!   current grants, so an item leaves every inbox once anyone decides it, and
//!   moves with the grants when they are reassigned;
//! - reminders a person sets for themselves, with an optional due date;
//! - mentions, added when someone names them on a record (comments call
//!   [`mention`]).
//!
//! An approval waiting two business days or more is late. The hourly [`nudge`]
//! emails each approver once per late item, to their work email.

use crate::access::{self, cap};
use crate::home::{allowed, business_days_between, companies, day_of_ns, org_time_zone, soft};
use crate::{
    audit, bills, budgets, claims, invoices, localtime, timesheet, CoreError, CoreResult, Ctx,
};
use rusqlite::{Connection, OptionalExtension};

/// An approval is late after this many business days.
pub const LATE_BUSINESS_DAYS: i64 = 2;
/// Open reminders and mentions one person can hold.
pub const MAX_OPEN: i64 = 200;
const MAX_TITLE: usize = 200;
/// Nudge records older than this are dropped.
const NUDGE_KEEP_NS: u64 = 90 * 24 * 3_600 * 1_000_000_000;
/// People checked per nudge run, so a run stays well under the instruction cap.
const NUDGE_PEOPLE: i64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Claim,
    Timesheet,
    Bill,
    InvoiceCredit,
    Budget,
    Reminder,
    Mention,
}

impl Kind {
    pub fn is_approval(self) -> bool {
        !matches!(self, Kind::Reminder | Kind::Mention)
    }

    fn prefix(self) -> &'static str {
        match self {
            Kind::Claim => "claim",
            Kind::Timesheet => "timesheet",
            Kind::Bill => "bill",
            Kind::InvoiceCredit => "invoice_credit",
            Kind::Budget => "budget",
            Kind::Reminder | Kind::Mention => "task",
        }
    }
}

/// One line in the inbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// Stable key, such as `claim:12` or `task:3`.
    pub key: String,
    pub kind: Kind,
    /// The claim, timesheet, bill or credit id; the task id for reminders and
    /// mentions.
    pub id: i64,
    pub title: String,
    /// The place it belongs to, if any.
    pub node_id: Option<i64>,
    /// The record a reminder or mention points at, such as `bill:12`.
    pub record: Option<String>,
    /// When it started waiting.
    pub since_ns: u64,
    /// Local date it is due: two business days after it arrived for approvals,
    /// the chosen date for reminders.
    pub due_date: Option<String>,
    pub late: bool,
    /// The receipt or bill file shown on the Tasks card (#387), for claims and bills.
    pub file_id: Option<i64>,
    /// Timesheets only: hours against the published schedule (#617).
    pub sheet: Option<SheetCheck>,
}

/// A timesheet's hours against the person's published shifts at that place
/// that week, for "matches the schedule" in Needs you (#617, board 104).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetCheck {
    pub worked_min: i64,
    pub scheduled_min: i64,
    pub overtime_min: i64,
}

/// Worked within this of the schedule counts as matching (#617).
pub const MATCH_TOLERANCE_MIN: i64 = 15;

impl SheetCheck {
    /// Safe to approve in bulk: a schedule exists, the hours match it and
    /// there is no overtime.
    pub fn matches(&self) -> bool {
        self.scheduled_min > 0
            && self.overtime_min == 0
            && (self.worked_min - self.scheduled_min).abs() <= MATCH_TOLERANCE_MIN
    }
}

/// Minutes of published shifts for a person at a place in the week from
/// `week_start` (a Monday), counting a shift in the week it starts.
pub(crate) fn scheduled_minutes(
    conn: &Connection,
    person_id: i64,
    place_id: i64,
    week_start: &str,
) -> CoreResult<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(end_ns - start_ns), 0) / 60000000000 FROM shift
         WHERE place_id = ?1 AND person_id = ?2 AND published = 1
           AND day >= ?3 AND day < date(?3, '+7 days')",
        rusqlite::params![place_id, person_id, week_start],
        |r| r.get(0),
    )?)
}

impl Task {
    /// Where the task is acted on: an app path with the tab and, where the
    /// screen opens one, the record (#365, decision 0037). `None` for a
    /// reminder that points at nothing.
    pub fn path(&self) -> Option<String> {
        match self.kind {
            Kind::Claim => Some("/expenses".into()),
            Kind::Timesheet => Some("/time".into()),
            Kind::Bill => Some(format!("/bills?tab=bills&bill={}", self.id)),
            Kind::InvoiceCredit => Some("/bills?tab=invoices".into()),
            Kind::Budget => Some("/plans?tab=budgets".into()),
            Kind::Reminder | Kind::Mention => self.record.as_deref().and_then(record_path),
        }
    }
}

/// The screen for a record key such as `bill:12`.
pub fn record_path(record: &str) -> Option<String> {
    let (kind, id) = record.split_once(':')?;
    let id: i64 = id.parse().ok()?;
    Some(match kind {
        "bill" => format!("/bills?tab=bills&bill={id}"),
        "invoice" => "/bills?tab=invoices".into(),
        "journal" => "/books?tab=journals".into(),
        "claim" => "/expenses".into(),
        "directive" => "/oversight?tab=directives".into(),
        "review" => "/oversight?tab=reviews".into(),
        "handover" => "/admin/owner".into(),
        "staff_invite" => "/admin/invitations".into(),
        "grant" => "/admin".into(),
        "time_off" => "/time?tab=time-off".into(),
        "time_fix" => "/time".into(),
        "busy_day" => "/time?tab=timeline".into(),
        "still_working" => "/today".into(),
        "auto_out" => "/time".into(),
        "shift" => "/today".into(),
        "shift_request" => "/time?tab=shifts".into(),
        "shift_review" => "/time?tab=schedule".into(),
        "shift_swap" => "/time?tab=shifts".into(),
        "shift_swap_review" => "/time?tab=schedule".into(),
        "availability" => "/time?tab=shifts".into(),
        "availability_review" => "/time?tab=schedule".into(),
        "open_shift" => "/time?tab=shifts".into(),
        "schedule" => "/today".into(),
        "schedule_review" => "/time?tab=schedule".into(),
        "schedule_confirm" => "/time?tab=shifts".into(),
        "job_move" => "/admin/people".into(),
        "hr_task" => format!("/people/joining?item={id}"),
        "holding" => "/people/items".into(),
        "license" => "/people/licenses".into(),
        "hr_doc" => "/me".into(),
        "job_change" => format!("/people/changes?change={id}"),
        "perf_review" | "perf_self" | "perf_ack" => format!("/people/reviews?review={id}"),
        "training_signoff" | "training_reset" | "training_late" => {
            format!("/people/training?tab=progress&copy={id}")
        }
        "training" => format!("/me/training?copy={id}"),
        _ => return None,
    })
}

/// A reminder a person sets for themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderInput {
    pub title: String,
    pub due_date: Option<String>,
    pub record: Option<String>,
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    Ok(())
}

fn member(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<access::Grant>> {
    signed_in(ctx)?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    Ok(grants)
}

/// The local date `n` business days after `day`.
pub fn add_business_days(day: i64, n: i64) -> i64 {
    let mut d = day;
    let mut left = n;
    while left > 0 {
        d += 1;
        if localtime::weekday(d) < 5 {
            left -= 1;
        }
    }
    d
}

fn date_of(day: i64) -> String {
    let (y, m, d) = localtime::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn money(c: i64) -> String {
    crate::invoices::money(c)
}

/// Approvals waiting for the caller, under their grants right now.
pub fn approvals(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Task>> {
    let grants = member(conn, ctx)?;
    let tz = org_time_zone(conn)?;
    let today = day_of_ns(ctx.now_ns, &tz);
    let mut out = Vec::new();
    let mut push =
        |kind: Kind, id: i64, title: String, node: Option<i64>, since: u64, file: Option<i64>| {
            let arrived = day_of_ns(since, &tz);
            out.push(Task {
                key: format!("{}:{id}", kind.prefix()),
                kind,
                id,
                title,
                node_id: node,
                record: None,
                since_ns: since,
                due_date: Some(date_of(add_business_days(arrived, LATE_BUSINESS_DAYS))),
                late: business_days_between(arrived, today) >= LATE_BUSINESS_DAYS,
                file_id: file,
                sheet: None,
            });
        };
    for c in soft(claims::to_review(conn, ctx))? {
        let at: Option<i64> = conn.query_row(
            "SELECT submitted_at_ns FROM claim WHERE id = ?1",
            [c.id],
            |r| r.get(0),
        )?;
        push(
            Kind::Claim,
            c.id,
            format!(
                "Expense claim from {}: {} at {}",
                c.person_name,
                money(c.amount_cents),
                c.vendor
            ),
            Some(c.location_id),
            at.unwrap_or(0) as u64,
            c.file_id,
        );
    }
    let mut checks = Vec::new();
    for s in soft(timesheet::to_approve(conn, ctx))? {
        checks.push((
            s.sheet.id,
            SheetCheck {
                worked_min: s.sheet.minutes,
                scheduled_min: scheduled_minutes(
                    conn,
                    s.sheet.person_id,
                    s.sheet.place_id,
                    &s.sheet.week_start,
                )?,
                overtime_min: s.sheet.overtime_minutes,
            },
        ));
        let at: i64 = conn.query_row(
            "SELECT submitted_at_ns FROM timesheet WHERE id = ?1",
            [s.sheet.id],
            |r| r.get(0),
        )?;
        push(
            Kind::Timesheet,
            s.sheet.id,
            format!(
                "Timesheet from {}, week of {}",
                s.sheet.person_name, s.sheet.week_start
            ),
            Some(s.sheet.place_id),
            at as u64,
            None,
        );
    }
    for (entity, _, _) in companies(conn)? {
        for b in soft(bills::list(conn, ctx, entity, true))? {
            let at: i64 = conn.query_row(
                "SELECT updated_at_ns FROM bill WHERE id = ?1",
                [b.id],
                |r| r.get(0),
            )?;
            push(
                Kind::Bill,
                b.id,
                format!(
                    "Bill from {}: {}, due {}",
                    b.vendor_name,
                    money(b.total_cents),
                    b.due_date
                ),
                Some(b.unit_id),
                at as u64,
                b.file_id,
            );
        }
        if allowed(conn, &grants, cap::INVOICE_CREDIT_APPROVE, entity)? {
            let mut stmt = conn.prepare_cached(
                "SELECT c.id, c.amount_cents, i.number, c.at_ns FROM invoice_credit c
                 JOIN invoice i ON i.id = c.invoice_id
                 WHERE i.legal_entity_id = ?1 AND c.status = 'waiting_owner'
                   AND c.requested_by != ?2
                 ORDER BY c.id",
            )?;
            let rows = stmt
                .query_map(rusqlite::params![entity, &ctx.actor], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<i64>>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            for (id, cents, number, at) in rows {
                let on =
                    number.map_or_else(|| "a draft invoice".into(), |n| format!("invoice {n}"));
                push(
                    Kind::InvoiceCredit,
                    id,
                    format!("Credit of {} on {on}", money(cents)),
                    Some(entity),
                    at as u64,
                    None,
                );
            }
        }
    }
    for b in soft(crate::budgets::waiting(conn, ctx))? {
        push(
            Kind::Budget,
            b.id,
            format!(
                "{} budget for {}, version {}",
                b.year_label, b.unit_name, b.version
            ),
            Some(b.unit_id),
            b.sent_at_ns,
            None,
        );
    }
    for t in out.iter_mut().filter(|t| t.kind == Kind::Timesheet) {
        t.sheet = checks.iter().find(|(id, _)| *id == t.id).map(|(_, c)| *c);
    }
    Ok(out)
}

/// Approves, or sends back with a note, an approval from the Tasks inbox
/// (#387). Each kind goes through the same core function as its own screen,
/// so limits, "never your own", the 24-hour holds and the audit all apply.
/// A bill has no send-back: it is changed or voided on the Bills screen.
///
/// The inbox is read by a query, which one replica answers without consensus
/// (decision 0079). So an approval carries `shown`, the card's text as the
/// person saw it, amount included; it goes through only if that is still what
/// the canister holds, so a wrong amount from a faulty replica can't be
/// approved.
pub fn decide(
    conn: &Connection,
    ctx: &Ctx,
    key: &str,
    approve: bool,
    note: &str,
    shown: Option<&str>,
) -> CoreResult<()> {
    signed_in(ctx)?;
    let (prefix, id) = key
        .split_once(':')
        .and_then(|(p, id)| Some((p, id.parse::<i64>().ok()?)))
        .ok_or_else(|| CoreError::Invalid("unknown task".into()))?;
    let note = note.trim();
    if !approve && note.is_empty() && prefix != "invoice_credit" {
        return Err(CoreError::Invalid("say why you are sending it back".into()));
    }
    if approve && APPROVAL_PREFIXES.contains(&prefix) {
        check_shown(conn, ctx, key, shown)?;
    }
    match (prefix, approve) {
        ("claim", true) => claims::approve(conn, ctx, id).map(|_| ()),
        ("claim", false) => claims::send_back(conn, ctx, id, note),
        ("timesheet", a) => timesheet::decide(conn, ctx, id, a, note),
        ("bill", true) => bills::approve(conn, ctx, id).map(|_| ()),
        ("bill", false) => Err(CoreError::Invalid(
            "a bill is changed or voided on the Bills screen".into(),
        )),
        ("invoice_credit", a) => {
            let today = localtime::local_date(ctx.now_ns, &org_time_zone(conn)?);
            invoices::decide_credit(conn, ctx, id, a, &today)
        }
        ("budget", a) => budgets::decide(conn, ctx, id, a, note),
        _ => Err(CoreError::Invalid(
            "this task has nothing to approve".into(),
        )),
    }
}

/// Task keys that are approvals, whose card text carries the amount.
const APPROVAL_PREFIXES: &[&str] = &["claim", "timesheet", "bill", "invoice_credit", "budget"];

/// Refuses an approval unless the card the person saw matches the canister's
/// own copy now (decision 0079).
fn check_shown(conn: &Connection, ctx: &Ctx, key: &str, shown: Option<&str>) -> CoreResult<()> {
    let now = approvals(conn, ctx)?;
    let Some(task) = now.iter().find(|t| t.key == key) else {
        return Err(CoreError::Invalid(
            "this is no longer waiting for you; reload Tasks".into(),
        ));
    };
    if shown != Some(task.title.as_str()) {
        return Err(CoreError::Invalid(
            "this changed since you opened it; reload Tasks and check it again".into(),
        ));
    }
    Ok(())
}

/// The caller's inbox: late first, then by due date, then oldest first.
pub fn inbox(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Task>> {
    let mut out = approvals(conn, ctx)?;
    let tz = org_time_zone(conn)?;
    let today = localtime::local_date(ctx.now_ns, &tz);
    let mut stmt = conn.prepare_cached(
        "SELECT id, kind, title, node_id, record, created_at_ns, due_date FROM task
         WHERE assignee = ?1 AND done_at_ns IS NULL ORDER BY id",
    )?;
    let rows = stmt.query_map([&ctx.actor], |r| {
        let kind: String = r.get(1)?;
        let id: i64 = r.get(0)?;
        let due: Option<String> = r.get(6)?;
        Ok(Task {
            key: format!("task:{id}"),
            kind: if kind == "mention" {
                Kind::Mention
            } else {
                Kind::Reminder
            },
            id,
            title: r.get(2)?,
            node_id: r.get(3)?,
            record: r.get(4)?,
            since_ns: r.get::<_, i64>(5)? as u64,
            late: due.as_deref().is_some_and(|d| d < today.as_str()),
            file_id: None,
            sheet: None,
            due_date: due,
        })
    })?;
    for t in rows {
        out.push(t?);
    }
    out.sort_by(|a, b| {
        b.late
            .cmp(&a.late)
            .then_with(|| match (&a.due_date, &b.due_date) {
                (Some(x), Some(y)) => x.cmp(y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
            .then(a.since_ns.cmp(&b.since_ns))
            .then(a.key.cmp(&b.key))
    });
    Ok(out)
}

fn clean_title(title: &str) -> CoreResult<String> {
    let t = title.trim();
    if t.is_empty() || t.chars().count() > MAX_TITLE || t.contains(['\r', '\n']) {
        return Err(CoreError::Invalid(
            "the title must be one line of up to 200 characters".into(),
        ));
    }
    Ok(t.to_string())
}

fn clean_record(record: Option<&str>) -> CoreResult<Option<String>> {
    let Some(r) = record.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    let ok = r.len() <= 64
        && r.split_once(':').is_some_and(|(k, id)| {
            !k.is_empty()
                && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                && id.parse::<i64>().is_ok_and(|n| n > 0)
        });
    if !ok {
        return Err(CoreError::Invalid("a record looks like bill:12".into()));
    }
    Ok(Some(r.to_string()))
}

fn open_count(conn: &Connection, who: &str) -> CoreResult<i64> {
    Ok(conn.query_row(
        "SELECT count(*) FROM task WHERE assignee = ?1 AND done_at_ns IS NULL",
        [who],
        |r| r.get(0),
    )?)
}

/// Adds a reminder for the caller. Returns its id.
pub fn add_reminder(conn: &Connection, ctx: &Ctx, input: &ReminderInput) -> CoreResult<i64> {
    member(conn, ctx)?;
    let title = clean_title(&input.title)?;
    let record = clean_record(input.record.as_deref())?;
    let due = match input
        .due_date
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(d) => {
            localtime::day_number(d)
                .ok_or_else(|| CoreError::Invalid("the due date must be YYYY-MM-DD".into()))?;
            Some(d.to_string())
        }
        None => None,
    };
    if open_count(conn, &ctx.actor)? >= MAX_OPEN {
        return Err(CoreError::Invalid(format!(
            "you already have {MAX_OPEN} open tasks; finish some first"
        )));
    }
    conn.execute(
        "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
         VALUES (?1, 'reminder', ?2, ?3, ?4, NULL, ?1, ?5)",
        rusqlite::params![&ctx.actor, &title, &due, &record, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("task.add").record(&format!("task:{id}")),
    )?;
    Ok(id)
}

/// Tells `who` (a principal) that the caller named them on `record`. Mentioning
/// yourself, or someone with no access, does nothing. Returns the task id.
pub fn mention(
    conn: &Connection,
    ctx: &Ctx,
    who: &str,
    record: &str,
    node_id: Option<i64>,
    text: &str,
) -> CoreResult<Option<i64>> {
    signed_in(ctx)?;
    let record = clean_record(Some(record))?
        .ok_or_else(|| CoreError::Invalid("a mention needs a record".into()))?;
    if who == ctx.actor || access::active_grants(conn, who, ctx.now_ns)?.is_empty() {
        return Ok(None);
    }
    if open_count(conn, who)? >= MAX_OPEN {
        return Ok(None);
    }
    let by: Option<String> = conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    let snippet: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let snippet: String = snippet.chars().take(120).collect();
    let title = clean_title(&format!(
        "{} mentioned you: {snippet}",
        by.as_deref().unwrap_or("Someone")
    ))?;
    conn.execute(
        "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
         VALUES (?1, 'mention', ?2, NULL, ?3, ?4, ?5, ?6)",
        rusqlite::params![who, &title, &record, node_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("task.mention").record(&format!("task:{id}")),
    )?;
    Ok(Some(id))
}

/// Gives `who` (a principal) a reminder another part of the app raises, such as
/// a drawer to review or a deposit bag to take to the bank (#92). Someone with no
/// access gets nothing; a full inbox still gets it. Returns the task id.
#[allow(clippy::too_many_arguments)]
pub fn assign(
    conn: &Connection,
    ctx: &Ctx,
    who: &str,
    title: &str,
    record: &str,
    node_id: Option<i64>,
    due_date: Option<&str>,
) -> CoreResult<Option<i64>> {
    let title = clean_title(title)?;
    let record = clean_record(Some(record))?
        .ok_or_else(|| CoreError::Invalid("a task needs a record".into()))?;
    // The open-task cap limits what people send each other; a reminder the app
    // raises is never dropped by it (#200).
    if access::active_grants(conn, who, ctx.now_ns)?.is_empty() {
        return Ok(None);
    }
    conn.execute(
        "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
         VALUES (?1, 'reminder', ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![who, &title, due_date, &record, node_id, &ctx.actor, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("task.assign").record(&format!("task:{id}")),
    )?;
    Ok(Some(id))
}

/// Marks every open task pointing at `record` done, for whoever holds it: the
/// thing it asked for was decided. Returns how many.
pub fn finish_record(conn: &Connection, ctx: &Ctx, record: &str) -> CoreResult<usize> {
    Ok(conn.execute(
        "UPDATE task SET done_at_ns = ?2 WHERE record = ?1 AND done_at_ns IS NULL",
        rusqlite::params![record, ctx.now_ns as i64],
    )?)
}

/// Marks one of the caller's reminders or mentions done. Approvals leave the
/// inbox when they are decided, not here.
pub fn finish(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let row: Option<(String, Option<i64>)> = conn
        .query_row(
            "SELECT assignee, done_at_ns FROM task WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((who, _)) if who != ctx.actor => Err(CoreError::NotFound(format!("task {id}"))),
        None => Err(CoreError::NotFound(format!("task {id}"))),
        Some((_, Some(_))) => Ok(()),
        Some((_, None)) => {
            conn.execute(
                "UPDATE task SET done_at_ns = ?2 WHERE id = ?1",
                rusqlite::params![id, ctx.now_ns as i64],
            )?;
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("task.done").record(&format!("task:{id}")),
            )?;
            Ok(())
        }
    }
}

/// Emails each signed-in person with a work email once about every approval
/// that has waited two business days or more. Returns how many emails were
/// queued. Run hourly.
pub fn nudge(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    conn.execute(
        "DELETE FROM task_nudge WHERE sent_at_ns < ?1",
        [now_ns.saturating_sub(NUDGE_KEEP_NS) as i64],
    )?;
    let mut stmt = conn.prepare_cached(
        "SELECT principal, work_email FROM person
         WHERE principal IS NOT NULL AND work_email IS NOT NULL
         ORDER BY id LIMIT ?1",
    )?;
    let people = stmt
        .query_map([NUDGE_PEOPLE], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let system = Ctx::system(now_ns);
    let mut sent = 0;
    for (principal, to) in people {
        let ctx = Ctx {
            actor: principal.clone(),
            now_ns,
        };
        // Late approvals, and late onboarding and offboarding items (#591).
        let late = match inbox(conn, &ctx) {
            Ok(list) => list
                .into_iter()
                .filter(|t| {
                    t.late
                        && (t.kind.is_approval()
                            || t.record
                                .as_deref()
                                .is_some_and(|r| r.starts_with("hr_task:")))
                })
                .collect::<Vec<_>>(),
            Err(CoreError::Denied(_)) => continue,
            Err(e) => return Err(e),
        };
        let mut fresh = Vec::new();
        for t in late {
            let seen: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM task_nudge WHERE assignee = ?1 AND item = ?2)",
                rusqlite::params![&principal, &t.key],
                |r| r.get(0),
            )?;
            if !seen {
                fresh.push(t);
            }
        }
        if fresh.is_empty() {
            continue;
        }
        // In the person's language (#274); task titles stay as written.
        let lang = crate::mail_text::lang_of(conn, &principal);
        let subject = crate::mail_text::tn(lang, "reminder.subject", fresh.len());
        let mut text = crate::mail_text::t(lang, "reminder.intro", &[]);
        text.push_str("\n\n");
        for t in fresh.iter().take(10) {
            text.push_str(&format!("- {}\n", t.title));
        }
        if fresh.len() > 10 {
            text.push_str(&crate::mail_text::t(
                lang,
                "reminder.more",
                &[("n", &(fresh.len() - 10).to_string())],
            ));
            text.push('\n');
        }
        text.push('\n');
        text.push_str(&crate::mail_text::t(lang, "reminder.outro", &[]));
        text.push('\n');
        match crate::email::enqueue(
            conn,
            &system,
            "approval_reminder",
            &to,
            &subject,
            &text,
            None,
        ) {
            Ok(_) => sent += 1,
            // A bad stored address skips this person; the rest still get theirs.
            Err(CoreError::Invalid(_)) => continue,
            Err(e) => return Err(e),
        }
        for t in &fresh {
            conn.execute(
                "INSERT OR IGNORE INTO task_nudge (assignee, item, sent_at_ns) VALUES (?1, ?2, ?3)",
                rusqlite::params![&principal, &t.key, now_ns as i64],
            )?;
        }
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::PayType;
    use crate::claims::ClaimInput;
    use crate::fixture::{give, sample, Sample, ACCOUNTANT, ADMIN, HR, OWNER, STRANGER};
    use crate::people::{self, JobInput, PersonInput};

    /// 2026-12-11 (a Friday), America/Chicago.
    const NOW: u64 = 1_797_000_000_000_000_000;
    const DAY: u64 = 86_400_000_000_000;
    const ANN: &str = "aaaaa-aaaaa";
    const MAI: &str = "ccccc-ccccc";

    fn at(actor: &str, now: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: now,
        }
    }

    fn person(s: &Sample, name: &str, principal: &str, email: Option<&str>) {
        people::save_person(
            &s.conn,
            &at(HR, NOW),
            &PersonInput {
                id: None,
                display_name: name.into(),
                work_email: email.map(Into::into),
                work_phone: None,
                principal: Some(principal.into()),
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

    /// Ann is staff at Location 1 and Mai manages it. Returns Mai's grant id
    /// and a submitted $30 claim from Ann.
    fn setup() -> (Sample, i64, i64) {
        let s = sample();
        give(
            &s.conn,
            OWNER,
            ANN,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        let mai = give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        person(&s, "Ann", ANN, None);
        person(&s, "Mai", MAI, Some("mai@example.com"));
        let meals = claims::categories(&s.conn, &at(ANN, NOW), s.location_1).unwrap()[0].account_id;
        let id = claims::save(
            &s.conn,
            &at(ANN, NOW),
            &ClaimInput {
                id: None,
                location_id: s.location_1,
                spent_on: "2026-12-10".into(),
                vendor: "Corner Cafe".into(),
                amount_cents: 3_000,
                account_id: meals,
                client_id: None,
                note: None,
                file_id: None,
            },
        )
        .unwrap();
        claims::submit(&s.conn, &at(ANN, NOW), id).unwrap();
        (s, mai, id)
    }

    fn keys(s: &Sample, who: &str, now: u64) -> Vec<String> {
        inbox(&s.conn, &at(who, now))
            .unwrap()
            .into_iter()
            .map(|t| t.key)
            .collect()
    }

    #[test]
    fn an_approval_done_by_another_approver_leaves_my_inbox() {
        let (s, _, id) = setup();
        let key = format!("claim:{id}");
        assert!(keys(&s, MAI, NOW).contains(&key));
        assert!(keys(&s, ACCOUNTANT, NOW).contains(&key));
        assert!(!keys(&s, ANN, NOW).contains(&key), "never your own");
        claims::approve(&s.conn, &at(MAI, NOW), id).unwrap();
        assert!(!keys(&s, ACCOUNTANT, NOW).contains(&key));
        assert!(!keys(&s, MAI, NOW).contains(&key));
    }

    #[test]
    fn approve_or_send_back_from_tasks_uses_the_screens_rules() {
        // #387: the same core functions as Expenses, so never one's own.
        let (s, _, id) = setup();
        let key = format!("claim:{id}");
        let mai = at(MAI, NOW);
        assert!(matches!(
            decide(&s.conn, &at(ANN, NOW), &key, true, "", None),
            Err(CoreError::Denied(_) | CoreError::Invalid(_) | CoreError::NotFound(_))
        ));
        assert!(matches!(
            decide(&s.conn, &mai, &key, false, "  ", None),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            decide(&s.conn, &mai, "bill:1", false, "wrong amount", None),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            decide(&s.conn, &mai, "reminder:1", true, "", None),
            Err(CoreError::Invalid(_))
        ));
        assert!(decide(&s.conn, &mai, "claim:x", true, "", None).is_err());
        decide(&s.conn, &mai, &key, false, "Receipt is cut off", None).unwrap();
        assert!(
            !keys(&s, MAI, NOW).contains(&key),
            "sent back leaves the inbox"
        );
        let status: String = s
            .conn
            .query_row("SELECT status FROM claim WHERE id = ?1", [id], |r| r.get(0))
            .unwrap();
        assert_ne!(status, "submitted");
    }

    #[test]
    fn approving_from_tasks_approves_the_claim() {
        let (s, _, id) = setup();
        let key = format!("claim:{id}");
        let shown = title(&s, MAI, &key);
        decide(&s.conn, &at(MAI, NOW), &key, true, "", Some(&shown)).unwrap();
        assert!(!keys(&s, MAI, NOW).contains(&key));
    }

    fn title(s: &Sample, who: &str, key: &str) -> String {
        inbox(&s.conn, &at(who, NOW))
            .unwrap()
            .into_iter()
            .find(|t| t.key == key)
            .expect("in the inbox")
            .title
    }

    #[test]
    fn an_approval_must_match_the_card_the_person_saw() {
        // Decision 0079: the inbox is a query, so the approval re-checks it.
        let (s, _, id) = setup();
        let key = format!("claim:{id}");
        let mai = at(MAI, NOW);
        let shown = title(&s, MAI, &key);
        assert!(shown.contains('$'), "the card shows the amount: {shown}");
        for wrong in [None, Some("Expense claim from Ann: $1.00 at Shop")] {
            assert!(matches!(
                decide(&s.conn, &mai, &key, true, "", wrong),
                Err(CoreError::Invalid(_))
            ));
        }
        assert!(keys(&s, MAI, NOW).contains(&key), "nothing approved");
        // Sending back needs no match: it moves no money.
        decide(&s.conn, &mai, &key, false, "Receipt is cut off", None).unwrap();
    }

    #[test]
    fn approvals_follow_reassigned_grants() {
        let (s, mai, id) = setup();
        let key = format!("claim:{id}");
        access::revoke(&s.conn, &at(ADMIN, NOW), mai).unwrap();
        assert!(
            inbox(&s.conn, &at(MAI, NOW)).is_err(),
            "no grants, no inbox"
        );
        give(
            &s.conn,
            ADMIN,
            "ddddd-ddddd",
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        assert!(keys(&s, "ddddd-ddddd", NOW).contains(&key));
    }

    #[test]
    fn approvals_are_due_two_business_days_later_and_then_late() {
        let (s, _, id) = setup();
        let t = inbox(&s.conn, &at(MAI, NOW)).unwrap();
        let c = t.iter().find(|t| t.key == format!("claim:{id}")).unwrap();
        // Submitted Friday: due Tuesday.
        assert_eq!(c.due_date.as_deref(), Some("2026-12-15"));
        assert!(!c.late);
        assert!(c.title.contains("Ann") && c.title.contains("$30.00"));
        // Monday is one business day; Tuesday is two.
        assert!(!inbox(&s.conn, &at(MAI, NOW + 3 * DAY)).unwrap()[0].late);
        assert!(inbox(&s.conn, &at(MAI, NOW + 4 * DAY)).unwrap()[0].late);
    }

    #[test]
    fn reminders_are_your_own_and_sorted_by_due_date() {
        let (s, _, _) = setup();
        let ann = at(ANN, NOW);
        let later = add_reminder(
            &s.conn,
            &ann,
            &ReminderInput {
                title: "Order napkins".into(),
                due_date: Some("2026-12-20".into()),
                record: None,
            },
        )
        .unwrap();
        let overdue = add_reminder(
            &s.conn,
            &ann,
            &ReminderInput {
                title: "Send the W-9".into(),
                due_date: Some("2026-12-01".into()),
                record: Some("bill:4".into()),
            },
        )
        .unwrap();
        let list = inbox(&s.conn, &ann).unwrap();
        assert_eq!(
            list.iter().map(|t| t.id).collect::<Vec<_>>(),
            vec![overdue, later]
        );
        assert!(list[0].late && !list[1].late);
        assert!(keys(&s, MAI, NOW).iter().all(|k| !k.starts_with("task:")));
        // Only the assignee can finish it; finishing twice is fine.
        assert!(matches!(
            finish(&s.conn, &at(MAI, NOW), later),
            Err(CoreError::NotFound(_))
        ));
        finish(&s.conn, &ann, later).unwrap();
        finish(&s.conn, &ann, later).unwrap();
        assert_eq!(keys(&s, ANN, NOW), vec![format!("task:{overdue}")]);
        // Bad input and strangers.
        for bad in [
            ReminderInput {
                title: " ".into(),
                due_date: None,
                record: None,
            },
            ReminderInput {
                title: "x".into(),
                due_date: Some("12/20".into()),
                record: None,
            },
            ReminderInput {
                title: "x".into(),
                due_date: None,
                record: Some("Bill 4".into()),
            },
        ] {
            assert!(matches!(
                add_reminder(&s.conn, &ann, &bad),
                Err(CoreError::Invalid(_))
            ));
        }
        let ok = ReminderInput {
            title: "x".into(),
            due_date: None,
            record: None,
        };
        assert!(matches!(
            add_reminder(&s.conn, &at(STRANGER, NOW), &ok),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn mentions_reach_people_with_access_only() {
        let (s, _, _) = setup();
        let id = mention(
            &s.conn,
            &at(MAI, NOW),
            ANN,
            "bill:7",
            Some(s.location_1),
            "@Ann can you  check\nthis?",
        )
        .unwrap()
        .unwrap();
        let t = inbox(&s.conn, &at(ANN, NOW)).unwrap();
        let m = t
            .iter()
            .find(|t| t.id == id && t.kind == Kind::Mention)
            .unwrap();
        assert_eq!(m.title, "Mai mentioned you: @Ann can you check this?");
        assert_eq!(m.record.as_deref(), Some("bill:7"));
        assert_eq!(
            mention(&s.conn, &at(MAI, NOW), MAI, "bill:7", None, "me").unwrap(),
            None
        );
        assert_eq!(
            mention(&s.conn, &at(MAI, NOW), STRANGER, "bill:7", None, "hi").unwrap(),
            None
        );
    }

    #[test]
    fn a_full_inbox_drops_mentions_but_not_reminders_the_app_raises() {
        let (s, _, _) = setup();
        for i in 1..=MAX_OPEN {
            mention(
                &s.conn,
                &at(MAI, NOW),
                ANN,
                &format!("bill:{i}"),
                None,
                "hi",
            )
            .unwrap()
            .unwrap();
        }
        assert_eq!(
            mention(&s.conn, &at(MAI, NOW), ANN, "bill:999", None, "hi").unwrap(),
            None
        );
        assert!(assign(
            &s.conn,
            &at(MAI, NOW),
            ANN,
            "Take the bag to the bank",
            "bill:1000",
            None,
            None
        )
        .unwrap()
        .is_some());
    }

    #[test]
    fn a_late_approval_emails_the_approver_once() {
        let (s, _, _) = setup();
        let queued = |s: &Sample| -> i64 {
            s.conn
                .query_row(
                    "SELECT count(*) FROM email_outbox WHERE kind = 'approval_reminder'",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(nudge(&s.conn, NOW).unwrap(), 0, "not late yet");
        assert_eq!(nudge(&s.conn, NOW + 4 * DAY).unwrap(), 1);
        let (to, subject, body): (String, String, String) = s
            .conn
            .query_row(
                "SELECT to_addr, subject, body_text FROM email_outbox WHERE kind = 'approval_reminder'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(to, "mai@example.com");
        assert_eq!(subject, "1 approval has waited 2 business days");
        assert!(body.contains("Expense claim from Ann"));
        // The next hour sends nothing new.
        assert_eq!(
            nudge(&s.conn, NOW + 4 * DAY + 3_600_000_000_000).unwrap(),
            0
        );
        assert_eq!(queued(&s), 1);
    }

    #[test]
    fn business_day_arithmetic() {
        let fri = localtime::day_number("2026-12-11").unwrap();
        assert_eq!(date_of(add_business_days(fri, 2)), "2026-12-15");
        assert_eq!(date_of(add_business_days(fri + 1, 1)), "2026-12-14");
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    fn task(kind: Kind, id: i64, record: Option<&str>) -> Task {
        Task {
            key: String::new(),
            kind,
            id,
            title: String::new(),
            node_id: None,
            record: record.map(Into::into),
            since_ns: 0,
            due_date: None,
            late: false,
            file_id: None,
            sheet: None,
        }
    }

    #[test]
    fn each_task_opens_where_it_is_acted_on() {
        assert_eq!(
            task(Kind::Bill, 4, None).path().as_deref(),
            Some("/bills?tab=bills&bill=4")
        );
        assert_eq!(
            task(Kind::InvoiceCredit, 2, None).path().as_deref(),
            Some("/bills?tab=invoices")
        );
        assert_eq!(
            task(Kind::Budget, 1, None).path().as_deref(),
            Some("/plans?tab=budgets")
        );
        assert_eq!(
            task(Kind::Claim, 9, None).path().as_deref(),
            Some("/expenses")
        );
        assert_eq!(
            task(Kind::Mention, 3, Some("bill:12")).path().as_deref(),
            Some("/bills?tab=bills&bill=12")
        );
        assert_eq!(
            task(Kind::Mention, 3, Some("directive:5"))
                .path()
                .as_deref(),
            Some("/oversight?tab=directives")
        );
        assert_eq!(
            task(Kind::Mention, 3, Some("handover:1")).path().as_deref(),
            Some("/admin/owner")
        );
    }

    #[test]
    fn reminders_without_a_known_record_open_nothing() {
        assert_eq!(task(Kind::Reminder, 3, None).path(), None);
        assert_eq!(task(Kind::Reminder, 3, Some("planet:1")).path(), None);
        assert_eq!(task(Kind::Reminder, 3, Some("bill:x")).path(), None);
    }
}
