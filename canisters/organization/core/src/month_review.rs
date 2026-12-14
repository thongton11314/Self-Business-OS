//! Month in review (#392; decision 0044; mockup board 49). When a company's
//! month is signed off, Ask writes a one-page plain-language summary from that
//! frozen version: sales, profit, cash, what happened, what to watch. It is
//! written once per version, the first time someone who reads that company's
//! books opens Home, and only within the owner's Ask spend limit (no new
//! spending). Only figures and account names go to Anthropic: no names of
//! people, customers or vendors, and not the company's name.
//!
//! Who sees it: whoever reads the company's books (the same people as the
//! frozen versions). The PDF is the same text; each download is audited.

use crate::assistant::{self, Begin};
use crate::package;
use crate::report_versions::{self, Sheet, Version};
use crate::{access, audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use serde_json::json;

/// Reviews are written for months signed off this recently.
pub const WRITE_WITHIN_NS: u64 = 45 * 24 * 3_600_000_000_000;
/// A write that never finished may start again after this long.
pub const STALE_WRITE_NS: u64 = 10 * 60 * 1_000_000_000;
/// The longest review kept, in characters.
pub const MAX_BODY: usize = 6_000;
const PDF_WIDTH: usize = 95;
const PDF_LINES: usize = 54;

const SYSTEM: &str = "You write a one-page Month in review for the owner of a small business, from the signed-off figures for one month. Use only the figures given; never invent a number, a cause or a name. Plain words, short sentences, no accounting jargon, US dollars. Use exactly these markdown headings, in this order: ## Sales, ## Profit, ## Cash, ## What happened, ## What to watch. Under each, two to four sentences or short bullets. Under 350 words in all. If a comparison with the month before isn't given, don't make one.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonthReview {
    pub id: i64,
    pub version_id: i64,
    pub legal_entity_id: i64,
    pub company_name: String,
    /// YYYYMM.
    pub period: u32,
    pub body: String,
    pub written_at_ns: u64,
}

/// What to do about a version's review.
pub enum Start {
    /// Send this request body to Anthropic, then call [`finish`] or [`fail`].
    Write { begin: Begin, body: Vec<u8> },
    /// Already written or being written: nothing to do.
    Done,
    /// Ask can't go ahead (no key, turned off, limit reached): the reason.
    Paused(String),
}

fn dollars(cents: i64) -> String {
    format!("${}", package::money(cents))
}

fn month_name(p: u32) -> String {
    const M: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let m = (p % 100).clamp(1, 12) as usize;
    format!("{} {}", M[m - 1], p / 100)
}

fn total(v: &Version, sheet: Sheet, name: &str) -> Option<i64> {
    v.totals
        .iter()
        .find(|t| t.sheet == sheet && t.name == name)
        .map(|t| t.amount_cents)
}

/// The figures sent to Anthropic: totals, the largest lines and the month
/// before when it was signed off too. Account names only; no company name.
pub fn facts(v: &Version, before: Option<&Version>) -> String {
    let mut out = vec![format!(
        "Month: {} (signed off, {} basis).",
        month_name(v.summary.period),
        v.summary.basis.key()
    )];
    let line = |label: &str, sheet: Sheet, name: &str, out: &mut Vec<String>| {
        if let Some(now) = total(v, sheet, name) {
            let prev = before.and_then(|b| total(b, sheet, name));
            out.push(match prev {
                Some(p) => format!("{label}: {} (month before: {}).", dollars(now), dollars(p)),
                None => format!("{label}: {}.", dollars(now)),
            });
        }
    };
    line("Sales (revenue)", Sheet::Pnl, "revenue", &mut out);
    line("Expenses", Sheet::Pnl, "expenses", &mut out);
    line("Profit (net income)", Sheet::Pnl, "net_income", &mut out);
    line(
        "Profit so far this fiscal year",
        Sheet::PnlYtd,
        "net_income",
        &mut out,
    );
    line(
        "Cash at the start of the month",
        Sheet::CashFlow,
        "cash_start",
        &mut out,
    );
    line(
        "Cash at the end of the month",
        Sheet::CashFlow,
        "cash_end",
        &mut out,
    );
    line(
        "Cash from day-to-day operations",
        Sheet::CashFlow,
        "operating",
        &mut out,
    );
    line(
        "Cash spent on equipment and investments",
        Sheet::CashFlow,
        "investing",
        &mut out,
    );
    line(
        "Cash from loans and owners",
        Sheet::CashFlow,
        "financing",
        &mut out,
    );
    line(
        "Owed to others at month end (liabilities)",
        Sheet::BalanceSheet,
        "liabilities",
        &mut out,
    );
    let mut top = |section: &str, label: &str, n: usize| {
        let mut ls: Vec<_> = v
            .lines
            .iter()
            .filter(|l| l.sheet == Sheet::Pnl && l.section == section && l.amount_cents != 0)
            .collect();
        ls.sort_by_key(|l| std::cmp::Reverse(l.amount_cents.abs()));
        if !ls.is_empty() {
            let list: Vec<String> = ls
                .iter()
                .take(n)
                .map(|l| format!("{} {}", l.name, dollars(l.amount_cents)))
                .collect();
            out.push(format!("{label}: {}.", list.join("; ")));
        }
    };
    top("revenue", "Largest sales lines", 3);
    top("expense", "Largest expense lines", 5);
    let tax: i64 = v.tax.iter().map(|t| t.tax_cents).sum();
    if tax != 0 {
        out.push(format!("Sales tax collected: {}.", dollars(tax)));
    }
    out.join("\n")
}

