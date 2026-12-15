//! Expense claims with receipt photos (#83; design doc module 6, mockup boards
//! 5 and 23).
//!
//! A person in the team directory claims money they spent for work: amount,
//! date, vendor, category (an expense account of the company), optional client,
//! the location (one of their current job places) and a receipt from the files
//! canister. They keep a draft, then submit it. A receipt is required over $75.
//! Only the claimant and reviewers (`claims.review` at the location or its
//! company) see a claim; a reviewer sends it back with a note or approves it
//! (#85). An approval within the reviewer's expense limit is final and creates
//! the reimbursement bill; above it, the approval is kept and the claim waits
//! for someone with a higher limit. The same receipt on two claims is flagged.
//! Amounts are US dollars only.

use crate::access::{self, cap};
use crate::{audit, bills, files, ledger, people, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// A receipt is required above this ($75).
pub const RECEIPT_REQUIRED_OVER_CENTS: i64 = 7_500;
pub const MAX_AMOUNT_CENTS: i64 = 10_000_000;
pub const MAX_TEXT_LEN: usize = 300;
pub const MAX_VENDOR_LEN: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Draft,
    Submitted,
    SentBack,
    Approved,
    Rejected,
    Reimbursed,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Submitted => "submitted",
            Status::SentBack => "sent_back",
            Status::Approved => "approved",
            Status::Rejected => "rejected",
            Status::Reimbursed => "reimbursed",
        }
    }
    fn from_key(k: &str) -> Status {
        match k {
            "submitted" => Status::Submitted,
            "sent_back" => Status::SentBack,
            "approved" => Status::Approved,
            "rejected" => Status::Rejected,
            "reimbursed" => Status::Reimbursed,
            _ => Status::Draft,
        }
    }
    /// The claimant may still change it.
    fn editable(self) -> bool {
        matches!(self, Status::Draft | Status::SentBack)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClaimInput {
    /// None for a new draft.
    pub id: Option<i64>,
    pub location_id: i64,
    pub spent_on: String,
    pub vendor: String,
    pub amount_cents: i64,
    pub account_id: i64,
    pub client_id: Option<i64>,
    pub note: Option<String>,
    pub file_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub id: i64,
    pub person_id: i64,
    pub person_name: String,
    pub company_id: i64,
    pub location_id: i64,
    pub spent_on: String,
    pub vendor: String,
    pub amount_cents: i64,
    pub account_id: i64,
    pub account_name: String,
    pub client_id: Option<i64>,
    pub note: Option<String>,
    pub file_id: Option<i64>,
    pub status: Status,
    pub decision_note: Option<String>,
    /// Another open claim uses the same receipt.
    pub duplicate_receipt_of: Option<i64>,
    pub mine: bool,
    /// The claimant's principal.
    pub owner: String,
    /// Approvals so far, oldest first.
    pub approvals: Vec<Approval>,
    /// The reimbursement bill, once approved.
    pub bill_id: Option<i64>,
}

/// One reviewer's approval of a claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    pub by: String,
    /// Their limit then; None is no limit.
    pub limit_cents: Option<i64>,
    pub at_ns: u64,
}

/// An expense account a claim can go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub account_id: i64,
    pub code: String,
    pub name: String,
}

const SELECT: &str = "SELECT c.id, c.person_id, p.display_name, c.company_id, c.location_id,
        c.spent_on, c.vendor, c.amount_cents, c.account_id, a.name, c.client_id, c.note,
        c.file_id, c.status, c.decision_note, c.owner_principal, c.bill_id
     FROM claim c JOIN person p ON p.id = c.person_id JOIN account a ON a.id = c.account_id";

