//! Periods: soft and hard close, the close checklist per location, owner-only
//! reopen and opening balances (design doc "Month-end close", module 10; #95).
//!
//! A period is a company's month (YYYYMM). It goes open, then soft closed by the
//! accountant once every location's checklist is ticked, then hard closed by a
//! controller or the owner (someone other than the soft closer). Soft closed takes
//! only manual journals; hard closed takes nothing. Reopening a hard-closed month
//! is the owner's alone and takes effect 24 hours after the owner approves it, so
//! it can be cancelled (decision 0003 #9).

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Longest reopen reason or checklist note, in characters.
pub const MAX_REASON: usize = 500;

/// Journal sources a soft-closed month still takes: the accountant's own entries.
/// Intercompany entries (#297) are the accountant's manual entries in two companies.
const SOFT_CLOSE_SOURCES: &[&str] = &["manual", "opening", "intercompany"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    SoftClosed,
    HardClosed,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::SoftClosed => "soft_closed",
            Status::HardClosed => "hard_closed",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "soft_closed" => Status::SoftClosed,
            "hard_closed" => Status::HardClosed,
            _ => Status::Open,
        }
    }
}

/// The close checklist items for each location (design doc "Month-end close").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckItem {
    DrawersClosed,
    BankReconciled,
    DocumentsApproved,
}

impl CheckItem {
    pub const ALL: [CheckItem; 3] = [
        CheckItem::DrawersClosed,
        CheckItem::BankReconciled,
        CheckItem::DocumentsApproved,
    ];
    pub fn key(self) -> &'static str {
        match self {
            CheckItem::DrawersClosed => "drawers_closed",
            CheckItem::BankReconciled => "bank_reconciled",
            CheckItem::DocumentsApproved => "documents_approved",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.key() == k)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckState {
    Done,
    /// Doesn't apply this month (a location with no drawer, say); needs a note.
    NotNeeded,
}

impl CheckState {
    pub fn key(self) -> &'static str {
        match self {
            CheckState::Done => "done",
            CheckState::NotNeeded => "not_needed",
        }
    }
    fn from_key(k: &str) -> Self {
        if k == "not_needed" {
            CheckState::NotNeeded
        } else {
            CheckState::Done
        }
    }
}

/// Checks that `period` is YYYYMM between 2000-01 and 2100-12.
pub fn valid_period(period: u32) -> CoreResult<()> {
    let (y, m) = (period / 100, period % 100);
    if !(2000..=2100).contains(&y) || !(1..=12).contains(&m) {
        return Err(CoreError::Invalid(format!(
            "periods are YYYYMM, got {period}"
        )));
    }
    Ok(())
}

/// "2026-11" for 202611.
pub fn label(period: u32) -> String {
    format!("{}-{:02}", period / 100, period % 100)
}

/// The period before `period`.
pub fn previous(period: u32) -> u32 {
    if period % 100 == 1 {
        (period / 100 - 1) * 100 + 12
    } else {
        period - 1
    }
}

fn require_company(conn: &Connection, id: i64) -> CoreResult<()> {
    let kind: Option<(String, String)> = conn
        .query_row("SELECT kind, status FROM node WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    match kind {
        Some((k, _)) if k != "legal_entity" => {
            Err(CoreError::Invalid("periods belong to a company".into()))
        }
        Some((_, s)) if s != "active" => Err(CoreError::Invalid(
            "this company is archived; restore it to change its books".into(),
        )),
        Some(_) => Ok(()),
        None => Err(CoreError::NotFound(format!("company {id}"))),
    }
}

struct Row {
    status: Status,
    soft_closed_by: Option<String>,
    hard_closed_by: Option<String>,
    hard_closed_at_ns: Option<u64>,
    changed_at_ns: u64,
}

fn load_row(conn: &Connection, entity: i64, period: u32) -> CoreResult<Option<Row>> {
    Ok(conn
        .query_row(
            "SELECT status, soft_closed_by, hard_closed_by, hard_closed_at_ns, changed_at_ns
             FROM period_close WHERE legal_entity_id = ?1 AND period = ?2",
            (entity, period),
            |r| {
                Ok(Row {
                    status: Status::from_key(&r.get::<_, String>(0)?),
                    soft_closed_by: r.get(1)?,
                    hard_closed_by: r.get(2)?,
                    hard_closed_at_ns: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                    changed_at_ns: r.get::<_, i64>(4)? as u64,
                })
            },
        )
        .optional()?)
}

/// Latest approved reopen that has taken effect by `now_ns`.
fn reopened_at(conn: &Connection, entity: i64, period: u32, now_ns: u64) -> CoreResult<u64> {
    let at: Option<i64> = conn.query_row(
        "SELECT MAX(effective_at_ns) FROM period_reopen
         WHERE legal_entity_id = ?1 AND period = ?2 AND status = 'approved'
           AND effective_at_ns <= ?3",
        (entity, period, now_ns as i64),
        |r| r.get(0),
    )?;
    Ok(at.unwrap_or(0) as u64)
}

