//! Invoices for the occasional business client (#86; design doc module 7,
//! decisions 0014 and 0016).
//!
//! A client has a billing method, terms, an hourly rate and a delivery choice
//! (PDF, private link or both). An invoice is drafted, then sent: sending gives
//! it the company's next number, posts it to the books (receivables against
//! revenue, per line) and, when the client has an email, queues the email. A
//! private link lets the client view it without an account; only its SHA-256 is
//! kept. Payments (partial allowed) post cash against receivables. Credits and
//! write-offs up to the accountant's limit ($500) apply at once; above it they
//! wait for the owner.

use crate::access::{self, cap};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// Credits and write-offs the accountant applies alone (design doc "Suggested
/// approval limits": client invoice credit or write-off, accountant up to $500).
pub const CREDIT_LIMIT_CENTS: i64 = 50_000;
/// Most lines on one invoice.
pub const MAX_LINES: usize = 200;
/// Largest quantity: one million (in thousandths).
const MAX_QTY_MILLI: i64 = 1_000_000_000;

const AR: &str = "1100";
const DEFAULT_REVENUE: &str = "4000";
const CREDITS: &str = "4800";
const DEFAULT_DEPOSIT: &str = "1000";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingMethod {
    Hourly,
    Fixed,
    Retainer,
    Mix,
}