/// The request body: one call, no tools.
pub fn request_body(model: &str, facts: &str) -> Vec<u8> {
    json!({
        "model": model,
        "max_tokens": 1500,
        "system": SYSTEM,
        "output_config": {"effort": "low"},
        "fallbacks": "default",
        "messages": [{"role": "user", "content": facts}],
    })
    .to_string()
    .into_bytes()
}

/// The current version of the month before, if signed off.
fn version_before(conn: &Connection, v: &Version) -> CoreResult<Option<Version>> {
    let p = v.summary.period;
    let prev = if p % 100 == 1 { p - 100 + 11 } else { p - 1 };
    let id: Option<i64> = conn
        .query_row(
            "SELECT id FROM report_version WHERE legal_entity_id = ?1 AND period = ?2
             ORDER BY version_no DESC LIMIT 1",
            (v.summary.legal_entity_id, prev),
            |r| r.get(0),
        )
        .optional()?;
    id.map(|i| report_versions::load(conn, i)).transpose()
}

/// Companies whose books the caller reads.
fn readable_companies(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<i64>> {
    let ids: Vec<i64> = conn
        .prepare_cached("SELECT id FROM node WHERE kind = 'legal_entity' ORDER BY id")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let mut out = Vec::new();
    for id in ids {
        let anc = access::ancestors(conn, id)?;
        if access::grants_allow(&grants, access::cap::LEDGER_READ, &anc) {
            out.push(id);
        }
    }
    Ok(out)
}

/// The newest signed-off version, among the caller's companies, that still
/// needs its review: signed off in the last 45 days, not superseded, none
/// written or being written.
pub fn next_to_write(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    let since = ctx.now_ns.saturating_sub(WRITE_WITHIN_NS) as i64;
    let stale = ctx.now_ns.saturating_sub(STALE_WRITE_NS) as i64;
    for company in readable_companies(conn, ctx)? {
        let id: Option<i64> = conn
            .query_row(
                "SELECT v.id FROM report_version v
                 WHERE v.legal_entity_id = ?1 AND v.signed_off_at_ns >= ?2
                   AND NOT EXISTS (SELECT 1 FROM report_version w
                       WHERE w.legal_entity_id = v.legal_entity_id AND w.period = v.period
                         AND w.version_no > v.version_no)
                   AND NOT EXISTS (SELECT 1 FROM month_review m WHERE m.version_id = v.id
                       AND (m.status = 'written' OR (m.status = 'writing' AND m.started_at_ns > ?3)
                            OR (m.status = 'failed' AND m.started_at_ns > ?3)))
                 ORDER BY v.period DESC LIMIT 1",
                (company, since, stale),
                |r| r.get(0),
            )
            .optional()?;
        if id.is_some() {
            return Ok(id);
        }
    }
    Ok(None)
}

/// Starts writing a version's review: checks the caller reads the books and
/// that Ask may go ahead (the owner's limits), then marks it as being written.
pub fn start(conn: &Connection, ctx: &Ctx, version_id: i64) -> CoreResult<Start> {
    let v = report_versions::get(conn, ctx, version_id)?;
    let stale = ctx.now_ns.saturating_sub(STALE_WRITE_NS) as i64;
    let busy: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM month_review WHERE version_id = ?1
             AND (status = 'written' OR (status IN ('writing', 'failed') AND started_at_ns > ?2)))",
        (version_id, stale),
        |r| r.get(0),
    )?;
    if busy || v.summary.superseded {
        return Ok(Start::Done);
    }
    let begin = assistant::begin(conn, ctx)?;
    let model = match &begin {
        Begin::Paused(why) => return Ok(Start::Paused(why.clone())),
        Begin::Ready { model, .. } => model.clone(),
    };
    let before = version_before(conn, &v)?;
    let body = request_body(&model, &facts(&v, before.as_ref()));
    conn.execute(
        "INSERT INTO month_review (version_id, legal_entity_id, period, status, started_by,
             started_at_ns)
         VALUES (?1, ?2, ?3, 'writing', ?4, ?5)
         ON CONFLICT (version_id) DO UPDATE SET status = 'writing', started_by = ?4,
             started_at_ns = ?5",
        rusqlite::params![
            version_id,
            v.summary.legal_entity_id,
            v.summary.period,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    Ok(Start::Write { begin, body })
}

