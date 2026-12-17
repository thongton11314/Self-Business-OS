//! Frozen month-end versions, the CPA package and the sales tax report (#98;
//! design doc module 11, decision 0016).
//!
//! When a month is hard closed (the sign-off: a controller or the owner, never
//! the soft closer) the month's statements and sales tax are copied into a
//! version that never changes; database triggers refuse any update or delete.
//! Reopening and closing again adds the next version, and the earlier one stays
//! so the CPA can see what was signed off when.
//!
//! The CPA package is built from a version, as a workbook and a PDF, on request
//! (the same version always gives the same bytes). Each download is audited.
//! Sharing it by expiring link reuses share links (#80): the browser stores the
//! two files with the company and makes a link.

use crate::access::{self, cap};
use crate::org::Basis as EntityBasis;
use crate::package::{self, Cell, Table};
use crate::reports::{self, Basis, Kind, Section};
use crate::{audit, period, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// Package bytes per call; bigger packages are fetched in chunks.
pub const CHUNK_BYTES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// The month's profit and loss.
    Pnl,
    /// Fiscal year to date, through the month.
    PnlYtd,
    BalanceSheet,
    CashFlow,
}

impl Sheet {
    pub const ALL: [Sheet; 4] = [
        Sheet::Pnl,
        Sheet::PnlYtd,
        Sheet::BalanceSheet,
        Sheet::CashFlow,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Sheet::Pnl => "pnl",
            Sheet::PnlYtd => "pnl_ytd",
            Sheet::BalanceSheet => "balance_sheet",
            Sheet::CashFlow => "cash_flow",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        Sheet::ALL.into_iter().find(|s| s.key() == k)
    }
    fn title(self) -> &'static str {
        match self {
            Sheet::Pnl => "Profit and loss",
            Sheet::PnlYtd => "Profit and loss, year to date",
            Sheet::BalanceSheet => "Balance sheet",
            Sheet::CashFlow => "Cash flow",
        }
    }
}

fn section_key(s: Section) -> &'static str {
    match s {
        Section::Revenue => "revenue",
        Section::Expense => "expense",
        Section::CashAdjustment => "cash_adjustment",
        Section::Asset => "asset",
        Section::Liability => "liability",
        Section::Equity => "equity",
        Section::Operating => "operating",
        Section::Investing => "investing",
        Section::Financing => "financing",
    }
}

