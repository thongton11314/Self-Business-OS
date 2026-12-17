//! Hiring, onboarding and offboarding (#77; design doc "Onboarding" and
//! "Offboarding", mockup board 11).
//!
//! A manager (or HR) opens a hire request. HR approves it when the pay is within
//! the job title's range, the owner otherwise. Approval adds the person to the
//! directory (or a new job, for a rehire), issues an invite whose access starts at
//! local midnight on the start date, and opens an onboarding checklist. Signing
//! in early shows only onboarding: the grant isn't in force yet.
//!
//! A last day ends every grant of the person at local midnight after it, so the
//! next call after that is denied with no timer involved, revokes their open
//! invites, ends their current jobs and opens an offboarding checklist. Nothing
//! is deleted: the directory record and history stay, read-only.
//!
//! The pay asked for is only compared with the title's range; it isn't stored.

use crate::access::{self, cap, Role};
use crate::catalogs::PayType;
use crate::invitations::{self, InviteInput};
use crate::people::{self, JobInput, PersonInput};
use crate::{audit, localtime, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Roles a hire can start with. Owner, Admin and CPA access are given on
/// purpose, by the owner, never through a hire.
pub const HIRE_ROLES: &[Role] = &[
    Role::Staff,
    Role::LocationManager,
    Role::HrManager,
    Role::Accountant,
    Role::FinanceController,
];

pub const ONBOARDING: &[(&str, bool)] = &[
    ("Personal and tax details", true),
    ("Documents uploaded", true),
    ("Policies signed", true),
    ("Equipment ready", false),
    ("Training planned", false),
    ("Cash drawer custody", false),
    ("Uniform", false),
];

pub const OFFBOARDING: &[(&str, bool)] = &[
    ("Keys and company cards handed over", false),
    ("Equipment returned", false),
    ("Final pay sent to payroll", false),
    ("Exit notes", false),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Submitted,
    Approved,
    Rejected,
    Cancelled,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Submitted => "submitted",
            Status::Approved => "approved",
            Status::Rejected => "rejected",
            Status::Cancelled => "cancelled",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "approved" => Status::Approved,
            "rejected" => Status::Rejected,
            "cancelled" => Status::Cancelled,
            _ => Status::Submitted,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireInput {
    pub company_id: i64,
    pub location_id: Option<i64>,
    /// A rehire: the person already in the directory.
    pub person_id: Option<i64>,
    pub display_name: String,
    /// Where the invite goes; none shows a QR code to the approver.
    pub email: Option<String>,
    pub job_title_id: Option<i64>,
    pub role: Role,
    pub pay_type: PayType,
    /// Per hour (hourly) or per year (salary), in cents. Checked, not stored.
    pub pay_cents: i64,
    /// YYYY-MM-DD.
    pub start_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireRequest {
    pub id: i64,
    pub company_id: i64,
    pub location_id: Option<i64>,
    pub person_id: Option<i64>,
    pub display_name: String,
    pub email: Option<String>,
    pub job_title_id: Option<i64>,
    pub role: Role,
    pub pay_type: PayType,
    pub needs_owner: bool,
    pub start_date: String,
    pub status: Status,
    pub requested_by: String,
    pub requested_at_ns: u64,
    pub decided_by: Option<String>,
    pub note: Option<String>,
    pub invite_id: Option<i64>,
}

/// What approval returns: the invite's code and link are shown this once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    pub person_id: i64,
    pub invite: invitations::Issued,
    /// UTC time access starts.
    pub starts_at_ns: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: i64,
    pub person_id: i64,
    pub kind: String,
    pub item: String,
    pub by_new_hire: bool,
    pub done_by: Option<String>,
    pub done_at_ns: Option<u64>,
    /// Who it waits on: `new_hire`, `location_manager`, `hr_manager`, `owner`
    /// (#591). None on items made before templates: the manager.
    pub owner_role: Option<String>,
    /// Local date it is due, from the start date or last day.
    pub due_date: Option<String>,
    pub needs_review: bool,
    /// Ticked and waiting for review.
    pub submitted: bool,
    pub skip_reason: Option<String>,
    pub tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offboarding {
    pub person_id: i64,
    pub last_day: String,
    pub reason: String,
    pub access_ends_ns: u64,
}

/// What a new hire sees before and after their start date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MyOnboarding {
    pub person_id: i64,
    pub display_name: String,
    pub place: String,
    pub start_date: String,
    pub starts_at_ns: u64,
    pub tasks: Vec<Task>,
    /// The company, for the page's header (#592, board 92).
    pub company: String,
    pub job_title: Option<String>,
    /// The manager on the job, or whoever asked for the hire.
    pub manager: Option<String>,
    /// When they first signed in with the invite.
    pub signed_in_at_ns: Option<u64>,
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

/// UTC nanoseconds at local midnight starting `date` in `tz`.
pub fn local_midnight_ns(date: &str, tz: &str) -> CoreResult<u64> {
    let day = localtime::day_number(date).ok_or_else(|| invalid("dates are YYYY-MM-DD"))?;
    let utc = day * 86_400;
    let first = utc - localtime::offset_secs(tz, utc);
    let secs = utc - localtime::offset_secs(tz, first);
    Ok((secs.max(0) as u64) * 1_000_000_000)
}

/// The place a job is at, and its time zone.
fn place_of(conn: &Connection, company: i64, location: Option<i64>) -> CoreResult<(i64, String)> {
    let c = org::get(conn, company)?;
    if c.kind != org::NodeKind::LegalEntity || c.archived {
        return Err(invalid("a hire is for an active company"));
    }
    match location {
        None => Ok((company, c.time_zone)),
        Some(l) => {
            let n = org::get(conn, l)?;
            if n.legal_entity_id != Some(company)
                || n.archived
                || n.kind == org::NodeKind::LegalEntity
            {
                return Err(invalid(
                    "the location isn't an active office or location of this company",
                ));
            }
            Ok((l, n.time_zone))
        }
    }
}

pub(crate) fn is_owner(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .iter()
        .any(|g| g.role == Role::Owner))
}

/// True when the pay is within the job title's range for its pay type.
pub(crate) fn within_range(
    conn: &Connection,
    title: Option<i64>,
    pay_type: PayType,
    cents: i64,
) -> CoreResult<bool> {
    let Some(t) = title else { return Ok(false) };
    let row: Option<(String, Option<i64>, Option<i64>, i64)> = conn
        .query_row(
            "SELECT pay_type, pay_min_cents, pay_max_cents, archived FROM job_title WHERE id = ?1",
            [t],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((ty, min, max, archived)) = row else {
        return Err(invalid("there is no such job title"));
    };
    if archived != 0 {
        return Err(invalid("that job title is archived"));
    }
    Ok(PayType::from_key(&ty) == pay_type
        && min.is_some_and(|m| cents >= m)
        && max.is_some_and(|m| cents <= m))
}

const COLUMNS: &str = "id, company_id, location_id, person_id, display_name, email, job_title_id, role,
     pay_type, needs_owner, start_date, status, requested_by, requested_at_ns, decided_by, note, invite_id
     FROM hire_request";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<HireRequest> {
    let role: String = r.get(7)?;
    let pay: String = r.get(8)?;
    let status: String = r.get(11)?;
    Ok(HireRequest {
        id: r.get(0)?,
        company_id: r.get(1)?,
        location_id: r.get(2)?,
        person_id: r.get(3)?,
        display_name: r.get(4)?,
        email: r.get(5)?,
        job_title_id: r.get(6)?,
        role: Role::from_key(&role).unwrap_or(Role::Staff),
        pay_type: PayType::from_key(&pay),
        needs_owner: r.get::<_, i64>(9)? != 0,
        start_date: r.get(10)?,
        status: Status::from_key(&status),
        requested_by: r.get(12)?,
        requested_at_ns: r.get::<_, i64>(13)? as u64,
        decided_by: r.get(14)?,
        note: r.get(15)?,
        invite_id: r.get(16)?,
    })
}

fn load(conn: &Connection, id: i64) -> CoreResult<HireRequest> {
    conn.query_row(&format!("SELECT {COLUMNS} WHERE id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound("no such hire request".into()))
}

/// Opens a hire request. Managers at their location, HR per company.
pub fn request_hire(conn: &Connection, ctx: &Ctx, h: &HireInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    let (place, tz) = place_of(conn, h.company_id, h.location_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_STAFFING, place)?;
    if !HIRE_ROLES.contains(&h.role) {
        return Err(invalid("a hire starts as staff, a manager, HR, an accountant or a controller; the owner gives other access"));
    }
    // A rehire takes the name and work email from the person's record, so the
    // invite can only reach that person (#192).
    let rehire = h
        .person_id
        .map(|p| people::get_person(conn, ctx, p))
        .transpose()?;
    let name = match &rehire {
        Some(r) => r.display_name.clone(),
        None => h.display_name.trim().to_string(),
    };
    if name.is_empty() || name.chars().count() > 80 {
        return Err(invalid("the name is 1 to 80 characters"));
    }
    let email = match &rehire {
        Some(r) => r.work_email.clone(),
        None => match h.email.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
            Some(e) => Some(crate::email::valid_address(e)?),
            None => None,
        },
    };
    if !(1..=100_000_000).contains(&h.pay_cents) {
        return Err(invalid("enter the pay"));
    }
    let today = localtime::local_date(ctx.now_ns, &tz);
    if localtime::day_number(&h.start_date).is_none() || h.start_date < today {
        return Err(invalid("the start date is today or later"));
    }
    let needs_owner = !within_range(conn, h.job_title_id, h.pay_type, h.pay_cents)?;
    conn.execute(
        "INSERT INTO hire_request (company_id, location_id, person_id, display_name, email, job_title_id,
             role, pay_type, needs_owner, start_date, status, requested_by, requested_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'submitted', ?11, ?12)",
        rusqlite::params![
            h.company_id,
            h.location_id,
            h.person_id,
            name,
            email,
            h.job_title_id,
            h.role.key(),
            h.pay_type.key(),
            needs_owner as i64,
            h.start_date,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hire.request")
            .node(place)
            .record(&format!("hire_request:{id}")),
    )?;
    Ok(id)
}

/// Hire requests the caller can see (people.read at the place), newest first.
pub fn list(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<Vec<HireRequest>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} WHERE company_id = ?1 ORDER BY id DESC LIMIT 200"
    ))?;
    let all = stmt
        .query_map([company], row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(all
        .into_iter()
        .filter(|h| {
            access::authorize(
                conn,
                ctx,
                cap::PEOPLE_READ,
                h.location_id.unwrap_or(h.company_id),
            )
            .is_ok()
        })
        .collect())
}

fn decide_rights(conn: &Connection, ctx: &Ctx, h: &HireRequest) -> CoreResult<()> {
    signed_in(ctx)?;
    if h.status != Status::Submitted {
        return Err(invalid("this hire request was already decided"));
    }
    let place = h.location_id.unwrap_or(h.company_id);
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, place)?;
    let owner = is_owner(conn, ctx)?;
    if h.needs_owner && !owner {
        return Err(CoreError::Denied(
            "the pay is outside the job title's range, so the owner approves this hire".into(),
        ));
    }
    if h.requested_by == ctx.actor && !owner {
        return Err(CoreError::Denied(
            "someone else approves your own hire request".into(),
        ));
    }
    Ok(())
}