/// A period's status at `now_ns`: an approved reopen counts once its 24 hours
/// have passed (unless the month was closed again after that).
pub fn status_at(conn: &Connection, entity: i64, period: u32, now_ns: u64) -> CoreResult<Status> {
    let Some(row) = load_row(conn, entity, period)? else {
        return Ok(Status::Open);
    };
    if row.status != Status::Open && reopened_at(conn, entity, period, now_ns)? > row.changed_at_ns
    {
        return Ok(Status::Open);
    }
    Ok(row.status)
}

/// Can a journal from `source` post into `period`? Hard closed: denied. Soft
/// closed: only the accountant's manual and opening entries. Called by the
/// ledger when a journal is created, submitted and posted.
pub fn check_postable(
    conn: &Connection,
    entity: i64,
    period: u32,
    source: &str,
    now_ns: u64,
) -> CoreResult<()> {
    match status_at(conn, entity, period, now_ns)? {
        Status::Open => Ok(()),
        Status::SoftClosed if SOFT_CLOSE_SOURCES.contains(&source) => Ok(()),
        Status::SoftClosed => Err(CoreError::Invalid(format!(
            "{} is soft closed; only the accountant's manual entries go in now",
            label(period)
        ))),
        Status::HardClosed => Err(CoreError::Denied(format!(
            "{} is closed; ask the owner to reopen it",
            label(period)
        ))),
    }
}

fn set_row(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    period: u32,
    status: Status,
) -> CoreResult<()> {
    let now = ctx.now_ns as i64;
    let (soft_by, soft_at, hard_by, hard_at): (
        Option<&str>,
        Option<i64>,
        Option<&str>,
        Option<i64>,
    ) = match status {
        Status::Open => (None, None, None, None),
        Status::SoftClosed => (Some(&ctx.actor), Some(now), None, None),
        Status::HardClosed => (None, None, Some(&ctx.actor), Some(now)),
    };
    conn.execute(
        "INSERT INTO period_close (legal_entity_id, period, status, soft_closed_by,
             soft_closed_at_ns, hard_closed_by, hard_closed_at_ns, changed_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (legal_entity_id, period) DO UPDATE SET
             status = excluded.status,
             soft_closed_by = CASE WHEN excluded.status = 'hard_closed'
                                   THEN period_close.soft_closed_by ELSE excluded.soft_closed_by END,
             soft_closed_at_ns = CASE WHEN excluded.status = 'hard_closed'
                                   THEN period_close.soft_closed_at_ns ELSE excluded.soft_closed_at_ns END,
             hard_closed_by = excluded.hard_closed_by,
             hard_closed_at_ns = excluded.hard_closed_at_ns,
             changed_at_ns = excluded.changed_at_ns",
        (
            entity,
            period,
            status.key(),
            soft_by,
            soft_at,
            hard_by,
            hard_at,
            now,
        ),
    )?;
    Ok(())
}

fn event(action: &str, entity: i64, period: u32) -> audit::Event<'_> {
    audit::Event::ok(action)
        .node(entity)
        .record(&format!("period:{entity}:{period}"))
}

/// Offices and locations of a company that are active: the checklist rows.
fn active_units(conn: &Connection, entity: i64) -> CoreResult<Vec<(i64, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name FROM node
         WHERE legal_entity_id = ?1 AND kind != 'legal_entity' AND status = 'active'
         ORDER BY id",
    )?;
    let rows = stmt.query_map([entity], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// One checklist line: a location's item and who ticked it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub unit_id: i64,
    pub unit_name: String,
    pub item: CheckItem,
    pub state: Option<CheckState>,
    pub note: String,
    pub by: Option<String>,
    pub at_ns: Option<u64>,
}

fn checklist_unchecked(conn: &Connection, entity: i64, period: u32) -> CoreResult<Vec<Check>> {
    let mut stmt = conn.prepare_cached(
        "SELECT state, note, by_principal, at_ns FROM close_check
         WHERE legal_entity_id = ?1 AND period = ?2 AND unit_id = ?3 AND item = ?4",
    )?;
    let mut out = Vec::new();
    for (unit_id, unit_name) in active_units(conn, entity)? {
        for item in CheckItem::ALL {
            let got: Option<(String, String, String, i64)> = stmt
                .query_row((entity, period, unit_id, item.key()), |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .optional()?;
            out.push(match got {
                Some((s, note, by, at)) => Check {
                    unit_id,
                    unit_name: unit_name.clone(),
                    item,
                    state: Some(CheckState::from_key(&s)),
                    note,
                    by: Some(by),
                    at_ns: Some(at as u64),
                },
                None => Check {
                    unit_id,
                    unit_name: unit_name.clone(),
                    item,
                    state: None,
                    note: String::new(),
                    by: None,
                    at_ns: None,
                },
            });
        }
    }
    Ok(out)
}

/// The close checklist of a month: every active office and location, each item.
pub fn checklist(conn: &Connection, ctx: &Ctx, entity: i64, period: u32) -> CoreResult<Vec<Check>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    valid_period(period)?;
    checklist_unchecked(conn, entity, period)
}

