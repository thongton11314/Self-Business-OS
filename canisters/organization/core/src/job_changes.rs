//! Pay and job changes with a date they take effect (#589, decision 0075,
//! board 96).
//!
//! A manager, HR or the owner (`people.staffing` at the job's place) asks for a
//! change on a person's job: a new pay rate, job title, pay type, or a
//! promotion (a title, with or without new pay), with the date it takes
//! effect and a reason. Approval follows hiring: HR (`people.manage`) approves
//! pay inside the title's range and changes without pay; the owner approves
//! pay outside the range (or a title with no range) and anything back-dated.
//! Nobody but the owner approves their own request.
//!
//! Pay is sealed with the company's HR key, as everywhere else (0034). The
//! request carries the new pay in the clear only to place it inside or
//! outside the range; it is never stored or logged, and a manager sees the
//! band, never the figures. The sealed copy goes with the request. On approval
//! HR's or the owner's browser seals the person's full record with the new
//! pay; the hourly run writes it, the new title and the new pay type at local
//! midnight on the date. A back-dated change applies at once and gives
//! payroll a task for the difference. A last day before the date drops it.
//!
//! The person's History lists their hire, moves, applied changes, reviews and
//! last day in date order; figures appear only in HR's browser, from sealed
//! copies.

use crate::access::{self, cap, Role};
use crate::catalogs::PayType;
use crate::hiring::{access_principals, is_owner, owners, within_range};
use crate::{audit, localtime, org, sensitive, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

const MAX_REASON: usize = 300;
/// Changes looked at per hourly run.
const SCAN: i64 = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pay,
    Title,
    PayType,
    Promotion,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Pay => "pay",
            Kind::Title => "title",
            Kind::PayType => "pay_type",
            Kind::Promotion => "promotion",
        }
    }
    fn from_key(k: &str) -> Kind {
        match k {
            "title" => Kind::Title,
            "pay_type" => Kind::PayType,
            "promotion" => Kind::Promotion,
            _ => Kind::Pay,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Inside,
    Outside,
    /// Pay doesn't change.
    None,
}

impl Band {
    fn key(self) -> &'static str {
        match self {
            Band::Inside => "inside",
            Band::Outside => "outside",
            Band::None => "none",
        }
    }
    fn from_key(k: &str) -> Band {
        match k {
            "inside" => Band::Inside,
            "outside" => Band::Outside,
            _ => Band::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Waiting,
    Approved,
    Rejected,
    Cancelled,
    Applied,
    /// A last day came before the date.
    Dropped,
}

impl Status {
    fn from_key(k: &str) -> Status {
        match k {
            "approved" => Status::Approved,
            "rejected" => Status::Rejected,
            "cancelled" => Status::Cancelled,
            "applied" => Status::Applied,
            "dropped" => Status::Dropped,
            _ => Status::Waiting,
        }
    }
}

/// The new pay: in the clear only to place it in the range, and sealed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPay {
    /// Cents per hour, or per year for a salary. Never stored.
    pub cents: i64,
    pub hr_version: u32,
    /// `{pay_cents, pay_per}` sealed to the company's HR key.
    pub ciphertext: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeInput {
    pub job_id: i64,
    pub kind: Kind,
    pub effective_date: String,
    pub reason: String,
    pub new_title_id: Option<i64>,
    pub new_pay_type: Option<PayType>,
    pub new_pay: Option<NewPay>,
}

/// The person's full sealed record with the new pay, sealed by the approver's
/// browser; written on the date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplySealed {
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    pub self_ciphertext: Vec<u8>,
    /// `updated_at_ns` of the record it was built on (0 for none).
    pub base_ns: u64,
    /// `{from, to}` sealed to the HR key, for the history.
    pub history_ciphertext: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub job_id: i64,
    pub company_id: i64,
    pub place_id: i64,
    pub place: String,
    pub kind: Kind,
    pub effective_date: String,
    pub reason: String,
    pub title_now: Option<String>,
    pub new_title_id: Option<i64>,
    pub new_title: Option<String>,
    pub new_pay_type: Option<PayType>,
    pub has_pay: bool,
    pub band: Band,
    pub needs_owner: bool,
    pub backdated: bool,
    pub status: Status,
    pub requested_by: String,
    pub requested_at_ns: u64,
    pub decided_by: Option<String>,
    pub decided_at_ns: Option<u64>,
    pub note: Option<String>,
    pub applied_at_ns: Option<u64>,
    /// May the caller approve or reject it now?
    pub can_decide: bool,
    /// May the caller cancel it?
    pub can_cancel: bool,
    /// Sealed copies, for callers who may open pay (`people.personal.read`).
    pub pay_hr_version: Option<u32>,
    pub pay_ciphertext: Option<Vec<u8>>,
    pub history_ciphertext: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Hired,
    Started,
    Moved,
    PayChange,
    TitleChange,
    PayTypeChange,
    Promotion,
    Review,
    LastDay,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub date: String,
    pub kind: EventKind,
    /// A plain line without pay figures, such as "Moved Frisco to Plano".
    pub text: String,
    pub by: Option<String>,
    /// The change, for HR's browser to open its sealed figures.
    pub change_id: Option<i64>,
    pub history_ciphertext: Option<Vec<u8>>,
    pub hr_version: Option<u32>,
}

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::Invalid(m.into())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in first".into()));
    }
    Ok(())
}