/// Approves a hire: the directory record (or a new job), the invite with access
/// from the start date, and the onboarding checklist. `random` makes the code.
pub fn approve(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    app_origin: &str,
    random: [u8; invitations::CODE_BYTES],
) -> CoreResult<Approved> {
    let h = load(conn, id)?;
    decide_rights(conn, ctx, &h)?;
    let (place, tz) = place_of(conn, h.company_id, h.location_id)?;
    let starts_at_ns = local_midnight_ns(&h.start_date, &tz)?;
    let job = JobInput {
        id: None,
        person_id: h.person_id.unwrap_or(0),
        company_id: h.company_id,
        location_id: h.location_id,
        job_title_id: h.job_title_id,
        manager_id: None,
        start_date: h.start_date.clone(),
        end_date: None,
        pay_type: h.pay_type,
        remote: None,
    };
    let (person_id, job_id) = match h.person_id {
        Some(p) => (p, people::save_job(conn, ctx, &job)?),
        None => {
            let p = people::save_person(
                conn,
                ctx,
                &PersonInput {
                    id: None,
                    display_name: h.display_name.clone(),
                    work_email: h.email.clone(),
                    work_phone: None,
                    principal: None,
                    personal: None,
                },
                Some(&job),
            )?;
            let j: i64 = conn.query_row(
                "SELECT id FROM job WHERE person_id = ?1 ORDER BY id DESC LIMIT 1",
                [p],
                |r| r.get(0),
            )?;
            (p, j)
        }
    };
    // The invite comes from whoever may give the role there: the requester (a
    // manager at their location) or the approver. HR alone can't give access.
    let input = InviteInput {
        email: h.email.clone(),
        role: h.role,
        node_id: place,
        mode: access::Mode::Operate,
        grant_valid_to_ns: None,
        needs_approval: false,
        app_origin: app_origin.into(),
        language: Default::default(),
    };
    let requester = Ctx {
        actor: h.requested_by.clone(),
        now_ns: ctx.now_ns,
    };
    let giver = if access::check_delegation(conn, ctx, h.role, place).is_ok() {
        ctx
    } else if access::check_delegation(conn, &requester, h.role, place).is_ok() {
        &requester
    } else {
        return Err(CoreError::Denied(
            "neither you nor the requester can give this role here; ask the owner to approve"
                .into(),
        ));
    };
    let invite = invitations::create(conn, giver, &input, random)?;
    conn.execute(
        "UPDATE staff_invite SET grant_valid_from_ns = ?2, person_id = ?3 WHERE id = ?1",
        (invite.id, starts_at_ns as i64, person_id),
    )?;
    conn.execute(
        "UPDATE hire_request SET status = 'approved', decided_by = ?2, decided_at_ns = ?3,
             person_id = ?4, invite_id = ?5, job_id = ?6 WHERE id = ?1",
        rusqlite::params![
            id,
            ctx.actor,
            ctx.now_ns as i64,
            person_id,
            invite.id,
            job_id
        ],
    )?;
    crate::hr_checklist::open(
        conn,
        person_id,
        crate::hr_checklist::Kind::Onboarding,
        h.company_id,
        h.job_title_id,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hire.approve")
            .node(place)
            .record(&format!("hire_request:{id}"))
            .after(format!("person:{person_id} invite:{}", invite.id).as_bytes()),
    )?;
    Ok(Approved {
        person_id,
        invite,
        starts_at_ns,
    })
}