impl BillingMethod {
    pub fn key(self) -> &'static str {
        match self {
            BillingMethod::Hourly => "hourly",
            BillingMethod::Fixed => "fixed",
            BillingMethod::Retainer => "retainer",
            BillingMethod::Mix => "mix",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "hourly" => BillingMethod::Hourly,
            "retainer" => BillingMethod::Retainer,
            "mix" => BillingMethod::Mix,
            _ => BillingMethod::Fixed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Pdf,
    Link,
    Both,
}

impl Delivery {
    pub fn key(self) -> &'static str {
        match self {
            Delivery::Pdf => "pdf",
            Delivery::Link => "link",
            Delivery::Both => "both",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "pdf" => Delivery::Pdf,
            "link" => Delivery::Link,
            _ => Delivery::Both,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    /// 0 when creating.
    pub id: i64,
    pub legal_entity_id: i64,
    pub name: String,
    /// Empty: invoices go by private link only.
    pub email: String,
    pub billing_method: BillingMethod,
    pub hourly_rate_cents: i64,
    pub terms_days: u32,
    pub delivery: Delivery,
    /// The office or location the client's revenue belongs to.
    pub unit_id: i64,
    pub business_line_id: Option<i64>,
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Draft,
    Sent,
    Paid,
    Void,
}

impl Status {
    pub fn key(self) -> &'static str {
        match self {
            Status::Draft => "draft",
            Status::Sent => "sent",
            Status::Paid => "paid",
            Status::Void => "void",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "sent" => Status::Sent,
            "paid" => Status::Paid,
            "void" => Status::Void,
            _ => Status::Draft,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub description: String,
    /// Thousandths: 1.5 hours is 1500.
    pub quantity_milli: i64,
    pub unit_price_cents: i64,
    /// Revenue account; the company's 4000 when absent.
    pub account_id: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payment {
    pub id: i64,
    pub paid_on: String,
    pub amount_cents: i64,
    pub journal_id: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditStatus {
    WaitingOwner,
    Applied,
    Declined,
}

impl CreditStatus {
    pub fn key(self) -> &'static str {
        match self {
            CreditStatus::WaitingOwner => "waiting_owner",
            CreditStatus::Applied => "applied",
            CreditStatus::Declined => "declined",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "applied" => CreditStatus::Applied,
            "declined" => CreditStatus::Declined,
            _ => CreditStatus::WaitingOwner,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credit {
    pub id: i64,
    pub amount_cents: i64,
    pub reason: String,
    pub status: CreditStatus,
    pub requested_by: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invoice {
    pub id: i64,
    pub legal_entity_id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub unit_id: i64,
    pub number: Option<i64>,
    pub status: Status,
    pub issue_date: Option<String>,
    pub due_date: Option<String>,
    pub memo: String,
    pub total_cents: i64,
    pub paid_cents: i64,
    pub credited_cents: i64,
    pub lines: Vec<(Line, i64)>,
    pub payments: Vec<Payment>,
    pub credits: Vec<Credit>,
    pub has_link: bool,
    pub last_reminded_at_ns: Option<u64>,
    /// When the private link stops working: 90 days after the invoice was paid in full.
    pub link_ends_at_ns: Option<u64>,
    /// The last views through the private link, newest first.
    pub link_views_ns: Vec<u64>,
}

impl Invoice {
    /// What the client still owes.
    pub fn balance_cents(&self) -> i64 {
        self.total_cents - self.paid_cents - self.credited_cents
    }
}

fn require_company(conn: &Connection, id: i64) -> CoreResult<()> {
    let k: Option<(String, String)> = conn
        .query_row("SELECT kind, status FROM node WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    match k {
        Some((k, s)) if k == "legal_entity" && s == "active" => Ok(()),
        Some((k, _)) if k == "legal_entity" => Err(CoreError::Invalid(
            "this company is archived; restore it first".into(),
        )),
        Some(_) => Err(CoreError::Invalid("invoices belong to a company".into())),
        None => Err(CoreError::NotFound(format!("company {id}"))),
    }
}

fn account_by_code(conn: &Connection, entity: i64, code: &str) -> CoreResult<i64> {
    conn.query_row(
        "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2 AND status = 'active'",
        (entity, code),
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| {
        CoreError::Invalid(format!(
            "the company needs an active account {code} for invoices"
        ))
    })
}

/// Days since 1970-01-01 for a YYYY-MM-DD date (checked by `ledger::period_of`).
fn days(date: &str) -> CoreResult<i64> {
    ledger::period_of(date)?;
    let (y, m, d) = (
        date[0..4].parse::<i64>().unwrap(),
        date[5..7].parse::<i64>().unwrap(),
        date[8..10].parse::<i64>().unwrap(),
    );
    // Howard Hinnant's days-from-civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Ok(era * 146_097 + doe - 719_468)
}

fn date_of(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

/// `date` plus `n` days.
pub fn add_days(date: &str, n: i64) -> CoreResult<String> {
    Ok(date_of(days(date)? + n))
}

fn clean_email(email: &str) -> CoreResult<String> {
    let e = email.trim();
    if e.is_empty() {
        return Ok(String::new());
    }
    crate::email::valid_address(e)
}

// ------------------------------------------------------------------ clients

/// Adds (id 0) or changes a client. Accountant.
pub fn save_client(conn: &Connection, ctx: &Ctx, c: &Client) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, c.legal_entity_id)?;
    require_company(conn, c.legal_entity_id)?;
    let name = c.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(CoreError::Invalid(
            "a client name of 1 to 120 characters is required".into(),
        ));
    }
    let email = clean_email(&c.email)?;
    if !(0..=ledger::MAX_LINE_CENTS).contains(&c.hourly_rate_cents) {
        return Err(CoreError::Invalid("the hourly rate is out of range".into()));
    }
    if c.terms_days > 365 {
        return Err(CoreError::Invalid("terms are 0 to 365 days".into()));
    }
    if c.billing_method == BillingMethod::Hourly && c.hourly_rate_cents == 0 {
        return Err(CoreError::Invalid(
            "an hourly client needs an hourly rate".into(),
        ));
    }
    ledger::require_unit_of(conn, c.legal_entity_id, c.unit_id)?;
    let digest = format!(
        "{name}|{email}|{}|{}|{}|{}|{}|{:?}|{}",
        c.billing_method.key(),
        c.hourly_rate_cents,
        c.terms_days,
        c.delivery.key(),
        c.unit_id,
        c.business_line_id,
        c.archived
    );
    let id = if c.id == 0 {
        conn.execute(
            "INSERT INTO client (legal_entity_id, name, email, billing_method, hourly_rate_cents,
                                 terms_days, delivery, unit_id, business_line_id, archived,
                                 updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            (
                c.legal_entity_id,
                name,
                &email,
                c.billing_method.key(),
                c.hourly_rate_cents,
                c.terms_days,
                c.delivery.key(),
                c.unit_id,
                c.business_line_id,
                c.archived as i64,
                &ctx.actor,
                ctx.now_ns as i64,
            ),
        )?;
        conn.last_insert_rowid()
    } else {
        let entity: i64 = conn
            .query_row(
                "SELECT legal_entity_id FROM client WHERE id = ?1",
                [c.id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| CoreError::NotFound(format!("client {}", c.id)))?;
        if entity != c.legal_entity_id {
            return Err(CoreError::Invalid("a client stays with its company".into()));
        }
        conn.execute(
            "UPDATE client SET name = ?2, email = ?3, billing_method = ?4, hourly_rate_cents = ?5,
                 terms_days = ?6, delivery = ?7, unit_id = ?8, business_line_id = ?9,
                 archived = ?10, updated_by = ?11, updated_at_ns = ?12
             WHERE id = ?1",
            (
                c.id,
                name,
                &email,
                c.billing_method.key(),
                c.hourly_rate_cents,
                c.terms_days,
                c.delivery.key(),
                c.unit_id,
                c.business_line_id,
                c.archived as i64,
                &ctx.actor,
                ctx.now_ns as i64,
            ),
        )?;
        c.id
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if c.id == 0 {
            "invoice.client.add"
        } else {
            "invoice.client.change"
        })
        .node(c.legal_entity_id)
        .record(&format!("client:{id}"))
        .after(digest.as_bytes()),
    )?;
    Ok(id)
}

fn row_to_client(r: &rusqlite::Row<'_>) -> rusqlite::Result<Client> {
    Ok(Client {
        id: r.get(0)?,
        legal_entity_id: r.get(1)?,
        name: r.get(2)?,
        email: r.get(3)?,
        billing_method: BillingMethod::from_key(&r.get::<_, String>(4)?),
        hourly_rate_cents: r.get(5)?,
        terms_days: r.get(6)?,
        delivery: Delivery::from_key(&r.get::<_, String>(7)?),
        unit_id: r.get(8)?,
        business_line_id: r.get(9)?,
        archived: r.get::<_, i64>(10)? != 0,
    })
}

const CLIENT_COLUMNS: &str = "id, legal_entity_id, name, email, billing_method, hourly_rate_cents,
    terms_days, delivery, unit_id, business_line_id, archived FROM client";

/// A company's clients, by name.
pub fn list_clients(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Client>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {CLIENT_COLUMNS} WHERE legal_entity_id = ?1 ORDER BY name COLLATE NOCASE, id"
    ))?;
    let rows = stmt.query_map([entity], row_to_client)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn load_client(conn: &Connection, id: i64) -> CoreResult<Client> {
    conn.query_row(
        &format!("SELECT {CLIENT_COLUMNS} WHERE id = ?1"),
        [id],
        row_to_client,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("client {id}")))
}

// ------------------------------------------------------------------ invoices

/// A draft invoice's content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub client_id: i64,
    pub memo: String,
    pub lines: Vec<Line>,
}

fn line_amount(l: &Line) -> CoreResult<i64> {
    if l.quantity_milli <= 0 || l.quantity_milli > MAX_QTY_MILLI {
        return Err(CoreError::Invalid("quantities are more than 0".into()));
    }
    if !(0..=ledger::MAX_LINE_CENTS).contains(&l.unit_price_cents) {
        return Err(CoreError::Invalid("a price is out of range".into()));
    }
    // Round half up to the cent.
    let raw = l.quantity_milli as i128 * l.unit_price_cents as i128;
    let cents = (raw + 500) / 1000;
    if cents > ledger::MAX_LINE_CENTS as i128 {
        return Err(CoreError::Invalid("a line is too large".into()));
    }
    Ok(cents as i64)
}

fn write_lines(conn: &Connection, invoice: i64, entity: i64, lines: &[Line]) -> CoreResult<i64> {
    if lines.is_empty() || lines.len() > MAX_LINES {
        return Err(CoreError::Invalid(format!(
            "an invoice has 1 to {MAX_LINES} lines"
        )));
    }
    let revenue = account_by_code(conn, entity, DEFAULT_REVENUE).ok();
    conn.execute("DELETE FROM invoice_line WHERE invoice_id = ?1", [invoice])?;
    let mut total = 0i64;
    for (i, l) in lines.iter().enumerate() {
        let d = l.description.trim();
        if d.is_empty() || d.chars().count() > 300 {
            return Err(CoreError::Invalid(format!(
                "line {}: a description of up to 300 characters",
                i + 1
            )));
        }
        let amount = line_amount(l)?;
        let account = match l.account_id {
            Some(a) => {
                let ok: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM account WHERE id = ?1 AND legal_entity_id = ?2
                       AND account_type = 'revenue' AND status = 'active')",
                    (a, entity),
                    |r| r.get(0),
                )?;
                if !ok {
                    return Err(CoreError::Invalid(format!(
                        "line {}: pick an active revenue account of this company",
                        i + 1
                    )));
                }
                a
            }
            None => revenue.ok_or_else(|| {
                CoreError::Invalid("the company needs an active account 4000 for invoices".into())
            })?,
        };
        conn.execute(
            "INSERT INTO invoice_line (invoice_id, description, quantity_milli, unit_price_cents,
                                       amount_cents, account_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            (
                invoice,
                d,
                l.quantity_milli,
                l.unit_price_cents,
                amount,
                account,
            ),
        )?;
        total += amount;
    }
    if total == 0 {
        return Err(CoreError::Invalid("the invoice total is zero".into()));
    }
    conn.execute(
        "UPDATE invoice SET total_cents = ?2 WHERE id = ?1",
        (invoice, total),
    )?;
    Ok(total)
}

/// Creates a draft invoice for a client. Accountant.
pub fn create_invoice(conn: &Connection, ctx: &Ctx, d: &Draft) -> CoreResult<i64> {
    let client = load_client(conn, d.client_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    require_company(conn, client.legal_entity_id)?;
    if client.archived {
        return Err(CoreError::Invalid("this client is archived".into()));
    }
    let memo = d.memo.trim();
    if memo.chars().count() > 500 {
        return Err(CoreError::Invalid("the memo is too long".into()));
    }
    conn.execute(
        "INSERT INTO invoice (legal_entity_id, client_id, unit_id, status, memo, created_by,
                              created_at_ns)
         VALUES (?1, ?2, ?3, 'draft', ?4, ?5, ?6)",
        (
            client.legal_entity_id,
            client.id,
            client.unit_id,
            memo,
            &ctx.actor,
            ctx.now_ns as i64,
        ),
    )?;
    let id = conn.last_insert_rowid();
    let total = write_lines(conn, id, client.legal_entity_id, &d.lines)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.create")
            .node(client.legal_entity_id)
            .record(&format!("invoice:{id}"))
            .after(format!("{}|{total}|{:?}", client.id, d.lines).as_bytes()),
    )?;
    Ok(id)
}

/// Replaces a draft's memo and lines. Accountant.
pub fn update_draft(conn: &Connection, ctx: &Ctx, id: i64, d: &Draft) -> CoreResult<()> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, inv.legal_entity_id)?;
    if inv.status != Status::Draft {
        return Err(CoreError::Invalid(
            "only drafts can change; credit a sent invoice instead".into(),
        ));
    }
    if d.client_id != inv.client_id {
        return Err(CoreError::Invalid(
            "start a new invoice for another client".into(),
        ));
    }
    let memo = d.memo.trim();
    if memo.chars().count() > 500 {
        return Err(CoreError::Invalid("the memo is too long".into()));
    }
    conn.execute("UPDATE invoice SET memo = ?2 WHERE id = ?1", (id, memo))?;
    let total = write_lines(conn, id, inv.legal_entity_id, &d.lines)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.update")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}"))
            .after(format!("{total}|{:?}", d.lines).as_bytes()),
    )?;
    Ok(())
}

