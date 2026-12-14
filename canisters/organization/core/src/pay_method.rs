//! Cash or split pay (#278; decision 0014, mockup board 21).
//!
//! Each person is paid at a company by direct deposit, in cash, or a split with
//! a fixed cash amount each payroll. Every dollar still runs through payroll,
//! so taxes are withheld and filed; this records how the net pay is handed
//! over. Only the owner (`payroll.approve`) or HR (`people.manage`) changes the
//! method. The person is told and the change waits 24 hours, so a change made
//! behind someone's back can be seen and stopped.
//!
//! When the owner posts a payroll register (#261), each cash part becomes a
//! receipt the person signs in the app. Someone without a sign-in signs on
//! paper and the owner records it. A corrected register voids the receipts of
//! the one it replaces and issues new ones.
//!
//! How the cash part is recorded in the payroll provider is the owner's
//! decision (#269); nothing here depends on it.

use crate::access::{self, cap, ANONYMOUS};
use crate::{audit, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

/// How long a change waits before it applies.
pub const WAIT_NS: u64 = 24 * 3_600 * 1_000_000_000;
/// Most cash in a split, per payroll ($10,000).
pub const MAX_CASH_CENTS: i64 = 1_000_000;
/// Most receipts listed at once.
pub const LIST_LIMIT: i64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Deposit,
    Cash,
    Split,
}