/// Turns a hire request down, with a note for the requester.
pub fn reject(conn: &Connection, ctx: &Ctx, id: i64, note: &str) -> CoreResult<()> {
    let h = load(conn, id)?;
    decide_rights(conn, ctx, &h)?;
    let note = note.trim();
    if note.is_empty() || note.chars().count() > 300 {
        return Err(invalid("say why, in up to 300 characters"));
    }
    conn.execute(
        "UPDATE hire_request SET status = 'rejected', decided_by = ?2, decided_at_ns = ?3, note = ?4 WHERE id = ?1",
        rusqlite::params![id, ctx.actor, ctx.now_ns as i64, note],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hire.reject")
            .node(h.location_id.unwrap_or(h.company_id))
            .record(&format!("hire_request:{id}")),
    )?;
    Ok(())
}

/// Moves an approved hire's start date (before it arrives): the job, the
/// invite and, once accepted, the grant all start on the new day.
pub fn move_start(conn: &Connection, ctx: &Ctx, id: i64, date: &str) -> CoreResult<u64> {
    signed_in(ctx)?;
    let h = load(conn, id)?;
    let (place, tz) = place_of(conn, h.company_id, h.location_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, place)?;
    if h.status != Status::Approved {
        return Err(invalid("only an approved hire has a start date to move"));
    }
    let old = local_midnight_ns(&h.start_date, &tz)?;
    if ctx.now_ns >= old {
        return Err(invalid("this person has already started"));
    }
    if localtime::day_number(date).is_none()
        || date < localtime::local_date(ctx.now_ns, &tz).as_str()
    {
        return Err(invalid("the new start date is today or later"));
    }
    let new = local_midnight_ns(date, &tz)?;
    conn.execute(
        "UPDATE hire_request SET start_date = ?2 WHERE id = ?1",
        (id, date),
    )?;
    conn.execute(
        "UPDATE job SET start_date = ?2 WHERE id = (SELECT job_id FROM hire_request WHERE id = ?1)",
        (id, date),
    )?;
    conn.execute(
        "UPDATE staff_invite SET grant_valid_from_ns = ?2 WHERE id = ?1",
        (h.invite_id, new as i64),
    )?;
    conn.execute(
        "UPDATE access_grant SET valid_from_ns = ?2
         WHERE id = (SELECT grant_id FROM staff_invite WHERE id = ?1) AND valid_from_ns > ?3",
        rusqlite::params![h.invite_id, new as i64, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("hire.move_start")
            .node(place)
            .record(&format!("hire_request:{id}"))
            .after(date.as_bytes()),
    )?;
    Ok(new)
}

/// The places of a person's jobs that are current or haven't started.
fn person_places(conn: &Connection, person: i64) -> CoreResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare(
        "SELECT company_id, location_id FROM job WHERE person_id = ?1 AND end_date IS NULL",
    )?;
    let jobs = stmt
        .query_map([person], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    jobs.into_iter()
        .map(|(c, l)| place_of(conn, c, l))
        .collect()
}

fn principal_of(conn: &Connection, person: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [person],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound("no such person".into()))?
        .filter(|p| !p.is_empty()))
}