/// What sending did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub number: i64,
    pub journal_id: i64,
    /// Whether an email was queued (the client has an email and isn't link only).
    pub emailed: bool,
}

/// A private link stops working this long after the invoice is paid in full (#212).
pub const LINK_AFTER_PAID_NS: u64 = 90 * 86_400 * 1_000_000_000;
/// Link views shown on the invoice.
pub const MAX_VIEWS_SHOWN: i64 = 20;

/// The text of a private link, as `https://<origin>/invoice#<code>`.
pub fn link_url(app_origin: &str, code: &[u8; 32]) -> String {
    format!("{}/invoice#{}", app_origin.trim_end_matches('/'), hex(code))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn link_hash(code_hex: &str) -> [u8; 32] {
    Sha256::digest(code_hex.trim().to_ascii_lowercase().as_bytes()).into()
}

/// Sends a draft: numbers it, posts it to the books dated `issue_date`, sets
/// the due date from the client's terms, keeps the hash of the private link
/// (`code`, 32 random bytes from the canister) and queues the email when the
/// client has one. Needs `ledger.post`.
pub fn send_invoice(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    issue_date: &str,
    code: &[u8; 32],
    app_origin: &str,
) -> CoreResult<Sent> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, inv.legal_entity_id)?;
    require_company(conn, inv.legal_entity_id)?;
    if inv.status != Status::Draft {
        return Err(CoreError::Invalid("this invoice was already sent".into()));
    }
    crate::invitations::valid_origin(app_origin)?;
    let client = load_client(conn, inv.client_id)?;
    let due = add_days(issue_date, client.terms_days as i64)?;
    let ar = account_by_code(conn, inv.legal_entity_id, AR)?;
    let number: i64 = conn.query_row(
        "SELECT COALESCE(MAX(number), 0) + 1 FROM invoice WHERE legal_entity_id = ?1",
        [inv.legal_entity_id],
        |r| r.get(0),
    )?;
    let mut lines = vec![LineInput {
        account_id: ar,
        unit_id: inv.unit_id,
        debit_cents: inv.total_cents,
        credit_cents: 0,
        memo: format!("Invoice {number}"),
        business_line_id: client.business_line_id,
        program_id: None,
    }];
    // One credit line per revenue account.
    let mut by_account: Vec<(i64, i64)> = Vec::new();
    for (l, amount) in &inv.lines {
        let a = l.account_id.expect("stored lines have an account");
        match by_account.iter_mut().find(|x| x.0 == a) {
            Some(x) => x.1 += amount,
            None => by_account.push((a, *amount)),
        }
    }
    for (a, amount) in by_account {
        lines.push(LineInput {
            account_id: a,
            unit_id: inv.unit_id,
            debit_cents: 0,
            credit_cents: amount,
            memo: format!("Invoice {number}"),
            business_line_id: client.business_line_id,
            program_id: None,
        });
    }
    let journal_id = ledger::post_subledger_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: inv.legal_entity_id,
            entry_date: issue_date.to_string(),
            memo: format!("Invoice {number} to {}", client.name),
            lines,
            submit: true,
        },
        "invoice",
    )?;
    let code_hex = hex(code);
    conn.execute(
        "UPDATE invoice SET status = 'sent', number = ?2, issue_date = ?3, due_date = ?4,
             journal_id = ?5, link_sha256 = ?6 WHERE id = ?1",
        (
            id,
            number,
            issue_date,
            &due,
            journal_id,
            link_hash(&code_hex).to_vec(),
        ),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.send")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}"))
            .after(format!("{number}|{issue_date}|{due}|{}", inv.total_cents).as_bytes()),
    )?;
    // "Link only" clients get the link from the accountant, never an email.
    let emailed = !client.email.is_empty() && client.delivery != Delivery::Link;
    if emailed {
        let company: String = conn.query_row(
            "SELECT name FROM node WHERE id = ?1",
            [inv.legal_entity_id],
            |r| r.get(0),
        )?;
        let url = link_url(app_origin, code);
        let mut text = format!(
            "{company} sent you invoice {number} for {} , due {due}.\n\n",
            money(inv.total_cents)
        );
        for (l, amount) in &inv.lines {
            text.push_str(&format!("- {}: {}\n", l.description, money(*amount)));
        }
        text.push_str(&format!(
            "\nView, print or save it as a PDF here: {url}\nThis link is private to you; don't forward it."
        ));
        crate::email::enqueue(
            conn,
            ctx,
            "invoice",
            &client.email,
            &format!("Invoice {number} from {company}"),
            &text,
            None,
        )?;
    }
    Ok(Sent {
        number,
        journal_id,
        emailed,
    })
}

/// "$1,234.56".
pub fn money(cents: i64) -> String {
    let neg = cents < 0;
    let a = cents.unsigned_abs();
    let dollars = (a / 100).to_string();
    let mut grouped = String::new();
    for (i, ch) in dollars.chars().enumerate() {
        if i > 0 && (dollars.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}${grouped}.{:02}", if neg { "-" } else { "" }, a % 100)
}

/// Minutes as thousandths of an hour, rounded half up (90 minutes = 1500).
pub fn hours_milli(minutes: i64) -> i64 {
    (minutes * 1000 + 30) / 60
}

/// Lines from approved time: one per person, project and rate, at the job
/// title's bill rate or else the client's hourly rate.
pub fn lines_from_time(
    entries: &[crate::timesheet::BillableEntry],
    client_rate_cents: i64,
    from: &str,
    to: &str,
) -> CoreResult<Vec<Line>> {
    let mut groups: Vec<(String, Option<String>, i64, i64)> = Vec::new();
    for e in entries {
        let rate = e
            .bill_rate_cents
            .filter(|r| *r > 0)
            .unwrap_or(client_rate_cents);
        if rate <= 0 {
            return Err(CoreError::Invalid(format!(
                "{}'s time has no rate: set the client's hourly rate or the job title's bill rate",
                e.person_name
            )));
        }
        match groups
            .iter_mut()
            .find(|g| g.0 == e.person_name && g.1 == e.project && g.2 == rate)
        {
            Some(g) => g.3 += e.minutes,
            None => groups.push((e.person_name.clone(), e.project.clone(), rate, e.minutes)),
        }
    }
    let span = if from == to {
        from.to_string()
    } else {
        format!("{from} to {to}")
    };
    Ok(groups
        .into_iter()
        .filter(|g| g.3 > 0)
        .map(|(name, project, rate, minutes)| Line {
            description: match project {
                Some(p) if !p.trim().is_empty() => format!("{name}, {}, {span}", p.trim()),
                _ => format!("{name}, {span}"),
            },
            quantity_milli: hours_milli(minutes),
            unit_price_cents: rate,
            account_id: None,
        })
        .collect())
}

/// Starts a draft for a client from approved, unbilled time tagged to them
/// between two local dates (YYYY-MM-DD), and marks that time billed on it so it
/// can't be invoiced twice. Voiding the draft frees the time again.
pub fn draft_from_time(
    conn: &Connection,
    ctx: &Ctx,
    client_id: i64,
    from: &str,
    to: &str,
) -> CoreResult<i64> {
    let client = load_client(conn, client_id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, client.legal_entity_id)?;
    let entries = crate::timesheet::approved_entries(
        conn,
        ctx,
        client.legal_entity_id,
        Some(client_id),
        from,
        to,
    )?;
    let lines = lines_from_time(&entries, client.hourly_rate_cents, from, to)?;
    if lines.is_empty() {
        return Err(CoreError::Invalid(format!(
            "no approved, unbilled time for {} from {from} to {to}",
            client.name
        )));
    }
    let id = create_invoice(
        conn,
        ctx,
        &Draft {
            client_id,
            memo: format!("Time from {from} to {to}"),
            lines,
        },
    )?;
    let ids: Vec<i64> = entries.iter().map(|e| e.entry_id).collect();
    crate::timesheet::mark_billed(conn, ctx, client.legal_entity_id, &ids, id)?;
    Ok(id)
}

/// Voids a draft (never sent, nothing posted). A sent invoice is credited instead.
pub fn void_draft(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_DRAFT, inv.legal_entity_id)?;
    if inv.status != Status::Draft {
        return Err(CoreError::Invalid(
            "only drafts can be voided; credit a sent invoice".into(),
        ));
    }
    conn.execute("UPDATE invoice SET status = 'void' WHERE id = ?1", [id])?;
    // Time billed on the draft can go on another invoice.
    crate::timesheet::unmark_billed(conn, ctx, inv.legal_entity_id, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.void")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}")),
    )?;
    Ok(())
}