/// Keeps the text Ask wrote: control characters dropped, at most 6,000.
pub fn clean_body(text: &str) -> String {
    text.trim()
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(MAX_BODY)
        .collect()
}

/// Saves the written review and audits it (not the words).
pub fn finish(
    conn: &Connection,
    ctx: &Ctx,
    version_id: i64,
    text: &str,
    model: &str,
) -> CoreResult<()> {
    let body = clean_body(text);
    if body.is_empty() {
        return fail(conn, version_id);
    }
    let company: i64 = conn
        .query_row(
            "SELECT legal_entity_id FROM month_review WHERE version_id = ?1",
            [version_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("month review for version {version_id}")))?;
    conn.execute(
        "UPDATE month_review SET status = 'written', body = ?1, model = ?2, written_at_ns = ?3
         WHERE version_id = ?4",
        rusqlite::params![body, model, ctx.now_ns as i64, version_id],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("report.month_review.write")
            .node(company)
            .record(&format!("report_version:{version_id}")),
    )
    .map(|_| ())
}

/// The write didn't finish; it may be tried again later.
pub fn fail(conn: &Connection, version_id: i64) -> CoreResult<()> {
    conn.execute(
        "UPDATE month_review SET status = 'failed' WHERE version_id = ?1 AND status = 'writing'",
        [version_id],
    )?;
    Ok(())
}

const SELECT: &str = "SELECT m.id, m.version_id, m.legal_entity_id, n.name, m.period, m.body,
        m.written_at_ns
     FROM month_review m JOIN node n ON n.id = m.legal_entity_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<MonthReview> {
    Ok(MonthReview {
        id: r.get(0)?,
        version_id: r.get(1)?,
        legal_entity_id: r.get(2)?,
        company_name: r.get(3)?,
        period: r.get(4)?,
        body: r.get(5)?,
        written_at_ns: r.get::<_, i64>(6)? as u64,
    })
}

/// The newest written review of each company whose books the caller reads.
pub fn latest(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<MonthReview>> {
    let mut out = Vec::new();
    for company in readable_companies(conn, ctx)? {
        let r = conn
            .query_row(
                &format!(
                    "{SELECT} WHERE m.legal_entity_id = ?1 AND m.status = 'written'
                     ORDER BY m.period DESC, m.id DESC LIMIT 1"
                ),
                [company],
                row,
            )
            .optional()?;
        out.extend(r);
    }
    out.sort_by(|a, b| {
        b.period
            .cmp(&a.period)
            .then(a.company_name.cmp(&b.company_name))
    });
    Ok(out)
}

/// Splits text into lines of at most `width` characters at spaces.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.lines() {
        let para = para.trim();
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut line = String::new();
        for word in para.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(line);
    }
    out
}

/// The review as a one-page PDF, the same text as the screen. Audited.
pub fn pdf(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Vec<u8>> {
    let r = conn
        .query_row(
            &format!("{SELECT} WHERE m.id = ?1 AND m.status = 'written'"),
            [id],
            row,
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("month review {id}")))?;
    report_versions::read_company(conn, ctx, r.legal_entity_id)?;
    let mut lines = vec![
        format!("{} in review", month_name(r.period)),
        format!(
            "{}, written by Ask from the signed-off books",
            r.company_name
        ),
        String::new(),
    ];
    let text = r
        .body
        .lines()
        .map(|l| l.trim_start_matches('#').trim().replace("**", ""))
        .collect::<Vec<_>>()
        .join("\n");
    lines.extend(wrap(&text, PDF_WIDTH));
    lines.truncate(PDF_LINES);
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("report.month_review.download")
            .node(r.legal_entity_id)
            .record(&format!("month_review:{id}")),
    )?;
    Ok(package::pdf(&lines, &[]))
}

#[cfg(test)]
mod tests;
