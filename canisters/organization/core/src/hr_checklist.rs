//! Owners, due dates, templates and the leaving steps for onboarding and
//! offboarding (#591, decision 0075, boards 90 and 91).
//!
//! Every checklist item comes from a template: the job title's, else the
//! company's default, else the built-in lists in [`crate::hiring`]. An item
//! waits on a role at the person's place (or the new hire), is due some days
//! from the start date or last day (so it moves when they move), can need a
//! review before it counts as done, and can be skipped with a reason.
//!
//! Late items reach their owner through Tasks: the hourly run gives each
//! holder of the item's role a reminder pointing at the item (`hr_task:N`), and
//! a ticked item waiting for review reaches HR the same way. Because they are
//! ordinary reminders, they show wherever Tasks shows, today's inbox or Home's
//! "Needs you" list, whichever the owner settles on.
//!
//! Leaving: recording a last day removes the person's shifts after it and asks
//! the manager to cover them; End access now ends what the caller may end at
//! once, with a reason, and tells the owner.

use crate::access::{self, cap, Role};
use crate::hiring::{access_principals, is_owner, local_midnight_ns, owners};
use crate::{audit, localtime, org, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// The most items in one template.
pub const MAX_ITEMS: usize = 30;
const MAX_ITEM_CHARS: usize = 120;
/// Due offsets run up to this many days before or after the date.
pub const MAX_OFFSET_DAYS: i64 = 90;
/// Items looked at per hourly run.
const SCAN: i64 = 500;

/// Who an item waits on. Each maps to one of the progress page's "waits on".
pub const OWNER_ROLES: &[&str] = &["new_hire", "location_manager", "hr_manager", "owner"];
/// Tags the app knows: `final_pay` shows the state's final pay rule.
pub const TAGS: &[&str] = &["final_pay"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Onboarding,
    Offboarding,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Onboarding => "onboarding",
            Kind::Offboarding => "offboarding",
        }
    }
    pub fn from_key(k: &str) -> Kind {
        if k == "offboarding" {
            Kind::Offboarding
        } else {
            Kind::Onboarding
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateItem {
    pub item: String,
    /// One of [`OWNER_ROLES`].
    pub owner_role: String,
    /// Days from the start date or last day; negative is before.
    pub due_offset_days: Option<i64>,
    pub needs_review: bool,
    pub tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub company_id: i64,
    /// None: the company's default.
    pub job_title_id: Option<i64>,
    pub kind: Kind,
    pub items: Vec<TemplateItem>,
    /// Where the items came from: `title`, `company` or `built_in`.
    pub source: &'static str,
    pub updated_by: Option<String>,
    pub updated_at_ns: Option<u64>,
}

fn ti(item: &str, owner: &str, due: Option<i64>, review: bool, tag: Option<&str>) -> TemplateItem {
    TemplateItem {
        item: item.into(),
        owner_role: owner.into(),
        due_offset_days: due,
        needs_review: review,
        tag: tag.map(Into::into),
    }
}

/// The built-in lists, with owners and due dates (board 90 and 91).
pub fn built_in(kind: Kind) -> Vec<TemplateItem> {
    match kind {
        Kind::Onboarding => vec![
            ti(
                "Personal and tax details",
                "new_hire",
                Some(-3),
                false,
                None,
            ),
            ti("Documents uploaded", "new_hire", Some(-3), true, None),
            ti("Policies signed", "new_hire", Some(-3), false, None),
            ti("Equipment ready", "location_manager", Some(-3), false, None),
            ti(
                "Training planned",
                "location_manager",
                Some(-3),
                false,
                None,
            ),
            ti(
                "Cash drawer custody",
                "location_manager",
                Some(0),
                false,
                None,
            ),
            ti("Uniform", "location_manager", Some(0), false, None),
        ],
        Kind::Offboarding => vec![
            ti(
                "Keys and company cards handed over",
                "location_manager",
                Some(0),
                false,
                None,
            ),
            ti(
                "Equipment returned",
                "location_manager",
                Some(0),
                false,
                None,
            ),
            ti(
                "Final pay sent to payroll",
                "hr_manager",
                Some(0),
                false,
                Some("final_pay"),
            ),
            ti("Exit notes", "hr_manager", Some(3), false, None),
        ],
    }
}

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::Invalid(m.into())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor.is_empty() || ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    Ok(())
}

fn stored(
    conn: &Connection,
    company: i64,
    title: i64,
    kind: Kind,
) -> CoreResult<Option<(Vec<TemplateItem>, String, u64)>> {
    let row: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT id, updated_by, updated_at_ns FROM hr_template
             WHERE company_id = ?1 AND job_title_id = ?2 AND kind = ?3",
            rusqlite::params![company, title, kind.key()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((id, by, at)) = row else {
        return Ok(None);
    };
    let items = conn
        .prepare_cached(
            "SELECT item, owner_role, due_offset_days, needs_review, tag FROM hr_template_item
             WHERE template_id = ?1 ORDER BY position",
        )?
        .query_map([id], |r| {
            Ok(TemplateItem {
                item: r.get(0)?,
                owner_role: r.get(1)?,
                due_offset_days: r.get(2)?,
                needs_review: r.get::<_, i64>(3)? != 0,
                tag: r.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some((items, by, at as u64)))
}

/// The items that apply: the title's template, else the company's, else the
/// built-in list. No access check: callers check.
pub(crate) fn resolve(
    conn: &Connection,
    company: i64,
    title: Option<i64>,
    kind: Kind,
) -> CoreResult<Template> {
    let mut t = Template {
        company_id: company,
        job_title_id: title,
        kind,
        items: Vec::new(),
        source: "built_in",
        updated_by: None,
        updated_at_ns: None,
    };
    if let Some(title) = title {
        if let Some((items, by, at)) = stored(conn, company, title, kind)? {
            t.items = items;
            t.source = "title";
            t.updated_by = Some(by);
            t.updated_at_ns = Some(at);
            return Ok(t);
        }
    }
    if let Some((items, by, at)) = stored(conn, company, 0, kind)? {
        t.items = items;
        t.source = "company";
        t.updated_by = Some(by);
        t.updated_at_ns = Some(at);
        return Ok(t);
    }
    t.items = built_in(kind);
    Ok(t)
}

fn company_of(conn: &Connection, company: i64) -> CoreResult<()> {
    let n = org::get(conn, company)?;
    if n.kind != org::NodeKind::LegalEntity {
        return Err(invalid("templates belong to a company"));
    }
    Ok(())
}

/// The template HR would get for a job title (or the company's default).
pub fn template(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    title: Option<i64>,
    kind: Kind,
) -> CoreResult<Template> {
    signed_in(ctx)?;
    company_of(conn, company)?;
    access::authorize(conn, ctx, cap::PEOPLE_READ, company)?;
    resolve(conn, company, title, kind)
}

fn clean(items: &[TemplateItem], kind: Kind) -> CoreResult<Vec<TemplateItem>> {
    if items.len() > MAX_ITEMS {
        return Err(invalid(format!("a checklist has up to {MAX_ITEMS} items")));
    }
    let mut out = Vec::new();
    for i in items {
        let item = i.item.trim();
        if item.is_empty() || item.chars().count() > MAX_ITEM_CHARS || item.contains(['\r', '\n']) {
            return Err(invalid(format!(
                "each item is one line of up to {MAX_ITEM_CHARS} characters"
            )));
        }
        if !OWNER_ROLES.contains(&i.owner_role.as_str()) {
            return Err(invalid(
                "an item waits on the new hire, the location manager, HR or the owner",
            ));
        }
        if kind == Kind::Offboarding && i.owner_role == "new_hire" {
            return Err(invalid(
                "a leaving item waits on a manager, HR or the owner",
            ));
        }
        if i.due_offset_days.is_some_and(|d| d.abs() > MAX_OFFSET_DAYS) {
            return Err(invalid(format!(
                "a due date is up to {MAX_OFFSET_DAYS} days from the date"
            )));
        }
        if let Some(t) = &i.tag {
            if !TAGS.contains(&t.as_str()) || kind != Kind::Offboarding {
                return Err(invalid("that tag isn't one the app knows"));
            }
        }
        out.push(TemplateItem {
            item: item.to_string(),
            ..i.clone()
        });
    }
    Ok(out)
}

/// Saves a template for a job title (or the company's default). Empty items
/// remove it, so the next one up applies again. Items already made stay.
pub fn save_template(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    title: Option<i64>,
    kind: Kind,
    items: &[TemplateItem],
) -> CoreResult<()> {
    signed_in(ctx)?;
    company_of(conn, company)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company)?;
    if let Some(t) = title {
        let ok: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM job_title WHERE id = ?1)",
            [t],
            |r| r.get(0),
        )?;
        if !ok {
            return Err(CoreError::NotFound("no such job title".into()));
        }
    }
    let items = clean(items, kind)?;
    let key = title.unwrap_or(0);
    let old: Option<i64> = conn
        .query_row(
            "SELECT id FROM hr_template WHERE company_id = ?1 AND job_title_id = ?2 AND kind = ?3",
            rusqlite::params![company, key, kind.key()],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = old {
        conn.execute("DELETE FROM hr_template_item WHERE template_id = ?1", [id])?;
        conn.execute("DELETE FROM hr_template WHERE id = ?1", [id])?;
    }
    if !items.is_empty() {
        conn.execute(
            "INSERT INTO hr_template (company_id, job_title_id, kind, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![company, key, kind.key(), ctx.actor, ctx.now_ns as i64],
        )?;
        let id = conn.last_insert_rowid();
        for (n, i) in items.iter().enumerate() {
            conn.execute(
                "INSERT INTO hr_template_item
                     (template_id, position, item, owner_role, due_offset_days, needs_review, tag)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                rusqlite::params![
                    id,
                    n as i64,
                    i.item,
                    i.owner_role,
                    i.due_offset_days,
                    i.needs_review as i64,
                    i.tag
                ],
            )?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hr_template.save")
            .node(company)
            .record(&format!("hr_template:{company}:{key}:{}", kind.key()))
            .after(format!("{} items", items.len()).as_bytes()),
    )?;
    Ok(())
}

/// Makes a person's checklist from the template that applies, unless one is
/// already running (a rehire, a moved date).
pub(crate) fn open(
    conn: &Connection,
    person: i64,
    kind: Kind,
    company: i64,
    title: Option<i64>,
) -> CoreResult<()> {
    let running: i64 = conn.query_row(
        "SELECT COUNT(*) FROM hr_task WHERE person_id = ?1 AND kind = ?2
           AND done_at_ns IS NULL AND skip_reason IS NULL",
        (person, kind.key()),
        |r| r.get(0),
    )?;
    if running > 0 {
        return Ok(());
    }
    let t = resolve(conn, company, title, kind)?;
    for (n, i) in t.items.iter().enumerate() {
        conn.execute(
            "INSERT INTO hr_task (person_id, kind, item, by_new_hire, position, owner_role,
                 due_offset_days, needs_review, tag)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            rusqlite::params![
                person,
                kind.key(),
                i.item,
                (i.owner_role == "new_hire") as i64,
                n as i64,
                i.owner_role,
                i.due_offset_days,
                i.needs_review as i64,
                i.tag
            ],
        )?;
    }
    Ok(())
}

/// What a checklist item is anchored to: the start date (onboarding) or last
/// day (offboarding), the place, its time zone and the hire (onboarding).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub date: String,
    pub place: i64,
    pub tz: String,
    pub hire_id: Option<i64>,
}

pub fn anchor(conn: &Connection, person: i64, kind: Kind) -> CoreResult<Option<Anchor>> {
    let row: Option<(String, i64, Option<i64>)> = match kind {
        Kind::Onboarding => conn
            .query_row(
                "SELECT start_date, COALESCE(location_id, company_id), id FROM hire_request
                 WHERE person_id = ?1 AND status = 'approved' ORDER BY id DESC LIMIT 1",
                [person],
                |r| Ok((r.get(0)?, r.get(1)?, Some(r.get(2)?))),
            )
            .optional()?,
        Kind::Offboarding => conn
            .query_row(
                "SELECT o.last_day,
                        (SELECT COALESCE(j.location_id, j.company_id) FROM job j
                         WHERE j.person_id = o.person_id
                         ORDER BY (j.end_date = o.last_day) DESC, j.end_date DESC, j.id DESC LIMIT 1),
                        NULL
                 FROM offboarding o WHERE o.person_id = ?1 ORDER BY o.id DESC LIMIT 1",
                [person],
                |r| Ok((r.get(0)?, r.get(1)?, None)),
            )
            .optional()?,
    };
    let Some((date, place, hire_id)) = row else {
        return Ok(None);
    };
    let tz = org::get(conn, place)?.time_zone;
    Ok(Some(Anchor {
        date,
        place,
        tz,
        hire_id,
    }))
}

/// The local date an item is due, from its anchor.
pub fn due_date(anchor: &str, offset: Option<i64>) -> Option<String> {
    localtime::add_days(anchor, offset?)
}

/// The sign-ins an item waits on: the new hire's, or everyone holding the role
/// at the place or above it. Nobody holding it: the owners.
pub fn holders(
    conn: &Connection,
    person: i64,
    role: Option<&str>,
    place: i64,
    now_ns: u64,
) -> CoreResult<Vec<String>> {
    let role = role.unwrap_or("location_manager");
    if role == "new_hire" {
        return access_principals(conn, person);
    }
    let mut out: Vec<String> = Vec::new();
    if let Some(r) = Role::from_key(role) {
        let up = access::ancestors(conn, place)?;
        let mut stmt = conn.prepare_cached(
            "SELECT DISTINCT principal FROM access_grant
             WHERE role = ?1 AND node_id = ?2 AND revoked_at_ns IS NULL
               AND valid_from_ns <= ?3 AND (valid_to_ns IS NULL OR valid_to_ns > ?3)
             ORDER BY principal",
        )?;
        for n in up {
            for p in stmt.query_map(rusqlite::params![r.key(), n, now_ns as i64], |r| {
                r.get::<_, String>(0)
            })? {
                let p = p?;
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    if out.is_empty() {
        out = owners(conn, now_ns)?;
    }
    // The person never owns an item about themselves beyond their own.
    let me = access_principals(conn, person)?;
    out.retain(|p| !me.contains(p));
    Ok(out)
}

/// One item as the hourly run and the actions see it.
struct Item {
    person: i64,
    kind: Kind,
    item: String,
    owner_role: Option<String>,
    due_offset_days: Option<i64>,
    submitted_by: Option<String>,
    done: bool,
    skipped: bool,
}

fn load(conn: &Connection, id: i64) -> CoreResult<Item> {
    conn.query_row(
        "SELECT person_id, kind, item, owner_role, due_offset_days,
                submitted_by, done_at_ns IS NOT NULL, skip_reason IS NOT NULL
         FROM hr_task WHERE id = ?1",
        [id],
        |r| {
            Ok(Item {
                person: r.get(0)?,
                kind: Kind::from_key(&r.get::<_, String>(1)?),
                item: r.get(2)?,
                owner_role: r.get(3)?,
                due_offset_days: r.get(4)?,
                submitted_by: r.get(5)?,
                done: r.get(6)?,
                skipped: r.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound("no such checklist item".into()))
}

/// The places of every job the person has had (an item outlives a job).
fn places_of(conn: &Connection, person: i64) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT DISTINCT COALESCE(location_id, company_id) FROM job WHERE person_id = ?1",
        )?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// The caller may manage the person's checklists (people.staffing at one of
/// their places).
fn staffing(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<()> {
    let ok = places_of(conn, person)?
        .iter()
        .any(|p| access::authorize(conn, ctx, cap::PEOPLE_STAFFING, *p).is_ok());
    if !ok {
        return Err(CoreError::Denied(
            "this checklist isn't yours to change".into(),
        ));
    }
    Ok(())
}

fn person_name(conn: &Connection, person: i64) -> CoreResult<String> {
    Ok(conn.query_row(
        "SELECT display_name FROM person WHERE id = ?1",
        [person],
        |r| r.get(0),
    )?)
}

fn record_of(id: i64) -> String {
    format!("hr_task:{id}")
}

/// Ticking a needs-review item: it waits on HR until they approve it.
pub(crate) fn submit(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let t = load(conn, id)?;
    conn.execute(
        "UPDATE hr_task SET submitted_by = ?2, submitted_at_ns = ?3 WHERE id = ?1",
        rusqlite::params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    let Some(a) = anchor(conn, t.person, t.kind)? else {
        return Ok(());
    };
    let name = person_name(conn, t.person)?;
    for who in holders(conn, t.person, Some("hr_manager"), a.place, ctx.now_ns)? {
        if who == ctx.actor {
            continue;
        }
        tasks::assign(
            conn,
            ctx,
            &who,
            &format!("Review {} for {name}", t.item),
            &record_of(id),
            Some(a.place),
            None,
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hr_task.submit").record(&record_of(id)),
    )?;
    Ok(())
}

/// Clears an item back to open: not done, not waiting for review, not skipped.
pub(crate) fn reopen(conn: &Connection, id: i64) -> CoreResult<()> {
    conn.execute(
        "UPDATE hr_task SET done_by = NULL, done_at_ns = NULL, submitted_by = NULL,
             submitted_at_ns = NULL, skip_reason = NULL WHERE id = ?1",
        [id],
    )?;
    Ok(())
}

/// The item is settled: its reminders leave everyone's Tasks.
pub(crate) fn settled(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    tasks::finish_record(conn, ctx, &record_of(id))?;
    Ok(())
}

/// Approves an item waiting for review (it counts as done), or sends it back
/// to its owner. HR or a manager at the person's place, not whoever ticked it.
pub fn review(conn: &Connection, ctx: &Ctx, id: i64, approve: bool) -> CoreResult<()> {
    signed_in(ctx)?;
    let t = load(conn, id)?;
    staffing(conn, ctx, t.person)?;
    let Some(by) = &t.submitted_by else {
        return Err(invalid("this item isn't waiting for a review"));
    };
    if t.done || t.skipped {
        return Err(invalid("this item is already settled"));
    }
    if by == &ctx.actor || access_principals(conn, t.person)?.contains(&ctx.actor) {
        return Err(CoreError::Denied(
            "someone else reviews what you ticked".into(),
        ));
    }
    if approve {
        conn.execute(
            "UPDATE hr_task SET done_by = ?2, done_at_ns = ?3 WHERE id = ?1",
            rusqlite::params![id, ctx.actor, ctx.now_ns as i64],
        )?;
    } else {
        conn.execute(
            "UPDATE hr_task SET submitted_by = NULL, submitted_at_ns = NULL WHERE id = ?1",
            [id],
        )?;
    }
    settled(conn, ctx, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hr_task.review")
            .record(&record_of(id))
            .after(if approve { b"approved" } else { b"sent_back" }),
    )?;
    Ok(())
}

/// Skips an item that isn't needed for this person, with a reason.
pub fn skip(conn: &Connection, ctx: &Ctx, id: i64, reason: &str) -> CoreResult<()> {
    signed_in(ctx)?;
    let t = load(conn, id)?;
    staffing(conn, ctx, t.person)?;
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 300 || reason.contains(['\r', '\n']) {
        return Err(invalid("say why, in one line of up to 300 characters"));
    }
    if t.done {
        return Err(invalid("this item is already done"));
    }
    conn.execute(
        "UPDATE hr_task SET skip_reason = ?2, done_by = ?3, submitted_by = NULL,
             submitted_at_ns = NULL WHERE id = ?1",
        rusqlite::params![id, reason, ctx.actor],
    )?;
    settled(conn, ctx, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hr_task.skip")
            .record(&record_of(id))
            .after(reason.as_bytes()),
    )?;
    Ok(())
}

/// Hourly: every open item past its due date gets a reminder in its owners'
/// Tasks, once. Returns how many reminders were added.
pub fn raise_late(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT t.id FROM hr_task t
             WHERE t.done_at_ns IS NULL AND t.skip_reason IS NULL AND t.submitted_by IS NULL
               AND t.due_offset_days IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM task k WHERE k.record = 'hr_task:' || t.id)
             ORDER BY t.id LIMIT ?1",
        )?
        .query_map([SCAN], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let ctx = Ctx::system(now_ns);
    let mut added = 0;
    for id in ids {
        let t = load(conn, id)?;
        let Some(a) = anchor(conn, t.person, t.kind)? else {
            continue;
        };
        let Some(due) = due_date(&a.date, t.due_offset_days) else {
            continue;
        };
        let today = localtime::local_date(now_ns, &a.tz);
        if due.as_str() >= today.as_str() {
            continue;
        }
        let name = person_name(conn, t.person)?;
        let title = if t.owner_role.as_deref() == Some("new_hire") {
            format!("{} (your onboarding)", t.item)
        } else {
            format!("{} for {name}", t.item)
        };
        for who in holders(conn, t.person, t.owner_role.as_deref(), a.place, now_ns)? {
            if tasks::assign(
                conn,
                &ctx,
                &who,
                &title,
                &record_of(id),
                Some(a.place),
                Some(&due),
            )?
            .is_some()
            {
                added += 1;
            }
        }
    }
    Ok(added)
}

/// Removes a leaver's shifts after their last day and asks each place's
/// manager to cover them. Returns how many were removed.
pub(crate) fn remove_shifts_after(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    last_day: &str,
) -> CoreResult<u32> {
    let rows: Vec<(i64, i64, String)> = conn
        .prepare_cached(
            "SELECT id, place_id, day FROM shift WHERE person_id = ?1 AND day > ?2 ORDER BY start_ns",
        )?
        .query_map((person, last_day), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut by_place: Vec<(i64, u32, String)> = Vec::new();
    for (id, place, day) in &rows {
        conn.execute("DELETE FROM shift WHERE id = ?1", [id])?;
        tasks::finish_record(conn, ctx, &format!("shift:{id}"))?;
        match by_place.iter_mut().find(|(p, _, _)| p == place) {
            Some(e) => e.1 += 1,
            None => by_place.push((*place, 1, day.clone())),
        }
    }
    let name = person_name(conn, person)?;
    for (place, n, first) in &by_place {
        let title = if *n == 1 {
            format!("Cover 1 shift after {name}'s last day")
        } else {
            format!("Cover {n} shifts after {name}'s last day")
        };
        for who in holders(conn, person, Some("location_manager"), *place, ctx.now_ns)? {
            tasks::assign(
                conn,
                ctx,
                &who,
                &title,
                &format!("schedule:{place}"),
                Some(*place),
                Some(first),
            )?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("shift.remove_after_last_day")
            .node(by_place[0].0)
            .record(&format!("person:{person}"))
            .after(format!("{} shifts", rows.len()).as_bytes()),
    )?;
    Ok(rows.len() as u32)
}

/// Ends a person's grants at `ends`: those the caller could have given, or all
/// for the owner. Owner and admin access only the owner ends. Grants the caller
/// can't end go to the owner as a task, with an email. Returns how many were
/// left for the owner.
pub(crate) fn end_grants(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    ends: u64,
    why: &str,
) -> CoreResult<usize> {
    let who = access_principals(conn, person)?;
    let mut grants: Vec<(i64, String, i64)> = Vec::new();
    for p in &who {
        let mut stmt = conn.prepare_cached(
            "SELECT id, role, node_id FROM access_grant
             WHERE principal = ?1 AND revoked_at_ns IS NULL AND (valid_to_ns IS NULL OR valid_to_ns > ?2)",
        )?;
        let rows = stmt.query_map((p, ends as i64), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        for g in rows {
            grants.push(g?);
        }
    }
    let owner = crate::ops::has_owner_powers(conn, ctx)?;
    for (_, role, _) in &grants {
        let high = matches!(Role::from_key(role), Some(Role::Owner | Role::Admin));
        if high && !owner {
            return Err(CoreError::Denied(
                "only the owner ends an owner's or admin's access".into(),
            ));
        }
    }
    let mut left = Vec::new();
    for (id, role, node) in &grants {
        let role = Role::from_key(role);
        // End only what the caller could have given; the rest goes to the owner
        // (#197), so a location manager can't remove someone's company-wide role.
        let may =
            owner || role.is_some_and(|r| access::check_delegation(conn, ctx, r, *node).is_ok());
        if may {
            conn.execute(
                "UPDATE access_grant SET valid_to_ns = ?2 WHERE id = ?1",
                (id, ends as i64),
            )?;
        } else {
            left.push(*id);
        }
    }
    if !left.is_empty() {
        crate::email::notify_owner(
            conn,
            ctx,
            "A leaver still has access",
            &format!(
                "{} {why} for person {person}, but {} of their grants are outside what \
                 they can end. Review them in Admin, Access.",
                ctx.actor,
                left.len()
            ),
        )?;
        for o in owners(conn, ctx.now_ns)? {
            tasks::assign(
                conn,
                ctx,
                &o,
                "End a leaver's remaining access",
                &format!("person:{person}"),
                None,
                None,
            )?;
        }
    }
    Ok(left.len())
}

/// Ends a leaver's access now instead of at midnight after their last day:
/// HR or the owner, with a reason. The owner is told when someone else does it.
/// Returns how many grants were left for the owner.
pub fn end_access_now(conn: &Connection, ctx: &Ctx, person: i64, reason: &str) -> CoreResult<u32> {
    signed_in(ctx)?;
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 300 || reason.contains(['\r', '\n']) {
        return Err(invalid("say why, in one line of up to 300 characters"));
    }
    let Some(a) = anchor(conn, person, Kind::Offboarding)? else {
        return Err(invalid("record a last day first"));
    };
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, a.place)?;
    if access_principals(conn, person)?.contains(&ctx.actor) {
        return Err(CoreError::Denied(
            "someone else ends your own access".into(),
        ));
    }
    let left = end_grants(conn, ctx, person, ctx.now_ns, "ended access now")?;
    conn.execute(
        "UPDATE offboarding SET access_ends_ns = MIN(access_ends_ns, ?2), ended_now_by = ?3,
             ended_now_reason = ?4
         WHERE id = (SELECT MAX(id) FROM offboarding WHERE person_id = ?1)",
        rusqlite::params![person, ctx.now_ns as i64, ctx.actor, reason],
    )?;
    if !is_owner(conn, ctx)? {
        let name = person_name(conn, person)?;
        crate::email::notify_owner(
            conn,
            ctx,
            "Access ended early",
            &format!(
                "{} ended {name}'s access now, before midnight after their last day. \
                 Reason: {reason}",
                crate::handover::name_of(conn, &ctx.actor)?
            ),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.end_access_now")
            .node(a.place)
            .record(&format!("person:{person}"))
            .after(reason.as_bytes()),
    )?;
    Ok(left as u32)
}

/// The final pay rule to show for a leaver: `tx_resigned` (by the next regular
/// payday), `tx_let_go` (within 6 days), `tx_unsure` (Texas, how they left not
/// recorded) or `check_state` (no rule in the app yet for that state).
pub fn final_pay_rule(state: Option<&str>, leave_type: Option<&str>) -> &'static str {
    match (state, leave_type) {
        (Some("TX"), Some("resigned")) => "tx_resigned",
        (Some("TX"), Some("let_go")) => "tx_let_go",
        (Some("TX"), _) => "tx_unsure",
        _ => "check_state",
    }
}

/// Local midnight after a due date: the moment an item turns late.
pub fn late_at_ns(due: &str, tz: &str) -> CoreResult<Option<u64>> {
    match localtime::add_days(due, 1) {
        Some(next) => Ok(Some(local_midnight_ns(&next, tz)?)),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests;