fn settle(conn: &Connection, id: i64, now_ns: u64) -> CoreResult<()> {
    conn.execute(
        "UPDATE invoice SET status = CASE WHEN total_cents - paid_cents - credited_cents <= 0
                                          THEN 'paid' ELSE 'sent' END,
             paid_at_ns = CASE WHEN total_cents - paid_cents - credited_cents <= 0
                               THEN COALESCE(paid_at_ns, ?2) END
         WHERE id = ?1 AND status IN ('sent', 'paid')",
        (id, now_ns as i64),
    )?;
    Ok(())
}

/// Records a payment (partial is fine, more than owed is refused) and posts it:
/// the deposit account (1000 unless given) against receivables. Needs `ledger.post`.
pub fn record_payment(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    paid_on: &str,
    amount_cents: i64,
    deposit_account_id: Option<i64>,
) -> CoreResult<i64> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, inv.legal_entity_id)?;
    require_company(conn, inv.legal_entity_id)?;
    if inv.status != Status::Sent {
        return Err(CoreError::Invalid(
            "payments go on a sent invoice with a balance".into(),
        ));
    }
    if amount_cents <= 0 || amount_cents > inv.balance_cents() {
        return Err(CoreError::Invalid(format!(
            "the payment must be more than 0 and at most the {} still owed",
            money(inv.balance_cents())
        )));
    }
    let deposit = match deposit_account_id {
        Some(a) => {
            let ok: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM account WHERE id = ?1 AND legal_entity_id = ?2
                   AND account_type = 'asset' AND status = 'active' AND code != ?3)",
                (a, inv.legal_entity_id, AR),
                |r| r.get(0),
            )?;
            if !ok {
                return Err(CoreError::Invalid(
                    "pick a bank or cash account of this company, not receivables".into(),
                ));
            }
            a
        }
        None => account_by_code(conn, inv.legal_entity_id, DEFAULT_DEPOSIT)?,
    };
    let ar = account_by_code(conn, inv.legal_entity_id, AR)?;
    let number = inv.number.unwrap_or_default();
    let journal_id = ledger::post_subledger_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: inv.legal_entity_id,
            entry_date: paid_on.to_string(),
            memo: format!("Payment on invoice {number} from {}", inv.client_name),
            lines: vec![
                LineInput {
                    account_id: deposit,
                    unit_id: inv.unit_id,
                    debit_cents: amount_cents,
                    credit_cents: 0,
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                },
                LineInput {
                    account_id: ar,
                    unit_id: inv.unit_id,
                    debit_cents: 0,
                    credit_cents: amount_cents,
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                },
            ],
            submit: true,
        },
        "invoice_payment",
    )?;
    conn.execute(
        "INSERT INTO invoice_payment (invoice_id, paid_on, amount_cents, deposit_account_id,
                                      journal_id, by_principal, at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        (
            id,
            paid_on,
            amount_cents,
            deposit,
            journal_id,
            &ctx.actor,
            ctx.now_ns as i64,
        ),
    )?;
    let pid = conn.last_insert_rowid();
    conn.execute(
        "UPDATE invoice SET paid_cents = paid_cents + ?2 WHERE id = ?1",
        (id, amount_cents),
    )?;
    settle(conn, id, ctx.now_ns)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.payment")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}"))
            .after(format!("{pid}|{paid_on}|{amount_cents}").as_bytes()),
    )?;
    Ok(pid)
}

fn apply_credit(
    owner_approval: bool,
    conn: &Connection,
    ctx: &Ctx,
    inv: &Invoice,
    credit_id: i64,
    amount: i64,
    date: &str,
) -> CoreResult<()> {
    let ar = account_by_code(conn, inv.legal_entity_id, AR)?;
    let credits = account_by_code(conn, inv.legal_entity_id, CREDITS)?;
    let number = inv.number.unwrap_or_default();
    let post = if owner_approval {
        ledger::post_approved_journal
    } else {
        ledger::post_subledger_journal
    };
    let journal_id = post(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: inv.legal_entity_id,
            entry_date: date.to_string(),
            memo: format!("Credit on invoice {number} to {}", inv.client_name),
            lines: vec![
                LineInput {
                    account_id: credits,
                    unit_id: inv.unit_id,
                    debit_cents: amount,
                    credit_cents: 0,
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                },
                LineInput {
                    account_id: ar,
                    unit_id: inv.unit_id,
                    debit_cents: 0,
                    credit_cents: amount,
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                },
            ],
            submit: true,
        },
        "invoice_credit",
    )?;
    conn.execute(
        "UPDATE invoice_credit SET status = 'applied', decided_by = ?2, journal_id = ?3 WHERE id = ?1",
        (credit_id, &ctx.actor, journal_id),
    )?;
    conn.execute(
        "UPDATE invoice SET credited_cents = credited_cents + ?2 WHERE id = ?1",
        (inv.id, amount),
    )?;
    settle(conn, inv.id, ctx.now_ns)
}

/// What a credit did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditOutcome {
    Applied,
    /// Over the accountant's $500: waits for the owner.
    WaitingOwner,
}

/// Credits or writes off part of a sent invoice, dated `date`. Up to $500 in
/// total on the invoice the accountant applies it; above, it goes to the owner (design doc limits;
/// decision 0016). The owner's own credits apply at once.
pub fn credit_invoice(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    amount_cents: i64,
    reason: &str,
    date: &str,
) -> CoreResult<CreditOutcome> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, inv.legal_entity_id)?;
    require_company(conn, inv.legal_entity_id)?;
    if inv.status != Status::Sent {
        return Err(CoreError::Invalid(
            "credits go on a sent invoice with a balance".into(),
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(CoreError::Invalid(
            "give a reason of up to 500 characters".into(),
        ));
    }
    let waiting: i64 = conn.query_row(
        "SELECT COALESCE(SUM(amount_cents), 0) FROM invoice_credit
         WHERE invoice_id = ?1 AND status = 'waiting_owner'",
        [id],
        |r| r.get(0),
    )?;
    if amount_cents <= 0 || amount_cents > inv.balance_cents() - waiting {
        return Err(CoreError::Invalid(format!(
            "the credit must be more than 0 and at most the {} still owed",
            money(inv.balance_cents() - waiting)
        )));
    }
    ledger::period_of(date)?;
    let owner = access::allows(conn, ctx, cap::INVOICE_CREDIT_APPROVE, inv.legal_entity_id);
    // Credits on this invoice that didn't go through the owner add up, so a
    // large credit can't be split into small ones (#191).
    let unchecked: i64 = conn.query_row(
        "SELECT COALESCE(SUM(amount_cents), 0) FROM invoice_credit
         WHERE invoice_id = ?1 AND status = 'applied' AND decided_by = requested_by",
        [id],
        |r| r.get(0),
    )?;
    let over = unchecked + amount_cents > CREDIT_LIMIT_CENTS && !owner;
    conn.execute(
        "INSERT INTO invoice_credit (invoice_id, amount_cents, reason, status, requested_by, at_ns)
         VALUES (?1, ?2, ?3, 'waiting_owner', ?4, ?5)",
        (id, amount_cents, reason, &ctx.actor, ctx.now_ns as i64),
    )?;
    let cid = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if over {
            "invoice.credit.escalate"
        } else {
            "invoice.credit"
        })
        .node(inv.legal_entity_id)
        .record(&format!("invoice:{id}"))
        .after(format!("{cid}|{amount_cents}|{reason}").as_bytes()),
    )?;
    if over {
        crate::email::notify_owner(
            conn,
            ctx,
            &format!("Credit of {} needs your approval", money(amount_cents)),
            &format!(
                "{} asked to credit {} on invoice {} to {}: {reason}. Approve or decline it in \
                 Bills and invoices.",
                ctx.actor,
                money(amount_cents),
                inv.number.unwrap_or_default(),
                inv.client_name
            ),
        )?;
        Ok(CreditOutcome::WaitingOwner)
    } else {
        apply_credit(false, conn, ctx, &inv, cid, amount_cents, date)?;
        Ok(CreditOutcome::Applied)
    }
}