fn row(conn: &Connection, ctx: &Ctx, r: &rusqlite::Row<'_>) -> rusqlite::Result<Claim> {
    let id: i64 = r.get(0)?;
    let file_id: Option<i64> = r.get(12)?;
    let duplicate = match file_id {
        Some(f) => conn
            .query_row(
                "SELECT id FROM claim WHERE file_id = ?1 AND id != ?2
                     AND status NOT IN ('rejected', 'draft') ORDER BY id LIMIT 1",
                rusqlite::params![f, id],
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    };
    let mut stmt = conn.prepare_cached(
        "SELECT approver, limit_cents, at_ns FROM claim_approval WHERE claim_id = ?1
         ORDER BY at_ns, approver",
    )?;
    let approvals = stmt
        .query_map([id], |r| {
            Ok(Approval {
                by: r.get(0)?,
                limit_cents: r.get(1)?,
                at_ns: r.get::<_, i64>(2)? as u64,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let owner: String = r.get(15)?;
    Ok(Claim {
        id,
        person_id: r.get(1)?,
        person_name: r.get(2)?,
        company_id: r.get(3)?,
        location_id: r.get(4)?,
        spent_on: r.get(5)?,
        vendor: r.get(6)?,
        amount_cents: r.get(7)?,
        account_id: r.get(8)?,
        account_name: r.get(9)?,
        client_id: r.get(10)?,
        note: r.get(11)?,
        file_id,
        status: Status::from_key(&r.get::<_, String>(13)?),
        decision_note: r.get(14)?,
        duplicate_receipt_of: duplicate,
        mine: owner == ctx.actor,
        owner,
        approvals,
        bill_id: r.get(16)?,
    })
}

fn load(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Claim> {
    conn.query_row(&format!("{SELECT} WHERE c.id = ?1"), [id], |r| {
        row(conn, ctx, r)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("claim {id}")))
}

fn digest(c: &Claim) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}|{:?}|{}|{:?}",
        c.location_id,
        c.spent_on,
        c.vendor,
        c.amount_cents,
        c.account_id,
        c.status.key(),
        c.client_id,
        c.file_id,
        c.person_id,
        c.decision_note,
        c.approvals.len(),
        c.bill_id
    )
}

fn event(
    conn: &Connection,
    ctx: &Ctx,
    action: &str,
    before: Option<&Claim>,
    after: &Claim,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(after.location_id)
        .record(&format!("claim:{}", after.id))
        .after(digest(after).as_bytes());
    if let Some(b) = before {
        e = e.before(digest(b).as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

fn text(v: &Option<String>, max: usize, what: &str) -> CoreResult<Option<String>> {
    let Some(t) = v.as_deref().map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if t.chars().count() > max || t.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "{what} is up to {max} characters"
        )));
    }
    Ok(Some(t.to_string()))
}

/// May the caller review claims at this location? A grant at the location or
/// at its company (an accountant works at the company).
pub fn may_review(conn: &Connection, ctx: &Ctx, location: i64, company: i64) -> bool {
    access::allows(conn, ctx, cap::CLAIMS_REVIEW, location)
        || access::allows(conn, ctx, cap::CLAIMS_REVIEW, company)
}

/// May the caller open this receipt because it is on a claim they review?
pub fn may_read_receipt(conn: &Connection, ctx: &Ctx, file_id: i64) -> CoreResult<bool> {
    let mut stmt = conn.prepare_cached(
        "SELECT location_id, company_id FROM claim WHERE file_id = ?1 AND status != 'draft'",
    )?;
    let places = stmt
        .query_map([file_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(places.iter().any(|(l, c)| may_review(conn, ctx, *l, *c)))
}

fn me(conn: &Connection, ctx: &Ctx) -> CoreResult<(i64, Vec<people::Job>)> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?
        .map(|(id, _, jobs)| (id, jobs))
        .ok_or_else(|| {
            CoreError::Invalid("you are not in the team directory yet; ask HR to add you".into())
        })
}

/// Expense accounts of the company a location belongs to, for the category
/// picker: a place the caller works, or one they review.
pub fn categories(conn: &Connection, ctx: &Ctx, location_id: i64) -> CoreResult<Vec<Category>> {
    let (_, jobs) = me(conn, ctx)?;
    let company_id = match jobs.iter().find(|j| j.place() == location_id) {
        Some(j) => j.company_id,
        None => {
            access::authorize(conn, ctx, cap::CLAIMS_REVIEW, location_id)?;
            conn.query_row(
                "SELECT coalesce(legal_entity_id, id) FROM node WHERE id = ?1",
                [location_id],
                |r| r.get(0),
            )?
        }
    };
    let mut stmt = conn.prepare_cached(
        "SELECT id, code, name FROM account
         WHERE legal_entity_id = ?1 AND account_type = 'expense' AND status = 'active'
         ORDER BY code",
    )?;
    let rows = stmt.query_map([company_id], |r| {
        Ok(Category {
            account_id: r.get(0)?,
            code: r.get(1)?,
            name: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Saves a draft (new, or an editable one of the caller's). Returns its id.
pub fn save(conn: &Connection, ctx: &Ctx, input: &ClaimInput) -> CoreResult<i64> {
    let (person, jobs) = me(conn, ctx)?;
    let job = jobs
        .iter()
        .find(|j| j.place() == input.location_id)
        .ok_or_else(|| CoreError::Invalid("pick one of the places you work".into()))?;
    let company = job.company_id;
    ledger::period_of(&input.spent_on)
        .map_err(|_| CoreError::Invalid("the date is YYYY-MM-DD".into()))?;
    let today = crate::localtime::local_date(ctx.now_ns, "Pacific/Kiritimati");
    if input.spent_on.as_str() > today.as_str() {
        return Err(CoreError::Invalid("the date can't be in the future".into()));
    }
    let vendor = text(&Some(input.vendor.clone()), MAX_VENDOR_LEN, "the vendor")?
        .ok_or_else(|| CoreError::Invalid("say where you spent it".into()))?;
    if input.amount_cents <= 0 || input.amount_cents > MAX_AMOUNT_CENTS {
        return Err(CoreError::Invalid("the amount is $0.01 to $100,000".into()));
    }
    let note = text(&input.note, MAX_TEXT_LEN, "the note")?;
    let ok_account: Option<i64> = conn
        .query_row(
            "SELECT id FROM account WHERE id = ?1 AND legal_entity_id = ?2
                 AND account_type = 'expense' AND status = 'active'",
            rusqlite::params![input.account_id, company],
            |r| r.get(0),
        )
        .optional()?;
    if ok_account.is_none() {
        return Err(CoreError::Invalid("pick a category".into()));
    }
    if let Some(c) = input.client_id {
        // Only a client of the claim's company (#204).
        let ok: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM client WHERE id = ?1 AND legal_entity_id = ?2)",
            (c, company),
            |r| r.get(0),
        )?;
        if !ok {
            return Err(CoreError::Invalid("pick a client of this company".into()));
        }
    }
    if let Some(f) = input.file_id {
        let file = files::get(conn, f)?;
        if file.owner != ctx.actor {
            return Err(CoreError::Denied("attach a receipt you uploaded".into()));
        }
        if !file.stored {
            return Err(CoreError::Invalid(
                "that receipt hasn't finished uploading".into(),
            ));
        }
    }
    match input.id {
        None => {
            conn.execute(
                "INSERT INTO claim (person_id, owner_principal, company_id, location_id, spent_on,
                     vendor, amount_cents, account_id, client_id, note, file_id, status,
                     created_at_ns, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'draft', ?12, ?12)",
                rusqlite::params![
                    person,
                    &ctx.actor,
                    company,
                    input.location_id,
                    &input.spent_on,
                    vendor,
                    input.amount_cents,
                    input.account_id,
                    input.client_id,
                    note,
                    input.file_id,
                    ctx.now_ns as i64
                ],
            )?;
            let id = conn.last_insert_rowid();
            event(conn, ctx, "claim.draft", None, &load(conn, ctx, id)?)?;
            Ok(id)
        }
        Some(id) => {
            let before = load(conn, ctx, id)?;
            if !before.mine {
                return Err(CoreError::Denied(
                    "only the claimant changes a claim".into(),
                ));
            }
            if !before.status.editable() {
                return Err(CoreError::Invalid(
                    "a submitted claim can't be changed".into(),
                ));
            }
            conn.execute(
                "UPDATE claim SET company_id = ?1, location_id = ?2, spent_on = ?3, vendor = ?4,
                     amount_cents = ?5, account_id = ?6, client_id = ?7, note = ?8, file_id = ?9,
                     updated_at_ns = ?10
                 WHERE id = ?11",
                rusqlite::params![
                    company,
                    input.location_id,
                    &input.spent_on,
                    vendor,
                    input.amount_cents,
                    input.account_id,
                    input.client_id,
                    note,
                    input.file_id,
                    ctx.now_ns as i64,
                    id
                ],
            )?;
            event(
                conn,
                ctx,
                "claim.edit",
                Some(&before),
                &load(conn, ctx, id)?,
            )?;
            Ok(id)
        }
    }
}

/// Submits the caller's draft (or a claim sent back). A receipt is required over
/// $75. Returns the claim, which flags a receipt already on another claim.
pub fn submit(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Claim> {
    me(conn, ctx)?;
    let before = load(conn, ctx, id)?;
    if !before.mine {
        return Err(CoreError::Denied(
            "only the claimant submits a claim".into(),
        ));
    }
    if !before.status.editable() {
        return Err(CoreError::Invalid("that claim is already submitted".into()));
    }
    if before.amount_cents > RECEIPT_REQUIRED_OVER_CENTS && before.file_id.is_none() {
        return Err(CoreError::Invalid(
            "a receipt is required for claims over $75".into(),
        ));
    }
    conn.execute("DELETE FROM claim_approval WHERE claim_id = ?1", [id])?;
    conn.execute(
        "UPDATE claim SET status = 'submitted', submitted_at_ns = ?1, updated_at_ns = ?1,
             decided_by = NULL, decided_at_ns = NULL
         WHERE id = ?2",
        rusqlite::params![ctx.now_ns as i64, id],
    )?;
    let after = load(conn, ctx, id)?;
    event(conn, ctx, "claim.submit", Some(&before), &after)?;
    Ok(after)
}

/// Deletes the caller's draft.
pub fn delete_draft(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let before = load(conn, ctx, id)?;
    if !before.mine {
        return Err(CoreError::Denied(
            "only the claimant deletes a draft".into(),
        ));
    }
    if before.status != Status::Draft {
        return Err(CoreError::Invalid("only a draft is deleted".into()));
    }
    conn.execute("DELETE FROM claim WHERE id = ?1", [id])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("claim.delete")
            .node(before.location_id)
            .record(&format!("claim:{id}"))
            .before(digest(&before).as_bytes()),
    )
    .map(|_| ())
}

/// One claim: the claimant's own, or one the caller reviews.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Claim> {
    let c = load(conn, ctx, id)?;
    if c.mine || (c.status != Status::Draft && may_review(conn, ctx, c.location_id, c.company_id)) {
        return Ok(c);
    }
    Err(CoreError::Denied(
        "only the claimant and reviewers see a claim".into(),
    ))
}

/// The caller's own claims, newest first.
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Claim>> {
    me(conn, ctx)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE c.owner_principal = ?1 ORDER BY c.id DESC LIMIT 200"
    ))?;
    let rows = stmt.query_map([&ctx.actor], |r| row(conn, ctx, r))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Submitted claims the caller reviews, oldest first. Never their own, nor
/// ones they already approved that wait for a higher limit.
pub fn to_review(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Claim>> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE c.status = 'submitted' AND c.owner_principal != ?1
             AND NOT EXISTS (SELECT 1 FROM claim_approval x
                             WHERE x.claim_id = c.id AND x.approver = ?1)
         ORDER BY c.id"
    ))?;
    let all = stmt
        .query_map([&ctx.actor], |r| row(conn, ctx, r))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(all
        .into_iter()
        .filter(|c| may_review(conn, ctx, c.location_id, c.company_id))
        .collect())
}

/// A reviewer sends a submitted claim back with a note. Never their own.
pub fn send_back(conn: &Connection, ctx: &Ctx, id: i64, note: &str) -> CoreResult<()> {
    let before = load(conn, ctx, id)?;
    if !may_review(conn, ctx, before.location_id, before.company_id) {
        access::authorize(conn, ctx, cap::CLAIMS_REVIEW, before.location_id)?;
    }
    if before.mine {
        return Err(CoreError::Denied(
            "your own claim is reviewed by someone else".into(),
        ));
    }
    if before.status != Status::Submitted {
        return Err(CoreError::Invalid(
            "that claim is not waiting for review".into(),
        ));
    }
    let n = text(&Some(note.to_string()), MAX_TEXT_LEN, "the note")?
        .ok_or_else(|| CoreError::Invalid("say what to fix when you send it back".into()))?;
    conn.execute(
        "UPDATE claim SET status = 'sent_back', decision_note = ?1, decided_by = ?2,
             decided_at_ns = ?3, updated_at_ns = ?3
         WHERE id = ?4",
        rusqlite::params![n, &ctx.actor, ctx.now_ns as i64, id],
    )?;
    let after = load(conn, ctx, id)?;
    event(conn, ctx, "claim.send_back", Some(&before), &after)
}

/// A reviewer approves a submitted claim. Never their own, and once each.
/// Within their expense limit (read now) the claim is approved and its
/// reimbursement bill is created and posted; above it, the approval is kept
/// and the claim waits for someone with a higher limit.
pub fn approve(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Claim> {
    let before = load(conn, ctx, id)?;
    if !may_review(conn, ctx, before.location_id, before.company_id) {
        access::authorize(conn, ctx, cap::CLAIMS_REVIEW, before.location_id)?;
    }
    if before.mine {
        return Err(CoreError::Denied(
            "your own claim is approved by someone else".into(),
        ));
    }
    if before.status != Status::Submitted {
        return Err(CoreError::Invalid(
            "that claim is not waiting for review".into(),
        ));
    }
    if before.approvals.iter().any(|a| a.by == ctx.actor) {
        return Err(CoreError::Invalid(
            "you already approved it; it waits for a higher limit".into(),
        ));
    }
    let limit = bills::limit_through(
        conn,
        ctx,
        cap::CLAIMS_REVIEW,
        before.company_id,
        before.location_id,
    )?;
    conn.execute(
        "INSERT INTO claim_approval (claim_id, approver, limit_cents, at_ns) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, &ctx.actor, limit, ctx.now_ns as i64],
    )?;
    let within = limit.is_none_or(|l| before.amount_cents <= l);
    if within {
        conn.execute(
            "UPDATE claim SET status = 'approved', decided_by = ?1, decided_at_ns = ?2,
                 updated_at_ns = ?2, decision_note = NULL
             WHERE id = ?3",
            rusqlite::params![&ctx.actor, ctx.now_ns as i64, id],
        )?;
        let approved = load(conn, ctx, id)?;
        let bill = bills::reimburse_claim(conn, ctx, &approved)?;
        conn.execute("UPDATE claim SET bill_id = ?1 WHERE id = ?2", (bill, id))?;
    } else {
        conn.execute(
            "UPDATE claim SET updated_at_ns = ?1 WHERE id = ?2",
            rusqlite::params![ctx.now_ns as i64, id],
        )?;
    }
    let after = load(conn, ctx, id)?;
    let action = if within {
        "claim.approve"
    } else {
        "claim.approve_step"
    };
    event(conn, ctx, action, Some(&before), &after)?;
    Ok(after)
}

/// Its reimbursement bill was paid in full.
pub(crate) fn mark_reimbursed(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let before = load(conn, ctx, id)?;
    if before.status != Status::Approved {
        return Ok(());
    }
    conn.execute(
        "UPDATE claim SET status = 'reimbursed', updated_at_ns = ?1 WHERE id = ?2",
        rusqlite::params![ctx.now_ns as i64, id],
    )?;
    event(
        conn,
        ctx,
        "claim.reimburse",
        Some(&before),
        &load(conn, ctx, id)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::catalogs::PayType;
    use crate::files::{Kind, UploadRequest};
    use crate::fixture::{give, sample, Sample, ACCOUNTANT, ADMIN, HR, OWNER, STAFF};
    use crate::people::{JobInput, PersonInput};
    use sha2::{Digest, Sha256};

    const ANN: &str = "aaaaa-aaaaa";
    const BAO: &str = "bbbbb-bbbbb";
    const MAI: &str = "ccccc-ccccc";
    /// 2026-12-11.
    const NOW: u64 = 1_797_000_000_000_000_000;

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: NOW,
        }
    }

    fn person(s: &Sample, name: &str, principal: &str) {
        people::save_person(
            &s.conn,
            &at(HR),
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

    /// Ann and Bao are staff at Location 1, Mai manages it.
    fn setup() -> (Sample, i64) {
        let s = sample();
        for p in [ANN, BAO] {
            give(&s.conn, OWNER, p, Role::Staff, s.location_1, Mode::Operate);
        }
        give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        for (n, p) in [("Ann", ANN), ("Bao", BAO), ("Mai", MAI)] {
            person(&s, n, p);
        }
        let meals = categories(&s.conn, &at(ANN), s.location_1).unwrap()[0].account_id;
        (s, meals)
    }

    fn claim(s: &Sample, account: i64, cents: i64, file: Option<i64>) -> ClaimInput {
        ClaimInput {
            id: None,
            location_id: s.location_1,
            spent_on: "2026-12-10".into(),
            vendor: "Corner Cafe".into(),
            amount_cents: cents,
            account_id: account,
            client_id: None,
            note: None,
            file_id: file,
        }
    }

    fn receipt(s: &Sample, who: &str, seed: u8) -> i64 {
        let req = UploadRequest {
            node_id: s.location_1,
            kind: Kind::Receipt,
            name: "r.jpg".into(),
            mime: "image/jpeg".into(),
            size: 150_000,
            sha256: Sha256::digest([seed]).to_vec(),
        };
        let t = files::request_upload(&s.conn, &at(who), &req, [seed; 32]).unwrap();
        files::stored(&s.conn, &at("files"), t.file_id, &req.sha256).unwrap();
        t.file_id
    }

    #[test]
    fn a_claim_over_75_without_a_receipt_is_refused() {
        let (s, meals) = setup();
        let id = save(&s.conn, &at(ANN), &claim(&s, meals, 9_000, None)).unwrap();
        assert!(matches!(
            submit(&s.conn, &at(ANN), id),
            Err(CoreError::Invalid(_))
        ));
        // $75 exactly needs none.
        let small = save(&s.conn, &at(ANN), &claim(&s, meals, 7_500, None)).unwrap();
        assert!(submit(&s.conn, &at(ANN), small).is_ok());
        // With a receipt it goes.
        let f = receipt(&s, ANN, 1);
        save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                id: Some(id),
                ..claim(&s, meals, 9_000, Some(f))
            },
        )
        .unwrap();
        let c = submit(&s.conn, &at(ANN), id).unwrap();
        assert_eq!(c.status, Status::Submitted);
        // Submitted claims can't be changed.
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                id: Some(id),
                ..claim(&s, meals, 1, Some(f))
            }
        )
        .is_err());
    }

    #[test]
    fn another_staff_member_cannot_see_a_submitted_claim() {
        let (s, meals) = setup();
        let f = receipt(&s, ANN, 2);
        let id = save(&s.conn, &at(ANN), &claim(&s, meals, 9_000, Some(f))).unwrap();
        // Drafts are the claimant's alone, even from the manager.
        assert!(get(&s.conn, &at(MAI), id).is_err());
        submit(&s.conn, &at(ANN), id).unwrap();
        assert!(matches!(
            get(&s.conn, &at(BAO), id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            get(&s.conn, &at(STAFF), id),
            Err(CoreError::Denied(_))
        ));
        assert!(to_review(&s.conn, &at(BAO)).unwrap().is_empty());
        // Nor its receipt; the manager and the accountant see both.
        assert!(files::request_download(&s.conn, &at(BAO), f, [9; 32]).is_err());
        assert!(get(&s.conn, &at(MAI), id).is_ok());
        assert!(get(&s.conn, &at(ACCOUNTANT), id).is_ok());
        assert!(files::request_download(&s.conn, &at(MAI), f, [10; 32]).is_ok());
        assert_eq!(to_review(&s.conn, &at(MAI)).unwrap().len(), 1);
    }

    #[test]
    fn send_back_needs_a_note_and_is_never_for_your_own() {
        let (s, meals) = setup();
        let id = save(&s.conn, &at(ANN), &claim(&s, meals, 2_000, None)).unwrap();
        submit(&s.conn, &at(ANN), id).unwrap();
        assert!(matches!(
            send_back(&s.conn, &at(BAO), id, "no"),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            send_back(&s.conn, &at(MAI), id, " "),
            Err(CoreError::Invalid(_))
        ));
        send_back(&s.conn, &at(MAI), id, "Which client was this for?").unwrap();
        let c = get(&s.conn, &at(ANN), id).unwrap();
        assert_eq!(c.status, Status::SentBack);
        assert_eq!(
            c.decision_note.as_deref(),
            Some("Which client was this for?")
        );
        // The claimant fixes it and submits again, with a client of the company;
        // another company's client is refused (#204).
        let client = |company: i64| {
            s.conn
                .execute(
                    "INSERT INTO client (legal_entity_id, name, billing_method, unit_id, updated_by,
                         updated_at_ns)
                     VALUES (?1, 'Acme', 'fixed', ?1, 'x', 0)",
                    [company],
                )
                .unwrap();
            s.conn.last_insert_rowid()
        };
        let theirs = client(s.company_b);
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                id: Some(id),
                client_id: Some(theirs),
                ..claim(&s, meals, 2_000, None)
            },
        )
        .is_err());
        let ours = client(s.company_a);
        save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                id: Some(id),
                client_id: Some(ours),
                ..claim(&s, meals, 2_000, None)
            },
        )
        .unwrap();
        submit(&s.conn, &at(ANN), id).unwrap();
        // The manager's own claim is someone else's to review.
        let own = save(&s.conn, &at(MAI), &claim(&s, meals, 1_000, None)).unwrap();
        submit(&s.conn, &at(MAI), own).unwrap();
        assert!(to_review(&s.conn, &at(MAI))
            .unwrap()
            .iter()
            .all(|c| c.id != own));
        assert!(matches!(
            send_back(&s.conn, &at(MAI), own, "x"),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn the_same_receipt_twice_is_flagged_and_receipts_must_be_your_own() {
        let (s, meals) = setup();
        let f = receipt(&s, ANN, 3);
        let a = save(&s.conn, &at(ANN), &claim(&s, meals, 9_000, Some(f))).unwrap();
        submit(&s.conn, &at(ANN), a).unwrap();
        let b = save(&s.conn, &at(ANN), &claim(&s, meals, 9_000, Some(f))).unwrap();
        let c = submit(&s.conn, &at(ANN), b).unwrap();
        assert_eq!(c.duplicate_receipt_of, Some(a));
        // Bao can't attach Ann's receipt.
        assert!(matches!(
            save(&s.conn, &at(BAO), &claim(&s, meals, 9_000, Some(f))),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn claims_check_place_category_amount_and_date() {
        let (s, meals) = setup();
        let ok = claim(&s, meals, 1_000, None);
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                location_id: s.location_2,
                ..ok.clone()
            }
        )
        .is_err());
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                amount_cents: 0,
                ..ok.clone()
            }
        )
        .is_err());
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                spent_on: "2027-01-01".into(),
                ..ok.clone()
            }
        )
        .is_err());
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                vendor: " ".into(),
                ..ok.clone()
            }
        )
        .is_err());
        let cash: i64 = s
            .conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'asset' LIMIT 1",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        assert!(save(
            &s.conn,
            &at(ANN),
            &ClaimInput {
                account_id: cash,
                ..ok.clone()
            }
        )
        .is_err());
        // Someone outside the directory can't claim.
        assert!(save(&s.conn, &at(STAFF), &ok).is_err());
        // Drafts can be deleted; mine lists the rest.
        let d = save(&s.conn, &at(ANN), &ok).unwrap();
        assert!(delete_draft(&s.conn, &at(BAO), d).is_err());
        delete_draft(&s.conn, &at(ANN), d).unwrap();
        assert!(mine(&s.conn, &at(ANN)).unwrap().is_empty());
    }

    fn posted(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT coalesce(sum(l.debit_cents - l.credit_cents), 0) FROM journal_line l
                 JOIN journal j ON j.id = l.journal_id JOIN account a ON a.id = l.account_id
                 WHERE a.code = ?1 AND a.legal_entity_id = ?2 AND l.unit_id = ?3
                   AND j.status = 'posted'",
                (code, s.company_a, s.location_1),
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_700_claim_goes_from_the_manager_to_the_accountant_then_becomes_a_bill() {
        let (s, meals) = setup();
        let f = receipt(&s, ANN, 3);
        let id = save(&s.conn, &at(ANN), &claim(&s, meals, 70_000, Some(f))).unwrap();
        submit(&s.conn, &at(ANN), id).unwrap();
        // Never your own, nor a stranger's.
        assert!(matches!(
            approve(&s.conn, &at(ANN), id),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            approve(&s.conn, &at(BAO), id),
            Err(CoreError::Denied(_))
        ));
        // Over the manager's $500: kept, and it moves on.
        let c = approve(&s.conn, &at(MAI), id).unwrap();
        assert_eq!(
            (c.status, c.approvals.len(), c.bill_id),
            (Status::Submitted, 1, None)
        );
        assert_eq!(c.approvals[0].limit_cents, Some(50_000));
        assert!(to_review(&s.conn, &at(MAI)).unwrap().is_empty());
        assert!(matches!(
            approve(&s.conn, &at(MAI), id),
            Err(CoreError::Invalid(_))
        ));
        assert_eq!(to_review(&s.conn, &at(ACCOUNTANT)).unwrap().len(), 1);
        // The accountant's $2,500 covers it: approved, and the bill is posted.
        let c = approve(&s.conn, &at(ACCOUNTANT), id).unwrap();
        assert_eq!(c.status, Status::Approved);
        let bill = bills::get(&s.conn, &at(ACCOUNTANT), c.bill_id.unwrap()).unwrap();
        assert_eq!(bill.status, bills::Status::Posted);
        assert_eq!(
            (bill.total_cents, bill.unit_id, bill.claim_id),
            (70_000, s.location_1, Some(id))
        );
        assert_eq!(bill.created_by, ANN);
        assert_eq!(bill.approved_by.as_deref(), Some(ACCOUNTANT));
        assert_eq!(bill.file_id, Some(f));
        assert_eq!(posted(&s, bills::REIMBURSABLE), -70_000);
        assert_eq!(posted(&s, bills::PAYABLE), 0);
        // The person is a hidden vendor, not in the vendor picker.
        assert!(bills::vendors(&s.conn, &at(ACCOUNTANT), s.company_a)
            .unwrap()
            .iter()
            .all(|v| v.name != "Ann"));
        // Paid in full: reimbursed.
        let cash: i64 = s
            .conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '1000'",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        bills::record_payment(
            &s.conn,
            &at(ACCOUNTANT),
            bill.id,
            "2026-12-11",
            70_000,
            cash,
        )
        .unwrap();
        assert_eq!(
            get(&s.conn, &at(ANN), id).unwrap().status,
            Status::Reimbursed
        );
        assert_eq!(posted(&s, bills::REIMBURSABLE), 0);
    }

    #[test]
    fn within_the_limit_one_approval_is_final_and_the_current_limit_applies() {
        let (s, meals) = setup();
        let id = save(&s.conn, &at(ANN), &claim(&s, meals, 3_000, None)).unwrap();
        submit(&s.conn, &at(ANN), id).unwrap();
        let c = approve(&s.conn, &at(MAI), id).unwrap();
        assert_eq!(c.status, Status::Approved);
        assert!(c.bill_id.is_some());
        // The owner lowers managers to $20; a $30 claim now waits.
        crate::limits::set(
            &s.conn,
            &at(OWNER),
            s.company_a,
            crate::limits::LimitKind::Expense,
            Role::LocationManager,
            Some(2_000),
        )
        .unwrap();
        let next = save(&s.conn, &at(BAO), &claim(&s, meals, 3_000, None)).unwrap();
        submit(&s.conn, &at(BAO), next).unwrap();
        assert_eq!(
            approve(&s.conn, &at(MAI), next).unwrap().status,
            Status::Submitted
        );
        // Sent back and submitted again, earlier approvals are cleared.
        send_back(&s.conn, &at(ACCOUNTANT), next, "Add the client").unwrap();
        submit(&s.conn, &at(BAO), next).unwrap();
        assert!(get(&s.conn, &at(BAO), next).unwrap().approvals.is_empty());
    }
}