impl Method {
    pub fn key(self) -> &'static str {
        match self {
            Method::Deposit => "deposit",
            Method::Cash => "cash",
            Method::Split => "split",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "cash" => Method::Cash,
            "split" => Method::Split,
            _ => Method::Deposit,
        }
    }
    fn text(self, cash_cents: i64) -> String {
        match self {
            Method::Deposit => "direct deposit".into(),
            Method::Cash => "cash".into(),
            Method::Split => format!(
                "${}.{:02} in cash, the rest by direct deposit",
                cash_cents / 100,
                cash_cents % 100
            ),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub method: Method,
    pub cash_cents: i64,
    pub effective_ns: u64,
    pub by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonMethod {
    pub person_id: i64,
    pub person_name: String,
    /// In effect now. Deposit when nothing was ever set.
    pub method: Method,
    pub cash_cents: i64,
    /// A change still waiting its 24 hours.
    pub pending: Option<Pending>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptStatus {
    Pending,
    Signed,
    Void,
}

impl ReceiptStatus {
    fn from_key(k: &str) -> Self {
        match k {
            "signed" => ReceiptStatus::Signed,
            "void" => ReceiptStatus::Void,
            _ => ReceiptStatus::Pending,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub id: i64,
    pub import_id: i64,
    pub company_id: i64,
    pub company_name: String,
    pub person_id: i64,
    pub person_name: String,
    pub location_name: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub amount_cents: i64,
    pub status: ReceiptStatus,
    pub signed_at_ns: Option<u64>,
    /// True when the owner recorded a paper signature.
    pub on_paper: bool,
    pub void_reason: Option<String>,
}

fn require_company(conn: &Connection, company: i64) -> CoreResult<()> {
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM node WHERE id = ?1", [company], |r| {
            r.get(0)
        })
        .optional()?;
    match kind.as_deref() {
        Some("legal_entity") => Ok(()),
        Some(_) => Err(CoreError::Invalid(
            "pay methods are kept per company".into(),
        )),
        None => Err(CoreError::NotFound(format!("company {company}"))),
    }
}

/// The owner (`payroll.approve`) or HR (`people.manage`) at the company.
fn authorize_change(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<()> {
    if access::allows(conn, ctx, cap::PAYROLL_APPROVE, company) {
        return Ok(());
    }
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company).map(|_| ())
}

type Row = (
    i64,
    String,
    i64,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<String>,
);

fn row(conn: &Connection, company: i64, person: i64) -> CoreResult<Option<Row>> {
    Ok(conn
        .query_row(
            "SELECT person_id, method, cash_cents, pending_method, pending_cash_cents, pending_effective_ns, pending_by
             FROM pay_method WHERE company_id = ?1 AND person_id = ?2",
            params![company, person],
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
        .optional()?)
}

/// The method in effect at `now`, applying a pending change whose wait is over.
fn resolve(r: Option<Row>, now_ns: u64) -> (Method, i64, Option<Pending>) {
    let Some((_, method, cash, pm, pc, pe, pb)) = r else {
        return (Method::Deposit, 0, None);
    };
    match (pm, pe) {
        (Some(pm), Some(pe)) if (pe as u64) <= now_ns => {
            (Method::from_key(&pm), pc.unwrap_or(0), None)
        }
        (Some(pm), Some(pe)) => (
            Method::from_key(&method),
            cash,
            Some(Pending {
                method: Method::from_key(&pm),
                cash_cents: pc.unwrap_or(0),
                effective_ns: pe as u64,
                by: pb.unwrap_or_default(),
            }),
        ),
        _ => (Method::from_key(&method), cash, None),
    }
}

fn principal_of(conn: &Connection, person: i64) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [person],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Everyone with a current job at the company and how they are paid
/// (`payroll.read`).
pub fn list(conn: &Connection, ctx: &Ctx, company: i64) -> CoreResult<Vec<PersonMethod>> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let today = crate::people::date_at(ctx.now_ns);
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT p.id, p.display_name FROM person p JOIN job j ON j.person_id = p.id
         WHERE j.company_id = ?1 AND (j.end_date IS NULL OR j.end_date >= ?2)
         ORDER BY p.display_name, p.id",
    )?;
    let people = stmt
        .query_map(params![company, today], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for (id, name) in people {
        let (method, cash_cents, pending) = resolve(row(conn, company, id)?, ctx.now_ns);
        out.push(PersonMethod {
            person_id: id,
            person_name: name,
            method,
            cash_cents,
            pending,
        });
    }
    Ok(out)
}

/// Asks for a change in how a person is paid. It applies after 24 hours; the
/// person gets a task saying so. A second change replaces a pending one and
/// restarts the wait.
pub fn set(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    person: i64,
    method: Method,
    cash_cents: i64,
) -> CoreResult<u64> {
    require_company(conn, company)?;
    authorize_change(conn, ctx, company)?;
    let works: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM job WHERE person_id = ?1 AND company_id = ?2)",
        params![person, company],
        |r| r.get(0),
    )?;
    if !works {
        return Err(CoreError::NotFound(format!(
            "person {person} at this company"
        )));
    }
    let cash_cents = match method {
        Method::Split => {
            if !(1..=MAX_CASH_CENTS).contains(&cash_cents) {
                return Err(CoreError::Invalid(
                    "a split pays from $0.01 to $10,000 in cash each payroll".into(),
                ));
            }
            cash_cents
        }
        _ => 0,
    };
    let (now_method, now_cash, _) = resolve(row(conn, company, person)?, ctx.now_ns);
    let effective = ctx.now_ns + WAIT_NS;
    conn.execute(
        "INSERT INTO pay_method (company_id, person_id, method, cash_cents, pending_method, pending_cash_cents,
             pending_effective_ns, pending_by, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)
         ON CONFLICT (company_id, person_id) DO UPDATE SET method = ?3, cash_cents = ?4,
             pending_method = ?5, pending_cash_cents = ?6, pending_effective_ns = ?7,
             pending_by = ?8, updated_by = ?8, updated_at_ns = ?9",
        params![
            company,
            person,
            now_method.key(),
            now_cash,
            method.key(),
            cash_cents,
            effective as i64,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    if let Some(p) = principal_of(conn, person)? {
        let day = crate::people::date_at(effective);
        tasks::assign(
            conn,
            ctx,
            &p,
            &format!(
                "Your pay changes to {} on {day}. Tell HR if you didn't ask for this.",
                method.text(cash_cents)
            ),
            &format!("person:{person}"),
            Some(company),
            None,
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.pay_method")
            .node(company)
            .record(&format!("person:{person}"))
            .before(format!("{}|{now_cash}", now_method.key()).as_bytes())
            .after(format!("{}|{cash_cents}|from:{effective}", method.key()).as_bytes()),
    )?;
    Ok(effective)
}

/// Cancels a change that is still waiting (same access as making one).
pub fn cancel(conn: &Connection, ctx: &Ctx, company: i64, person: i64) -> CoreResult<()> {
    require_company(conn, company)?;
    authorize_change(conn, ctx, company)?;
    let (method, cash, pending) = resolve(row(conn, company, person)?, ctx.now_ns);
    if pending.is_none() {
        return Err(CoreError::Invalid("no change is waiting".into()));
    }
    conn.execute(
        "UPDATE pay_method SET method = ?3, cash_cents = ?4, pending_method = NULL,
             pending_cash_cents = NULL, pending_effective_ns = NULL, pending_by = NULL,
             updated_by = ?5, updated_at_ns = ?6
         WHERE company_id = ?1 AND person_id = ?2",
        params![
            company,
            person,
            method.key(),
            cash,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.pay_method_cancel")
            .node(company)
            .record(&format!("person:{person}")),
    )?;
    Ok(())
}

/// After a register is posted (called by `payroll_register::post`): voids the
/// receipts of the import it replaces and issues one per cash part, each with
/// a task for the person to sign.
pub(crate) fn issue_receipts(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    import_id: i64,
    replaced: Option<i64>,
) -> CoreResult<usize> {
    if let Some(old) = replaced {
        conn.execute(
            "UPDATE cash_pay_receipt SET status = 'void', void_reason = 'replaced by a corrected register'
             WHERE import_id = ?1 AND status != 'void'",
            [old],
        )?;
        let mut stmt =
            conn.prepare_cached("SELECT id FROM cash_pay_receipt WHERE import_id = ?1")?;
        let ids = stmt
            .query_map([old], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        for id in ids {
            tasks::finish_record(conn, ctx, &format!("cash_receipt:{id}"))?;
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, cash_pay_cents FROM payroll_register_row
         WHERE import_id = ?1 AND cash_pay_cents > 0 ORDER BY person_id",
    )?;
    let rows = stmt
        .query_map([import_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut place = conn.prepare_cached(
        "SELECT location_id FROM job WHERE person_id = ?1 AND company_id = ?2
         ORDER BY end_date IS NOT NULL, start_date DESC, id DESC LIMIT 1",
    )?;
    for (person, cents) in &rows {
        let location: Option<i64> = place
            .query_row(params![person, company], |r| r.get(0))
            .optional()?
            .flatten();
        conn.execute(
            "INSERT INTO cash_pay_receipt (import_id, company_id, person_id, location_id, amount_cents, status, created_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6)",
            params![import_id, company, person, location, cents, ctx.now_ns as i64],
        )?;
        let id = conn.last_insert_rowid();
        if let Some(p) = principal_of(conn, *person)? {
            tasks::assign(
                conn,
                ctx,
                &p,
                &format!(
                    "Sign for ${}.{:02} of your pay in cash",
                    cents / 100,
                    cents % 100
                ),
                &format!("cash_receipt:{id}"),
                Some(company),
                None,
            )?;
        }
    }
    Ok(rows.len())
}

const RECEIPT_SELECT: &str = "SELECT r.id, r.import_id, r.company_id, c.name, r.person_id, p.display_name,
        COALESCE(l.name, ''), per.start_date, per.end_date, COALESCE(i.pay_date, ''), r.amount_cents,
        r.status, r.signed_at_ns, r.signed_how, r.void_reason
     FROM cash_pay_receipt r
     JOIN node c ON c.id = r.company_id
     JOIN person p ON p.id = r.person_id
     LEFT JOIN node l ON l.id = r.location_id
     JOIN payroll_import i ON i.id = r.import_id
     JOIN payroll_period per ON per.id = i.period_id";

fn receipt(r: &rusqlite::Row) -> rusqlite::Result<Receipt> {
    Ok(Receipt {
        id: r.get(0)?,
        import_id: r.get(1)?,
        company_id: r.get(2)?,
        company_name: r.get(3)?,
        person_id: r.get(4)?,
        person_name: r.get(5)?,
        location_name: r.get(6)?,
        period_start: r.get(7)?,
        period_end: r.get(8)?,
        pay_date: r.get(9)?,
        amount_cents: r.get(10)?,
        status: ReceiptStatus::from_key(&r.get::<_, String>(11)?),
        signed_at_ns: r.get::<_, Option<i64>>(12)?.map(|v| v as u64),
        on_paper: r.get::<_, Option<String>>(13)?.as_deref() == Some("paper"),
        void_reason: r.get(14)?,
    })
}

fn my_person(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    if ctx.actor == ANONYMOUS {
        return Err(CoreError::Denied("sign in first".into()));
    }
    Ok(conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?)
}

/// The caller's own receipts, newest first.
pub fn my_receipts(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Receipt>> {
    let Some(me) = my_person(conn, ctx)? else {
        return Ok(Vec::new());
    };
    let mut stmt = conn.prepare_cached(&format!(
        "{RECEIPT_SELECT} WHERE r.person_id = ?1 AND r.status != 'void' ORDER BY r.id DESC LIMIT ?2"
    ))?;
    let out = stmt
        .query_map(params![me, LIST_LIMIT], receipt)?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

/// A company's receipts for a period, signed or not (`payroll.read`).
pub fn period_receipts(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
) -> CoreResult<Vec<Receipt>> {
    require_company(conn, company)?;
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{RECEIPT_SELECT} WHERE r.company_id = ?1 AND per.start_date = ?2
         ORDER BY r.status = 'void', p.display_name, r.id LIMIT ?3"
    ))?;
    let out = stmt
        .query_map(params![company, start, LIST_LIMIT], receipt)?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

fn load(conn: &Connection, id: i64) -> CoreResult<Receipt> {
    let mut stmt = conn.prepare_cached(&format!("{RECEIPT_SELECT} WHERE r.id = ?1"))?;
    stmt.query_row([id], receipt)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("cash receipt {id}")))
}

fn mark_signed(conn: &Connection, ctx: &Ctx, r: &Receipt, how: &str) -> CoreResult<()> {
    if r.status != ReceiptStatus::Pending {
        return Err(CoreError::Invalid(
            "this receipt is already signed or void".into(),
        ));
    }
    conn.execute(
        "UPDATE cash_pay_receipt SET status = 'signed', signed_at_ns = ?2, signed_by = ?3, signed_how = ?4
         WHERE id = ?1",
        params![r.id, ctx.now_ns as i64, ctx.actor, how],
    )?;
    tasks::finish_record(conn, ctx, &format!("cash_receipt:{}", r.id))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.cash_signed")
            .node(r.company_id)
            .record(&format!("cash_receipt:{}", r.id))
            .after(format!("{how}|{}", r.amount_cents).as_bytes()),
    )?;
    Ok(())
}

/// The person signs that they received the cash.
pub fn sign(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let me = my_person(conn, ctx)?;
    let r = load(conn, id)?;
    if me != Some(r.person_id) {
        return Err(CoreError::Denied(
            "only the person paid signs for their cash".into(),
        ));
    }
    mark_signed(conn, ctx, &r, "person")
}

/// The owner records a signature on paper, for someone who doesn't use the app
/// (`payroll.approve`).
pub fn sign_on_paper(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let r = load(conn, id)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, r.company_id)?;
    mark_signed(conn, ctx, &r, "paper")
}