/// The owner approves (posted, dated `date`) or declines a credit over the limit.
pub fn decide_credit(
    conn: &Connection,
    ctx: &Ctx,
    credit_id: i64,
    approve: bool,
    date: &str,
) -> CoreResult<()> {
    let (invoice_id, amount, status, requester): (i64, i64, String, String) = conn
        .query_row(
            "SELECT invoice_id, amount_cents, status, requested_by FROM invoice_credit WHERE id = ?1",
            [credit_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("credit {credit_id}")))?;
    let inv = load(conn, invoice_id)?;
    access::authorize(conn, ctx, cap::INVOICE_CREDIT_APPROVE, inv.legal_entity_id)?;
    if CreditStatus::from_key(&status) != CreditStatus::WaitingOwner {
        return Err(CoreError::Invalid("this credit was already decided".into()));
    }
    if requester == ctx.actor {
        return Err(CoreError::Denied(
            "you cannot approve your own credit".into(),
        ));
    }
    if approve {
        if inv.balance_cents() < amount {
            return Err(CoreError::Invalid(
                "the invoice no longer owes that much".into(),
            ));
        }
        apply_credit(true, conn, ctx, &inv, credit_id, amount, date)?;
    } else {
        conn.execute(
            "UPDATE invoice_credit SET status = 'declined', decided_by = ?2 WHERE id = ?1",
            (credit_id, &ctx.actor),
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if approve {
            "invoice.credit.approve"
        } else {
            "invoice.credit.decline"
        })
        .node(inv.legal_entity_id)
        .record(&format!("invoice:{invoice_id}"))
        .after(format!("{credit_id}|{amount}").as_bytes()),
    )?;
    Ok(())
}

/// Queues a reminder email for an overdue invoice (needs the client's email).
pub fn send_reminder(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    today: &str,
    app_origin: &str,
) -> CoreResult<()> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, inv.legal_entity_id)?;
    crate::invitations::valid_origin(app_origin)?;
    if inv.status != Status::Sent {
        return Err(CoreError::Invalid(
            "only unpaid sent invoices get reminders".into(),
        ));
    }
    let due = inv.due_date.clone().unwrap_or_default();
    if days(today)? <= days(&due)? {
        return Err(CoreError::Invalid("this invoice isn't overdue yet".into()));
    }
    let client = load_client(conn, inv.client_id)?;
    if client.email.is_empty() {
        return Err(CoreError::Invalid(
            "this client has no email; send them the link yourself".into(),
        ));
    }
    let company: String = conn.query_row(
        "SELECT name FROM node WHERE id = ?1",
        [inv.legal_entity_id],
        |r| r.get(0),
    )?;
    crate::email::enqueue(
        conn,
        ctx,
        "invoice_reminder",
        &client.email,
        &format!(
            "Reminder: invoice {} from {company}",
            inv.number.unwrap_or_default()
        ),
        &format!(
            "Invoice {} from {company} was due {due}. {} is still owed. Use the link in the \
             original email to view it, or reply to {company} with any questions.",
            inv.number.unwrap_or_default(),
            money(inv.balance_cents())
        ),
        None,
    )?;
    conn.execute(
        "UPDATE invoice SET last_reminded_at_ns = ?2 WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.remind")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}")),
    )?;
    Ok(())
}