/// A tick (`state: Some`) or a cleared tick (`None`) on one location's item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckInput {
    pub unit_id: i64,
    pub item: CheckItem,
    pub state: Option<CheckState>,
    pub note: String,
}

/// Ticks or clears a checklist item. "Not needed" needs a note.
pub fn set_check(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    period: u32,
    input: &CheckInput,
) -> CoreResult<()> {
    let CheckInput {
        unit_id,
        item,
        state,
        ref note,
    } = *input;
    access::authorize(conn, ctx, cap::PERIOD_CLOSE, entity)?;
    require_company(conn, entity)?;
    valid_period(period)?;
    let note = note.trim();
    if note.chars().count() > MAX_REASON {
        return Err(CoreError::Invalid("the note is too long".into()));
    }
    if state == Some(CheckState::NotNeeded) && note.is_empty() {
        return Err(CoreError::Invalid("say why this item isn't needed".into()));
    }
    if !active_units(conn, entity)?
        .iter()
        .any(|(id, _)| *id == unit_id)
    {
        return Err(CoreError::Invalid(
            "pick an active office or location of this company".into(),
        ));
    }
    if status_at(conn, entity, period, ctx.now_ns)? != Status::Open {
        return Err(CoreError::Invalid(format!(
            "{} is already closed",
            label(period)
        )));
    }
    match state {
        Some(s) => conn.execute(
            "INSERT INTO close_check (legal_entity_id, period, unit_id, item, state, note,
                                      by_principal, at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (legal_entity_id, period, unit_id, item) DO UPDATE SET
                 state = excluded.state, note = excluded.note,
                 by_principal = excluded.by_principal, at_ns = excluded.at_ns",
            (
                entity,
                period,
                unit_id,
                item.key(),
                s.key(),
                note,
                &ctx.actor,
                ctx.now_ns as i64,
            ),
        )?,
        None => conn.execute(
            "DELETE FROM close_check
             WHERE legal_entity_id = ?1 AND period = ?2 AND unit_id = ?3 AND item = ?4",
            (entity, period, unit_id, item.key()),
        )?,
    };
    audit::record(
        conn,
        ctx,
        &event("period.check", entity, period).after(
            format!(
                "{unit_id}|{}|{}|{note}",
                item.key(),
                state.map(CheckState::key).unwrap_or("cleared")
            )
            .as_bytes(),
        ),
    )?;
    Ok(())
}

fn waiting_journals(conn: &Connection, entity: i64, period: u32) -> CoreResult<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM journal WHERE legal_entity_id = ?1 AND period = ?2
           AND status IN ('submitted', 'escalated')",
        (entity, period),
        |r| r.get(0),
    )?)
}

/// Soft closes a month once every location's checklist is ticked and no journal
/// in it is waiting for approval. Accountant.
pub fn soft_close(conn: &Connection, ctx: &Ctx, entity: i64, period: u32) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::PERIOD_CLOSE, entity)?;
    require_company(conn, entity)?;
    valid_period(period)?;
    if status_at(conn, entity, period, ctx.now_ns)? != Status::Open {
        return Err(CoreError::Invalid(format!("{} is not open", label(period))));
    }
    let open: Vec<String> = checklist_unchecked(conn, entity, period)?
        .into_iter()
        .filter(|c| c.state.is_none())
        .map(|c| format!("{} ({})", c.unit_name, c.item.key().replace('_', " ")))
        .collect();
    if !open.is_empty() {
        return Err(CoreError::Invalid(format!(
            "the checklist isn't finished: {}",
            open.join(", ")
        )));
    }
    let waiting = waiting_journals(conn, entity, period)?;
    if waiting > 0 {
        return Err(CoreError::Invalid(format!(
            "{waiting} journal(s) in {} are waiting for approval",
            label(period)
        )));
    }
    set_row(conn, ctx, entity, period, Status::SoftClosed)?;
    audit::record(conn, ctx, &event("period.soft_close", entity, period))?;
    Ok(())
}

/// Takes back a soft close (the month isn't locked yet). Accountant.
pub fn undo_soft_close(conn: &Connection, ctx: &Ctx, entity: i64, period: u32) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::PERIOD_CLOSE, entity)?;
    require_company(conn, entity)?;
    valid_period(period)?;
    if status_at(conn, entity, period, ctx.now_ns)? != Status::SoftClosed {
        return Err(CoreError::Invalid(format!(
            "{} is not soft closed",
            label(period)
        )));
    }
    set_row(conn, ctx, entity, period, Status::Open)?;
    audit::record(conn, ctx, &event("period.undo_soft_close", entity, period))?;
    Ok(())
}