fn can(conn: &Connection, ctx: &Ctx, c: access::Cap, place: i64) -> bool {
    access::authorize(conn, ctx, c, place).is_ok()
}

struct Job {
    person: i64,
    company: i64,
    place: i64,
    title: Option<i64>,
    pay_type: PayType,
    end: Option<String>,
}

fn job(conn: &Connection, id: i64) -> CoreResult<Job> {
    conn.query_row(
        "SELECT person_id, company_id, COALESCE(location_id, company_id), job_title_id, pay_type,
                end_date FROM job WHERE id = ?1",
        [id],
        |r| {
            Ok(Job {
                person: r.get(0)?,
                company: r.get(1)?,
                place: r.get(2)?,
                title: r.get(3)?,
                pay_type: PayType::from_key(&r.get::<_, String>(4)?),
                end: r.get(5)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("job {id}")))
}

fn today_at(conn: &Connection, place: i64, now_ns: u64) -> CoreResult<String> {
    Ok(localtime::local_date(
        now_ns,
        &org::get(conn, place)?.time_zone,
    ))
}

/// Inside or outside the range, for the form: the band only, never the range.
pub fn band(
    conn: &Connection,
    ctx: &Ctx,
    job_id: i64,
    new_title: Option<i64>,
    new_pay_type: Option<PayType>,
    cents: i64,
) -> CoreResult<Band> {
    signed_in(ctx)?;
    let j = job(conn, job_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_STAFFING, j.place)?;
    let inside = within_range(
        conn,
        new_title.or(j.title),
        new_pay_type.unwrap_or(j.pay_type),
        cents,
    )?;
    Ok(if inside { Band::Inside } else { Band::Outside })
}

/// Who approves: HR at the company, or the owners.
fn approvers(conn: &Connection, company: i64, owner: bool, now_ns: u64) -> CoreResult<Vec<String>> {
    if owner {
        return owners(conn, now_ns);
    }
    let all: Vec<String> = conn
        .prepare(
            "SELECT DISTINCT principal FROM access_grant WHERE revoked_at_ns IS NULL
               AND valid_from_ns <= ?1 AND (valid_to_ns IS NULL OR valid_to_ns > ?1)",
        )?
        .query_map([now_ns as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(all
        .into_iter()
        .filter(|p| {
            let c = Ctx {
                actor: p.clone(),
                now_ns,
            };
            access::active_grants(conn, p, now_ns)
                .map(|g| {
                    g.iter()
                        .any(|g| g.role == Role::HrManager || g.role == Role::Owner)
                })
                .unwrap_or(false)
                && can(conn, &c, cap::PEOPLE_MANAGE, company)
        })
        .collect())
}

fn title_name(conn: &Connection, id: Option<i64>) -> CoreResult<Option<String>> {
    let Some(id) = id else { return Ok(None) };
    Ok(conn
        .query_row("SELECT name FROM job_title WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?)
}

fn person_name(conn: &Connection, id: i64) -> CoreResult<String> {
    Ok(
        conn.query_row("SELECT display_name FROM person WHERE id = ?1", [id], |r| {
            r.get(0)
        })?,
    )
}

fn what(kind: Kind) -> &'static str {
    match kind {
        Kind::Pay => "pay change",
        Kind::Title => "job title change",
        Kind::PayType => "pay type change",
        Kind::Promotion => "promotion",
    }
}

/// Asks for a change. Returns the change's id.
pub fn request(conn: &Connection, ctx: &Ctx, input: &ChangeInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    let j = job(conn, input.job_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_STAFFING, j.place)?;
    let today = today_at(conn, j.place, ctx.now_ns)?;
    if j.end.as_deref().is_some_and(|e| e < today.as_str()) {
        return Err(invalid("this job has ended"));
    }
    if localtime::day_number(&input.effective_date).is_none() {
        return Err(invalid("pick the date it takes effect"));
    }
    let started: String = conn.query_row(
        "SELECT start_date FROM job WHERE id = ?1",
        [input.job_id],
        |r| r.get(0),
    )?;
    if input.effective_date < started {
        return Err(invalid("the date is before the job started"));
    }
    if j.end
        .as_deref()
        .is_some_and(|e| e < input.effective_date.as_str())
    {
        return Err(invalid("the date is after their last day"));
    }
    let reason = input.reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON {
        return Err(invalid(format!(
            "give a reason of up to {MAX_REASON} characters"
        )));
    }
    match input.kind {
        Kind::Pay if input.new_pay.is_none() => return Err(invalid("enter the new pay")),
        Kind::Title | Kind::Promotion if input.new_title_id.is_none() => {
            return Err(invalid("pick the new job title"))
        }
        Kind::PayType if input.new_pay_type.is_none() || input.new_pay.is_none() => {
            return Err(invalid("pick the new pay type and enter the pay"))
        }
        _ => {}
    }
    if input.new_title_id.is_some() && input.new_title_id == j.title {
        return Err(invalid("that is already their job title"));
    }
    if let Some(t) = input.new_title_id {
        let archived: Option<i64> = conn
            .query_row("SELECT archived FROM job_title WHERE id = ?1", [t], |r| {
                r.get(0)
            })
            .optional()?;
        match archived {
            None => return Err(invalid("there is no such job title")),
            Some(1) => return Err(invalid("that job title is archived")),
            _ => {}
        }
    }
    if let Some(p) = &input.new_pay {
        if !(1..=100_000_000).contains(&p.cents) {
            return Err(invalid("enter the new pay"));
        }
        if p.hr_version != sensitive::version(conn, j.company)? {
            return Err(invalid("the HR key changed; reload and try again"));
        }
        if p.ciphertext.is_empty() || p.ciphertext.len() > sensitive::MAX_CIPHERTEXT {
            return Err(invalid("the sealed pay is the wrong size"));
        }
    }
    let clash: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM job_change WHERE job_id = ?1 AND effective_date = ?2
           AND status IN ('waiting', 'approved'))",
        (input.job_id, &input.effective_date),
        |r| r.get(0),
    )?;
    if clash {
        return Err(invalid(
            "a change for that date is already waiting; change or cancel it first",
        ));
    }
    let band = match &input.new_pay {
        None => Band::None,
        Some(p) => {
            if within_range(
                conn,
                input.new_title_id.or(j.title),
                input.new_pay_type.unwrap_or(j.pay_type),
                p.cents,
            )? {
                Band::Inside
            } else {
                Band::Outside
            }
        }
    };
    let backdated = input.effective_date < today;
    let needs_owner = band == Band::Outside || backdated;
    conn.execute(
        "INSERT INTO job_change (person_id, job_id, company_id, kind, effective_date, reason,
             new_title_id, new_pay_type, pay_hr_version, pay_ciphertext, band, needs_owner,
             backdated, status, requested_by, requested_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'waiting', ?14, ?15)",
        rusqlite::params![
            j.person,
            input.job_id,
            j.company,
            input.kind.key(),
            input.effective_date,
            reason,
            input.new_title_id,
            input.new_pay_type.map(|p| p.key()),
            input.new_pay.as_ref().map(|p| p.hr_version as i64),
            input.new_pay.as_ref().map(|p| p.ciphertext.clone()),
            band.key(),
            needs_owner as i64,
            backdated as i64,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    let name = person_name(conn, j.person)?;
    let title = format!(
        "Approve {name}'s {} from {}",
        what(input.kind),
        input.effective_date
    );
    for p in approvers(conn, j.company, needs_owner, ctx.now_ns)? {
        if p == ctx.actor {
            continue;
        }
        tasks::assign(
            conn,
            ctx,
            &p,
            &title,
            &format!("job_change:{id}"),
            Some(j.place),
            None,
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("job_change.request")
            .node(j.place)
            .record(&format!("job_change:{id}"))
            .after(
                format!(
                    "{} {} {}",
                    input.kind.key(),
                    input.effective_date,
                    band.key()
                )
                .as_bytes(),
            ),
    )?;
    Ok(id)
}

struct Row {
    id: i64,
    person: i64,
    job: i64,
    company: i64,
    kind: Kind,
    date: String,
    reason: String,
    new_title: Option<i64>,
    new_pay_type: Option<PayType>,
    pay_version: Option<u32>,
    pay_ct: Option<Vec<u8>>,
    band: Band,
    needs_owner: bool,
    backdated: bool,
    status: Status,
    requested_by: String,
    requested_at: u64,
    decided_by: Option<String>,
    decided_at: Option<u64>,
    note: Option<String>,
    applied_at: Option<u64>,
    history_ct: Option<Vec<u8>>,
}

const SELECT: &str = "SELECT id, person_id, job_id, company_id, kind, effective_date, reason,
    new_title_id, new_pay_type, pay_hr_version, pay_ciphertext, band, needs_owner, backdated,
    status, requested_by, requested_at_ns, decided_by, decided_at_ns, note, applied_at_ns,
    history_ciphertext FROM job_change";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        person: r.get(1)?,
        job: r.get(2)?,
        company: r.get(3)?,
        kind: Kind::from_key(&r.get::<_, String>(4)?),
        date: r.get(5)?,
        reason: r.get(6)?,
        new_title: r.get(7)?,
        new_pay_type: r
            .get::<_, Option<String>>(8)?
            .map(|k| PayType::from_key(&k)),
        pay_version: r.get::<_, Option<i64>>(9)?.map(|v| v as u32),
        pay_ct: r.get(10)?,
        band: Band::from_key(&r.get::<_, String>(11)?),
        needs_owner: r.get::<_, i64>(12)? != 0,
        backdated: r.get::<_, i64>(13)? != 0,
        status: Status::from_key(&r.get::<_, String>(14)?),
        requested_by: r.get(15)?,
        requested_at: r.get::<_, i64>(16)? as u64,
        decided_by: r.get(17)?,
        decided_at: r.get::<_, Option<i64>>(18)?.map(|v| v as u64),
        note: r.get(19)?,
        applied_at: r.get::<_, Option<i64>>(20)?.map(|v| v as u64),
        history_ct: r.get(21)?,
    })
}

fn load(conn: &Connection, id: i64) -> CoreResult<Row> {
    conn.query_row(&format!("{SELECT} WHERE id = ?1"), [id], row)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("change {id}")))
}

