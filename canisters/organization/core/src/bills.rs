//! Vendors and bills with approval (#84; design doc module 8).
//!
//! Accountants (`ledger.draft` at the company) keep vendors with payment terms
//! and enter bills: vendor, the vendor's invoice number, date, location, lines
//! by expense account and the receipt from the files canister. A vendor credit
//! note is a bill of kind `credit`. A repeated vendor invoice number warns.
//!
//! A submitted bill is approved by someone else (maker-checker) who holds
//! `bills.approve` at its location or company and whose expense limit covers it
//! (design doc "Suggested approval limits": location manager $500, accountant
//! $2,500, controller $10,000, owner above). Approval posts it at once: each
//! expense line at the bill's location against accounts payable (2000); a
//! credit note the other way. Payments, partial ones too, post the paying
//! account against payables (`ledger.post`). Aging buckets what is still owed.

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::limits::{self, LimitKind};
use crate::{audit, files, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

pub const PAYABLE: &str = "2000";
/// Employee reimbursements payable: where a claim's bill is owed.
pub const REIMBURSABLE: &str = "2010";
/// A reimbursement bill is due a week after approval.
pub const REIMBURSE_TERMS_DAYS: i64 = 7;

/// The payable account a bill is owed on.
fn payable_code(b: &Bill) -> &'static str {
    if b.claim_id.is_some() {
        REIMBURSABLE
    } else {
        PAYABLE
    }
}
pub const MAX_LINES: usize = 50;
pub const MAX_TEXT_LEN: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bill,
    Credit,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Bill => "bill",
            Kind::Credit => "credit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Draft,
    Submitted,
    Posted,
    Paid,
    Void,
}