fn section_title(k: &str) -> &'static str {
    match k {
        "revenue" => "Revenue",
        "expense" => "Expenses",
        "cash_adjustment" => "Cash adjustments",
        "asset" => "Assets",
        "liability" => "Liabilities",
        "equity" => "Equity",
        "operating" => "Operating",
        "investing" => "Investing",
        "financing" => "Financing",
        _ => "Other",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionLine {
    pub sheet: Sheet,
    pub section: String,
    pub code: String,
    pub name: String,
    pub amount_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionTotal {
    pub sheet: Sheet,
    pub name: String,
    pub amount_cents: i64,
}

/// Sales tax collected at one location in a month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxRow {
    /// Two-letter state from the location's address, or "" when the address
    /// has none.
    pub state: String,
    pub unit_id: i64,
    pub unit_name: String,
    /// Net sales (collected less tax and tips) and the tax collected on them.
    pub sales_cents: i64,
    pub tax_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionSummary {
    pub id: i64,
    pub legal_entity_id: i64,
    pub period: u32,
    pub version_no: u32,
    pub basis: EntityBasis,
    pub signed_off_by: String,
    pub signed_off_at_ns: u64,
    pub content_sha256: Vec<u8>,
    /// Newer versions of the same month exist (it was reopened and closed again).
    pub superseded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub summary: VersionSummary,
    pub company_name: String,
    pub lines: Vec<VersionLine>,
    pub totals: Vec<VersionTotal>,
    pub tax: Vec<TaxRow>,
}

// ---- sales tax ----

const STATES: &[&str] = &[
    "AL", "AK", "AZ", "AR", "CA", "CO", "CT", "DE", "DC", "FL", "GA", "HI", "ID", "IL", "IN", "IA",
    "KS", "KY", "LA", "ME", "MD", "MA", "MI", "MN", "MS", "MO", "MT", "NE", "NV", "NH", "NJ", "NM",
    "NY", "NC", "ND", "OH", "OK", "OR", "PA", "RI", "SC", "SD", "TN", "TX", "UT", "VT", "VA", "WA",
    "WV", "WI", "WY", "PR", "GU", "VI", "AS", "MP",
];

/// The state in a typed US address: the last two-letter state code, so
/// "12 Main St, Houston, TX 77002" gives "TX". "" when there is none.
pub fn state_of(address: &str) -> String {
    address
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() == 2)
        .map(|t| t.to_ascii_uppercase())
        .rfind(|t| STATES.contains(&t.as_str()))
        .unwrap_or_default()
}

fn month_prefix(p: u32) -> String {
    format!("{:04}-{:02}-", p / 100, p % 100)
}

/// Sales tax by state and location for a company's month, from point-of-sale
/// data (Square and file imports), with no access check.
fn tax_rows(conn: &Connection, entity: i64, p: u32) -> CoreResult<Vec<TaxRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT n.id, n.name, n.address,
                COALESCE(SUM(CASE WHEN e.bucket = 'sales' THEN e.amount_cents END), 0),
                COALESCE(SUM(CASE WHEN e.bucket = 'tax' THEN e.amount_cents END), 0)
         FROM node n JOIN pos_entry e ON e.unit_id = n.id
         WHERE n.legal_entity_id = ?1 AND substr(e.for_day, 1, 8) = ?2
         GROUP BY n.id",
    )?;
    let mut rows: Vec<TaxRow> = stmt
        .query_map((entity, month_prefix(p)), |r| {
            Ok(TaxRow {
                unit_id: r.get(0)?,
                unit_name: r.get(1)?,
                state: state_of(&r.get::<_, Option<String>>(2)?.unwrap_or_default()),
                sales_cents: r.get(3)?,
                tax_cents: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    rows.retain(|r| r.sales_cents != 0 || r.tax_cents != 0);
    rows.sort_by(|a, b| {
        (a.state.is_empty(), &a.state, a.unit_name.to_lowercase()).cmp(&(
            b.state.is_empty(),
            &b.state,
            b.unit_name.to_lowercase(),
        ))
    });
    Ok(rows)
}

pub(crate) fn read_company(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<()> {
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM node WHERE id = ?1", [entity], |r| {
            r.get(0)
        })
        .optional()?;
    if kind.as_deref() != Some("legal_entity") {
        return Err(CoreError::NotFound(format!("company {entity}")));
    }
    access::authorize(conn, ctx, cap::LEDGER_READ, entity).map(|_| ())
}

/// The live sales tax report for a company's month (Reports). Readers of the
/// company's books or its sales.
pub fn sales_tax(conn: &Connection, ctx: &Ctx, entity: i64, p: u32) -> CoreResult<Vec<TaxRow>> {
    period::valid_period(p)?;
    if !access::allows(conn, ctx, cap::SALES_READ, entity) {
        read_company(conn, ctx, entity)?;
    }
    tax_rows(conn, entity, p)
}

// ---- freezing ----

fn entity_basis(conn: &Connection, entity: i64) -> CoreResult<EntityBasis> {
    let b: Option<String> = conn
        .query_row(
            "SELECT basis FROM legal_entity WHERE node_id = ?1",
            [entity],
            |r| r.get(0),
        )
        .optional()?;
    Ok(if b.as_deref() == Some("cash") {
        EntityBasis::Cash
    } else {
        EntityBasis::Accrual
    })
}

/// Canonical bytes of a version's numbers, for its SHA-256.
fn digest(
    entity: i64,
    p: u32,
    no: u32,
    lines: &[VersionLine],
    totals: &[VersionTotal],
    tax: &[TaxRow],
) -> Vec<u8> {
    let mut h = Sha256::new();
    h.update(format!("v1|{entity}|{p}|{no}\n"));
    for l in lines {
        h.update(format!(
            "L|{}|{}|{}|{}|{}\n",
            l.sheet.key(),
            l.section,
            l.code,
            l.name,
            l.amount_cents
        ));
    }
    for t in totals {
        h.update(format!(
            "T|{}|{}|{}\n",
            t.sheet.key(),
            t.name,
            t.amount_cents
        ));
    }
    for t in tax {
        h.update(format!(
            "X|{}|{}|{}|{}|{}\n",
            t.state, t.unit_id, t.unit_name, t.sales_cents, t.tax_cents
        ));
    }
    h.finalize().to_vec()
}

/// Copies the month's statements and sales tax into a new version. Called by
/// `period::hard_close` after its own checks, in the same transaction.
pub(crate) fn freeze(conn: &Connection, ctx: &Ctx, entity: i64, p: u32) -> CoreResult<i64> {
    let basis = entity_basis(conn, entity)?;
    let pnl_basis = match basis {
        EntityBasis::Accrual => Basis::Accrual,
        EntityBasis::Cash => Basis::Cash,
    };
    let fy = reports::first_period_of_fiscal_year(conn, entity, p)?;
    let built = [
        (Sheet::Pnl, Kind::ProfitAndLoss, p),
        (Sheet::PnlYtd, Kind::ProfitAndLoss, fy),
        (Sheet::BalanceSheet, Kind::BalanceSheet, p),
        (Sheet::CashFlow, Kind::CashFlow, p),
    ];
    let mut lines = Vec::new();
    let mut totals = Vec::new();
    for (sheet, kind, from) in built {
        let st = reports::build(conn, &[entity], None, kind, pnl_basis, from, p)?;
        for l in st.lines {
            lines.push(VersionLine {
                sheet,
                section: section_key(l.section).into(),
                code: l.code,
                name: l.name,
                amount_cents: l.amount_cents,
            });
        }
        for (name, amount_cents) in st.totals {
            totals.push(VersionTotal {
                sheet,
                name,
                amount_cents,
            });
        }
    }
    let tax = tax_rows(conn, entity, p)?;
    let no: u32 = conn.query_row(
        "SELECT COALESCE(MAX(version_no), 0) + 1 FROM report_version
         WHERE legal_entity_id = ?1 AND period = ?2",
        (entity, p),
        |r| r.get(0),
    )?;
    let sha = digest(entity, p, no, &lines, &totals, &tax);
    conn.execute(
        "INSERT INTO report_version (legal_entity_id, period, version_no, basis,
             signed_off_by, signed_off_at_ns, content_sha256)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            entity,
            p,
            no,
            basis.key(),
            &ctx.actor,
            ctx.now_ns as i64,
            &sha
        ],
    )?;
    let id = conn.last_insert_rowid();
    {
        let mut ins = conn.prepare_cached(
            "INSERT INTO report_version_line (version_id, sheet, position, section, code, name, amount_cents)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (i, l) in lines.iter().enumerate() {
            ins.execute(rusqlite::params![
                id,
                l.sheet.key(),
                i as i64,
                &l.section,
                &l.code,
                &l.name,
                l.amount_cents
            ])?;
        }
        let mut ins = conn.prepare_cached(
            "INSERT INTO report_version_total (version_id, sheet, name, amount_cents)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for t in &totals {
            ins.execute(rusqlite::params![
                id,
                t.sheet.key(),
                &t.name,
                t.amount_cents
            ])?;
        }
        let mut ins = conn.prepare_cached(
            "INSERT INTO report_version_tax (version_id, position, state, unit_id, unit_name, sales_cents, tax_cents)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (i, t) in tax.iter().enumerate() {
            ins.execute(rusqlite::params![
                id,
                i as i64,
                &t.state,
                t.unit_id,
                &t.unit_name,
                t.sales_cents,
                t.tax_cents
            ])?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("report.version_freeze")
            .node(entity)
            .record(&format!("report_version:{id}"))
            .after(&sha),
    )?;
    Ok(id)
}

// ---- reading ----

const SUMMARY: &str = "SELECT v.id, v.legal_entity_id, v.period, v.version_no, v.basis,
        v.signed_off_by, v.signed_off_at_ns, v.content_sha256,
        EXISTS (SELECT 1 FROM report_version w WHERE w.legal_entity_id = v.legal_entity_id
                AND w.period = v.period AND w.version_no > v.version_no)
    FROM report_version v";

fn summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<VersionSummary> {
    Ok(VersionSummary {
        id: r.get(0)?,
        legal_entity_id: r.get(1)?,
        period: r.get(2)?,
        version_no: r.get(3)?,
        basis: if r.get::<_, String>(4)? == "cash" {
            EntityBasis::Cash
        } else {
            EntityBasis::Accrual
        },
        signed_off_by: r.get(5)?,
        signed_off_at_ns: r.get::<_, i64>(6)? as u64,
        content_sha256: r.get(7)?,
        superseded: r.get(8)?,
    })
}

/// A company's frozen versions, newest month first. Readers of its books (the
/// accountant, controller, owner and an unexpired CPA).
pub fn list(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<VersionSummary>> {
    read_company(conn, ctx, entity)?;
    let mut stmt = conn.prepare_cached(&format!(
        "{SUMMARY} WHERE v.legal_entity_id = ?1 ORDER BY v.period DESC, v.version_no DESC"
    ))?;
    let rows = stmt.query_map([entity], summary)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn load(conn: &Connection, id: i64) -> CoreResult<Version> {
    let summary = conn
        .query_row(&format!("{SUMMARY} WHERE v.id = ?1"), [id], summary)
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("report version {id}")))?;
    let company_name: String = conn.query_row(
        "SELECT name FROM node WHERE id = ?1",
        [summary.legal_entity_id],
        |r| r.get(0),
    )?;
    let lines = conn
        .prepare_cached(
            "SELECT sheet, section, code, name, amount_cents FROM report_version_line
             WHERE version_id = ?1 ORDER BY position",
        )?
        .query_map([id], |r| {
            Ok(VersionLine {
                sheet: Sheet::from_key(&r.get::<_, String>(0)?).unwrap_or(Sheet::Pnl),
                section: r.get(1)?,
                code: r.get(2)?,
                name: r.get(3)?,
                amount_cents: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let totals = conn
        .prepare_cached(
            "SELECT sheet, name, amount_cents FROM report_version_total
             WHERE version_id = ?1 ORDER BY rowid",
        )?
        .query_map([id], |r| {
            Ok(VersionTotal {
                sheet: Sheet::from_key(&r.get::<_, String>(0)?).unwrap_or(Sheet::Pnl),
                name: r.get(1)?,
                amount_cents: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let tax = conn
        .prepare_cached(
            "SELECT state, unit_id, unit_name, sales_cents, tax_cents FROM report_version_tax
             WHERE version_id = ?1 ORDER BY position",
        )?
        .query_map([id], |r| {
            Ok(TaxRow {
                state: r.get(0)?,
                unit_id: r.get(1)?,
                unit_name: r.get(2)?,
                sales_cents: r.get(3)?,
                tax_cents: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Version {
        summary,
        company_name,
        lines,
        totals,
        tax,
    })
}

/// One frozen version with its numbers.
pub fn get(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Version> {
    let v = load(conn, id)?;
    read_company(conn, ctx, v.summary.legal_entity_id)?;
    Ok(v)
}

// ---- the package ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Xlsx,
}

impl Format {
    pub fn key(self) -> &'static str {
        match self {
            Format::Pdf => "pdf",
            Format::Xlsx => "xlsx",
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Format::Pdf => "application/pdf",
            Format::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageChunk {
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub chunks: u32,
    /// SHA-256 of the whole file, to check the chunks put back together.
    pub sha256: Vec<u8>,
    pub bytes: Vec<u8>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn total_label(name: &str) -> String {
    match name {
        "net_income" => "Net income".into(),
        "net_change" => "Net change in cash".into(),
        "cash_start" => "Cash at start".into(),
        "cash_end" => "Cash at end".into(),
        other => {
            let mut s = other.replace('_', " ");
            if let Some(f) = s.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            s
        }
    }
}

fn tables(v: &Version) -> Vec<Table> {
    let mut out = Vec::new();
    for sheet in Sheet::ALL {
        let mut rows = Vec::new();
        let mut last = String::new();
        for l in v.lines.iter().filter(|l| l.sheet == sheet) {
            if l.section != last {
                rows.push(vec![
                    Cell::Text(String::new()),
                    Cell::Text(section_title(&l.section).to_uppercase()),
                ]);
                last = l.section.clone();
            }
            rows.push(vec![
                Cell::Text(l.code.clone()),
                Cell::Text(l.name.clone()),
                Cell::Money(l.amount_cents),
            ]);
        }
        for t in v.totals.iter().filter(|t| t.sheet == sheet) {
            rows.push(vec![
                Cell::Text(String::new()),
                Cell::Text(total_label(&t.name)),
                Cell::Money(t.amount_cents),
            ]);
        }
        out.push(Table {
            title: sheet.title().into(),
            header: vec!["Code".into(), "Account".into(), "Amount ($)".into()],
            rows,
        });
    }
    let mut rows: Vec<Vec<Cell>> = v
        .tax
        .iter()
        .map(|t| {
            vec![
                Cell::Text(if t.state.is_empty() {
                    "No state".into()
                } else {
                    t.state.clone()
                }),
                Cell::Text(t.unit_name.clone()),
                Cell::Money(t.sales_cents),
                Cell::Money(t.tax_cents),
            ]
        })
        .collect();
    let mut states: Vec<&str> = v.tax.iter().map(|t| t.state.as_str()).collect();
    states.dedup();
    for s in states {
        let (sales, tax) = v
            .tax
            .iter()
            .filter(|t| t.state == s)
            .fold((0, 0), |(a, b), t| (a + t.sales_cents, b + t.tax_cents));
        rows.push(vec![
            Cell::Text(if s.is_empty() {
                "No state".into()
            } else {
                s.into()
            }),
            Cell::Text("State total".into()),
            Cell::Money(sales),
            Cell::Money(tax),
        ]);
    }
    out.push(Table {
        title: "Sales tax collected".into(),
        header: vec![
            "State".into(),
            "Location".into(),
            "Net sales ($)".into(),
            "Tax collected ($)".into(),
        ],
        rows,
    });
    out
}

fn heading(v: &Version) -> Vec<String> {
    let s = &v.summary;
    vec![
        format!("{}: CPA package", v.company_name),
        format!(
            "{}, version {}{}, {} basis",
            period::label(s.period),
            s.version_no,
            if s.superseded { " (superseded)" } else { "" },
            s.basis.key()
        ),
        format!(
            "Signed off by {} at {} (UTC)",
            s.signed_off_by,
            crate::localtime::local_date(s.signed_off_at_ns, "UTC")
        ),
        format!("Version fingerprint (SHA-256): {}", hex(&s.content_sha256)),
        "Sales tax is what the point of sale recorded; filing stays with the CPA.".into(),
    ]
}

/// The package file for a version.
pub fn package_bytes(v: &Version, format: Format) -> Vec<u8> {
    package_bytes_with(v, format, &[])
}

/// The package file, with the month's self-approved entries (decision 0083)
/// as their own table when there are any.
pub fn package_bytes_with(
    v: &Version,
    format: Format,
    self_approved: &[crate::self_approval::SelfApproved],
) -> Vec<u8> {
    let mut t = tables(v);
    if !self_approved.is_empty() {
        t.push(Table {
            title: "Self-approved entries".into(),
            header: vec![
                "Date (UTC)".into(),
                "Who".into(),
                "What".into(),
                "Amount ($)".into(),
            ],
            rows: self_approved
                .iter()
                .map(|e| {
                    vec![
                        Cell::Text(crate::localtime::local_date(e.at_ns, "UTC")),
                        Cell::Text(e.who.clone()),
                        Cell::Text(e.what.clone()),
                        e.amount_cents
                            .map_or(Cell::Text(String::new()), Cell::Money),
                    ]
                })
                .collect(),
        });
    }
    match format {
        Format::Xlsx => {
            let mut all = vec![Table {
                title: "About".into(),
                header: vec!["".into(), "".into()],
                rows: heading(v)
                    .into_iter()
                    .map(|h| vec![Cell::Text(String::new()), Cell::Text(h)])
                    .collect(),
            }];
            all.extend(t);
            package::xlsx(&all)
        }
        Format::Pdf => package::pdf(&heading(v), &t),
    }
}

/// One chunk of a version's package. Readers of the company's books; the first
/// chunk's request is audited as a download.
pub fn package(
    conn: &Connection,
    ctx: &Ctx,
    id: i64,
    format: Format,
    chunk: u32,
) -> CoreResult<PackageChunk> {
    let v = get(conn, ctx, id)?;
    let own = crate::self_approval::in_period(conn, v.summary.legal_entity_id, v.summary.period)?;
    let bytes = package_bytes_with(&v, format, &own);
    let chunks = bytes.len().div_ceil(CHUNK_BYTES).max(1) as u32;
    if chunk >= chunks {
        return Err(CoreError::Invalid(format!(
            "the package has {chunks} part(s)"
        )));
    }
    if chunk == 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("report.package_download")
                .node(v.summary.legal_entity_id)
                .record(&format!("report_version:{id}:{}", format.key())),
        )?;
    }
    let start = chunk as usize * CHUNK_BYTES;
    let end = (start + CHUNK_BYTES).min(bytes.len());
    let company: String = v
        .company_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Ok(PackageChunk {
        name: format!(
            "{company}-{}-v{}-cpa-package.{}",
            v.summary.period,
            v.summary.version_no,
            format.key()
        ),
        mime: format.mime().into(),
        size: bytes.len() as u64,
        chunks,
        sha256: Sha256::digest(&bytes).to_vec(),
        bytes: bytes[start..end].to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::fixture::*;
    use crate::ledger::{approve_journal, create_journal, JournalInput, LineInput};
    use crate::period::{self, CheckInput, CheckState};

    const NOV: u32 = 202611;
    const DAY: u64 = 24 * 3600 * 1_000_000_000;

    fn acct(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                (s.company_a, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    fn post_at(s: &Sample, now: u64, date: &str, dr: &str, cr: &str, cents: i64) {
        let line = |code: &str, d: i64, c: i64| LineInput {
            account_id: acct(s, code),
            unit_id: s.location_1,
            debit_cents: d,
            credit_cents: c,
            memo: String::new(),
            business_line_id: None,
            program_id: None,
        };
        let at = |who: &str| Ctx {
            actor: who.into(),
            now_ns: now,
        };
        let id = create_journal(
            &s.conn,
            &at(ACCOUNTANT),
            &JournalInput {
                legal_entity_id: s.company_a,
                entry_date: date.into(),
                memo: String::new(),
                lines: vec![line(dr, cents, 0), line(cr, 0, cents)],
                submit: true,
            },
        )
        .unwrap();
        approve_journal(&s.conn, &at(OWNER), id, "").unwrap();
    }

    fn close(s: &Sample, now: u64, p: u32) {
        let at = |who: &str| Ctx {
            actor: who.into(),
            now_ns: now,
        };
        for c in period::checklist(&s.conn, &at(ACCOUNTANT), s.company_a, p).unwrap() {
            period::set_check(
                &s.conn,
                &at(ACCOUNTANT),
                s.company_a,
                p,
                &CheckInput {
                    unit_id: c.unit_id,
                    item: c.item,
                    state: Some(CheckState::Done),
                    note: String::new(),
                },
            )
            .unwrap();
        }
        period::soft_close(&s.conn, &at(ACCOUNTANT), s.company_a, p).unwrap();
        period::hard_close(&s.conn, &at(OWNER), s.company_a, p).unwrap();
    }

    fn pos(s: &Sample, unit: i64, day: &str, bucket: &str, cents: i64) {
        s.conn
            .execute(
                "INSERT INTO pos_entry (unit_id, external_id, bucket, for_day, business_day,
                     amount_cents, created_at_ns) VALUES (?1, 'o1', ?2, ?3, ?3, ?4, 0)",
                rusqlite::params![unit, bucket, day, cents],
            )
            .unwrap();
    }

    fn sample_with_sales() -> Sample {
        let s = sample();
        s.conn
            .execute(
                "UPDATE node SET address = '12 Main St, Houston, TX 77002' WHERE id = ?1",
                [s.location_1],
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE node SET address = '9 Elm Ave, Tulsa, ok 74103' WHERE id = ?1",
                [s.location_2],
            )
            .unwrap();
        pos(&s, s.location_1, "2026-11-03", "sales", 10_000);
        pos(&s, s.location_1, "2026-11-03", "tax", 825);
        pos(&s, s.location_1, "2026-12-01", "tax", 99);
        pos(&s, s.location_2, "2026-11-20", "sales", 4_000);
        pos(&s, s.location_2, "2026-11-20", "tax", 180);
        s
    }

    #[test]
    fn states_come_from_the_address() {
        assert_eq!(state_of("12 Main St, Houston, TX 77002"), "TX");
        assert_eq!(state_of("1 Oak Rd, Portland, Or 97201"), "OR");
        assert_eq!(state_of("Suite 4, 5 Pine, Albany NY"), "NY");
        assert_eq!(state_of("somewhere"), "");
        assert_eq!(state_of(""), "");
    }

    #[test]
    fn sales_tax_by_state_and_location() {
        let s = sample_with_sales();
        let rows = sales_tax(&s.conn, &ctx(ACCOUNTANT), s.company_a, NOV).unwrap();
        let got: Vec<(&str, i64, i64)> = rows
            .iter()
            .map(|r| (r.state.as_str(), r.sales_cents, r.tax_cents))
            .collect();
        assert_eq!(got, vec![("OK", 4_000, 180), ("TX", 10_000, 825)]);
        // A stranger reads nothing.
        assert!(sales_tax(&s.conn, &ctx(STRANGER), s.company_a, NOV).is_err());
    }

    #[test]
    fn a_signed_off_version_never_changes() {
        let s = sample_with_sales();
        post_at(&s, NOW, "2026-11-05", "1000", "4000", 50_000);
        close(&s, NOW, NOV);
        let list = list(&s.conn, &ctx(CPA), s.company_a).unwrap();
        assert_eq!(list.len(), 1);
        let v1 = get(&s.conn, &ctx(CPA), list[0].id).unwrap();
        assert_eq!(v1.summary.signed_off_by, OWNER);
        assert_eq!(v1.tax.len(), 2);
        let ni = |v: &Version| {
            v.totals
                .iter()
                .find(|t| t.sheet == Sheet::Pnl && t.name == "net_income")
                .unwrap()
                .amount_cents
        };
        assert_eq!(ni(&v1), 50_000);
        let pdf1 = package_bytes(&v1, Format::Pdf);

        // The owner reopens November, a late sale goes in and it closes again.
        period::request_reopen(&s.conn, &ctx(OWNER), s.company_a, NOV, "late sale").unwrap();
        let later = NOW + 2 * DAY;
        post_at(&s, later, "2026-11-20", "1000", "4000", 7_000);
        close(&s, later, NOV);

        let again = get(&s.conn, &ctx(CPA), v1.summary.id).unwrap();
        assert_eq!(ni(&again), 50_000, "the signed-off numbers stay");
        assert!(again.summary.superseded);
        assert_eq!(
            (&again.lines, &again.totals, &again.tax),
            (&v1.lines, &v1.totals, &v1.tax)
        );
        // The package only adds "(superseded)" to its heading.
        assert_eq!(package_bytes(&again, Format::Pdf).len(), pdf1.len() + 15);
        let list = super::list(&s.conn, &ctx(CPA), s.company_a).unwrap();
        assert_eq!(list.len(), 2);
        let v2 = get(&s.conn, &ctx(CPA), list[0].id).unwrap();
        assert_eq!((v2.summary.version_no, ni(&v2)), (2, 57_000));
        assert_ne!(v2.summary.content_sha256, v1.summary.content_sha256);

        // Not even a direct database change gets through.
        assert!(s
            .conn
            .execute("UPDATE report_version_total SET amount_cents = 1", [])
            .is_err());
        assert!(s.conn.execute("DELETE FROM report_version", []).is_err());
    }

    #[test]
    fn package_downloads_are_audited_and_chunked() {
        let s = sample_with_sales();
        post_at(&s, NOW, "2026-11-05", "1000", "4000", 50_000);
        close(&s, NOW, NOV);
        let id = list(&s.conn, &ctx(CPA), s.company_a).unwrap()[0].id;
        let p = package(&s.conn, &ctx(CPA), id, Format::Xlsx, 0).unwrap();
        assert_eq!(p.chunks, 1);
        assert_eq!(p.bytes.len() as u64, p.size);
        assert!(p.name.ends_with("-202611-v1-cpa-package.xlsx"));
        assert!(matches!(
            package(&s.conn, &ctx(CPA), id, Format::Xlsx, 1),
            Err(CoreError::Invalid(_))
        ));
        let pdf = package(&s.conn, &ctx(CPA), id, Format::Pdf, 0).unwrap();
        assert!(pdf.bytes.starts_with(b"%PDF"));
        let logged: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action = 'report.package_download'
                 AND actor = ?1",
                [CPA],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(logged, 2);
        // Location staff and strangers can't.
        assert!(package(&s.conn, &ctx(MANAGER), id, Format::Pdf, 0).is_err());
        assert!(package(&s.conn, &ctx(STRANGER), id, Format::Pdf, 0).is_err());
    }

    #[test]
    fn a_cpa_past_the_end_date_is_denied() {
        let s = sample_with_sales();
        post_at(&s, NOW, "2026-11-05", "1000", "4000", 50_000);
        close(&s, NOW, NOV);
        let id = list(&s.conn, &ctx(CPA), s.company_a).unwrap()[0].id;
        let late = Ctx {
            actor: CPA.into(),
            now_ns: LATER + 1,
        };
        assert!(matches!(
            list(&s.conn, &late, s.company_a),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            package(&s.conn, &late, id, Format::Pdf, 0),
            Err(CoreError::Denied(_))
        ));
        // A second CPA with a current grant still can.
        give(
            &s.conn,
            ADMIN,
            "cpa-two",
            Role::Cpa,
            s.company_a,
            Mode::Oversee,
        );
        assert!(package(&s.conn, &ctx("cpa-two"), id, Format::Pdf, 0).is_ok());
    }
}