/// Why the caller can't decide it, if they can't.
fn decide_rights(conn: &Connection, ctx: &Ctx, r: &Row, place: i64) -> CoreResult<()> {
    if r.status != Status::Waiting {
        return Err(invalid("this change was already decided"));
    }
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, place)?;
    let owner = is_owner(conn, ctx)?;
    if r.needs_owner && !owner {
        return Err(CoreError::Denied(if r.backdated {
            "a back-dated change goes to the owner".into()
        } else {
            "the pay is outside the job title's range, so the owner approves it".into()
        }));
    }
    if r.requested_by == ctx.actor && !owner {
        return Err(CoreError::Denied(
            "someone else approves your own request".into(),
        ));
    }
    Ok(())
}

/// Approves (with the sealed record for a pay change) or rejects with a note.
/// A change whose date has come applies at once.
pub fn decide(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    approve: bool,
    note: &str,
    sealed: Option<&ApplySealed>,
) -> CoreResult<()> {
    signed_in(ctx)?;
    let r = load(conn, id)?;
    let j = job(conn, r.job)?;
    decide_rights(conn, ctx, &r, j.place)?;
    let note = note.trim();
    if note.chars().count() > MAX_REASON {
        return Err(invalid("keep the note short"));
    }
    if !approve {
        if note.is_empty() {
            return Err(invalid("say why it's sent back"));
        }
        conn.execute(
            "UPDATE job_change SET status = 'rejected', decided_by = ?2, decided_at_ns = ?3,
                 note = ?4 WHERE id = ?1",
            rusqlite::params![id, ctx.actor, ctx.now_ns as i64, note],
        )?;
        tasks::finish_record(conn, ctx, &format!("job_change:{id}"))?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("job_change.reject")
                .node(j.place)
                .record(&format!("job_change:{id}")),
        )?;
        return Ok(());
    }
    if r.pay_ct.is_some() {
        let s = sealed.ok_or_else(|| {
            invalid("open the new pay with the HR key and seal their record to approve")
        })?;
        sensitive::check_sealed(
            conn,
            j.company,
            s.hr_version,
            &s.hr_ciphertext,
            &s.self_ciphertext,
        )?;
        if s.history_ciphertext.is_empty() || s.history_ciphertext.len() > sensitive::MAX_CIPHERTEXT
        {
            return Err(invalid("the sealed history is the wrong size"));
        }
        access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, j.company)?;
        conn.execute(
            "UPDATE job_change SET apply_hr_version = ?2, apply_hr_ciphertext = ?3,
                 apply_self_ciphertext = ?4, apply_base_ns = ?5, history_ciphertext = ?6
             WHERE id = ?1",
            rusqlite::params![
                id,
                s.hr_version as i64,
                s.hr_ciphertext,
                s.self_ciphertext,
                s.base_ns as i64,
                s.history_ciphertext
            ],
        )?;
    }
    conn.execute(
        "UPDATE job_change SET status = 'approved', decided_by = ?2, decided_at_ns = ?3,
             note = ?4 WHERE id = ?1",
        rusqlite::params![
            id,
            ctx.actor,
            ctx.now_ns as i64,
            (!note.is_empty()).then_some(note)
        ],
    )?;
    tasks::finish_record(conn, ctx, &format!("job_change:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("job_change.approve")
            .node(j.place)
            .record(&format!("job_change:{id}")),
    )?;
    if r.backdated {
        let name = person_name(conn, r.person)?;
        let title = format!(
            "Pay {name} the difference: a {} back-dated to {}",
            what(r.kind),
            r.date
        );
        for p in payroll_people(conn, j.company, ctx.now_ns)? {
            tasks::assign(
                conn,
                ctx,
                &p,
                &title,
                &format!("job_change:{id}"),
                Some(j.place),
                None,
            )?;
        }
    }
    if r.date <= today_at(conn, j.place, ctx.now_ns)? {
        apply_one(conn, ctx, id)?;
    }
    Ok(())
}