fn load(conn: &Connection, id: i64) -> CoreResult<Invoice> {
    let mut inv = conn
        .query_row(
            "SELECT i.id, i.legal_entity_id, i.client_id, c.name, i.unit_id, i.number, i.status,
                    i.issue_date, i.due_date, i.memo, i.total_cents, i.paid_cents,
                    i.credited_cents, i.link_sha256 IS NOT NULL, i.last_reminded_at_ns,
                    i.paid_at_ns
             FROM invoice i JOIN client c ON c.id = i.client_id WHERE i.id = ?1",
            [id],
            |r| {
                Ok(Invoice {
                    id: r.get(0)?,
                    legal_entity_id: r.get(1)?,
                    client_id: r.get(2)?,
                    client_name: r.get(3)?,
                    unit_id: r.get(4)?,
                    number: r.get(5)?,
                    status: Status::from_key(&r.get::<_, String>(6)?),
                    issue_date: r.get(7)?,
                    due_date: r.get(8)?,
                    memo: r.get(9)?,
                    total_cents: r.get(10)?,
                    paid_cents: r.get(11)?,
                    credited_cents: r.get(12)?,
                    has_link: r.get(13)?,
                    last_reminded_at_ns: r.get::<_, Option<i64>>(14)?.map(|v| v as u64),
                    link_ends_at_ns: r
                        .get::<_, Option<i64>>(15)?
                        .map(|v| v as u64 + LINK_AFTER_PAID_NS),
                    link_views_ns: Vec::new(),
                    lines: Vec::new(),
                    payments: Vec::new(),
                    credits: Vec::new(),
                })
            },
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("invoice {id}")))?;
    let mut stmt = conn.prepare_cached(
        "SELECT description, quantity_milli, unit_price_cents, account_id, amount_cents
         FROM invoice_line WHERE invoice_id = ?1 ORDER BY id",
    )?;
    inv.lines = stmt
        .query_map([id], |r| {
            Ok((
                Line {
                    description: r.get(0)?,
                    quantity_milli: r.get(1)?,
                    unit_price_cents: r.get(2)?,
                    account_id: Some(r.get(3)?),
                },
                r.get(4)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare_cached(
        "SELECT viewed_at_ns FROM invoice_link_view WHERE invoice_id = ?1
         ORDER BY viewed_at_ns DESC LIMIT ?2",
    )?;
    inv.link_views_ns = stmt
        .query_map((id, MAX_VIEWS_SHOWN), |r| {
            r.get::<_, i64>(0).map(|v| v as u64)
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare_cached(
        "SELECT id, paid_on, amount_cents, journal_id FROM invoice_payment WHERE invoice_id = ?1 ORDER BY id",
    )?;
    inv.payments = stmt
        .query_map([id], |r| {
            Ok(Payment {
                id: r.get(0)?,
                paid_on: r.get(1)?,
                amount_cents: r.get(2)?,
                journal_id: r.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare_cached(
        "SELECT id, amount_cents, reason, status, requested_by FROM invoice_credit
         WHERE invoice_id = ?1 ORDER BY id",
    )?;
    inv.credits = stmt
        .query_map([id], |r| {
            Ok(Credit {
                id: r.get(0)?,
                amount_cents: r.get(1)?,
                reason: r.get(2)?,
                status: CreditStatus::from_key(&r.get::<_, String>(3)?),
                requested_by: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(inv)
}

/// One invoice.
pub fn get_invoice(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Invoice> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_READ, inv.legal_entity_id)?;
    Ok(inv)
}

/// A company's invoices, newest first, a page at a time (keyset on id).
pub fn list_invoices(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    status: Option<Status>,
    before_id: Option<i64>,
    limit: u32,
) -> CoreResult<Vec<Invoice>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM invoice WHERE legal_entity_id = ?1 AND (?2 IS NULL OR status = ?2)
               AND id < ?3 ORDER BY id DESC LIMIT ?4",
        )?
        .query_map(
            (
                entity,
                status.map(Status::key),
                before_id.unwrap_or(i64::MAX),
                limit.clamp(1, 100),
            ),
            |r| r.get(0),
        )?
        .collect::<Result<_, _>>()?;
    ids.into_iter().map(|id| load(conn, id)).collect()
}

/// Money owed by clients on `today`, by how late it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgingRow {
    pub client_id: i64,
    pub client_name: String,
    pub current_cents: i64,
    pub days_1_30_cents: i64,
    pub days_31_60_cents: i64,
    pub over_60_cents: i64,
}

/// Receivables aging per client (design: 0 to 30, 31 to 60, over 60 days late).
pub fn aging(conn: &Connection, ctx: &Ctx, entity: i64, today: &str) -> CoreResult<Vec<AgingRow>> {
    access::authorize(conn, ctx, cap::LEDGER_READ, entity)?;
    let now = days(today)?;
    let mut stmt = conn.prepare_cached(
        "SELECT i.client_id, c.name, i.due_date, i.total_cents - i.paid_cents - i.credited_cents
         FROM invoice i JOIN client c ON c.id = i.client_id
         WHERE i.legal_entity_id = ?1 AND i.status = 'sent'
         ORDER BY c.name COLLATE NOCASE, i.client_id",
    )?;
    let mut out: Vec<AgingRow> = Vec::new();
    for r in stmt.query_map([entity], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })? {
        let (client_id, name, due, owed) = r?;
        let late = now - days(&due)?;
        if out.last().map(|x| x.client_id) != Some(client_id) {
            out.push(AgingRow {
                client_id,
                client_name: name,
                ..Default::default()
            });
        }
        let row = out.last_mut().unwrap();
        match late {
            i64::MIN..=0 => row.current_cents += owed,
            1..=30 => row.days_1_30_cents += owed,
            31..=60 => row.days_31_60_cents += owed,
            _ => row.over_60_cents += owed,
        }
    }
    Ok(out)
}

/// What a client sees through the private link: no internal ids or people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicInvoice {
    pub company_name: String,
    pub client_name: String,
    pub number: i64,
    pub issue_date: String,
    pub due_date: String,
    pub memo: String,
    pub lines: Vec<(String, i64, i64, i64)>,
    pub total_cents: i64,
    pub paid_cents: i64,
    pub credited_cents: i64,
    pub paid: bool,
}

/// The answer for every link that doesn't open: unknown, replaced, revoked,
/// expired, draft or void all read the same.
fn link_unknown() -> CoreError {
    CoreError::NotFound("this invoice link isn't valid".into())
}

/// The invoice behind a live private link, if any.
fn linked_invoice(conn: &Connection, code_hex: &str, now_ns: u64) -> CoreResult<i64> {
    let code = code_hex.trim();
    if code.len() != 64 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(link_unknown());
    }
    conn.query_row(
        "SELECT id FROM invoice WHERE link_sha256 = ?1 AND status IN ('sent', 'paid')
           AND (paid_at_ns IS NULL OR paid_at_ns + ?2 > ?3)",
        (
            link_hash(code).to_vec(),
            LINK_AFTER_PAID_NS as i64,
            now_ns as i64,
        ),
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(link_unknown)
}

/// Whether `code_hex` opens a live invoice link: the free ingress filter drops
/// calls with any other code (#454). Reads only.
pub fn link_is_live(conn: &Connection, code_hex: &str, now_ns: u64) -> bool {
    linked_invoice(conn, code_hex, now_ns).is_ok()
}

/// Opens the invoice behind a private link, for anyone holding it (the client
/// has no account), and records the view: the time only, nothing about who.
pub fn open_by_link(conn: &Connection, ctx: &Ctx, code_hex: &str) -> CoreResult<PublicInvoice> {
    let id = linked_invoice(conn, code_hex, ctx.now_ns)?;
    conn.execute(
        "INSERT INTO invoice_link_view (invoice_id, viewed_at_ns) VALUES (?1, ?2)",
        (id, ctx.now_ns as i64),
    )?;
    public_invoice(conn, id)
}

/// A new private link for a sent invoice; the old one stops working at once.
/// Returns the new link's text, shown once. Needs `ledger.post`.
pub fn replace_link(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    code: &[u8; 32],
    app_origin: &str,
) -> CoreResult<String> {
    let inv = linkable(conn, ctx, id)?;
    crate::invitations::valid_origin(app_origin)?;
    conn.execute(
        "UPDATE invoice SET link_sha256 = ?2 WHERE id = ?1",
        (id, link_hash(&hex(code)).to_vec()),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.link.replace")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}")),
    )?;
    Ok(link_url(app_origin, code))
}

/// Turns off an invoice's private link. Needs `ledger.post`.
pub fn revoke_link(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let inv = linkable(conn, ctx, id)?;
    conn.execute("UPDATE invoice SET link_sha256 = NULL WHERE id = ?1", [id])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("invoice.link.revoke")
            .node(inv.legal_entity_id)
            .record(&format!("invoice:{id}")),
    )?;
    Ok(())
}

fn linkable(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Invoice> {
    let inv = load(conn, id)?;
    access::authorize(conn, ctx, cap::LEDGER_POST, inv.legal_entity_id)?;
    if !matches!(inv.status, Status::Sent | Status::Paid) {
        return Err(CoreError::Invalid("only a sent invoice has a link".into()));
    }
    Ok(inv)
}

fn public_invoice(conn: &Connection, id: i64) -> CoreResult<PublicInvoice> {
    let inv = load(conn, id)?;
    let company_name: String = conn.query_row(
        "SELECT name FROM node WHERE id = ?1",
        [inv.legal_entity_id],
        |r| r.get(0),
    )?;
    Ok(PublicInvoice {
        company_name,
        client_name: inv.client_name,
        number: inv.number.unwrap_or_default(),
        issue_date: inv.issue_date.unwrap_or_default(),
        due_date: inv.due_date.unwrap_or_default(),
        memo: inv.memo,
        lines: inv
            .lines
            .into_iter()
            .map(|(l, a)| (l.description, l.quantity_milli, l.unit_price_cents, a))
            .collect(),
        total_cents: inv.total_cents,
        paid_cents: inv.paid_cents,
        credited_cents: inv.credited_cents,
        paid: inv.status == Status::Paid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    const CODE: [u8; 32] = [7; 32];
    const ORIGIN: &str = "https://abcde-aaaaa-aaaaa-aaaaa-cai.icp0.io";

    fn client(s: &Sample, email: &str) -> i64 {
        save_client(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Client {
                id: 0,
                legal_entity_id: s.company_a,
                name: "Acme Studio".into(),
                email: email.into(),
                billing_method: BillingMethod::Fixed,
                hourly_rate_cents: 0,
                terms_days: 30,
                delivery: Delivery::Both,
                unit_id: s.location_1,
                business_line_id: None,
                archived: false,
            },
        )
        .unwrap()
    }

    fn draft(s: &Sample, client_id: i64, cents: i64) -> i64 {
        create_invoice(
            &s.conn,
            &ctx(ACCOUNTANT),
            &Draft {
                client_id,
                memo: "November work".into(),
                lines: vec![Line {
                    description: "Design work".into(),
                    quantity_milli: 1000,
                    unit_price_cents: cents,
                    account_id: None,
                }],
            },
        )
        .unwrap()
    }

    fn sent(s: &Sample, cents: i64) -> i64 {
        let c = client(s, "billing@example.com");
        let id = draft(s, c, cents);
        send_invoice(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-01", &CODE, ORIGIN).unwrap();
        id
    }

    fn balance(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT COALESCE(SUM(b.debit_cents - b.credit_cents), 0) FROM balance b
                 JOIN account a ON a.id = b.account_id
                 WHERE a.legal_entity_id = ?1 AND a.code = ?2",
                (s.company_a, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn dates_add_up() {
        assert_eq!(add_days("2026-11-01", 30).unwrap(), "2026-12-01");
        assert_eq!(add_days("2028-02-28", 1).unwrap(), "2028-02-29");
        assert_eq!(add_days("2026-12-31", 1).unwrap(), "2027-01-01");
        assert_eq!(money(12_345_678), "$123,456.78");
        assert_eq!(money(5), "$0.05");
    }

    #[test]
    fn sending_numbers_posts_and_emails() {
        let s = sample();
        let c = client(&s, "billing@example.com");
        let id = draft(&s, c, 120_000);
        let out = send_invoice(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-01", &CODE, ORIGIN).unwrap();
        assert_eq!(out.number, 1);
        assert!(out.emailed);
        assert_eq!(balance(&s, "1100"), 120_000);
        assert_eq!(balance(&s, "4000"), -120_000);
        let inv = get_invoice(&s.conn, &ctx(CPA), id).unwrap();
        assert_eq!(inv.due_date.as_deref(), Some("2026-12-01"));
        assert!(send_invoice(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-01", &CODE, ORIGIN).is_err());
        let next = draft(&s, c, 100);
        assert_eq!(
            send_invoice(
                &s.conn,
                &ctx(ACCOUNTANT),
                next,
                "2026-11-02",
                &[8; 32],
                ORIGIN
            )
            .unwrap()
            .number,
            2
        );
        // A draft can't be sent to another site.
        let third = draft(&s, c, 100);
        assert!(send_invoice(
            &s.conn,
            &ctx(ACCOUNTANT),
            third,
            "2026-11-02",
            &[9; 32],
            "https://evil.example"
        )
        .is_err());
    }

    #[test]
    fn a_client_with_no_email_gets_a_link_only() {
        let s = sample();
        let c = client(&s, "");
        let id = draft(&s, c, 5_000);
        let out = send_invoice(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-01", &CODE, ORIGIN).unwrap();
        assert!(!out.emailed);
        let anyone = ctx("2vxsx-fae");
        let public = open_by_link(&s.conn, &anyone, &hex(&CODE)).unwrap();
        assert_eq!(public.total_cents, 5_000);
        assert_eq!(public.company_name, "Company A");
        assert!(open_by_link(&s.conn, &anyone, &hex(&[1; 32])).is_err());
        assert!(open_by_link(&s.conn, &anyone, "short").is_err());
    }

    fn not_available(r: CoreResult<PublicInvoice>) -> bool {
        matches!(r, Err(CoreError::NotFound(m)) if m == "this invoice link isn't valid")
    }

    #[test]
    fn a_replaced_or_revoked_link_reads_like_an_unknown_one() {
        let s = sample();
        let id = sent(&s, 10_000);
        let anyone = ctx("2vxsx-fae");
        let old = hex(&CODE);
        assert!(open_by_link(&s.conn, &anyone, &old).is_ok());
        let url = replace_link(&s.conn, &ctx(ACCOUNTANT), id, &[8; 32], ORIGIN).unwrap();
        assert!(url.ends_with(&hex(&[8; 32])));
        assert!(not_available(open_by_link(&s.conn, &anyone, &old)));
        assert!(open_by_link(&s.conn, &anyone, &hex(&[8; 32])).is_ok());
        assert!(replace_link(&s.conn, &ctx(STAFF), id, &[6; 32], ORIGIN).is_err());
        revoke_link(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert!(not_available(open_by_link(
            &s.conn,
            &anyone,
            &hex(&[8; 32])
        )));
        assert!(!load(&s.conn, id).unwrap().has_link);
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action IN ('invoice.link.replace', 'invoice.link.revoke')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 2);
    }

    #[test]
    fn a_link_stops_90_days_after_payment_and_views_are_kept() {
        let s = sample();
        let id = sent(&s, 10_000);
        let code = hex(&CODE);
        let at = |ns: u64| Ctx {
            actor: "2vxsx-fae".into(),
            now_ns: ns,
        };
        open_by_link(&s.conn, &at(NOW + 1), &code).unwrap();
        open_by_link(&s.conn, &at(NOW + 2), &code).unwrap();
        assert_eq!(
            load(&s.conn, id).unwrap().link_views_ns,
            vec![NOW + 2, NOW + 1]
        );
        record_payment(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-10", 10_000, None).unwrap();
        let inv = load(&s.conn, id).unwrap();
        assert_eq!(inv.link_ends_at_ns, Some(NOW + LINK_AFTER_PAID_NS));
        let day = 86_400 * 1_000_000_000;
        assert!(open_by_link(&s.conn, &at(NOW + 89 * day), &code).is_ok());
        assert!(not_available(open_by_link(
            &s.conn,
            &at(NOW + 91 * day),
            &code
        )));
    }

    #[test]
    fn partial_payments_then_paid() {
        let s = sample();
        let id = sent(&s, 100_000);
        // Not into receivables itself, which would mark it paid with no money (#204).
        let ar = account_by_code(&s.conn, s.company_a, AR).unwrap();
        assert!(record_payment(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-10", 1, Some(ar)).is_err());
        record_payment(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-10", 40_000, None).unwrap();
        assert_eq!(
            get_invoice(&s.conn, &ctx(ACCOUNTANT), id).unwrap().status,
            Status::Sent
        );
        assert!(
            record_payment(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-11", 70_000, None).is_err(),
            "more than owed"
        );
        record_payment(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-12", 60_000, None).unwrap();
        let inv = get_invoice(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert_eq!(inv.status, Status::Paid);
        assert_eq!(inv.payments.len(), 2);
        assert_eq!(balance(&s, "1100"), 0);
        assert_eq!(balance(&s, "1000"), 100_000);
        assert!(record_payment(&s.conn, &ctx(CPA), id, "2026-11-12", 1, None).is_err());
    }

    #[test]
    fn a_600_credit_goes_to_the_owner() {
        let s = sample();
        let id = sent(&s, 100_000);
        assert_eq!(
            credit_invoice(
                &s.conn,
                &ctx(ACCOUNTANT),
                id,
                60_000,
                "service issue",
                "2026-11-15"
            )
            .unwrap(),
            CreditOutcome::WaitingOwner
        );
        assert_eq!(
            get_invoice(&s.conn, &ctx(ACCOUNTANT), id)
                .unwrap()
                .credited_cents,
            0
        );
        let cid = get_invoice(&s.conn, &ctx(ACCOUNTANT), id).unwrap().credits[0].id;
        assert!(matches!(
            decide_credit(&s.conn, &ctx(CONTROLLER), cid, true, "2026-11-16"),
            Err(CoreError::Denied(_))
        ));
        decide_credit(&s.conn, &ctx(OWNER), cid, true, "2026-11-16").unwrap();
        let inv = get_invoice(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert_eq!(inv.credited_cents, 60_000);
        assert_eq!(inv.balance_cents(), 40_000);
        assert_eq!(balance(&s, "4800"), 60_000);
        assert_eq!(balance(&s, "1100"), 40_000);
    }

    #[test]
    fn a_small_credit_applies_at_once() {
        let s = sample();
        let id = sent(&s, 100_000);
        assert_eq!(
            credit_invoice(
                &s.conn,
                &ctx(ACCOUNTANT),
                id,
                50_000,
                "discount",
                "2026-11-15"
            )
            .unwrap(),
            CreditOutcome::Applied
        );
        assert!(credit_invoice(
            &s.conn,
            &ctx(ACCOUNTANT),
            id,
            50_001,
            "too much",
            "2026-11-15"
        )
        .is_err());
        assert!(credit_invoice(&s.conn, &ctx(ACCOUNTANT), id, 10, " ", "2026-11-15").is_err());
    }

    #[test]
    fn small_credits_that_add_up_over_500_go_to_the_owner() {
        let s = sample();
        let id = sent(&s, 400_000);
        let credit = |who, cents| {
            credit_invoice(&s.conn, &ctx(who), id, cents, "split", "2026-11-15").unwrap()
        };
        assert_eq!(credit(ACCOUNTANT, 40_000), CreditOutcome::Applied);
        // $400 already applied without the owner: $200 more is over $500 (#191).
        assert_eq!(credit(ACCOUNTANT, 20_000), CreditOutcome::WaitingOwner);
        assert_eq!(credit(ACCOUNTANT, 10_000), CreditOutcome::Applied);
        assert_eq!(credit(ACCOUNTANT, 1), CreditOutcome::WaitingOwner);
    }

    #[test]
    fn aging_buckets_and_reminders() {
        let s = sample();
        let id = sent(&s, 10_000);
        let rows = aging(&s.conn, &ctx(ACCOUNTANT), s.company_a, "2026-12-20").unwrap();
        assert_eq!(rows[0].days_1_30_cents, 10_000);
        let rows = aging(&s.conn, &ctx(ACCOUNTANT), s.company_a, "2027-02-15").unwrap();
        assert_eq!(rows[0].over_60_cents, 10_000);
        assert!(
            send_reminder(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-20", ORIGIN).is_err(),
            "not overdue"
        );
        send_reminder(&s.conn, &ctx(ACCOUNTANT), id, "2026-12-20", ORIGIN).unwrap();
        assert!(get_invoice(&s.conn, &ctx(ACCOUNTANT), id)
            .unwrap()
            .last_reminded_at_ns
            .is_some());
    }

    #[test]
    fn drafts_change_and_void_but_sent_ones_dont() {
        let s = sample();
        let c = client(&s, "");
        let id = draft(&s, c, 1_000);
        let d = Draft {
            client_id: c,
            memo: String::new(),
            lines: vec![Line {
                description: "Two hours".into(),
                quantity_milli: 2_500,
                unit_price_cents: 3_333,
                account_id: None,
            }],
        };
        update_draft(&s.conn, &ctx(ACCOUNTANT), id, &d).unwrap();
        assert_eq!(
            get_invoice(&s.conn, &ctx(ACCOUNTANT), id)
                .unwrap()
                .total_cents,
            8_333,
            "rounded to the cent"
        );
        void_draft(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        let other = sent(&s, 1_000);
        assert!(update_draft(&s.conn, &ctx(ACCOUNTANT), other, &d).is_err());
        assert!(void_draft(&s.conn, &ctx(ACCOUNTANT), other).is_err());
    }

    #[test]
    fn clients_are_checked() {
        let s = sample();
        let mut c = Client {
            id: 0,
            legal_entity_id: s.company_a,
            name: "Hourly Co".into(),
            email: "not an email".into(),
            billing_method: BillingMethod::Hourly,
            hourly_rate_cents: 0,
            terms_days: 15,
            delivery: Delivery::Link,
            unit_id: s.location_1,
            business_line_id: None,
            archived: false,
        };
        assert!(save_client(&s.conn, &ctx(ACCOUNTANT), &c).is_err());
        c.email = "ap@example.com".into();
        assert!(
            save_client(&s.conn, &ctx(ACCOUNTANT), &c).is_err(),
            "hourly needs a rate"
        );
        c.hourly_rate_cents = 9_500;
        assert!(save_client(&s.conn, &ctx(STAFF), &c).is_err());
        c.unit_id = s.location_3;
        assert!(
            save_client(&s.conn, &ctx(ACCOUNTANT), &c).is_err(),
            "location of another company"
        );
        c.unit_id = s.location_1;
        let id = save_client(&s.conn, &ctx(ACCOUNTANT), &c).unwrap();
        assert_eq!(
            list_clients(&s.conn, &ctx(CPA), s.company_a).unwrap()[0].id,
            id
        );
    }

    #[test]
    fn closed_months_refuse_invoices() {
        let s = sample();
        let c = client(&s, "");
        let id = draft(&s, c, 1_000);
        s.conn
            .execute(
                "INSERT INTO period_close (legal_entity_id, period, status, changed_at_ns)
                 VALUES (?1, 202611, 'hard_closed', 1)",
                [s.company_a],
            )
            .unwrap();
        assert!(matches!(
            send_invoice(&s.conn, &ctx(ACCOUNTANT), id, "2026-11-05", &CODE, ORIGIN),
            Err(CoreError::Denied(_))
        ));
        send_invoice(&s.conn, &ctx(ACCOUNTANT), id, "2026-12-01", &CODE, ORIGIN).unwrap();
    }

    #[test]
    fn hourly_drafts_come_from_approved_time_once() {
        use crate::catalogs::PayType;
        use crate::people::{self, JobInput, PersonInput};
        let s = sample();
        let mut c = Client {
            id: 0,
            legal_entity_id: s.company_a,
            name: "Hourly Co".into(),
            email: String::new(),
            billing_method: BillingMethod::Hourly,
            hourly_rate_cents: 9_000,
            terms_days: 15,
            delivery: Delivery::Link,
            unit_id: s.location_1,
            business_line_id: None,
            archived: false,
        };
        c.id = save_client(&s.conn, &ctx(ACCOUNTANT), &c).unwrap();
        let person = people::save_person(
            &s.conn,
            &ctx(HR),
            &PersonInput {
                id: None,
                display_name: "Ann".into(),
                work_email: None,
                work_phone: None,
                principal: None,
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
        let job: i64 = s
            .conn
            .query_row("SELECT id FROM job WHERE person_id = ?1", [person], |r| {
                r.get(0)
            })
            .unwrap();
        // Monday 2026-12-07 15:00 UTC (9:00 in Chicago): 90 minutes, then 60 more.
        let start = 1_796_655_600u64 * 1_000_000_000;
        for (offset_h, minutes) in [(0u64, 90u64), (3, 60)] {
            let a = start + offset_h * 3_600_000_000_000;
            s.conn
                .execute(
                    "INSERT INTO time_entry (person_id, job_id, place_id, started_at_ns, ended_at_ns,
                                             client_id, project, created_by, updated_by, updated_at_ns)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'Website', 'x', 'x', 1)",
                    (person, job, s.location_1, a as i64, (a + minutes * 60_000_000_000) as i64, c.id),
                )
                .unwrap();
        }
        let draft_ =
            || draft_from_time(&s.conn, &ctx(ACCOUNTANT), c.id, "2026-12-07", "2026-12-13");
        assert!(draft_().is_err(), "the week isn't approved yet");
        s.conn
            .execute(
                "INSERT INTO timesheet (person_id, place_id, week_start, status, minutes,
                     overtime_minutes, needs_owner, submitted_by, submitted_at_ns)
                 VALUES (?1, ?2, '2026-12-07', 'approved', 150, 0, 0, 'x', 1)",
                (person, s.location_1),
            )
            .unwrap();
        let id = draft_().unwrap();
        let inv = get_invoice(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert_eq!(inv.lines.len(), 1);
        assert_eq!(inv.lines[0].0.quantity_milli, 2_500);
        assert_eq!(
            inv.lines[0].0.description,
            "Ann, Website, 2026-12-07 to 2026-12-13"
        );
        assert_eq!(inv.total_cents, 22_500);
        assert!(draft_().is_err(), "the time is billed now");
        void_draft(&s.conn, &ctx(ACCOUNTANT), id).unwrap();
        assert!(draft_().is_ok(), "voiding frees the time");
    }

    #[test]
    fn time_rounds_and_groups() {
        use crate::timesheet::BillableEntry;
        let e = |name: &str, minutes, rate| BillableEntry {
            entry_id: 1,
            person_id: 1,
            person_name: name.into(),
            date: "2026-12-07".into(),
            minutes,
            client_id: Some(1),
            project: None,
            job_title_id: None,
            bill_rate_cents: rate,
        };
        assert_eq!(hours_milli(1), 17);
        assert_eq!(hours_milli(90), 1_500);
        let lines = lines_from_time(
            &[
                e("Ann", 30, None),
                e("Ann", 30, None),
                e("Bo", 45, Some(12_000)),
            ],
            9_000,
            "2026-12-07",
            "2026-12-07",
        )
        .unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            (lines[0].quantity_milli, lines[0].unit_price_cents),
            (1_000, 9_000)
        );
        assert_eq!(
            (lines[1].quantity_milli, lines[1].unit_price_cents),
            (750, 12_000)
        );
        assert!(lines_from_time(&[e("Ann", 30, None)], 0, "2026-12-07", "2026-12-07").is_err());
    }
}