/// Months of a company with any posted activity or close record before `period`.
fn earlier_months(conn: &Connection, entity: i64, period: u32) -> CoreResult<Vec<u32>> {
    let mut stmt = conn.prepare_cached(
        "SELECT period FROM balance WHERE legal_entity_id = ?1 AND period < ?2
         UNION SELECT period FROM period_close WHERE legal_entity_id = ?1 AND period < ?2
         ORDER BY 1",
    )?;
    let rows = stmt.query_map((entity, period), |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Hard closes a soft-closed month: nothing posts into it any more. A controller
/// or the owner, never the person who soft closed it (four eyes). Every earlier
/// month with activity must be hard closed first, so a closed balance sheet can't
/// move. Returns the month closed.
pub fn hard_close(conn: &Connection, ctx: &Ctx, entity: i64, period: u32) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::PERIOD_SIGNOFF, entity)?;
    require_company(conn, entity)?;
    valid_period(period)?;
    if status_at(conn, entity, period, ctx.now_ns)? != Status::SoftClosed {
        return Err(CoreError::Invalid(format!(
            "soft close {} before closing it",
            label(period)
        )));
    }
    let row = load_row(conn, entity, period)?.expect("soft closed months have a row");
    if row.soft_closed_by.as_deref() == Some(ctx.actor.as_str()) {
        return Err(CoreError::Denied(
            "someone other than the person who soft closed the month closes it".into(),
        ));
    }
    let open: Vec<String> = earlier_months(conn, entity, period)?
        .into_iter()
        .map(|p| Ok((p, status_at(conn, entity, p, ctx.now_ns)?)))
        .collect::<CoreResult<Vec<_>>>()?
        .into_iter()
        .filter(|(_, s)| *s != Status::HardClosed)
        .map(|(p, _)| label(p))
        .collect();
    if !open.is_empty() {
        return Err(CoreError::Invalid(format!(
            "close the earlier months first: {}",
            open.join(", ")
        )));
    }
    set_row(conn, ctx, entity, period, Status::HardClosed)?;
    audit::record(conn, ctx, &event("period.hard_close", entity, period))?;
    // The sign-off freezes the month's statements and sales tax (#98).
    crate::report_versions::freeze(conn, ctx, entity, period)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReopenStatus {
    Requested,
    Approved,
    Declined,
    Cancelled,
}

impl ReopenStatus {
    pub fn key(self) -> &'static str {
        match self {
            ReopenStatus::Requested => "requested",
            ReopenStatus::Approved => "approved",
            ReopenStatus::Declined => "declined",
            ReopenStatus::Cancelled => "cancelled",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "approved" => ReopenStatus::Approved,
            "declined" => ReopenStatus::Declined,
            "cancelled" => ReopenStatus::Cancelled,
            _ => ReopenStatus::Requested,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reopen {
    pub id: i64,
    pub legal_entity_id: i64,
    pub period: u32,
    pub reason: String,
    pub requested_by: String,
    pub requested_at_ns: u64,
    pub status: ReopenStatus,
    pub decided_by: Option<String>,
    pub effective_at_ns: Option<u64>,
}

fn load_reopen(conn: &Connection, id: i64) -> CoreResult<Reopen> {
    conn.query_row(
        "SELECT id, legal_entity_id, period, reason, requested_by, requested_at_ns, status,
                decided_by, effective_at_ns
         FROM period_reopen WHERE id = ?1",
        [id],
        row_to_reopen,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("reopen request {id}")))
}

fn row_to_reopen(r: &rusqlite::Row<'_>) -> rusqlite::Result<Reopen> {
    Ok(Reopen {
        id: r.get(0)?,
        legal_entity_id: r.get(1)?,
        period: r.get(2)?,
        reason: r.get(3)?,
        requested_by: r.get(4)?,
        requested_at_ns: r.get::<_, i64>(5)? as u64,
        status: ReopenStatus::from_key(&r.get::<_, String>(6)?),
        decided_by: r.get(7)?,
        effective_at_ns: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
    })
}

fn approve_row(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<u64> {
    let effective = ctx.now_ns.saturating_add(access::HIGH_RISK_DELAY_NS);
    conn.execute(
        "UPDATE period_reopen SET status = 'approved', decided_by = ?2, decided_at_ns = ?3,
             effective_at_ns = ?4 WHERE id = ?1",
        (id, &ctx.actor, ctx.now_ns as i64, effective as i64),
    )?;
    Ok(effective)
}

fn company_name(conn: &Connection, entity: i64) -> CoreResult<String> {
    Ok(conn
        .query_row("SELECT name FROM node WHERE id = ?1", [entity], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_default())
}

/// Asks to reopen a hard-closed month. The owner decides; when the owner asks,
/// it is approved at once. Either way it takes effect 24 hours after approval.
pub fn request_reopen(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    period: u32,
    reason: &str,
) -> CoreResult<i64> {
    let is_owner = access::allows(conn, ctx, cap::PERIOD_REOPEN, entity);
    if !is_owner {
        access::authorize(conn, ctx, cap::PERIOD_CLOSE, entity)?;
    }
    require_company(conn, entity)?;
    valid_period(period)?;
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON {
        return Err(CoreError::Invalid(format!(
            "give a reason of up to {MAX_REASON} characters"
        )));
    }
    if status_at(conn, entity, period, ctx.now_ns)? != Status::HardClosed {
        return Err(CoreError::Invalid(format!(
            "{} isn't closed",
            label(period)
        )));
    }
    let pending: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM period_reopen WHERE legal_entity_id = ?1 AND period = ?2
           AND (status = 'requested' OR (status = 'approved' AND effective_at_ns > ?3)))",
        (entity, period, ctx.now_ns as i64),
        |r| r.get(0),
    )?;
    if pending {
        return Err(CoreError::Invalid(format!(
            "a reopen of {} is already waiting",
            label(period)
        )));
    }
    conn.execute(
        "INSERT INTO period_reopen (legal_entity_id, period, reason, requested_by,
                                    requested_at_ns, status)
         VALUES (?1, ?2, ?3, ?4, ?5, 'requested')",
        (entity, period, reason, &ctx.actor, ctx.now_ns as i64),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &event("period.reopen.request", entity, period)
            .record(&format!("reopen:{id}"))
            .after(reason.as_bytes()),
    )?;
    let company = company_name(conn, entity)?;
    if is_owner {
        approve_row(conn, ctx, id)?;
        audit::record(
            conn,
            ctx,
            &event("period.reopen.approve", entity, period).record(&format!("reopen:{id}")),
        )?;
        crate::email::notify_owner(
            conn,
            ctx,
            &format!("{company}: {} reopens in 24 hours", label(period)),
            &format!(
                "You approved reopening {} for {company}. It reopens 24 hours from now. \
                 If you didn't do this, cancel it in Books, Periods before then.",
                label(period)
            ),
        )?;
    } else {
        crate::email::notify_owner(
            conn,
            ctx,
            &format!("{company}: reopen {} requested", label(period)),
            &format!(
                "{} asked to reopen {} for {company}: {reason}. Approve or decline it in \
                 Books, Periods. An approved reopen takes effect 24 hours later.",
                ctx.actor,
                label(period)
            ),
        )?;
    }
    Ok(id)
}

/// The owner approves (takes effect in 24 hours) or declines a reopen request.
pub fn decide_reopen(conn: &Connection, ctx: &Ctx, id: i64, approve: bool) -> CoreResult<()> {
    let r = load_reopen(conn, id)?;
    access::authorize(conn, ctx, cap::PERIOD_REOPEN, r.legal_entity_id)?;
    if r.status != ReopenStatus::Requested {
        return Err(CoreError::Invalid(
            "this request was already decided".into(),
        ));
    }
    if approve {
        let effective = approve_row(conn, ctx, id)?;
        audit::record(
            conn,
            ctx,
            &event("period.reopen.approve", r.legal_entity_id, r.period)
                .record(&format!("reopen:{id}")),
        )?;
        let company = company_name(conn, r.legal_entity_id)?;
        crate::email::notify_owner(
            conn,
            ctx,
            &format!("{company}: {} reopens in 24 hours", label(r.period)),
            &format!(
                "Reopening {} for {company} was approved and takes effect 24 hours from now \
                 ({} ns). If you didn't do this, cancel it in Books, Periods before then.",
                label(r.period),
                effective
            ),
        )?;
    } else {
        conn.execute(
            "UPDATE period_reopen SET status = 'declined', decided_by = ?2, decided_at_ns = ?3
             WHERE id = ?1",
            (id, &ctx.actor, ctx.now_ns as i64),
        )?;
        audit::record(
            conn,
            ctx,
            &event("period.reopen.decline", r.legal_entity_id, r.period)
                .record(&format!("reopen:{id}")),
        )?;
    }
    Ok(())
}

/// Cancels a reopen: its requester or the owner while it waits for a decision,
/// the owner during the 24 hours after approval.
pub fn cancel_reopen(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let r = load_reopen(conn, id)?;
    let is_owner = access::allows(conn, ctx, cap::PERIOD_REOPEN, r.legal_entity_id);
    let ok = match r.status {
        ReopenStatus::Requested => {
            is_owner
                || (r.requested_by == ctx.actor
                    && access::allows(conn, ctx, cap::PERIOD_CLOSE, r.legal_entity_id))
        }
        ReopenStatus::Approved => {
            if r.effective_at_ns.is_some_and(|e| e <= ctx.now_ns) {
                return Err(CoreError::Invalid(
                    "this reopen has already taken effect".into(),
                ));
            }
            is_owner
        }
        _ => {
            return Err(CoreError::Invalid(
                "this request is already finished".into(),
            ))
        }
    };
    if !ok {
        return Err(CoreError::Denied("period.reopen cancel".into()));
    }
    conn.execute(
        "UPDATE period_reopen SET status = 'cancelled', decided_by = ?2, decided_at_ns = ?3
         WHERE id = ?1",
        (id, &ctx.actor, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &event("period.reopen.cancel", r.legal_entity_id, r.period).record(&format!("reopen:{id}")),
    )?;
    Ok(())
}

/// One month on the Periods screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodSummary {
    pub period: u32,
    pub status: Status,
    pub soft_closed_by: Option<String>,
    pub hard_closed_by: Option<String>,
    pub hard_closed_at_ns: Option<u64>,
    pub checks_done: u32,
    pub checks_total: u32,
    pub waiting_journals: u32,
    pub reopens: Vec<Reopen>,
}

/// Most months the Periods screen lists (three years).
pub const MAX_MONTHS: usize = 36;

/// Months of a company, newest first: every month with journals or a close
/// record, and `current` (the caller's this month), up to three years.
pub fn list_periods(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    current: u32,
) -> CoreResult<Vec<PeriodSummary>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    valid_period(current)?;
    let mut months: Vec<u32> = conn
        .prepare_cached(
            "SELECT DISTINCT period FROM journal WHERE legal_entity_id = ?1
             UNION SELECT period FROM period_close WHERE legal_entity_id = ?1
             UNION SELECT period FROM period_reopen WHERE legal_entity_id = ?1",
        )?
        .query_map([entity], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    if !months.contains(&current) {
        months.push(current);
    }
    months.sort_unstable_by(|a, b| b.cmp(a));
    months.truncate(MAX_MONTHS);
    let units = active_units(conn, entity)?.len() as u32;
    let mut reopen_stmt = conn.prepare_cached(
        "SELECT id, legal_entity_id, period, reason, requested_by, requested_at_ns, status,
                decided_by, effective_at_ns
         FROM period_reopen WHERE legal_entity_id = ?1 AND period = ?2 ORDER BY id DESC LIMIT 5",
    )?;
    let mut out = Vec::new();
    for p in months {
        let row = load_row(conn, entity, p)?;
        let done: u32 = conn.query_row(
            "SELECT COUNT(*) FROM close_check c JOIN node n ON n.id = c.unit_id
             WHERE c.legal_entity_id = ?1 AND c.period = ?2 AND n.status = 'active'",
            (entity, p),
            |r| r.get(0),
        )?;
        out.push(PeriodSummary {
            period: p,
            status: status_at(conn, entity, p, ctx.now_ns)?,
            soft_closed_by: row.as_ref().and_then(|r| r.soft_closed_by.clone()),
            hard_closed_by: row.as_ref().and_then(|r| r.hard_closed_by.clone()),
            hard_closed_at_ns: row.as_ref().and_then(|r| r.hard_closed_at_ns),
            checks_done: done,
            checks_total: units * CheckItem::ALL.len() as u32,
            waiting_journals: waiting_journals(conn, entity, p)? as u32,
            reopens: reopen_stmt
                .query_map((entity, p), row_to_reopen)?
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(out)
}

/// Enters a company's opening balances as one journal (source "opening"), dated
/// the day before the books start. It must balance, and goes through the normal
/// approval like any journal. A company has one; correct it with a reversal.
pub fn enter_opening_balances(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    as_of_date: &str,
    lines: Vec<LineInput>,
) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, entity)?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM journal WHERE legal_entity_id = ?1 AND source = 'opening'
           AND status != 'rejected' AND reversed_by_journal_id IS NULL)",
        [entity],
        |r| r.get(0),
    )?;
    if exists {
        return Err(CoreError::Invalid(
            "this company already has opening balances; reverse them to enter new ones".into(),
        ));
    }
    ledger::create_journal_with_source(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: entity,
            entry_date: as_of_date.to_string(),
            memo: "Opening balances".into(),
            lines,
            submit: true,
        },
        "opening",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;
    use crate::ledger::{approve_journal, create_journal, ApprovalOutcome};

    const NOV: u32 = 202611;
    const OCT: u32 = 202610;

    fn acct(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                (s.company_a, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    fn line(account_id: i64, unit_id: i64, debit: i64, credit: i64) -> LineInput {
        LineInput {
            account_id,
            unit_id,
            debit_cents: debit,
            credit_cents: credit,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        }
    }

    fn journal(s: &Sample, date: &str, cents: i64) -> JournalInput {
        JournalInput {
            legal_entity_id: s.company_a,
            entry_date: date.into(),
            memo: "rent".into(),
            lines: vec![
                line(acct(s, "6100"), s.location_1, cents, 0),
                line(acct(s, "1000"), s.location_1, 0, cents),
            ],
            submit: true,
        }
    }

    fn post(s: &Sample, date: &str, cents: i64) -> i64 {
        let id = create_journal(&s.conn, &ctx(ACCOUNTANT), &journal(s, date, cents)).unwrap();
        assert_eq!(
            approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap(),
            ApprovalOutcome::Posted
        );
        id
    }

    fn tick_all(s: &Sample, period: u32) {
        for c in checklist(&s.conn, &ctx(ACCOUNTANT), s.company_a, period).unwrap() {
            set_check(
                &s.conn,
                &ctx(ACCOUNTANT),
                s.company_a,
                period,
                &CheckInput {
                    unit_id: c.unit_id,
                    item: c.item,
                    state: Some(CheckState::Done),
                    note: String::new(),
                },
            )
            .unwrap();
        }
    }

    fn close(s: &Sample, period: u32) {
        tick_all(s, period);
        soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, period).unwrap();
        hard_close(&s.conn, &ctx(CONTROLLER), s.company_a, period).unwrap();
    }

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    #[test]
    fn checklist_covers_every_office_and_location() {
        let s = sample();
        let list = checklist(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        assert_eq!(
            list.len(),
            3 * 3,
            "head office and two locations, three items"
        );
        assert!(list.iter().all(|c| c.state.is_none()));
        assert!(checklist(&s.conn, &ctx(STAFF), s.company_a, NOV).is_err());
    }

    #[test]
    fn soft_close_needs_the_whole_checklist() {
        let s = sample();
        let err = soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap_err();
        assert!(matches!(err, CoreError::Invalid(m) if m.contains("checklist")));
        tick_all(&s, NOV);
        soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        assert_eq!(
            status_at(&s.conn, s.company_a, NOV, NOW).unwrap(),
            Status::SoftClosed
        );
    }

    #[test]
    fn not_needed_takes_a_note() {
        let s = sample();
        let err = set_check(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            NOV,
            &CheckInput {
                unit_id: s.head_office_a,
                item: CheckItem::DrawersClosed,
                state: Some(CheckState::NotNeeded),
                note: " ".into(),
            },
        )
        .unwrap_err();
        assert!(matches!(err, CoreError::Invalid(_)));
        set_check(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            NOV,
            &CheckInput {
                unit_id: s.head_office_a,
                item: CheckItem::DrawersClosed,
                state: Some(CheckState::NotNeeded),
                note: "no drawer at the office".into(),
            },
        )
        .unwrap();
    }

    #[test]
    fn waiting_journals_block_the_soft_close() {
        let s = sample();
        create_journal(&s.conn, &ctx(ACCOUNTANT), &journal(&s, "2026-11-03", 100)).unwrap();
        tick_all(&s, NOV);
        let err = soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap_err();
        assert!(matches!(err, CoreError::Invalid(m) if m.contains("waiting")));
    }

    #[test]
    fn soft_closed_takes_manual_entries_only() {
        let s = sample();
        tick_all(&s, NOV);
        soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        check_postable(&s.conn, s.company_a, NOV, "manual", NOW).unwrap();
        assert!(matches!(
            check_postable(&s.conn, s.company_a, NOV, "bank_import", NOW),
            Err(CoreError::Invalid(_))
        ));
        post(&s, "2026-11-20", 500);
    }

    #[test]
    fn a_hard_closed_month_takes_no_posts() {
        let s = sample();
        let waiting =
            create_journal(&s.conn, &ctx(ACCOUNTANT), &journal(&s, "2026-11-04", 100)).unwrap();
        // Approve it so the month can close, then try more.
        approve_journal(&s.conn, &ctx(CONTROLLER), waiting, "").unwrap();
        close(&s, NOV);
        let err =
            create_journal(&s.conn, &ctx(ACCOUNTANT), &journal(&s, "2026-11-30", 100)).unwrap_err();
        assert!(matches!(err, CoreError::Denied(_)), "{err:?}");
        // Nor the owner, nor a reversal dated in it.
        assert!(matches!(
            check_postable(&s.conn, s.company_a, NOV, "manual", NOW),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            ledger::reverse_journal(&s.conn, &ctx(ACCOUNTANT), waiting, "2026-11-30", ""),
            Err(CoreError::Denied(_))
        ));
        // December is still open.
        post(&s, "2026-12-01", 100);
    }

    #[test]
    fn a_journal_waiting_when_the_month_closes_cannot_post() {
        let s = sample();
        let id =
            create_journal(&s.conn, &ctx(ACCOUNTANT), &journal(&s, "2026-11-04", 100)).unwrap();
        // Force the month closed underneath it (the soft close normally blocks this).
        set_row(
            &s.conn,
            &ctx(CONTROLLER),
            s.company_a,
            NOV,
            Status::HardClosed,
        )
        .unwrap();
        let err = approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap_err();
        assert!(matches!(err, CoreError::Denied(_)));
    }

    #[test]
    fn the_soft_closer_cannot_hard_close() {
        let s = sample();
        crate::fixture::give(
            &s.conn,
            ADMIN,
            ACCOUNTANT,
            access::Role::FinanceController,
            s.company_a,
            access::Mode::Oversee,
        );
        tick_all(&s, NOV);
        soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        let err = hard_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap_err();
        assert!(matches!(err, CoreError::Denied(_)));
        hard_close(&s.conn, &ctx(OWNER), s.company_a, NOV).unwrap();
    }

    #[test]
    fn earlier_months_close_first() {
        let s = sample();
        post(&s, "2026-10-10", 100);
        tick_all(&s, NOV);
        soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        let err = hard_close(&s.conn, &ctx(CONTROLLER), s.company_a, NOV).unwrap_err();
        assert!(matches!(err, CoreError::Invalid(m) if m.contains("2026-10")));
        close(&s, OCT);
        hard_close(&s.conn, &ctx(CONTROLLER), s.company_a, NOV).unwrap();
    }

    #[test]
    fn undo_soft_close_reopens_without_the_owner() {
        let s = sample();
        tick_all(&s, NOV);
        soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        undo_soft_close(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        assert_eq!(
            status_at(&s.conn, s.company_a, NOV, NOW).unwrap(),
            Status::Open
        );
    }

    #[test]
    fn an_accountant_reopen_goes_to_the_owner_and_waits_24_hours() {
        let s = sample();
        close(&s, NOV);
        let id =
            request_reopen(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV, "missed a bill").unwrap();
        // The accountant and controller can't approve it.
        for who in [ACCOUNTANT, CONTROLLER] {
            assert!(matches!(
                decide_reopen(&s.conn, &ctx(who), id, true),
                Err(CoreError::Denied(_))
            ));
        }
        decide_reopen(&s.conn, &ctx(OWNER), id, true).unwrap();
        let day = access::HIGH_RISK_DELAY_NS;
        assert_eq!(
            status_at(&s.conn, s.company_a, NOV, NOW + day - 1).unwrap(),
            Status::HardClosed,
            "still closed during the wait"
        );
        assert_eq!(
            status_at(&s.conn, s.company_a, NOV, NOW + day).unwrap(),
            Status::Open
        );
        // Closing it again later wins over the old reopen.
        let later = NOW + day + 10;
        for c in checklist_unchecked(&s.conn, s.company_a, NOV).unwrap() {
            assert!(c.state.is_some(), "ticks are kept");
        }
        soft_close(&s.conn, &at(ACCOUNTANT, later), s.company_a, NOV).unwrap();
        hard_close(&s.conn, &at(CONTROLLER, later), s.company_a, NOV).unwrap();
        assert_eq!(
            status_at(&s.conn, s.company_a, NOV, later + 1).unwrap(),
            Status::HardClosed
        );
    }

    #[test]
    fn the_owner_can_cancel_during_the_wait() {
        let s = sample();
        close(&s, NOV);
        let id = request_reopen(&s.conn, &ctx(OWNER), s.company_a, NOV, "fix a typo").unwrap();
        let r = load_reopen(&s.conn, id).unwrap();
        assert_eq!(
            r.status,
            ReopenStatus::Approved,
            "the owner's own request is approved"
        );
        cancel_reopen(&s.conn, &ctx(OWNER), id).unwrap();
        assert_eq!(
            status_at(
                &s.conn,
                s.company_a,
                NOV,
                NOW + 2 * access::HIGH_RISK_DELAY_NS
            )
            .unwrap(),
            Status::HardClosed
        );
    }

    #[test]
    fn reopen_requests_are_checked() {
        let s = sample();
        assert!(
            matches!(
                request_reopen(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV, "x"),
                Err(CoreError::Invalid(_))
            ),
            "open months can't be reopened"
        );
        close(&s, NOV);
        assert!(request_reopen(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV, "  ").is_err());
        assert!(matches!(
            request_reopen(&s.conn, &ctx(CPA), s.company_a, NOV, "x"),
            Err(CoreError::Denied(_))
        ));
        let id = request_reopen(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV, "x").unwrap();
        assert!(request_reopen(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV, "y").is_err());
        decide_reopen(&s.conn, &ctx(OWNER), id, false).unwrap();
        assert_eq!(
            load_reopen(&s.conn, id).unwrap().status,
            ReopenStatus::Declined
        );
        assert!(decide_reopen(&s.conn, &ctx(OWNER), id, true).is_err());
    }

    #[test]
    fn opening_balances_must_balance_and_are_entered_once() {
        let s = sample();
        let bad = vec![
            line(acct(&s, "1000"), s.location_1, 10_000, 0),
            line(acct(&s, "3950"), s.location_1, 0, 9_000),
        ];
        assert!(matches!(
            enter_opening_balances(&s.conn, &ctx(ACCOUNTANT), s.company_a, "2026-10-31", bad),
            Err(CoreError::Invalid(_))
        ));
        let good = vec![
            line(acct(&s, "1000"), s.location_1, 10_000, 0),
            line(acct(&s, "3950"), s.location_1, 0, 10_000),
        ];
        let id = enter_opening_balances(
            &s.conn,
            &ctx(ACCOUNTANT),
            s.company_a,
            "2026-10-31",
            good.clone(),
        )
        .unwrap();
        let src: String = s
            .conn
            .query_row("SELECT source FROM journal WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(src, "opening");
        assert!(
            enter_opening_balances(&s.conn, &ctx(ACCOUNTANT), s.company_a, "2026-10-31", good)
                .is_err()
        );
        approve_journal(&s.conn, &ctx(CONTROLLER), id, "").unwrap();
    }

    #[test]
    fn list_periods_shows_months_with_activity_and_this_month() {
        let s = sample();
        post(&s, "2026-10-10", 100);
        let list = list_periods(&s.conn, &ctx(CPA), s.company_a, 202612).unwrap();
        let months: Vec<u32> = list.iter().map(|p| p.period).collect();
        assert_eq!(months, vec![202612, OCT]);
        assert_eq!(list[1].checks_total, 9);
        assert!(list_periods(&s.conn, &ctx(MANAGER), s.company_a, 202612).is_err());
    }

    #[test]
    fn helpers() {
        assert_eq!(previous(202601), 202512);
        assert_eq!(previous(202611), 202610);
        assert!(valid_period(202613).is_err());
        assert_eq!(label(202603), "2026-03");
    }
}