/// Who runs payroll at the company (`payroll.read`), owners included.
fn payroll_people(conn: &Connection, company: i64, now_ns: u64) -> CoreResult<Vec<String>> {
    let all: Vec<String> = conn
        .prepare(
            "SELECT DISTINCT principal FROM access_grant WHERE revoked_at_ns IS NULL
               AND valid_from_ns <= ?1 AND (valid_to_ns IS NULL OR valid_to_ns > ?1)",
        )?
        .query_map([now_ns as i64], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(all
        .into_iter()
        .filter(|p| {
            can(
                conn,
                &Ctx {
                    actor: p.clone(),
                    now_ns,
                },
                cap::PAYROLL_READ,
                company,
            )
        })
        .collect())
}

/// Cancels a change before it applies: whoever asked, or HR and the owner.
pub fn cancel(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let r = load(conn, id)?;
    let j = job(conn, r.job)?;
    if !matches!(r.status, Status::Waiting | Status::Approved) {
        return Err(invalid(
            "only a change that hasn't applied can be cancelled",
        ));
    }
    if r.requested_by != ctx.actor {
        access::authorize(conn, ctx, cap::PEOPLE_MANAGE, j.place)?;
    } else {
        access::authorize(conn, ctx, cap::PEOPLE_STAFFING, j.place)?;
    }
    conn.execute(
        "UPDATE job_change SET status = 'cancelled', decided_by = COALESCE(decided_by, ?2),
             decided_at_ns = COALESCE(decided_at_ns, ?3) WHERE id = ?1",
        rusqlite::params![id, ctx.actor, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &format!("job_change:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("job_change.cancel")
            .node(j.place)
            .record(&format!("job_change:{id}")),
    )?;
    Ok(())
}

/// Applies one approved change: the title and pay type on the job, and the
/// sealed record with the new pay. A last day before the date drops it; a
/// record saved after the approval was sealed waits for HR instead of being
/// overwritten.
fn apply_one(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<bool> {
    let r = load(conn, id)?;
    if r.status != Status::Approved {
        return Ok(false);
    }
    let j = job(conn, r.job)?;
    let name = person_name(conn, r.person)?;
    if j.end.as_deref().is_some_and(|e| e < r.date.as_str()) {
        conn.execute(
            "UPDATE job_change SET status = 'dropped' WHERE id = ?1",
            [id],
        )?;
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("job_change.drop")
                .node(j.place)
                .record(&format!("job_change:{id}")),
        )?;
        return Ok(false);
    }
    type Apply = (Option<i64>, Option<Vec<u8>>, Option<Vec<u8>>, Option<i64>);
    let (version, hr_ct, self_ct, base): Apply = conn.query_row(
        "SELECT apply_hr_version, apply_hr_ciphertext, apply_self_ciphertext, apply_base_ns
         FROM job_change WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
    )?;
    if let (Some(version), Some(hr_ct), Some(self_ct)) = (version, hr_ct, self_ct) {
        let now: Option<i64> = conn
            .query_row(
                "SELECT updated_at_ns FROM person_sensitive WHERE person_id = ?1 AND company_id = ?2",
                (r.person, r.company),
                |x| x.get(0),
            )
            .optional()?;
        let current_version = sensitive::version(conn, r.company)? as i64;
        if now.unwrap_or(0) != base.unwrap_or(0) || current_version != version {
            // Their record changed since the approval (or the HR key rotated):
            // HR seals it again rather than lose the newer details.
            let title = format!("Seal {name}'s new pay again: their private details changed");
            for p in approvers(conn, r.company, false, ctx.now_ns)? {
                tasks::assign(
                    conn,
                    ctx,
                    &p,
                    &title,
                    &format!("job_change:{id}"),
                    Some(j.place),
                    None,
                )?;
            }
            return Ok(false);
        }
        sensitive::write_system(
            conn,
            ctx,
            r.person,
            r.company,
            version as u32,
            &hr_ct,
            &self_ct,
        )?;
    }
    if r.new_title.is_some() || r.new_pay_type.is_some() {
        conn.execute(
            "UPDATE job SET job_title_id = COALESCE(?2, job_title_id),
                 pay_type = COALESCE(?3, pay_type), updated_by = ?4, updated_at_ns = ?5
             WHERE id = ?1",
            rusqlite::params![
                r.job,
                r.new_title,
                r.new_pay_type.map(|p| p.key()),
                ctx.actor,
                ctx.now_ns as i64
            ],
        )?;
    }
    conn.execute(
        "UPDATE job_change SET status = 'applied', applied_at_ns = ?2 WHERE id = ?1",
        rusqlite::params![id, ctx.now_ns as i64],
    )?;
    tasks::finish_record(conn, ctx, &format!("job_change:{id}"))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("job_change.apply")
            .node(j.place)
            .record(&format!("job_change:{id}")),
    )?;
    // Tell the person: on Me, and by email, without figures.
    let subject = format!("Your {} from {}", what(r.kind), r.date);
    for p in access_principals(conn, r.person)? {
        tasks::assign(
            conn,
            ctx,
            &p,
            &subject,
            &format!("job_change:{id}"),
            Some(j.place),
            None,
        )?;
        if let Some(addr) = crate::email_confirm::confirmed_email(conn, &p)? {
            let text = format!(
                "Hi {name},\n\nYour {} took effect on {}. Open Business OS and go to Me to see it.",
                what(r.kind),
                r.date
            );
            crate::email::enqueue(conn, ctx, "job_change", &addr, &subject, &text, None)?;
        }
    }
    Ok(true)
}

/// Hourly: applies approved changes whose date has come at the job's place.
/// Returns how many applied.
pub fn apply_due(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let ids: Vec<(i64, i64, String)> = conn
        .prepare(
            "SELECT c.id, COALESCE(j.location_id, j.company_id), c.effective_date
             FROM job_change c JOIN job j ON j.id = c.job_id
             WHERE c.status = 'approved' ORDER BY c.effective_date, c.id LIMIT ?1",
        )?
        .query_map([SCAN], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut n = 0;
    for (id, place, date) in ids {
        if date <= today_at(conn, place, now_ns)? && apply_one(conn, &ctx, id)? {
            n += 1;
        }
    }
    Ok(n)
}

fn to_change(conn: &Connection, ctx: &Ctx, r: Row) -> CoreResult<Change> {
    let j = job(conn, r.job)?;
    let pay_open = can(conn, ctx, cap::PEOPLE_PERSONAL_READ, r.company);
    let can_decide = decide_rights(conn, ctx, &r, j.place).is_ok();
    let can_cancel = matches!(r.status, Status::Waiting | Status::Approved)
        && (r.requested_by == ctx.actor || can(conn, ctx, cap::PEOPLE_MANAGE, j.place));
    Ok(Change {
        id: r.id,
        person_name: person_name(conn, r.person)?,
        person_id: r.person,
        job_id: r.job,
        company_id: r.company,
        place_id: j.place,
        place: org::get(conn, j.place)?.name,
        kind: r.kind,
        effective_date: r.date,
        reason: r.reason,
        title_now: title_name(conn, j.title)?,
        new_title_id: r.new_title,
        new_title: title_name(conn, r.new_title)?,
        new_pay_type: r.new_pay_type,
        has_pay: r.pay_ct.is_some(),
        band: r.band,
        needs_owner: r.needs_owner,
        backdated: r.backdated,
        status: r.status,
        requested_by: crate::handover::name_of(conn, &r.requested_by)?,
        requested_at_ns: r.requested_at,
        decided_by: match &r.decided_by {
            Some(d) => Some(crate::handover::name_of(conn, d)?),
            None => None,
        },
        decided_at_ns: r.decided_at,
        note: r.note,
        applied_at_ns: r.applied_at,
        can_decide,
        can_cancel,
        pay_hr_version: if pay_open { r.pay_version } else { None },
        pay_ciphertext: if pay_open { r.pay_ct } else { None },
        history_ciphertext: if pay_open { r.history_ct } else { None },
    })
}

/// Changes waiting or approved and not yet applied, that the caller may see
/// (`people.read` at the place), soonest date first.
pub fn waiting(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Change>> {
    signed_in(ctx)?;
    let rows: Vec<Row> = conn
        .prepare(&format!(
            "{SELECT} WHERE status IN ('waiting', 'approved') ORDER BY effective_date, id LIMIT 200"
        ))?
        .query_map([], row)?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for r in rows {
        let place = job(conn, r.job)?.place;
        if can(conn, ctx, cap::PEOPLE_READ, place) {
            out.push(to_change(conn, ctx, r)?);
        }
    }
    Ok(out)
}

fn may_see_person(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    if access_principals(conn, person)?.contains(&ctx.actor) {
        return Ok(true);
    }
    let places: Vec<i64> = conn
        .prepare_cached(
            "SELECT DISTINCT COALESCE(location_id, company_id) FROM job WHERE person_id = ?1",
        )?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(places.iter().any(|p| can(conn, ctx, cap::PEOPLE_READ, *p)))
}

/// A person's changes, newest first: for the person and whoever reads them.
pub fn of_person(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<Vec<Change>> {
    signed_in(ctx)?;
    if !may_see_person(conn, ctx, person)? {
        return Err(CoreError::Denied("you can't see this person".into()));
    }
    let rows: Vec<Row> = conn
        .prepare(&format!(
            "{SELECT} WHERE person_id = ?1 ORDER BY effective_date DESC, id DESC LIMIT 100"
        ))?
        .query_map([person], row)?
        .collect::<Result<_, _>>()?;
    rows.into_iter().map(|r| to_change(conn, ctx, r)).collect()
}

/// The person's dated history: hire, starts, moves, applied changes, reviews
/// and last day, newest first. No pay figures; HR's browser opens the sealed
/// copies on pay changes.
pub fn history(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<Vec<Event>> {
    signed_in(ctx)?;
    if !may_see_person(conn, ctx, person)? {
        return Err(CoreError::Denied("you can't see this person".into()));
    }
    let mut out = Vec::new();
    let names = |p: Option<i64>| -> CoreResult<String> {
        Ok(match p {
            Some(p) => org::get(conn, p)?.name,
            None => String::new(),
        })
    };
    // Hires through the app, then jobs that started without one.
    type HireRow = (String, Option<i64>, i64, Option<i64>, Option<String>);
    let hires: Vec<HireRow> = conn
        .prepare(
            "SELECT start_date, job_title_id, COALESCE(location_id, company_id), job_id, decided_by
             FROM hire_request WHERE person_id = ?1 AND status = 'approved'",
        )?
        .query_map([person], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut hired_jobs = Vec::new();
    for (date, title, place, job_id, by) in hires {
        hired_jobs.extend(job_id);
        let t = title_name(conn, title)?;
        out.push(Event {
            date,
            kind: EventKind::Hired,
            text: match t {
                Some(t) => format!("Hired, {t} at {}", names(Some(place))?),
                None => format!("Hired at {}", names(Some(place))?),
            },
            by: match by {
                Some(b) => Some(crate::handover::name_of(conn, &b)?),
                None => None,
            },
            change_id: None,
            history_ciphertext: None,
            hr_version: None,
        });
    }
    let moved_to: Vec<i64> = conn
        .prepare("SELECT to_job_id FROM job_move WHERE person_id = ?1 AND to_job_id IS NOT NULL")?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    type JobRow = (i64, String, Option<i64>, i64, Option<String>);
    let jobs: Vec<JobRow> = conn
        .prepare(
            "SELECT id, start_date, job_title_id, COALESCE(location_id, company_id), end_date
             FROM job WHERE person_id = ?1",
        )?
        .query_map([person], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, start, title, place, _) in &jobs {
        if hired_jobs.contains(id) || moved_to.contains(id) {
            continue;
        }
        let t = title_name(conn, *title)?;
        out.push(Event {
            date: start.clone(),
            kind: EventKind::Started,
            text: match t {
                Some(t) => format!("Started, {t} at {}", names(Some(*place))?),
                None => format!("Started at {}", names(Some(*place))?),
            },
            by: None,
            change_id: None,
            history_ciphertext: None,
            hr_version: None,
        });
    }
    let moves: Vec<(String, i64, i64, String)> = conn
        .prepare(
            "SELECT first_day, from_place_id, to_place_id, recorded_by FROM job_move
             WHERE person_id = ?1 AND cancelled_by IS NULL",
        )?
        .query_map([person], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    for (date, from, to, by) in moves {
        out.push(Event {
            date,
            kind: EventKind::Moved,
            text: format!("Moved {} to {}", names(Some(from))?, names(Some(to))?),
            by: Some(crate::handover::name_of(conn, &by)?),
            change_id: None,
            history_ciphertext: None,
            hr_version: None,
        });
    }
    for c in of_person(conn, ctx, person)?
        .into_iter()
        .filter(|c| c.status == Status::Applied)
    {
        let text = match (c.kind, &c.new_title) {
            (Kind::Promotion, Some(t)) => format!("Promoted to {t}"),
            (Kind::Title, Some(t)) => format!("Job title to {t}"),
            (Kind::PayType, _) => format!(
                "Pay type to {}",
                if c.new_pay_type == Some(PayType::Salary) {
                    "salaried"
                } else {
                    "hourly"
                }
            ),
            _ => "Pay change".to_string(),
        };
        out.push(Event {
            date: c.effective_date.clone(),
            kind: match c.kind {
                Kind::Pay => EventKind::PayChange,
                Kind::Title => EventKind::TitleChange,
                Kind::PayType => EventKind::PayTypeChange,
                Kind::Promotion => EventKind::Promotion,
            },
            text,
            by: c.decided_by.clone(),
            change_id: Some(c.id),
            history_ciphertext: c.history_ciphertext.clone(),
            hr_version: c.pay_hr_version,
        });
    }
    let reviews: Vec<(String, i64, i64)> = conn
        .prepare(
            "SELECT c.name, r.signed_at_ns, r.company_id FROM perf_review r
             JOIN review_cycle c ON c.id = r.cycle_id
             WHERE r.person_id = ?1 AND r.signed_at_ns IS NOT NULL",
        )?
        .query_map([person], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (name, at, company) in reviews {
        let tz = org::get(conn, company)?.time_zone;
        out.push(Event {
            date: localtime::local_date(at as u64, &tz),
            kind: EventKind::Review,
            text: format!("{name} review signed off"),
            by: None,
            change_id: None,
            history_ciphertext: None,
            hr_version: None,
        });
    }
    let last: Option<(String, String)> = conn
        .query_row(
            "SELECT last_day, recorded_by FROM offboarding WHERE person_id = ?1
             ORDER BY id DESC LIMIT 1",
            [person],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((date, by)) = last {
        out.push(Event {
            date,
            kind: EventKind::LastDay,
            text: "Last day".into(),
            by: Some(crate::handover::name_of(conn, &by)?),
            change_id: None,
            history_ciphertext: None,
            hr_version: None,
        });
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(out)
}

/// Hours worked before and from an applied pay change inside a pay period,
/// for payroll's "Changes this period": the old rate pays the first part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RateSplit {
    pub change_id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub date: String,
    pub minutes_before: i64,
    pub minutes_from: i64,
}

/// Applied pay changes at the company dated inside `from..=to` (local days,
/// YYYY-MM-DD), with the finished time in the period split at the date.
pub fn rate_splits(
    conn: &Connection,
    company: i64,
    from: &str,
    to: &str,
) -> CoreResult<Vec<RateSplit>> {
    let rows: Vec<(i64, i64, String, i64)> = conn
        .prepare_cached(
            "SELECT c.id, c.person_id, c.effective_date, COALESCE(j.location_id, j.company_id)
             FROM job_change c JOIN job j ON j.id = c.job_id
             WHERE c.company_id = ?1 AND c.status = 'applied' AND c.pay_ciphertext IS NOT NULL
               AND c.effective_date > ?2 AND c.effective_date <= ?3
             ORDER BY c.effective_date, c.id",
        )?
        .query_map(rusqlite::params![company, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, person, date, place) in rows {
        let tz = org::get(conn, place)?.time_zone;
        let (Some(lo), Some(hi)) = (
            crate::hiring::local_midnight_ns(from, &tz).ok(),
            localtime::add_days(to, 1).and_then(|d| crate::hiring::local_midnight_ns(&d, &tz).ok()),
        ) else {
            continue;
        };
        let cut = crate::hiring::local_midnight_ns(&date, &tz)?;
        let entries: Vec<(i64, i64)> = conn
            .prepare_cached(
                "SELECT e.started_at_ns, e.ended_at_ns FROM time_entry e JOIN job j ON j.id = e.job_id
                 WHERE e.person_id = ?1 AND j.company_id = ?2 AND e.ended_at_ns IS NOT NULL
                   AND e.started_at_ns >= ?3 AND e.started_at_ns < ?4",
            )?
            .query_map(
                rusqlite::params![person, company, lo as i64, hi as i64],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?
            .collect::<Result<_, _>>()?;
        let (mut before, mut after) = (0, 0);
        for (a, b) in entries {
            let mins = (b - a).max(0) / 60_000_000_000;
            if (a as u64) < cut {
                before += mins;
            } else {
                after += mins;
            }
        }
        out.push(RateSplit {
            change_id: id,
            person_id: person,
            person_name: person_name(conn, person)?,
            date,
            minutes_before: before,
            minutes_from: after,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