impl Status {
    fn from_key(k: &str) -> Status {
        match k {
            "submitted" => Status::Submitted,
            "posted" => Status::Posted,
            "paid" => Status::Paid,
            "void" => Status::Void,
            _ => Status::Draft,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vendor {
    pub id: Option<i64>,
    pub legal_entity_id: i64,
    pub name: String,
    pub email: Option<String>,
    pub terms_days: i64,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub account_id: i64,
    pub amount_cents: i64,
    pub memo: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillInput {
    pub legal_entity_id: i64,
    pub vendor_id: i64,
    pub kind: Kind,
    pub vendor_ref: Option<String>,
    pub bill_date: String,
    /// None: the bill date plus the vendor's terms.
    pub due_date: Option<String>,
    pub unit_id: i64,
    pub memo: Option<String>,
    pub file_id: Option<i64>,
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bill {
    pub id: i64,
    pub legal_entity_id: i64,
    pub vendor_id: i64,
    pub vendor_name: String,
    pub kind: Kind,
    pub vendor_ref: Option<String>,
    pub bill_date: String,
    pub due_date: String,
    pub unit_id: i64,
    pub memo: Option<String>,
    pub file_id: Option<i64>,
    pub claim_id: Option<i64>,
    pub total_cents: i64,
    pub paid_cents: i64,
    pub status: Status,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub journal_id: Option<i64>,
    pub lines: Vec<Line>,
    /// Another bill from this vendor has the same invoice number.
    pub duplicate_of: Option<i64>,
}

impl Bill {
    pub fn balance_cents(&self) -> i64 {
        self.total_cents - self.paid_cents
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AgingRow {
    pub vendor_id: i64,
    pub vendor_name: String,
    pub current_cents: i64,
    pub days_1_30_cents: i64,
    pub days_31_60_cents: i64,
    pub days_61_90_cents: i64,
    pub over_90_cents: i64,
}

// ---------------------------------------------------------------- helpers

fn text(v: &Option<String>, what: &str) -> CoreResult<Option<String>> {
    let Some(t) = v.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if t.chars().count() > MAX_TEXT_LEN || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} is up to {MAX_TEXT_LEN} characters"
        )));
    }
    Ok(Some(t.to_string()))
}

fn account_by_code(conn: &Connection, entity: i64, code: &str) -> CoreResult<i64> {
    conn.query_row(
        "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2 AND status = 'active'",
        (entity, code),
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::Invalid(format!("the company needs an active account {code}")))
}

fn account_type(conn: &Connection, entity: i64, id: i64) -> CoreResult<String> {
    conn.query_row(
        "SELECT account_type FROM account WHERE id = ?1 AND legal_entity_id = ?2 AND status = 'active'",
        (id, entity),
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::Invalid(format!("account {id} is not an active account of this company")))
}

fn unit_of(conn: &Connection, entity: i64, unit: i64) -> CoreResult<()> {
    let ok: Option<i64> = conn
        .query_row(
            "SELECT id FROM node WHERE id = ?1 AND (id = ?2 OR legal_entity_id = ?2)
                 AND status = 'active'",
            (unit, entity),
            |r| r.get(0),
        )
        .optional()?;
    ok.map(|_| ())
        .ok_or_else(|| CoreError::Invalid("pick a location of this company".into()))
}

fn day_number(date: &str) -> CoreResult<i64> {
    ledger::period_of(date).map_err(|_| CoreError::Invalid(format!("{date} is not YYYY-MM-DD")))?;
    crate::localtime::day_number(date)
        .ok_or_else(|| CoreError::Invalid(format!("{date} is not a date")))
}

fn date_of(day: i64) -> String {
    crate::localtime::add_days("1970-01-01", day).unwrap_or_default()
}

fn digest(b: &Bill) -> String {
    format!(
        "{}|{}|{:?}|{}|{}|{}|{}|{}|{:?}",
        b.vendor_id,
        b.kind.key(),
        b.vendor_ref,
        b.bill_date,
        b.unit_id,
        b.total_cents,
        b.paid_cents,
        match b.status {
            Status::Draft => "draft",
            Status::Submitted => "submitted",
            Status::Posted => "posted",
            Status::Paid => "paid",
            Status::Void => "void",
        },
        b.lines
            .iter()
            .map(|l| (l.account_id, l.amount_cents))
            .collect::<Vec<_>>()
    )
}

fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    before: Option<&Bill>,
    after: &Bill,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(after.unit_id)
        .record(&format!("bill:{}", after.id))
        .after(digest(after).as_bytes());
    if let Some(b) = before {
        e = e.before(digest(b).as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

// ---------------------------------------------------------------- vendors

pub fn save_vendor(conn: &Connection, ctx: &Ctx, v: &Vendor) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, v.legal_entity_id)?;
    let name = text(&Some(v.name.clone()), "a vendor name")?
        .ok_or_else(|| CoreError::Invalid("a vendor needs a name".into()))?;
    let email = text(&v.email, "an email")?;
    if email.as_deref().is_some_and(|e| !e.contains('@')) {
        return Err(CoreError::Invalid("that email doesn't look right".into()));
    }
    if !(0..=365).contains(&v.terms_days) {
        return Err(CoreError::Invalid("terms are 0 to 365 days".into()));
    }
    let clash: Option<i64> = conn
        .query_row(
            "SELECT id FROM vendor WHERE legal_entity_id = ?1 AND lower(name) = lower(?2)
                 AND archived = 0 AND id != ?3",
            rusqlite::params![v.legal_entity_id, name, v.id.unwrap_or(0)],
            |r| r.get(0),
        )
        .optional()?;
    if clash.is_some() && !v.archived {
        return Err(CoreError::Invalid(format!(
            "there is already a vendor named {name}"
        )));
    }
    let id = match v.id {
        None => {
            conn.execute(
                "INSERT INTO vendor (legal_entity_id, name, email, terms_days, archived, created_at_ns)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                rusqlite::params![v.legal_entity_id, name, email, v.terms_days, ctx.now_ns as i64],
            )?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            let n = conn.execute(
                "UPDATE vendor SET name = ?1, email = ?2, terms_days = ?3, archived = ?4
                 WHERE id = ?5 AND legal_entity_id = ?6",
                rusqlite::params![name, email, v.terms_days, v.archived, id, v.legal_entity_id],
            )?;
            if n == 0 {
                return Err(CoreError::NotFound(format!("vendor {id}")));
            }
            id
        }
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("vendor.save")
            .node(v.legal_entity_id)
            .record(&format!("vendor:{id}"))
            .after(format!("{name}|{email:?}|{}|{}", v.terms_days, v.archived).as_bytes()),
    )?;
    Ok(id)
}

pub fn vendors(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Vendor>> {
    if !access::allows(conn, ctx, cap::LEDGER_READ, entity) {
        access::authorize(conn, ctx, cap::BILLS_APPROVE, entity)?;
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, legal_entity_id, name, email, terms_days, archived FROM vendor
         WHERE legal_entity_id = ?1 AND person_id IS NULL ORDER BY archived, lower(name)",
    )?;
    let rows = stmt.query_map([entity], |r| {
        Ok(Vendor {
            id: Some(r.get(0)?),
            legal_entity_id: r.get(1)?,
            name: r.get(2)?,
            email: r.get(3)?,
            terms_days: r.get(4)?,
            archived: r.get::<_, i64>(5)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---------------------------------------------------------------- bills

fn load(conn: &Connection, id: i64) -> CoreResult<Bill> {
    let mut b = conn
        .query_row(
            "SELECT b.id, b.legal_entity_id, b.vendor_id, v.name, b.kind, b.vendor_ref, b.bill_date,
                 b.due_date, b.unit_id, b.memo, b.file_id, b.claim_id, b.total_cents, b.paid_cents,
                 b.status, b.created_by, b.approved_by, b.journal_id
             FROM bill b JOIN vendor v ON v.id = b.vendor_id WHERE b.id = ?1",
            [id],
            |r| {
                Ok(Bill {
                    id: r.get(0)?,
                    legal_entity_id: r.get(1)?,
                    vendor_id: r.get(2)?,
                    vendor_name: r.get(3)?,
                    kind: if r.get::<_, String>(4)? == "credit" {
                        Kind::Credit
                    } else {
                        Kind::Bill
                    },
                    vendor_ref: r.get(5)?,
                    bill_date: r.get(6)?,
                    due_date: r.get(7)?,
                    unit_id: r.get(8)?,
                    memo: r.get(9)?,
                    file_id: r.get(10)?,
                    claim_id: r.get(11)?,
                    total_cents: r.get(12)?,
                    paid_cents: r.get(13)?,
                    status: Status::from_key(&r.get::<_, String>(14)?),
                    created_by: r.get(15)?,
                    approved_by: r.get(16)?,
                    journal_id: r.get(17)?,
                    lines: Vec::new(),
                    duplicate_of: None,
                })
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("bill {id}")))?;
    let mut stmt = conn.prepare_cached(
        "SELECT account_id, amount_cents, memo FROM bill_line WHERE bill_id = ?1 ORDER BY id",
    )?;
    b.lines = stmt
        .query_map([id], |r| {
            Ok(Line {
                account_id: r.get(0)?,
                amount_cents: r.get(1)?,
                memo: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    b.duplicate_of = match &b.vendor_ref {
        Some(r) => conn
            .query_row(
                "SELECT id FROM bill WHERE vendor_id = ?1 AND lower(vendor_ref) = lower(?2)
                     AND id != ?3 AND status != 'void' AND kind = ?4 ORDER BY id LIMIT 1",
                rusqlite::params![b.vendor_id, r, id, b.kind.key()],
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    };
    Ok(b)
}

/// Notes that `who` entered, changed or submitted bill `id` (#190).
fn hand(conn: &Connection, id: i64, who: &str) -> CoreResult<()> {
    conn.prepare_cached("INSERT OR IGNORE INTO bill_hand (bill_id, principal) VALUES (?1, ?2)")?
        .execute(rusqlite::params![id, who])?;
    Ok(())
}

/// Whether `who` entered, changed or submitted the bill, so may not approve it.
fn had_a_hand(conn: &Connection, id: i64, created_by: &str, who: &str) -> CoreResult<bool> {
    if created_by == who {
        return Ok(true);
    }
    Ok(conn
        .prepare_cached("SELECT 1 FROM bill_hand WHERE bill_id = ?1 AND principal = ?2")?
        .exists(rusqlite::params![id, who])?)
}

fn write(
    conn: &Connection,
    ctx: &Ctx,
    id: Option<i64>,
    d: &BillInput,
    claim: Option<i64>,
) -> CoreResult<i64> {
    let entity = d.legal_entity_id;
    let (vendor_entity, terms, archived): (i64, i64, bool) = conn
        .query_row(
            "SELECT legal_entity_id, terms_days, archived FROM vendor WHERE id = ?1",
            [d.vendor_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("vendor {}", d.vendor_id)))?;
    if vendor_entity != entity || archived {
        return Err(CoreError::Invalid(
            "pick an active vendor of this company".into(),
        ));
    }
    unit_of(conn, entity, d.unit_id)?;
    let start = day_number(&d.bill_date)?;
    let due = match &d.due_date {
        Some(due) => {
            if day_number(due)? < start {
                return Err(CoreError::Invalid(
                    "the due date is before the bill date".into(),
                ));
            }
            due.clone()
        }
        None => date_of(start + terms),
    };
    if d.lines.is_empty() || d.lines.len() > MAX_LINES {
        return Err(CoreError::Invalid(format!(
            "a bill has 1 to {MAX_LINES} lines"
        )));
    }
    let mut total: i64 = 0;
    for l in &d.lines {
        if l.amount_cents <= 0 || l.amount_cents > ledger::MAX_LINE_CENTS {
            return Err(CoreError::Invalid("each line is more than $0".into()));
        }
        let t = account_type(conn, entity, l.account_id)?;
        if t != "expense" && t != "asset" {
            return Err(CoreError::Invalid(
                "bill lines go to an expense (or an asset you bought) account".into(),
            ));
        }
        text(&l.memo, "a line memo")?;
        total = total
            .checked_add(l.amount_cents)
            .filter(|t| *t <= ledger::MAX_LINE_CENTS)
            .ok_or_else(|| CoreError::Invalid("the bill total is too large".into()))?;
    }
    if let Some(f) = d.file_id {
        let file = files::get(conn, f)?;
        if !file.stored {
            return Err(CoreError::Invalid(
                "that receipt hasn't finished uploading".into(),
            ));
        }
        if file.owner != ctx.actor && !files::may_read(conn, ctx, &file)? {
            return Err(CoreError::Denied("attach a file you can open".into()));
        }
    }
    let vendor_ref = text(&d.vendor_ref, "the vendor's invoice number")?;
    let memo = text(&d.memo, "the memo")?;
    let id = match id {
        None => {
            conn.execute(
                "INSERT INTO bill (legal_entity_id, vendor_id, kind, vendor_ref, bill_date, due_date,
                     unit_id, memo, file_id, claim_id, total_cents, status, created_by,
                     created_at_ns, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'draft', ?12, ?13, ?13)",
                rusqlite::params![
                    entity,
                    d.vendor_id,
                    d.kind.key(),
                    vendor_ref,
                    &d.bill_date,
                    due,
                    d.unit_id,
                    memo,
                    d.file_id,
                    claim,
                    total,
                    &ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            let id = conn.last_insert_rowid();
            hand(conn, id, &ctx.actor)?;
            id
        }
        Some(id) => {
            hand(conn, id, &ctx.actor)?;
            conn.execute(
                "UPDATE bill SET vendor_id = ?1, kind = ?2, vendor_ref = ?3, bill_date = ?4,
                     due_date = ?5, unit_id = ?6, memo = ?7, file_id = ?8, total_cents = ?9,
                     updated_at_ns = ?10
                 WHERE id = ?11",
                rusqlite::params![
                    d.vendor_id,
                    d.kind.key(),
                    vendor_ref,
                    &d.bill_date,
                    due,
                    d.unit_id,
                    memo,
                    d.file_id,
                    total,
                    ctx.now_ns as i64,
                    id
                ],
            )?;
            conn.execute("DELETE FROM bill_line WHERE bill_id = ?1", [id])?;
            id
        }
    };
    for l in &d.lines {
        conn.execute(
            "INSERT INTO bill_line (bill_id, account_id, amount_cents, memo) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![id, l.account_id, l.amount_cents, text(&l.memo, "a line memo")?],
        )?;
    }
    Ok(id)
}

/// Enters a draft bill or credit note. The result flags a repeated vendor
/// invoice number (a warning, not a refusal).
pub fn create(conn: &Connection, ctx: &Ctx, d: &BillInput) -> CoreResult<Bill> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, d.legal_entity_id)?;
    let id = write(conn, ctx, None, d, None)?;
    let b = load(conn, id)?;
    event(conn, ctx, "bill.create", None, &b)?;
    Ok(b)
}

/// Creates and posts the bill that reimburses an approved expense claim (#85):
/// payable to the claimant (a vendor standing for them, made on first use) on
/// employee reimbursements payable, dated the day it's approved, with the
/// claim's receipt. The claimant counts as who entered it; the approver as who
/// approved it. Returns the bill id.
pub(crate) fn reimburse_claim(
    conn: &Connection,
    ctx: &Ctx,
    claim: &crate::claims::Claim,
) -> CoreResult<i64> {
    let entity = claim.company_id;
    let vendor: i64 = match conn
        .query_row(
            "SELECT id FROM vendor WHERE legal_entity_id = ?1 AND person_id = ?2",
            (entity, claim.person_id),
            |r| r.get(0),
        )
        .optional()?
    {
        Some(v) => {
            conn.execute("UPDATE vendor SET archived = 0 WHERE id = ?1", [v])?;
            v
        }
        None => {
            conn.execute(
                "INSERT INTO vendor (legal_entity_id, name, email, terms_days, archived, person_id, created_at_ns)
                 VALUES (?1, ?2, NULL, ?3, 0, ?4, ?5)",
                rusqlite::params![
                    entity,
                    &claim.person_name,
                    REIMBURSE_TERMS_DAYS,
                    claim.person_id,
                    ctx.now_ns as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    let tz: String = conn.query_row("SELECT time_zone FROM node WHERE id = ?1", [entity], |r| {
        r.get(0)
    })?;
    let input = BillInput {
        legal_entity_id: entity,
        vendor_id: vendor,
        kind: Kind::Bill,
        vendor_ref: Some(format!("Claim {}", claim.id)),
        bill_date: crate::localtime::local_date(ctx.now_ns, &tz),
        due_date: None,
        unit_id: claim.location_id,
        memo: Some(format!("{}: {}", claim.vendor, claim.account_name)),
        file_id: claim.file_id,
        lines: vec![Line {
            account_id: claim.account_id,
            amount_cents: claim.amount_cents,
            memo: Some(claim.vendor.clone()),
        }],
    };
    let id = write(conn, ctx, None, &input, Some(claim.id))?;
    let b = load(conn, id)?;
    let journal = post_journal(conn, ctx, &b)?;
    conn.execute(
        "UPDATE bill SET status = 'posted', created_by = ?1, approved_by = ?2, journal_id = ?3
         WHERE id = ?4",
        rusqlite::params![&claim.owner, &ctx.actor, journal, id],
    )?;
    event(conn, ctx, "bill.reimburse", None, &load(conn, id)?)?;
    Ok(id)
}

/// Changes a draft (or a submitted bill, which goes back to draft).
pub fn update(conn: &Connection, ctx: &Ctx, id: i64, d: &BillInput) -> CoreResult<Bill> {
    let before = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, before.legal_entity_id)?;
    if d.legal_entity_id != before.legal_entity_id {
        return Err(CoreError::Invalid("a bill stays with its company".into()));
    }
    if !matches!(before.status, Status::Draft | Status::Submitted) {
        return Err(CoreError::Invalid("a posted bill can't be changed".into()));
    }
    write(conn, ctx, Some(id), d, before.claim_id)?;
    conn.execute("UPDATE bill SET status = 'draft' WHERE id = ?1", [id])?;
    let after = load(conn, id)?;
    event(conn, ctx, "bill.edit", Some(&before), &after)?;
    Ok(after)
}

/// Sends a draft for approval.
pub fn submit(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let before = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, before.legal_entity_id)?;
    if before.status != Status::Draft {
        return Err(CoreError::Invalid("only a draft is submitted".into()));
    }
    hand(conn, id, &ctx.actor)?;
    conn.execute(
        "UPDATE bill SET status = 'submitted', updated_at_ns = ?1 WHERE id = ?2",
        rusqlite::params![ctx.now_ns as i64, id],
    )?;
    event(conn, ctx, "bill.submit", Some(&before), &load(conn, id)?)
}

/// Voids a bill that hasn't been posted.
pub fn void(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let before = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, before.legal_entity_id)?;
    if !matches!(before.status, Status::Draft | Status::Submitted) {
        return Err(CoreError::Invalid(
            "a posted bill is reversed with a credit note, not voided".into(),
        ));
    }
    conn.execute(
        "UPDATE bill SET status = 'void', updated_at_ns = ?1 WHERE id = ?2",
        rusqlite::params![ctx.now_ns as i64, id],
    )?;
    event(conn, ctx, "bill.void", Some(&before), &load(conn, id)?)
}

/// The caller's largest expense limit that applies at this place: over every
/// grant holding `bills.approve` at the place or its company. `Ok(None)` is no
/// limit; an error means no such grant.
pub fn approval_limit(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    unit: i64,
) -> CoreResult<Option<i64>> {
    limit_through(conn, ctx, cap::BILLS_APPROVE, entity, unit)
}

/// The caller's largest expense limit over their grants holding `capability`
/// at the place or its company. Limits are read now, so a change applies to
/// what is still waiting.
pub(crate) fn limit_through(
    conn: &Connection,
    ctx: &Ctx,
    capability: access::Cap,
    entity: i64,
    unit: i64,
) -> CoreResult<Option<i64>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let at_unit = access::ancestors(conn, unit)?;
    let at_company = access::ancestors(conn, entity)?;
    let mut best: Option<Option<i64>> = None;
    for g in &grants {
        let covers = g.role.has(capability)
            && (access::mode_covers(g.mode, capability, g.node_id, &at_unit)
                || access::mode_covers(g.mode, capability, g.node_id, &at_company));
        if !covers {
            continue;
        }
        let l = limits::limit_for(conn, entity, LimitKind::Expense, g.role)?;
        best = Some(match (best, l) {
            (Some(None), _) | (_, None) => None,
            (Some(Some(a)), Some(b)) => Some(a.max(b)),
            (None, Some(b)) => Some(b),
        });
    }
    best.ok_or_else(|| CoreError::Denied(format!("{} at node {unit}", capability.key)))
}

fn post_journal(conn: &Connection, ctx: &Ctx, b: &Bill) -> CoreResult<i64> {
    let ap = account_by_code(conn, b.legal_entity_id, payable_code(b))?;
    let credit = b.kind == Kind::Credit;
    let mut lines: Vec<LineInput> = b
        .lines
        .iter()
        .map(|l| LineInput {
            account_id: l.account_id,
            unit_id: b.unit_id,
            debit_cents: if credit { 0 } else { l.amount_cents },
            credit_cents: if credit { l.amount_cents } else { 0 },
            memo: l.memo.clone().unwrap_or_default(),
            business_line_id: None,
            program_id: None,
        })
        .collect();
    lines.push(LineInput {
        account_id: ap,
        unit_id: b.unit_id,
        debit_cents: if credit { b.total_cents } else { 0 },
        credit_cents: if credit { 0 } else { b.total_cents },
        memo: b.vendor_name.clone(),
        business_line_id: None,
        program_id: None,
    });
    let memo = format!(
        "{} {}{}",
        if credit { "Vendor credit" } else { "Bill" },
        b.vendor_name,
        b.vendor_ref
            .as_deref()
            .map(|r| format!(" #{r}"))
            .unwrap_or_default()
    );
    ledger::post_approved_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: b.legal_entity_id,
            entry_date: b.bill_date.clone(),
            memo,
            lines,
            submit: true,
        },
        "bill",
    )
}

/// Approves a submitted bill and posts it. Someone else than who entered it,
/// within their expense limit.
pub fn approve(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<i64> {
    let before = load(conn, id)?;
    let limit = approval_limit(conn, ctx, before.legal_entity_id, before.unit_id)?;
    if had_a_hand(conn, id, &before.created_by, &ctx.actor)? {
        return Err(CoreError::Denied(
            "a bill is approved by someone other than who entered, changed or submitted it".into(),
        ));
    }
    if before.status != Status::Submitted {
        return Err(CoreError::Invalid(
            "that bill is not waiting for approval".into(),
        ));
    }
    if limit.is_some_and(|l| before.total_cents > l) {
        return Err(CoreError::Denied(format!(
            "this bill is over your approval limit of {}",
            crate::invoices::money(limit.unwrap_or(0))
        )));
    }
    let journal = post_journal(conn, ctx, &before)?;
    conn.execute(
        "UPDATE bill SET status = 'posted', approved_by = ?1, journal_id = ?2, updated_at_ns = ?3
         WHERE id = ?4",
        rusqlite::params![&ctx.actor, journal, ctx.now_ns as i64, id],
    )?;
    event(conn, ctx, "bill.approve", Some(&before), &load(conn, id)?)?;
    Ok(journal)
}

/// Records a payment on a posted bill (partial is fine; more than owed is
/// refused) and posts it: payables against the paying account. Credit notes
/// are settled with a refund the same way.
pub fn record_payment(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    paid_on: &str,
    amount_cents: i64,
    account_id: i64,
) -> CoreResult<i64> {
    let before = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, before.legal_entity_id)?;
    if before.status != Status::Posted {
        return Err(CoreError::Invalid(
            "payments go on a posted bill with a balance".into(),
        ));
    }
    if amount_cents <= 0 || amount_cents > before.balance_cents() {
        return Err(CoreError::Invalid(format!(
            "the payment is more than $0 and at most the {} still owed",
            crate::invoices::money(before.balance_cents())
        )));
    }
    day_number(paid_on)?;
    let t = account_type(conn, before.legal_entity_id, account_id)?;
    if t != "asset" && t != "liability" {
        return Err(CoreError::Invalid(
            "pay from a bank, cash or card account".into(),
        ));
    }
    let ap = account_by_code(conn, before.legal_entity_id, payable_code(&before))?;
    let payables = [PAYABLE, REIMBURSABLE]
        .iter()
        .filter_map(|c| account_by_code(conn, before.legal_entity_id, c).ok())
        .collect::<Vec<_>>();
    if payables.contains(&account_id) {
        return Err(CoreError::Invalid(
            "pay from a bank, cash or card account, not accounts payable".into(),
        ));
    }
    let credit = before.kind == Kind::Credit;
    let line = |acct: i64, debit: bool| LineInput {
        account_id: acct,
        unit_id: before.unit_id,
        debit_cents: if debit { amount_cents } else { 0 },
        credit_cents: if debit { 0 } else { amount_cents },
        memo: before.vendor_name.clone(),
        business_line_id: None,
        program_id: None,
    };
    let journal = ledger::post_subledger_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: before.legal_entity_id,
            entry_date: paid_on.to_string(),
            memo: format!(
                "{} {}",
                if credit { "Refund from" } else { "Payment to" },
                before.vendor_name
            ),
            lines: vec![line(ap, !credit), line(account_id, credit)],
            submit: true,
        },
        "bill_payment",
    )?;
    conn.execute(
        "INSERT INTO bill_payment (bill_id, paid_on, amount_cents, account_id, journal_id,
             created_by, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            id,
            paid_on,
            amount_cents,
            account_id,
            journal,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    conn.execute(
        "UPDATE bill SET paid_cents = paid_cents + ?1,
             status = CASE WHEN paid_cents + ?1 >= total_cents THEN 'paid' ELSE status END,
             updated_at_ns = ?2
         WHERE id = ?3",
        rusqlite::params![amount_cents, ctx.now_ns as i64, id],
    )?;
    let after = load(conn, id)?;
    event(conn, ctx, "bill.pay", Some(&before), &after)?;
    if let (Status::Paid, Some(claim)) = (after.status, after.claim_id) {
        crate::claims::mark_reimbursed(conn, ctx, claim)?;
    }
    Ok(journal)
}

/// One bill, for book readers and approvers at its place.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Bill> {
    let b = load(conn, id)?;
    if access::allows(conn, ctx, cap::LEDGER_READ, b.legal_entity_id)
        || approval_limit(conn, ctx, b.legal_entity_id, b.unit_id).is_ok()
    {
        return Ok(b);
    }
    Err(CoreError::Denied(
        "bills are for the books team and approvers".into(),
    ))
}

/// A company's bills (newest first, up to 500), or only those waiting for the
/// caller's approval.
pub fn list(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    waiting_for_me: bool,
) -> CoreResult<Vec<Bill>> {
    let reader = access::allows(conn, ctx, cap::LEDGER_READ, entity);
    let mut stmt = conn.prepare_cached(
        "SELECT id FROM bill WHERE legal_entity_id = ?1 AND (?2 = 0 OR status = 'submitted')
         ORDER BY id DESC LIMIT 500",
    )?;
    let ids = stmt
        .query_map(rusqlite::params![entity, waiting_for_me], |r| {
            r.get::<_, i64>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for id in ids {
        let b = load(conn, id)?;
        let limit = approval_limit(conn, ctx, entity, b.unit_id);
        if waiting_for_me {
            let fits = matches!(limit, Ok(l) if l.is_none_or(|l| b.total_cents <= l));
            if fits && !had_a_hand(conn, b.id, &b.created_by, &ctx.actor)? {
                out.push(b);
            }
        } else if reader || limit.is_ok() {
            out.push(b);
        }
    }
    if !reader && out.is_empty() && !waiting_for_me {
        access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    }
    Ok(out)
}

/// What is still owed to each vendor on `today`, by days past due.
pub fn aging(conn: &Connection, ctx: &Ctx, entity: i64, today: &str) -> CoreResult<Vec<AgingRow>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let now = day_number(today)?;
    let mut stmt = conn.prepare_cached(
        "SELECT b.vendor_id, v.name, b.due_date, b.kind, b.total_cents - b.paid_cents
         FROM bill b JOIN vendor v ON v.id = b.vendor_id
         WHERE b.legal_entity_id = ?1 AND b.status = 'posted'
         ORDER BY lower(v.name)",
    )?;
    let rows = stmt
        .query_map([entity], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out: Vec<AgingRow> = Vec::new();
    for (vendor, name, due, kind, owed) in rows {
        let owed = if kind == "credit" { -owed } else { owed };
        let late = now - day_number(&due)?;
        if out.last().is_none_or(|r| r.vendor_id != vendor) {
            out.push(AgingRow {
                vendor_id: vendor,
                vendor_name: name,
                ..AgingRow::default()
            });
        }
        let r = out.last_mut().expect("pushed");
        match late {
            i64::MIN..=0 => r.current_cents += owed,
            1..=30 => r.days_1_30_cents += owed,
            31..=60 => r.days_31_60_cents += owed,
            61..=90 => r.days_61_90_cents += owed,
            _ => r.over_90_cents += owed,
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, Sample, ACCOUNTANT, CONTROLLER, MANAGER, OWNER, STAFF};

    /// 2026-12-11.
    const NOW: u64 = 1_797_000_000_000_000_000;

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: NOW,
        }
    }

    fn account(s: &Sample, code: &str) -> i64 {
        account_by_code(&s.conn, s.company_a, code).unwrap()
    }

    fn expense(s: &Sample) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense'
                 ORDER BY code LIMIT 1",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn vendor(s: &Sample) -> i64 {
        save_vendor(
            &s.conn,
            &at(ACCOUNTANT),
            &Vendor {
                id: None,
                legal_entity_id: s.company_a,
                name: "Fresh Produce Co".into(),
                email: None,
                terms_days: 30,
                archived: false,
            },
        )
        .unwrap()
    }

    fn bill(s: &Sample, v: i64, cents: i64, r: &str) -> BillInput {
        BillInput {
            legal_entity_id: s.company_a,
            vendor_id: v,
            kind: Kind::Bill,
            vendor_ref: Some(r.into()),
            bill_date: "2026-12-01".into(),
            due_date: None,
            unit_id: s.location_1,
            memo: None,
            file_id: None,
            lines: vec![Line {
                account_id: expense(s),
                amount_cents: cents,
                memo: None,
            }],
        }
    }

    fn entered(s: &Sample, v: i64, cents: i64, r: &str) -> i64 {
        let b = create(&s.conn, &at(ACCOUNTANT), &bill(s, v, cents, r)).unwrap();
        submit(&s.conn, &at(ACCOUNTANT), b.id).unwrap();
        b.id
    }

    fn balance(s: &Sample, account: i64, unit: i64) -> i64 {
        s.conn
            .query_row(
                "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                 JOIN journal j ON j.id = l.journal_id
                 WHERE l.account_id = ?1 AND l.unit_id = ?2 AND j.status = 'posted'",
                (account, unit),
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn an_approved_bill_posts_payables_and_the_expense_at_its_location() {
        let s = sample();
        let v = vendor(&s);
        let id = entered(&s, v, 40_000, "INV-1");
        assert_eq!(
            load(&s.conn, id).unwrap().due_date,
            "2026-12-31",
            "30-day terms"
        );
        // Maker-checker: whoever entered it can't approve it.
        assert!(matches!(
            approve(&s.conn, &at(ACCOUNTANT), id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            approve(&s.conn, &at(STAFF), id),
            Err(CoreError::Denied(_))
        ));
        approve(&s.conn, &at(MANAGER), id).unwrap();
        let b = load(&s.conn, id).unwrap();
        assert_eq!(b.status, Status::Posted);
        assert_eq!(balance(&s, expense(&s), s.location_1), 40_000);
        assert_eq!(balance(&s, account(&s, PAYABLE), s.location_1), -40_000);
        // A partial payment, then the rest; more than owed is refused.
        let bank = account(&s, "1000");
        record_payment(&s.conn, &at(ACCOUNTANT), id, "2026-12-05", 15_000, bank).unwrap();
        assert!(record_payment(&s.conn, &at(ACCOUNTANT), id, "2026-12-06", 30_000, bank).is_err());
        record_payment(&s.conn, &at(ACCOUNTANT), id, "2026-12-06", 25_000, bank).unwrap();
        assert_eq!(load(&s.conn, id).unwrap().status, Status::Paid);
        assert_eq!(balance(&s, account(&s, PAYABLE), s.location_1), 0);
    }

    #[test]
    fn whoever_changed_or_submitted_a_bill_cannot_approve_it() {
        let s = sample();
        let v = vendor(&s);
        let other = "accountant-2-principal";
        crate::fixture::give(
            &s.conn,
            crate::fixture::ADMIN,
            other,
            crate::access::Role::Accountant,
            s.company_a,
            crate::access::Mode::Operate,
        );
        let b = create(&s.conn, &at(ACCOUNTANT), &bill(&s, v, 4_000, "INV-9")).unwrap();
        // Someone else rewrites the draft and sends it for approval (#190).
        update(&s.conn, &at(other), b.id, &bill(&s, v, 249_900, "INV-9")).unwrap();
        submit(&s.conn, &at(other), b.id).unwrap();
        assert!(matches!(
            approve(&s.conn, &at(other), b.id),
            Err(CoreError::Denied(_))
        ));
        assert!(list(&s.conn, &at(other), s.company_a, true)
            .unwrap()
            .is_empty());
        // Nor the person who entered it; a third person within their limit can.
        assert!(approve(&s.conn, &at(ACCOUNTANT), b.id).is_err());
        approve(&s.conn, &at(OWNER), b.id).unwrap();
        // Submitting someone else's draft counts too.
        let c = create(&s.conn, &at(ACCOUNTANT), &bill(&s, v, 4_000, "INV-10")).unwrap();
        submit(&s.conn, &at(other), c.id).unwrap();
        assert!(approve(&s.conn, &at(other), c.id).is_err());
        approve(&s.conn, &at(MANAGER), c.id).unwrap();
    }

    #[test]
    fn approval_limits_decide_who_can_approve() {
        let s = sample();
        let v = vendor(&s);
        // $600 is over the location manager's $500.
        let id = entered(&s, v, 60_000, "INV-2");
        assert!(matches!(
            approve(&s.conn, &at(MANAGER), id),
            Err(CoreError::Denied(_))
        ));
        assert!(list(&s.conn, &at(MANAGER), s.company_a, true)
            .unwrap()
            .is_empty());
        assert_eq!(
            list(&s.conn, &at(CONTROLLER), s.company_a, true)
                .unwrap()
                .len(),
            1
        );
        approve(&s.conn, &at(CONTROLLER), id).unwrap();
        // $20,000 needs the owner.
        let big = entered(&s, v, 2_000_000, "INV-3");
        assert!(approve(&s.conn, &at(CONTROLLER), big).is_err());
        approve(&s.conn, &at(OWNER), big).unwrap();
    }

    #[test]
    fn a_repeated_vendor_invoice_number_warns() {
        let s = sample();
        let v = vendor(&s);
        let first = create(&s.conn, &at(ACCOUNTANT), &bill(&s, v, 1_000, "A-77")).unwrap();
        assert_eq!(first.duplicate_of, None);
        let again = create(&s.conn, &at(ACCOUNTANT), &bill(&s, v, 1_000, "a-77")).unwrap();
        assert_eq!(again.duplicate_of, Some(first.id));
        // Voiding the first clears the warning.
        void(&s.conn, &at(ACCOUNTANT), first.id).unwrap();
        assert_eq!(load(&s.conn, again.id).unwrap().duplicate_of, None);
    }

    #[test]
    fn a_credit_note_reverses_and_aging_buckets_what_is_owed() {
        let s = sample();
        let v = vendor(&s);
        let id = entered(&s, v, 10_000, "INV-4");
        approve(&s.conn, &at(MANAGER), id).unwrap();
        let credit = create(
            &s.conn,
            &at(ACCOUNTANT),
            &BillInput {
                kind: Kind::Credit,
                ..bill(&s, v, 2_500, "CN-1")
            },
        )
        .unwrap();
        submit(&s.conn, &at(ACCOUNTANT), credit.id).unwrap();
        approve(&s.conn, &at(MANAGER), credit.id).unwrap();
        assert_eq!(balance(&s, account(&s, PAYABLE), s.location_1), -7_500);
        // Due 2026-12-31: current on the 20th, 31 to 60 days late on Feb 15.
        let now = aging(&s.conn, &at(ACCOUNTANT), s.company_a, "2026-12-20").unwrap();
        assert_eq!(now[0].current_cents, 7_500);
        let later = aging(&s.conn, &at(ACCOUNTANT), s.company_a, "2027-02-15").unwrap();
        assert_eq!(later[0].days_31_60_cents, 7_500);
        assert!(aging(&s.conn, &at(STAFF), s.company_a, "2026-12-20").is_err());
        // A posted bill can't be changed or voided.
        assert!(void(&s.conn, &at(ACCOUNTANT), id).is_err());
        assert!(update(&s.conn, &at(ACCOUNTANT), id, &bill(&s, v, 1, "x")).is_err());
    }

    #[test]
    fn vendors_and_lines_are_checked() {
        let s = sample();
        let v = vendor(&s);
        let dup = Vendor {
            id: None,
            legal_entity_id: s.company_a,
            name: "fresh produce co".into(),
            email: None,
            terms_days: 15,
            archived: false,
        };
        assert!(save_vendor(&s.conn, &at(ACCOUNTANT), &dup).is_err());
        assert!(save_vendor(
            &s.conn,
            &at(STAFF),
            &Vendor {
                name: "X".into(),
                ..dup.clone()
            }
        )
        .is_err());
        let mut b = bill(&s, v, 1_000, "Z");
        b.lines[0].account_id = account(&s, PAYABLE);
        assert!(
            create(&s.conn, &at(ACCOUNTANT), &b).is_err(),
            "lines go to expenses"
        );
        assert!(create(
            &s.conn,
            &at(ACCOUNTANT),
            &BillInput {
                unit_id: s.location_3,
                ..bill(&s, v, 1, "Z")
            }
        )
        .is_err());
        assert!(create(
            &s.conn,
            &at(ACCOUNTANT),
            &BillInput {
                lines: vec![],
                ..bill(&s, v, 1, "Z")
            }
        )
        .is_err());
        assert!(create(&s.conn, &at(MANAGER), &bill(&s, v, 1_000, "Z")).is_err());
    }
}