/// The sign-ins a person's access is keyed by: the linked one, and whoever
/// redeemed an invite for this person or to their work email (people who joined
/// by a plain invite are often not linked), so a leaver's or a moved person's
/// access really changes (#197, #524).
pub(crate) fn access_principals(conn: &Connection, person: i64) -> CoreResult<Vec<String>> {
    let mut who: Vec<String> = principal_of(conn, person)?.into_iter().collect();
    let redeemers: Vec<String> = conn
        .prepare(
            "SELECT DISTINCT redeemed_by FROM staff_invite
             WHERE status = 'redeemed' AND redeemed_by IS NOT NULL
               AND (person_id = ?1 OR (email IS NOT NULL AND lower(email) =
                   (SELECT lower(work_email) FROM person WHERE id = ?1)))",
        )?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for r in redeemers {
        if !who.contains(&r) {
            who.push(r);
        }
    }
    Ok(who)
}

pub(crate) fn owners(conn: &Connection, now_ns: u64) -> CoreResult<Vec<String>> {
    Ok(conn
        .prepare(
            "SELECT DISTINCT principal FROM access_grant
             WHERE role = 'owner' AND revoked_at_ns IS NULL AND valid_from_ns <= ?1
               AND (valid_to_ns IS NULL OR valid_to_ns > ?1)",
        )?
        .query_map([now_ns as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// Records a last day: every grant ends at local midnight after it, open
/// invites are cancelled, current jobs end, shifts after it are removed and the
/// offboarding checklist opens.
pub fn record_last_day(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    last_day: &str,
    reason: &str,
) -> CoreResult<u64> {
    record_last_day_as(conn, ctx, person, last_day, reason, None)
}

/// [`record_last_day`] with how they left (`resigned` or `let_go`), for the
/// final pay rule (#591).
pub fn record_last_day_as(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    last_day: &str,
    reason: &str,
    leave_type: Option<&str>,
) -> CoreResult<u64> {
    signed_in(ctx)?;
    let places = person_places(conn, person)?;
    if places.is_empty() {
        return Err(invalid("this person has no current job"));
    }
    for (p, _) in &places {
        access::authorize(conn, ctx, cap::PEOPLE_STAFFING, *p)?;
    }
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 300 {
        return Err(invalid("give the reason, in up to 300 characters"));
    }
    if leave_type.is_some_and(|t| !matches!(t, "resigned" | "let_go")) {
        return Err(invalid("they resigned or were let go"));
    }
    let next =
        localtime::add_days(last_day, 1).ok_or_else(|| invalid("the last day is YYYY-MM-DD"))?;
    let tz = &places[0].1;
    let ends = local_midnight_ns(&next, tz)?;
    let who = access_principals(conn, person)?;
    if who.contains(&ctx.actor) {
        return Err(CoreError::Denied(
            "someone else records your own last day".into(),
        ));
    }
    // The job that ends says which template applies.
    let (company, title): (i64, Option<i64>) = conn.query_row(
        "SELECT company_id, job_title_id FROM job WHERE person_id = ?1 AND end_date IS NULL
         ORDER BY start_date DESC, id DESC LIMIT 1",
        [person],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    crate::hr_checklist::end_grants(
        conn,
        ctx,
        person,
        ends,
        &format!("recorded a last day of {last_day}"),
    )?;
    conn.execute(
        "UPDATE staff_invite SET status = 'revoked', revoked_by = ?2, revoked_at_ns = ?3
         WHERE status IN ('open', 'awaiting_approval')
           AND (person_id = ?1 OR (person_id IS NULL AND email IS NOT NULL AND lower(email) =
               (SELECT lower(work_email) FROM person WHERE id = ?1)))",
        rusqlite::params![person, ctx.actor, ctx.now_ns as i64],
    )?;
    conn.execute(
        "UPDATE job SET end_date = ?2 WHERE person_id = ?1 AND end_date IS NULL",
        (person, last_day),
    )?;
    let removed = crate::hr_checklist::remove_shifts_after(conn, ctx, person, last_day)?;
    conn.execute(
        "INSERT INTO offboarding (person_id, last_day, reason, access_ends_ns, recorded_by,
             recorded_at_ns, leave_type, shifts_removed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        rusqlite::params![
            person,
            last_day,
            reason,
            ends as i64,
            ctx.actor,
            ctx.now_ns as i64,
            leave_type,
            removed
        ],
    )?;
    crate::hr_checklist::open(
        conn,
        person,
        crate::hr_checklist::Kind::Offboarding,
        company,
        title,
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.offboard")
            .node(places[0].0)
            .record(&format!("person:{person}"))
            .after(last_day.as_bytes()),
    )?;
    Ok(ends)
}

const TASK_COLUMNS: &str = "id, person_id, kind, item, by_new_hire, done_by, done_at_ns,
     owner_role, due_offset_days, needs_review, submitted_by IS NOT NULL, skip_reason, tag";

/// A row and its due offset; the due date is filled in by [`with_due`].
fn task_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Task, Option<i64>)> {
    Ok((
        Task {
            id: r.get(0)?,
            person_id: r.get(1)?,
            kind: r.get(2)?,
            item: r.get(3)?,
            by_new_hire: r.get::<_, i64>(4)? != 0,
            done_by: r.get(5)?,
            done_at_ns: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
            owner_role: r.get(7)?,
            due_date: None,
            needs_review: r.get::<_, i64>(9)? != 0,
            submitted: r.get(10)?,
            skip_reason: r.get(11)?,
            tag: r.get(12)?,
        },
        r.get(8)?,
    ))
}

fn with_due(conn: &Connection, rows: Vec<(Task, Option<i64>)>) -> CoreResult<Vec<Task>> {
    use crate::hr_checklist::{anchor, due_date, Kind};
    let mut anchors: Vec<(i64, String, Option<String>)> = Vec::new();
    let mut out = Vec::new();
    for (mut t, offset) in rows {
        let date = match anchors
            .iter()
            .find(|(p, k, _)| *p == t.person_id && *k == t.kind)
        {
            Some((_, _, d)) => d.clone(),
            None => {
                let d = anchor(conn, t.person_id, Kind::from_key(&t.kind))?.map(|a| a.date);
                anchors.push((t.person_id, t.kind.clone(), d.clone()));
                d
            }
        };
        t.due_date = date.and_then(|d| due_date(&d, offset));
        out.push(t);
    }
    Ok(out)
}

fn tasks_of(conn: &Connection, person: i64) -> CoreResult<Vec<Task>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {TASK_COLUMNS} FROM hr_task WHERE person_id = ?1 ORDER BY kind, position, id"
    ))?;
    let rows = stmt
        .query_map([person], task_row)?
        .collect::<Result<Vec<_>, _>>()?;
    with_due(conn, rows)
}

/// A person's checklists and last day, for HR and their managers.
pub fn checklists(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
) -> CoreResult<(Vec<Task>, Option<Offboarding>)> {
    // The reason for leaving can be personal: HR (who may read personal fields)
    // and whoever recorded it see it; other managers see the date only (#204).
    let hr = people::get_person(conn, ctx, person)?.personal.is_some();
    let off = conn
        .query_row(
            "SELECT person_id, last_day, reason, access_ends_ns, recorded_by FROM offboarding
             WHERE person_id = ?1 ORDER BY id DESC LIMIT 1",
            [person],
            |r| {
                let by: String = r.get(4)?;
                Ok(Offboarding {
                    person_id: r.get(0)?,
                    last_day: r.get(1)?,
                    reason: if hr || by == ctx.actor {
                        r.get(2)?
                    } else {
                        String::new()
                    },
                    access_ends_ns: r.get::<_, i64>(3)? as u64,
                })
            },
        )
        .optional()?;
    Ok((tasks_of(conn, person)?, off))
}

/// The directory record linked to the caller, if any.
fn my_person(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<(i64, String)>> {
    Ok(conn
        .query_row(
            "SELECT id, display_name FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Ticks or unticks a checklist item. HR and managers (people.staffing) tick any
/// item at the person's places; the new hire ticks their own items. Ticking an
/// item that needs a review sends it to HR; it counts as done once they approve
/// (#591). Unticking reopens it, skipped or not.
pub fn set_task(conn: &Connection, ctx: &Ctx, task: i64, done: bool) -> CoreResult<()> {
    signed_in(ctx)?;
    let (t, _) = conn
        .query_row(
            &format!("SELECT {TASK_COLUMNS} FROM hr_task WHERE id = ?1"),
            [task],
            task_row,
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound("no such checklist item".into()))?;
    let own = t.by_new_hire && my_person(conn, ctx)?.map(|(p, _)| p) == Some(t.person_id);
    if !own {
        let mut stmt =
            conn.prepare("SELECT company_id, location_id FROM job WHERE person_id = ?1")?;
        let places = stmt
            .query_map([t.person_id], |r| {
                Ok(r.get::<_, Option<i64>>(1)?.unwrap_or(r.get(0)?))
            })?
            .collect::<Result<Vec<i64>, _>>()?;
        if !places
            .iter()
            .any(|p| access::authorize(conn, ctx, cap::PEOPLE_STAFFING, *p).is_ok())
        {
            return Err(CoreError::Denied(
                "this checklist isn't yours to tick".into(),
            ));
        }
    }
    if !done {
        crate::hr_checklist::reopen(conn, task)?;
    } else if t.needs_review {
        if t.done_at_ns.is_some() || t.submitted {
            return Ok(());
        }
        // The owner's late reminders go; HR's review reminders come.
        crate::hr_checklist::reopen(conn, task)?;
        crate::hr_checklist::settled(conn, ctx, task)?;
        crate::hr_checklist::submit(conn, ctx, task)?;
        return Ok(());
    } else {
        conn.execute(
            "UPDATE hr_task SET done_by = ?2, done_at_ns = ?3, skip_reason = NULL,
                 submitted_by = NULL, submitted_at_ns = NULL WHERE id = ?1",
            rusqlite::params![task, ctx.actor, ctx.now_ns as i64],
        )?;
        crate::hr_checklist::settled(conn, ctx, task)?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if done {
            "hr_task.done"
        } else {
            "hr_task.undone"
        })
        .record(&format!("hr_task:{task}")),
    )?;
    Ok(())
}

/// For a new hire: their start, place and onboarding items. None for everyone
/// else, so the app shows onboarding only to someone who is starting.
pub fn my_onboarding(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<MyOnboarding>> {
    signed_in(ctx)?;
    let Some((person, name)) = my_person(conn, ctx)? else {
        return Ok(None);
    };
    type Hire = (
        String,
        i64,
        i64,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        String,
    );
    let hire: Option<Hire> = conn
        .query_row(
            "SELECT start_date, COALESCE(location_id, company_id), company_id, job_title_id,
                    job_id, invite_id, requested_by
             FROM hire_request
             WHERE person_id = ?1 AND status = 'approved' ORDER BY id DESC LIMIT 1",
            [person],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()?;
    let Some((start_date, place, company, title, job, invite, requested_by)) = hire else {
        return Ok(None);
    };
    let node = org::get(conn, place)?;
    // Board 92 (#592): the page stays until the start date's local midnight,
    // even once the hire's own items are done; then the full app opens.
    let starts_at_ns = local_midnight_ns(&start_date, &node.time_zone)?;
    if ctx.now_ns >= starts_at_ns {
        return Ok(None);
    }
    let tasks: Vec<Task> = tasks_of(conn, person)?
        .into_iter()
        .filter(|t| t.kind == "onboarding")
        .collect();
    let job_title: Option<String> = match title {
        Some(t) => conn
            .query_row("SELECT name FROM job_title WHERE id = ?1", [t], |r| {
                r.get(0)
            })
            .optional()?,
        None => None,
    };
    let manager: Option<String> = match job {
        Some(j) => conn
            .query_row(
                "SELECT m.display_name FROM job j JOIN person m ON m.id = j.manager_id WHERE j.id = ?1",
                [j],
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    };
    let manager = match manager {
        Some(m) => Some(m),
        None => Some(crate::handover::name_of(conn, &requested_by)?),
    };
    let signed_in_at_ns: Option<u64> = match invite {
        Some(i) => conn
            .query_row(
                "SELECT COALESCE(joined_at_ns, redeemed_at_ns) FROM staff_invite WHERE id = ?1",
                [i],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten()
            .map(|v| v as u64),
        None => None,
    };
    Ok(Some(MyOnboarding {
        person_id: person,
        display_name: name,
        place: node.name,
        starts_at_ns,
        start_date,
        tasks,
        company: org::get(conn, company)?.name,
        job_title,
        manager,
        signed_in_at_ns,
    }))
}

/// True while the caller holds a grant that hasn't ended, started or not: a new
/// hire before their start date (the ingress filter lets onboarding through).
pub fn has_current_or_future_grant(
    conn: &Connection,
    principal: &str,
    now_ns: u64,
) -> CoreResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM access_grant WHERE principal = ?1 AND revoked_at_ns IS NULL
             AND (valid_to_ns IS NULL OR valid_to_ns > ?2))",
        rusqlite::params![principal, now_ns as i64],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests;
