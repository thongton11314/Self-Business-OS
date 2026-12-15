//! Payroll register import (#261; decision 0031, mockup board 25 step 3).
//!
//! After the provider runs payroll, the owner imports its register: what each
//! person was paid for an exported period. The browser reads the file and maps
//! its columns; this module checks the rows against the approved period, keeps
//! them as a draft with the differences listed, and on the owner's word posts
//! one journal for the company:
//!
//! | Line | Account | Amount, per place |
//! |---|---|---|
//! | Debit | 6000 Wages and salaries | gross pay, less tips (cash tips were never the business's money; paycheck tips were owed already) |
//! | Debit | 2310 Tips payable | paycheck tips (card tips held until payroll pays them) |
//! | Debit | 2010 Employee reimbursements payable | reimbursements paid through payroll |
//! | Debit | 6010 Payroll taxes | employer taxes |
//! | Credit | 1050 Cash drawers | the part of net pay paid in cash |
//! | Credit | 2300 Payroll liabilities | the rest: taxes withheld, deductions, employer taxes and the net pay the provider draws from the bank |
//!
//! Each person's amounts are split across the places they worked in the
//! period by paid time (overtime counts one and a half), so wages land on the
//! right location. A person paid with no time in the period (a salary or a
//! bonus) is booked to the location of their job. Each place's lines balance
//! on their own.
//!
//! A corrected register replaces a draft outright; a posted one is reversed and
//! the new one posted in the same call. Amounts per person are visible only
//! with `payroll.read`; importing and posting need `payroll.approve`.

use crate::access::{self, cap};
use crate::error::{CoreError, CoreResult};
use crate::ledger::{self, JournalInput, LineInput};
use crate::{audit, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};

/// Most rows in one register.
pub const MAX_ROWS: usize = 2_000;
/// Largest amount in one cell: $10 million.
pub const MAX_CENTS: i64 = 1_000_000_000;
/// Largest gap, per person, between pay in and pay out before the row is
/// refused as wrongly mapped. Smaller gaps are the provider's rounding.
pub const ROUNDING_CENTS: i64 = 2;
/// Hours are compared to the minute (registers round to the hundredth).
const MINUTES_TOLERANCE: i64 = 1;
/// A file name, as shown in the history.
const MAX_FILE_NAME: usize = 120;

/// One register row as the browser mapped it. Amounts are cents, zero or more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegisterRow {
    pub provider_id: String,
    pub gross_cents: i64,
    pub cash_tips_cents: i64,
    pub paycheck_tips_cents: i64,
    pub reimbursement_cents: i64,
    pub employee_taxes_cents: i64,
    pub deductions_cents: i64,
    pub employer_taxes_cents: i64,
    /// Everything paid to the person: deposit and cash.
    pub net_cents: i64,
    /// The part of net pay paid in cash.
    pub cash_pay_cents: i64,
    /// Hours in the register (minutes), when it has them.
    pub minutes: Option<i64>,
    /// The pay period the row says it belongs to, when the file has it.
    pub period_start: Option<String>,
    pub period_end: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportStatus {
    Draft,
    Posted,
    Replaced,
}

impl ImportStatus {
    fn from_key(k: &str) -> Self {
        match k {
            "posted" => ImportStatus::Posted,
            "replaced" => ImportStatus::Replaced,
            _ => ImportStatus::Draft,
        }
    }
}

/// A person's imported pay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonPay {
    pub person_id: i64,
    pub person_name: String,
    pub provider_id: String,
    pub gross_cents: i64,
    pub cash_tips_cents: i64,
    pub paycheck_tips_cents: i64,
    pub reimbursement_cents: i64,
    pub employee_taxes_cents: i64,
    pub deductions_cents: i64,
    pub employer_taxes_cents: i64,
    pub net_cents: i64,
    pub cash_pay_cents: i64,
    pub minutes: Option<i64>,
    /// Paid time approved for the period (all places, carried-forward lines included).
    pub approved_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// Paid in the approved period, missing from the register.
    NotInRegister { person_id: i64, person_name: String },
    /// In the register, with no approved time in the period (a salary or a bonus).
    NoApprovedTime { person_id: i64, person_name: String },
    /// The register's hours differ from the approved hours.
    Hours {
        person_id: i64,
        person_name: String,
        register_minutes: i64,
        approved_minutes: i64,
    },
    /// The register's cash tips differ from the tips entered at clock-out.
    CashTips {
        person_id: i64,
        person_name: String,
        register_cents: i64,
        approved_cents: i64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Totals {
    pub gross_cents: i64,
    pub employee_taxes_cents: i64,
    pub deductions_cents: i64,
    pub employer_taxes_cents: i64,
    pub net_cents: i64,
    pub cash_pay_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportView {
    pub id: i64,
    pub period_start: String,
    pub period_end: String,
    pub status: ImportStatus,
    pub file_name: String,
    pub imported_by: String,
    pub imported_at_ns: u64,
    /// A posted import this one will replace when posted (draft only).
    pub replaces_posted_import_id: Option<i64>,
    pub corrects_import_id: Option<i64>,
    pub pay_date: Option<String>,
    pub journal_id: Option<i64>,
    pub people: Vec<PersonPay>,
    pub differences: Vec<Difference>,
    pub totals: Totals,
}

struct Period {
    id: i64,
    company: i64,
    start: String,
    end: String,
    exported: bool,
}

fn period(conn: &Connection, company: i64, start: &str) -> CoreResult<Period> {
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM node WHERE id = ?1", [company], |r| {
            r.get(0)
        })
        .optional()?;
    match kind.as_deref() {
        Some("legal_entity") => {}
        Some(_) => return Err(CoreError::Invalid("pay periods belong to a company".into())),
        None => return Err(CoreError::NotFound(format!("company {company}"))),
    }
    conn.query_row(
        "SELECT id, start_date, end_date, status FROM payroll_period
         WHERE company_id = ?1 AND start_date = ?2",
        params![company, start],
        |r| {
            Ok(Period {
                id: r.get(0)?,
                company,
                start: r.get(1)?,
                end: r.get(2)?,
                exported: r.get::<_, String>(3)? == "exported",
            })
        },
    )
    .optional()?
    .ok_or_else(|| CoreError::Invalid(format!("no approved pay period starts on {start}")))
}

fn amount(name: &str, v: i64, row: usize) -> CoreResult<()> {
    if !(0..=MAX_CENTS).contains(&v) {
        return Err(CoreError::Invalid(format!(
            "row {row}: {name} must be between $0 and $10,000,000"
        )));
    }
    Ok(())
}

/// Checks the shape of each row, then sums the rows of each provider ID.
fn sum_rows(rows: &[RegisterRow], p: &Period) -> CoreResult<BTreeMap<String, RegisterRow>> {
    if rows.is_empty() {
        return Err(CoreError::Invalid("the register has no rows".into()));
    }
    if rows.len() > MAX_ROWS {
        return Err(CoreError::Invalid(format!(
            "a register has at most {MAX_ROWS} rows"
        )));
    }
    let mut by_id: BTreeMap<String, RegisterRow> = BTreeMap::new();
    for (i, r) in rows.iter().enumerate() {
        let n = i + 1;
        let id = r.provider_id.trim();
        if id.is_empty()
            || id.chars().count() > crate::payroll::MAX_PROVIDER_ID
            || id.chars().any(char::is_control)
        {
            return Err(CoreError::Invalid(format!(
                "row {n}: the employee ID is missing or not valid"
            )));
        }
        for (name, v) in [
            ("gross pay", r.gross_cents),
            ("cash tips", r.cash_tips_cents),
            ("paycheck tips", r.paycheck_tips_cents),
            ("reimbursements", r.reimbursement_cents),
            ("employee taxes", r.employee_taxes_cents),
            ("deductions", r.deductions_cents),
            ("employer taxes", r.employer_taxes_cents),
            ("net pay", r.net_cents),
            ("cash pay", r.cash_pay_cents),
        ] {
            amount(name, v, n)?;
        }
        if let Some(m) = r.minutes {
            if !(0..=60 * 24 * 62).contains(&m) {
                return Err(CoreError::Invalid(format!("row {n}: hours are not valid")));
            }
        }
        for (label, v, want) in [
            ("starts", &r.period_start, &p.start),
            ("ends", &r.period_end, &p.end),
        ] {
            if let Some(d) = v.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
                if d != want {
                    return Err(CoreError::Invalid(format!(
                        "row {n}: this register's pay period {label} {d}, not {want}; import it for its own period"
                    )));
                }
            }
        }
        let e = by_id.entry(id.to_string()).or_insert_with(|| RegisterRow {
            provider_id: id.to_string(),
            minutes: Some(0),
            ..RegisterRow::default()
        });
        e.gross_cents += r.gross_cents;
        e.cash_tips_cents += r.cash_tips_cents;
        e.paycheck_tips_cents += r.paycheck_tips_cents;
        e.reimbursement_cents += r.reimbursement_cents;
        e.employee_taxes_cents += r.employee_taxes_cents;
        e.deductions_cents += r.deductions_cents;
        e.employer_taxes_cents += r.employer_taxes_cents;
        e.net_cents += r.net_cents;
        e.cash_pay_cents += r.cash_pay_cents;
        e.minutes = match (e.minutes, r.minutes) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
    }
    for r in by_id.values() {
        let who = &r.provider_id;
        if r.cash_pay_cents > r.net_cents {
            return Err(CoreError::Invalid(format!(
                "employee {who}: cash pay is more than net pay"
            )));
        }
        let gap = gap(r);
        if gap.abs() > ROUNDING_CENTS {
            return Err(CoreError::Invalid(format!(
                "employee {who}: gross pay less tips and withholdings, plus reimbursements, \
                 doesn't match net pay (off by {}); check the column mapping",
                dollars(gap)
            )));
        }
    }
    Ok(by_id)
}

/// Pay in minus pay out for a person: zero, or the provider's rounding.
fn gap(r: &RegisterRow) -> i64 {
    r.gross_cents - r.cash_tips_cents + r.reimbursement_cents
        - r.employee_taxes_cents
        - r.deductions_cents
        - r.net_cents
}

fn dollars(c: i64) -> String {
    let sign = if c < 0 { "-" } else { "" };
    format!("{sign}${}.{:02}", c.abs() / 100, c.abs() % 100)
}

/// Paid time per person and place in the period (all lines, carried forward
/// included), with overtime at one and a half: half-minutes.
fn weights(conn: &Connection, period_id: i64) -> CoreResult<HashMap<i64, BTreeMap<i64, i64>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, place_id, SUM(2 * regular_minutes + 3 * overtime_minutes)
         FROM payroll_line WHERE period_id = ?1 GROUP BY person_id, place_id",
    )?;
    let mut out: HashMap<i64, BTreeMap<i64, i64>> = HashMap::new();
    for row in stmt.query_map([period_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (person, place, w) = row?;
        if w > 0 {
            out.entry(person).or_default().insert(place, w);
        }
    }
    Ok(out)
}

/// Approved minutes and cash tips per person in the period.
fn approved(conn: &Connection, period_id: i64) -> CoreResult<HashMap<i64, (i64, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, SUM(regular_minutes + overtime_minutes), SUM(tips_cents)
         FROM payroll_line WHERE period_id = ?1 GROUP BY person_id",
    )?;
    let rows = stmt
        .query_map([period_id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// The location of the person's job at the company on the period's last day,
/// for pay with no time behind it.
fn job_place(conn: &Connection, company: i64, person: i64, end: &str) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT location_id FROM job
             WHERE person_id = ?1 AND company_id = ?2 AND location_id IS NOT NULL
               AND start_date <= ?3
             ORDER BY (end_date IS NULL OR end_date >= ?3) DESC, start_date DESC, id DESC
             LIMIT 1",
            params![person, company, end],
            |r| r.get(0),
        )
        .optional()?)
}

fn names(
    conn: &Connection,
    ids: impl IntoIterator<Item = i64>,
) -> CoreResult<HashMap<i64, String>> {
    let mut stmt = conn.prepare_cached("SELECT display_name FROM person WHERE id = ?1")?;
    let mut out = HashMap::new();
    for id in ids {
        let n: Option<String> = stmt.query_row([id], |r| r.get(0)).optional()?;
        out.insert(id, n.unwrap_or_else(|| format!("person {id}")));
    }
    Ok(out)
}

/// Imports a register for an exported period as a draft, replacing any earlier
/// draft. Refused, with the reason, when a row doesn't add up, belongs to
/// another period or names someone the company has no employee ID for.
pub fn import(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
    file_name: &str,
    file_sha256: &str,
    rows: &[RegisterRow],
) -> CoreResult<ImportView> {
    let p = period(conn, company, start)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, company)?;
    if !p.exported {
        return Err(CoreError::Invalid(
            "mark this period as submitted to the provider before importing its register".into(),
        ));
    }
    let file_name = file_name.trim();
    if file_name.is_empty()
        || file_name.chars().count() > MAX_FILE_NAME
        || file_name.chars().any(char::is_control)
    {
        return Err(CoreError::Invalid(
            "the file name is missing or too long".into(),
        ));
    }
    if file_sha256.len() != 64 || !file_sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CoreError::Invalid("the file digest is not valid".into()));
    }
    let summed = sum_rows(rows, &p)?;
    // Employee IDs to people at this company.
    let mut stmt = conn.prepare_cached(
        "SELECT provider_id, person_id FROM payroll_provider_id WHERE company_id = ?1",
    )?;
    let pairs: Vec<(String, i64)> = stmt
        .query_map([company], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    // An ID held by two people (set before #294) can't say whose pay a row is.
    let mut by_provider: HashMap<String, i64> = HashMap::new();
    for (id, person) in pairs {
        if by_provider.insert(id.clone(), person).is_some() && summed.contains_key(&id) {
            return Err(CoreError::Invalid(format!(
                "two people have the employee ID {id}; give each their own in Payroll first"
            )));
        }
    }
    let unknown: Vec<&str> = summed
        .keys()
        .filter(|k| !by_provider.contains_key(k.as_str()))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        let shown: Vec<&str> = unknown.iter().take(10).copied().collect();
        return Err(CoreError::Invalid(format!(
            "no one at this company has the employee ID {}{}; set it on their profile first",
            shown.join(", "),
            if unknown.len() > shown.len() {
                " and others"
            } else {
                ""
            }
        )));
    }
    // Every person needs a place to book their pay to.
    let w = weights(conn, p.id)?;
    let mut no_place = Vec::new();
    for id in summed.keys() {
        let person = by_provider[id];
        if !w.contains_key(&person) && job_place(conn, company, person, &p.end)?.is_none() {
            no_place.push(person);
        }
    }
    if !no_place.is_empty() {
        let n = names(conn, no_place.iter().copied())?;
        let mut list: Vec<String> = no_place.iter().map(|i| n[i].clone()).collect();
        list.sort();
        return Err(CoreError::Invalid(format!(
            "{} worked no approved time this period and has no job at a location to book pay to",
            list.join(", ")
        )));
    }

    let posted: Option<i64> = conn
        .query_row(
            "SELECT id FROM payroll_import WHERE period_id = ?1 AND status = 'posted'",
            [p.id],
            |r| r.get(0),
        )
        .optional()?;
    // A new draft replaces the old one.
    conn.execute(
        "UPDATE payroll_import SET status = 'replaced' WHERE period_id = ?1 AND status = 'draft'",
        [p.id],
    )?;
    conn.execute(
        "INSERT INTO payroll_import (period_id, status, file_name, file_sha256, imported_by,
                                     imported_at_ns, corrects_import_id)
         VALUES (?1, 'draft', ?2, ?3, ?4, ?5, ?6)",
        params![
            p.id,
            file_name,
            file_sha256.to_ascii_lowercase(),
            ctx.actor,
            ctx.now_ns as i64,
            posted
        ],
    )?;
    let import_id = conn.last_insert_rowid();
    let mut ins = conn.prepare_cached(
        "INSERT INTO payroll_register_row (import_id, person_id, provider_id, gross_cents,
             cash_tips_cents, paycheck_tips_cents, reimbursement_cents, employee_taxes_cents,
             deductions_cents, employer_taxes_cents, net_cents, cash_pay_cents, minutes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?;
    for (id, r) in &summed {
        ins.execute(params![
            import_id,
            by_provider[id],
            id,
            r.gross_cents,
            r.cash_tips_cents,
            r.paycheck_tips_cents,
            r.reimbursement_cents,
            r.employee_taxes_cents,
            r.deductions_cents,
            r.employer_taxes_cents,
            r.net_cents,
            r.cash_pay_cents,
            r.minutes
        ])?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.import")
            .node(company)
            .record(&format!("payroll_import:{import_id}"))
            .after(file_sha256.to_ascii_lowercase().as_bytes()),
    )?;
    view_of(conn, &p, import_id)
}

/// The period's latest import: the draft if there is one, else the posted one
/// (`payroll.read`). None before anything is imported.
pub fn latest(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
) -> CoreResult<Option<ImportView>> {
    let p = period(conn, company, start)?;
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let id: Option<i64> = conn
        .query_row(
            "SELECT id FROM payroll_import WHERE period_id = ?1 AND status IN ('draft', 'posted')
             ORDER BY status = 'draft' DESC, id DESC LIMIT 1",
            [p.id],
            |r| r.get(0),
        )
        .optional()?;
    id.map(|id| view_of(conn, &p, id)).transpose()
}

fn view_of(conn: &Connection, p: &Period, id: i64) -> CoreResult<ImportView> {
    let (status, file_name, by, at, corrects, pay_date, journal) = conn.query_row(
        "SELECT status, file_name, imported_by, imported_at_ns, corrects_import_id, pay_date, journal_id
         FROM payroll_import WHERE id = ?1",
        [id],
        |r| {
            Ok((
                ImportStatus::from_key(&r.get::<_, String>(0)?),
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? as u64,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        },
    )?;
    let replaces = if status == ImportStatus::Draft {
        conn.query_row(
            "SELECT id FROM payroll_import WHERE period_id = ?1 AND status = 'posted'",
            [p.id],
            |r| r.get(0),
        )
        .optional()?
    } else {
        None
    };
    let mut stmt = conn.prepare_cached(
        "SELECT r.person_id, COALESCE(pe.display_name, ''), r.provider_id, r.gross_cents,
                r.cash_tips_cents, r.paycheck_tips_cents, r.reimbursement_cents,
                r.employee_taxes_cents, r.deductions_cents, r.employer_taxes_cents,
                r.net_cents, r.cash_pay_cents, r.minutes
         FROM payroll_register_row r LEFT JOIN person pe ON pe.id = r.person_id
         WHERE r.import_id = ?1",
    )?;
    let approved = approved(conn, p.id)?;
    let mut people: Vec<PersonPay> = stmt
        .query_map([id], |r| {
            Ok(PersonPay {
                person_id: r.get(0)?,
                person_name: r.get(1)?,
                provider_id: r.get(2)?,
                gross_cents: r.get(3)?,
                cash_tips_cents: r.get(4)?,
                paycheck_tips_cents: r.get(5)?,
                reimbursement_cents: r.get(6)?,
                employee_taxes_cents: r.get(7)?,
                deductions_cents: r.get(8)?,
                employer_taxes_cents: r.get(9)?,
                net_cents: r.get(10)?,
                cash_pay_cents: r.get(11)?,
                minutes: r.get(12)?,
                approved_minutes: 0,
            })
        })?
        .collect::<Result<_, _>>()?;
    for pp in &mut people {
        pp.approved_minutes = approved.get(&pp.person_id).map_or(0, |a| a.0);
    }
    people.sort_by(|a, b| {
        a.person_name
            .cmp(&b.person_name)
            .then(a.person_id.cmp(&b.person_id))
    });

    let mut differences = Vec::new();
    let in_register: HashMap<i64, &PersonPay> =
        people.iter().map(|pp| (pp.person_id, pp)).collect();
    let missing: Vec<i64> = approved
        .iter()
        .filter(|(pid, (m, t))| !in_register.contains_key(pid) && (*m != 0 || *t != 0))
        .map(|(pid, _)| *pid)
        .collect();
    let missing_names = names(conn, missing.iter().copied())?;
    let mut missing_rows: Vec<Difference> = missing
        .iter()
        .map(|pid| Difference::NotInRegister {
            person_id: *pid,
            person_name: missing_names[pid].clone(),
        })
        .collect();
    missing_rows.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    differences.extend(missing_rows);
    for pp in &people {
        let (mins, tips) = approved.get(&pp.person_id).copied().unwrap_or((0, 0));
        if !approved.contains_key(&pp.person_id) {
            differences.push(Difference::NoApprovedTime {
                person_id: pp.person_id,
                person_name: pp.person_name.clone(),
            });
            continue;
        }
        if let Some(m) = pp.minutes {
            if (m - mins).abs() > MINUTES_TOLERANCE {
                differences.push(Difference::Hours {
                    person_id: pp.person_id,
                    person_name: pp.person_name.clone(),
                    register_minutes: m,
                    approved_minutes: mins,
                });
            }
        }
        if pp.cash_tips_cents != tips && (pp.cash_tips_cents != 0 || tips != 0) {
            differences.push(Difference::CashTips {
                person_id: pp.person_id,
                person_name: pp.person_name.clone(),
                register_cents: pp.cash_tips_cents,
                approved_cents: tips,
            });
        }
    }
    let totals = Totals {
        gross_cents: people.iter().map(|x| x.gross_cents).sum(),
        employee_taxes_cents: people.iter().map(|x| x.employee_taxes_cents).sum(),
        deductions_cents: people.iter().map(|x| x.deductions_cents).sum(),
        employer_taxes_cents: people.iter().map(|x| x.employer_taxes_cents).sum(),
        net_cents: people.iter().map(|x| x.net_cents).sum(),
        cash_pay_cents: people.iter().map(|x| x.cash_pay_cents).sum(),
    };
    Ok(ImportView {
        id,
        period_start: p.start.clone(),
        period_end: p.end.clone(),
        status,
        file_name,
        imported_by: by,
        imported_at_ns: at,
        replaces_posted_import_id: replaces,
        corrects_import_id: corrects,
        pay_date,
        journal_id: journal,
        people,
        differences,
        totals,
    })
}

/// Splits `total` over `weights` in proportion, to the cent, largest
/// remainders first (ties to the lower place id), so the parts add up.
fn split(total: i64, weights: &BTreeMap<i64, i64>) -> BTreeMap<i64, i64> {
    let sum: i64 = weights.values().sum();
    let mut out = BTreeMap::new();
    if sum <= 0 || total == 0 {
        if let Some((&k, _)) = weights.iter().next() {
            out.insert(k, total);
        }
        return out;
    }
    let mut given = 0i64;
    let mut rems: Vec<(i128, i64)> = Vec::new();
    for (&k, &w) in weights {
        let exact = total as i128 * w as i128;
        let part = (exact / sum as i128) as i64;
        given += part;
        out.insert(k, part);
        rems.push((exact % sum as i128, k));
    }
    rems.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    for (_, k) in rems.into_iter().take((total - given) as usize) {
        *out.get_mut(&k).unwrap() += 1;
    }
    out
}

#[derive(Default, Clone, Copy)]
struct PlaceSums {
    wages: i64,
    tips: i64,
    reimbursements: i64,
    employer_taxes: i64,
    cash: i64,
}

/// The journal lines for an import: per place, balanced on their own.
fn journal_lines(conn: &Connection, p: &Period, import_id: i64) -> CoreResult<Vec<LineInput>> {
    let w = weights(conn, p.id)?;
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, gross_cents, cash_tips_cents, paycheck_tips_cents, reimbursement_cents,
                employer_taxes_cents, cash_pay_cents
         FROM payroll_register_row WHERE import_id = ?1 ORDER BY person_id",
    )?;
    let rows: Vec<(i64, i64, i64, i64, i64, i64, i64)> = stmt
        .query_map([import_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut places: BTreeMap<i64, PlaceSums> = BTreeMap::new();
    for (person, gross, cash_tips, paycheck_tips, reimb, employer, cash) in rows {
        let wt = match w.get(&person) {
            Some(x) => x.clone(),
            None => {
                let place = job_place(conn, p.company, person, &p.end)?.ok_or_else(|| {
                    CoreError::Invalid(format!("person {person} has no location to book pay to"))
                })?;
                BTreeMap::from([(place, 1)])
            }
        };
        let parts = [
            split(gross - cash_tips - paycheck_tips, &wt),
            split(paycheck_tips, &wt),
            split(reimb, &wt),
            split(employer, &wt),
            split(cash, &wt),
        ];
        for &place in wt.keys() {
            let s = places.entry(place).or_default();
            let g = |i: usize| parts[i].get(&place).copied().unwrap_or(0);
            s.wages += g(0);
            s.tips += g(1);
            s.reimbursements += g(2);
            s.employer_taxes += g(3);
            s.cash += g(4);
        }
    }
    let entity = p.company;
    let acct = |code: &str| ledger::account_id_by_code(conn, entity, code);
    let (wages, tips, reimb, taxes, cash, liab) = (
        acct("6000")?,
        acct("2310")?,
        acct("2010")?,
        acct("6010")?,
        acct("1050")?,
        acct("2300")?,
    );
    let memo = format!("Payroll {} to {}", p.start, p.end);
    let line = |account_id: i64, unit_id: i64, amount: i64| LineInput {
        account_id,
        unit_id,
        debit_cents: amount.max(0),
        credit_cents: (-amount).max(0),
        memo: memo.clone(),
        business_line_id: None,
        program_id: None,
    };
    let mut lines = Vec::new();
    for (&place, s) in &places {
        // Debits positive, credits negative; liabilities take what's left, so
        // each place balances.
        let rest = s.wages + s.tips + s.reimbursements + s.employer_taxes - s.cash;
        for (account, amount) in [
            (wages, s.wages),
            (tips, s.tips),
            (reimb, s.reimbursements),
            (taxes, s.employer_taxes),
            (cash, -s.cash),
            (liab, -rest),
        ] {
            if amount != 0 {
                lines.push(line(account, place, amount));
            }
        }
    }
    if lines.len() < 2 {
        return Err(CoreError::Invalid(
            "this register has nothing to post".into(),
        ));
    }
    if lines.len() > 500 {
        return Err(CoreError::Invalid(
            "this register touches too many locations for one journal".into(),
        ));
    }
    Ok(lines)
}

/// Posts the period's draft import to the books, dated `pay_date`
/// (`payroll.approve`). A posted import for the period is reversed on the same
/// date first, so a corrected register replaces it. Returns the new journal.
pub fn post(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    start: &str,
    pay_date: &str,
) -> CoreResult<i64> {
    let p = period(conn, company, start)?;
    access::authorize(conn, ctx, cap::PAYROLL_APPROVE, company)?;
    if pay_date.len() != 10 || crate::localtime::day_number(pay_date).is_none() {
        return Err(CoreError::Invalid(format!(
            "{pay_date} is not a date (YYYY-MM-DD)"
        )));
    }
    if pay_date < p.start.as_str() {
        return Err(CoreError::Invalid(
            "the pay date is before the period starts".into(),
        ));
    }
    let draft: i64 = conn
        .query_row(
            "SELECT id FROM payroll_import WHERE period_id = ?1 AND status = 'draft'",
            [p.id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::Invalid("import this period's register first".into()))?;
    let lines = journal_lines(conn, &p, draft)?;
    let old: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT id, journal_id FROM payroll_import WHERE period_id = ?1 AND status = 'posted'",
            [p.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let mut reversal = None;
    if let Some((old_id, Some(old_journal))) = old {
        let rid = ledger::post_approved_reversal(
            conn,
            ctx,
            old_journal,
            pay_date,
            &format!("Payroll {} to {}: corrected register", p.start, p.end),
            "payroll",
        )?;
        conn.execute(
            "UPDATE payroll_import SET status = 'replaced', reversal_journal_id = ?2 WHERE id = ?1",
            params![old_id, rid],
        )?;
        reversal = Some(rid);
    }
    let journal = ledger::post_approved_journal(
        conn,
        ctx,
        &JournalInput {
            legal_entity_id: company,
            entry_date: pay_date.to_string(),
            memo: format!("Payroll {} to {}", p.start, p.end),
            lines,
            submit: true,
        },
        "payroll",
    )?;
    conn.execute(
        "UPDATE payroll_import SET status = 'posted', pay_date = ?2, journal_id = ?3,
             posted_by = ?4, posted_at_ns = ?5
         WHERE id = ?1",
        params![draft, pay_date, journal, ctx.actor, ctx.now_ns as i64],
    )?;
    // Cash parts become receipts to sign (#278).
    crate::pay_method::issue_receipts(conn, ctx, company, draft, old.map(|(id, _)| id))?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("payroll.post")
            .node(company)
            .record(&format!("payroll_import:{draft}"))
            .after(
                format!(
                    "journal:{journal}{}",
                    reversal
                        .map(|r| format!(" reverses:{r}"))
                        .unwrap_or_default()
                )
                .as_bytes(),
            ),
    )?;
    Ok(journal)
}

// --- Pay stubs (#262) ---------------------------------------------------------

/// Most stubs listed at once (about five years of weekly pay).
pub const STUB_LIMIT: i64 = 260;

/// One person's pay for one posted payroll, from the imported register.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayStub {
    pub import_id: i64,
    pub company_id: i64,
    pub company_name: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub gross_cents: i64,
    pub cash_tips_cents: i64,
    pub paycheck_tips_cents: i64,
    pub reimbursement_cents: i64,
    pub employee_taxes_cents: i64,
    pub deductions_cents: i64,
    pub net_cents: i64,
    /// Net pay by direct deposit (net less the cash part).
    pub deposit_cents: i64,
    pub cash_pay_cents: i64,
    /// From a corrected register that replaced an earlier one.
    pub corrected: bool,
}

fn stubs_where(conn: &Connection, person: i64, company: Option<i64>) -> CoreResult<Vec<PayStub>> {
    let mut stmt = conn.prepare_cached(
        "SELECT i.id, p.company_id, COALESCE(n.name, ''), p.start_date, p.end_date,
                COALESCE(i.pay_date, ''), r.gross_cents, r.cash_tips_cents, r.paycheck_tips_cents,
                r.reimbursement_cents, r.employee_taxes_cents, r.deductions_cents, r.net_cents,
                r.cash_pay_cents, i.corrects_import_id IS NOT NULL
         FROM payroll_register_row r
         JOIN payroll_import i ON i.id = r.import_id AND i.status = 'posted'
         JOIN payroll_period p ON p.id = i.period_id
         LEFT JOIN node n ON n.id = p.company_id
         WHERE r.person_id = ?1 AND (?2 IS NULL OR p.company_id = ?2)
         ORDER BY i.pay_date DESC, p.start_date DESC, i.id DESC
         LIMIT ?3",
    )?;
    let rows = stmt
        .query_map(params![person, company, STUB_LIMIT], |r| {
            let net: i64 = r.get(12)?;
            let cash: i64 = r.get(13)?;
            Ok(PayStub {
                import_id: r.get(0)?,
                company_id: r.get(1)?,
                company_name: r.get(2)?,
                period_start: r.get(3)?,
                period_end: r.get(4)?,
                pay_date: r.get(5)?,
                gross_cents: r.get(6)?,
                cash_tips_cents: r.get(7)?,
                paycheck_tips_cents: r.get(8)?,
                reimbursement_cents: r.get(9)?,
                employee_taxes_cents: r.get(10)?,
                deductions_cents: r.get(11)?,
                net_cents: net,
                deposit_cents: net - cash,
                cash_pay_cents: cash,
                corrected: r.get(14)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// The caller's own pay stubs at every company, newest first. Anyone signed
/// in with a linked person; others get an empty list.
pub fn my_stubs(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<PayStub>> {
    if ctx.actor.is_empty() || ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in to see your pay".into()));
    }
    let me: Option<i64> = conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    match me {
        Some(id) => stubs_where(conn, id, None),
        None => Ok(Vec::new()),
    }
}

/// A person's pay stubs at a company (`payroll.read`: the owner and HR
/// managers). Viewing someone else's stubs is audited.
pub fn person_stubs(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    person: i64,
) -> CoreResult<Vec<PayStub>> {
    access::authorize(conn, ctx, cap::PAYROLL_READ, company)?;
    let principal: Option<Option<String>> = conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [person],
            |r| r.get(0),
        )
        .optional()?;
    let principal = principal.ok_or_else(|| CoreError::NotFound(format!("person {person}")))?;
    if principal.as_deref() != Some(ctx.actor.as_str()) {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("payroll.stub_view")
                .node(company)
                .record(&format!("person:{person}")),
        )?;
    }
    stubs_where(conn, person, Some(company))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogs::PayType;
    use crate::fixture::{sample, Sample, HR, OWNER, STAFF};
    use crate::people::{self, JobInput, PersonInput};

    const NOW: u64 = 1_765_800_000_000_000_000;
    const START: &str = "2026-12-07";
    const SHA: &str = "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12";

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: NOW,
        }
    }

    struct T {
        s: Sample,
        ann: i64,
        bo: i64,
        cy: i64,
        period: i64,
    }

    fn person(s: &Sample, name: &str, place: i64, provider: &str) -> i64 {
        let id = people::save_person(
            &s.conn,
            &at(HR),
            &PersonInput {
                id: None,
                display_name: name.into(),
                work_email: None,
                work_phone: None,
                principal: None,
                personal: None,
            },
            Some(&JobInput {
                id: None,
                person_id: 0,
                company_id: s.company_a,
                location_id: Some(place),
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: None,
            }),
        )
        .unwrap();
        crate::payroll::set_provider_id(&s.conn, &at(HR), s.company_a, id, Some(provider)).unwrap();
        id
    }

    fn line(t: &T, person: i64, place: i64, reg: i64, ot: i64, tips: i64) {
        t.s.conn
            .execute(
                "INSERT INTO payroll_line (period_id, person_id, place_id, origin_period_id,
                     regular_minutes, overtime_minutes, tips_cents)
                 VALUES (?1, ?2, ?3, ?1, ?4, ?5, ?6)",
                params![t.period, person, place, reg, ot, tips],
            )
            .unwrap();
    }

    /// Ann works at locations 1 and 2, Bo at location 1; Cy (salaried, no
    /// time) has a job at location 2. The period is exported.
    fn setup() -> T {
        let s = sample();
        let ann = person(&s, "Ann", s.location_1, "G-1");
        let bo = person(&s, "Bo", s.location_1, "G-2");
        let cy = person(&s, "Cy", s.location_2, "G-3");
        s.conn
            .execute(
                "INSERT INTO payroll_period (company_id, start_date, end_date, status, approved_by,
                     approved_at_ns, exported_by, exported_at_ns)
                 VALUES (?1, ?2, '2026-12-13', 'exported', ?3, 1, ?3, 2)",
                params![s.company_a, START, OWNER],
            )
            .unwrap();
        let period = s.conn.last_insert_rowid();
        let t = T {
            s,
            ann,
            bo,
            cy,
            period,
        };
        // Ann: 30 h at location 1, 10 h at location 2 (equal weights 3:1).
        line(&t, ann, t.s.location_1, 30 * 60, 0, 2_000);
        line(&t, ann, t.s.location_2, 10 * 60, 0, 0);
        line(&t, bo, t.s.location_1, 40 * 60, 5 * 60, 0);
        t
    }

    fn row(id: &str, gross: i64, emp_tax: i64, employer: i64) -> RegisterRow {
        RegisterRow {
            provider_id: id.into(),
            gross_cents: gross,
            employee_taxes_cents: emp_tax,
            employer_taxes_cents: employer,
            net_cents: gross - emp_tax,
            ..RegisterRow::default()
        }
    }

    fn balance(t: &T, code: &str, unit: i64) -> i64 {
        t.s.conn
            .query_row(
                "SELECT COALESCE(SUM(b.debit_cents - b.credit_cents), 0)
                 FROM balance b JOIN account a ON a.id = b.account_id
                 WHERE a.legal_entity_id = ?1 AND a.code = ?2 AND b.unit_id = ?3",
                params![t.s.company_a, code, unit],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn unit_total(t: &T, unit: i64) -> i64 {
        t.s.conn
            .query_row(
                "SELECT COALESCE(SUM(debit_cents - credit_cents), 0) FROM balance
                 WHERE legal_entity_id = ?1 AND unit_id = ?2",
                params![t.s.company_a, unit],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn rows() -> Vec<RegisterRow> {
        let mut ann = row("G-1", 100_000, 15_000, 8_000);
        ann.cash_tips_cents = 2_000;
        ann.net_cents = 100_000 - 2_000 - 15_000;
        ann.minutes = Some(40 * 60);
        let mut bo = row("G-2", 90_000, 10_000, 7_000);
        bo.minutes = Some(45 * 60);
        bo.cash_pay_cents = 30_000;
        vec![ann, bo]
    }

    #[test]
    fn a_register_is_matched_checked_and_posted_per_location() {
        let t = setup();
        let v = import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "register.csv",
            SHA,
            &rows(),
        )
        .unwrap();
        assert_eq!(v.status, ImportStatus::Draft);
        assert_eq!(v.people.len(), 2);
        assert!(v.differences.is_empty(), "{:?}", v.differences);
        assert_eq!(v.totals.gross_cents, 190_000);
        // HR reads; staff can't.
        assert!(latest(&t.s.conn, &at(HR), t.s.company_a, START)
            .unwrap()
            .is_some());
        assert!(matches!(
            latest(&t.s.conn, &at(STAFF), t.s.company_a, START),
            Err(CoreError::Denied(_))
        ));
        // HR can't post.
        assert!(matches!(
            post(&t.s.conn, &at(HR), t.s.company_a, START, "2026-12-16"),
            Err(CoreError::Denied(_))
        ));
        let j = post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-16").unwrap();
        let (l1, l2) = (t.s.location_1, t.s.location_2);
        // Ann's wages, less cash tips, 3:1; Bo's all at location 1.
        assert_eq!(balance(&t, "6000", l1), 73_500 + 90_000);
        assert_eq!(balance(&t, "6000", l2), 24_500);
        assert_eq!(balance(&t, "6010", l1), 6_000 + 7_000);
        assert_eq!(balance(&t, "6010", l2), 2_000);
        // Bo's cash part comes out of location 1's cash.
        assert_eq!(balance(&t, "1050", l1), -30_000);
        // Each location balances on its own.
        assert_eq!(unit_total(&t, l1), 0);
        assert_eq!(unit_total(&t, l2), 0);
        assert_eq!(
            balance(&t, "2300", l1) + balance(&t, "2300", l2),
            -(190_000 - 2_000 + 15_000 - 30_000)
        );
        let v = latest(&t.s.conn, &at(OWNER), t.s.company_a, START)
            .unwrap()
            .unwrap();
        assert_eq!((v.status, v.journal_id), (ImportStatus::Posted, Some(j)));
        let posted: i64 =
            t.s.conn
                .query_row(
                    "SELECT COUNT(*) FROM audit_event WHERE action = 'payroll.post'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
        assert_eq!(posted, 1);
    }

    #[test]
    fn differences_are_listed_before_posting() {
        let t = setup();
        let mut r = rows();
        r[1].minutes = Some(44 * 60); // Bo: an hour short
        r[0].cash_tips_cents = 2_500; // Ann: tips differ
        r[0].net_cents -= 500;
        r.remove(1);
        let mut bo = row("G-2", 90_000, 10_000, 7_000);
        bo.minutes = Some(44 * 60);
        r.push(bo);
        r.push(row("G-3", 50_000, 5_000, 4_000)); // Cy: salaried, no time
        let v = import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r.csv",
            SHA,
            &r,
        )
        .unwrap();
        assert!(v.differences.contains(&Difference::Hours {
            person_id: t.bo,
            person_name: "Bo".into(),
            register_minutes: 44 * 60,
            approved_minutes: 45 * 60
        }));
        assert!(v.differences.contains(&Difference::CashTips {
            person_id: t.ann,
            person_name: "Ann".into(),
            register_cents: 2_500,
            approved_cents: 2_000
        }));
        assert!(v.differences.contains(&Difference::NoApprovedTime {
            person_id: t.cy,
            person_name: "Cy".into()
        }));
        // Cy's pay goes to his job's location.
        post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-16").unwrap();
        assert_eq!(balance(&t, "6010", t.s.location_2), 2_000 + 4_000);

        // A register that leaves Bo out lists him.
        let t = setup();
        let v = import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r.csv",
            SHA,
            &rows()[..1],
        )
        .unwrap();
        assert_eq!(
            v.differences,
            vec![Difference::NotInRegister {
                person_id: t.bo,
                person_name: "Bo".into()
            }]
        );
    }

    #[test]
    fn wrong_period_unknown_people_and_bad_rows_are_refused() {
        let t = setup();
        let imp = |r: &[RegisterRow]| {
            import(&t.s.conn, &at(OWNER), t.s.company_a, START, "r.csv", SHA, r)
        };
        let mut r = rows();
        r[0].period_start = Some("2026-11-30".into());
        assert!(
            matches!(imp(&r), Err(CoreError::Invalid(m)) if m.contains("pay period starts 2026-11-30"))
        );
        let mut r = rows();
        r.push(row("G-99", 1_000, 0, 0));
        assert!(matches!(imp(&r), Err(CoreError::Invalid(m)) if m.contains("G-99")));
        let mut r = rows();
        r[0].net_cents += 300; // a wrong column
        assert!(
            matches!(imp(&r), Err(CoreError::Invalid(m)) if m.contains("G-1") && m.contains("$3.00"))
        );
        let mut r = rows();
        r[0].gross_cents = -5;
        assert!(matches!(imp(&r), Err(CoreError::Invalid(_))));
        let mut r = rows();
        r[1].cash_pay_cents = r[1].net_cents + 1;
        assert!(matches!(imp(&r), Err(CoreError::Invalid(m)) if m.contains("cash pay")));
        assert!(matches!(imp(&[]), Err(CoreError::Invalid(_))));
        let many = vec![row("G-1", 0, 0, 0); MAX_ROWS + 1];
        assert!(matches!(imp(&many), Err(CoreError::Invalid(_))));
        assert!(matches!(
            import(
                &t.s.conn,
                &at(OWNER),
                t.s.company_a,
                START,
                "r.csv",
                "nope",
                &rows()
            ),
            Err(CoreError::Invalid(_))
        ));
        // A few cents of rounding are fine.
        let mut r = rows();
        r[0].net_cents += ROUNDING_CENTS;
        assert!(imp(&r).is_ok());
        // Not yet submitted to the provider: refused.
        t.s.conn
            .execute("UPDATE payroll_period SET status = 'approved'", [])
            .unwrap();
        assert!(matches!(imp(&rows()), Err(CoreError::Invalid(m)) if m.contains("submitted")));
        // No such period.
        assert!(matches!(
            import(
                &t.s.conn,
                &at(OWNER),
                t.s.company_a,
                "2026-11-30",
                "r.csv",
                SHA,
                &rows()
            ),
            Err(CoreError::Invalid(_))
        ));
        // Staff can't import.
        assert!(matches!(
            import(
                &t.s.conn,
                &at(STAFF),
                t.s.company_a,
                START,
                "r.csv",
                SHA,
                &rows()
            ),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn an_id_two_people_hold_is_refused() {
        let t = setup();
        let imp = |r: &[RegisterRow]| {
            import(&t.s.conn, &at(OWNER), t.s.company_a, START, "r.csv", SHA, r)
        };
        // An ID two people hold (left from before #294) is refused, not guessed.
        let ids: Vec<(i64, String)> = t
            .s
            .conn
            .prepare("SELECT person_id, provider_id FROM payroll_provider_id ORDER BY provider_id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        t.s.conn
            .execute(
                "UPDATE payroll_provider_id SET provider_id = ?1 WHERE person_id = ?2",
                rusqlite::params![ids[0].1, ids[1].0],
            )
            .unwrap();
        assert!(matches!(imp(&rows()), Err(CoreError::Invalid(m)) if m.contains("two people")));
    }

    #[test]
    fn two_rows_for_one_person_are_summed() {
        let t = setup();
        let mut r = rows();
        let mut extra = row("G-2", 10_000, 0, 0); // a bonus line
        extra.minutes = Some(0);
        r.push(extra);
        let v = import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r.csv",
            SHA,
            &r,
        )
        .unwrap();
        let bo = v.people.iter().find(|p| p.person_id == t.bo).unwrap();
        assert_eq!((bo.gross_cents, bo.minutes), (100_000, Some(45 * 60)));
    }

    #[test]
    fn a_corrected_register_reverses_the_posted_journal_and_posts_again() {
        let t = setup();
        import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r.csv",
            SHA,
            &rows(),
        )
        .unwrap();
        let first = post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-16").unwrap();
        // Re-importing a draft just replaces it; nothing posts.
        let mut fixed = rows();
        fixed[1].gross_cents += 1_000;
        fixed[1].net_cents += 1_000;
        import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r2.csv",
            SHA,
            &rows(),
        )
        .unwrap();
        let v = import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r3.csv",
            SHA,
            &fixed,
        )
        .unwrap();
        assert!(v.replaces_posted_import_id.is_some());
        assert_eq!(balance(&t, "6000", t.s.location_1), 73_500 + 90_000);
        let second = post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-17").unwrap();
        assert_ne!(first, second);
        assert_eq!(balance(&t, "6000", t.s.location_1), 73_500 + 91_000);
        assert_eq!(unit_total(&t, t.s.location_1), 0);
        let reversed_by: Option<i64> =
            t.s.conn
                .query_row(
                    "SELECT reversed_by_journal_id FROM journal WHERE id = ?1",
                    [first],
                    |r| r.get(0),
                )
                .unwrap();
        assert!(reversed_by.is_some());
        let v = latest(&t.s.conn, &at(OWNER), t.s.company_a, START)
            .unwrap()
            .unwrap();
        assert_eq!(
            (v.status, v.journal_id, v.file_name.as_str()),
            (ImportStatus::Posted, Some(second), "r3.csv")
        );
        assert!(v.corrects_import_id.is_some());
        // Nothing left to post.
        assert!(matches!(
            post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-17"),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn split_adds_up_to_the_cent() {
        let w = BTreeMap::from([(1, 1), (2, 1), (3, 1)]);
        let s = split(100, &w);
        assert_eq!(s.values().sum::<i64>(), 100);
        assert_eq!(s[&1], 34);
        let w = BTreeMap::from([(5, 3), (9, 1)]);
        assert_eq!(
            split(98_000, &w),
            BTreeMap::from([(5, 73_500), (9, 24_500)])
        );
        assert_eq!(split(0, &w).values().sum::<i64>(), 0);
    }

    /// Hostile registers (#48): extreme or wrong values never panic, and
    /// whatever posts leaves the books balanced and every place balanced.
    #[test]
    fn pay_method_changes_wait_a_day_and_cash_parts_are_signed() {
        use crate::pay_method::{self as pm, Method, ReceiptStatus};
        let t = setup();
        t.s.conn
            .execute(
                "UPDATE person SET principal = ?1 WHERE id = ?2",
                params![STAFF, t.bo],
            )
            .unwrap();
        let now = at(HR).now_ns;
        // Staff can't change how they're paid; HR can, and it waits 24 hours.
        assert!(matches!(
            pm::set(&t.s.conn, &at(STAFF), t.s.company_a, t.bo, Method::Cash, 0),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            pm::set(&t.s.conn, &at(HR), t.s.company_a, t.bo, Method::Split, 0),
            Err(CoreError::Invalid(_))
        ));
        pm::set(
            &t.s.conn,
            &at(HR),
            t.s.company_a,
            t.bo,
            Method::Split,
            30_000,
        )
        .unwrap();
        let bo = |ns: u64| {
            pm::list(
                &t.s.conn,
                &Ctx {
                    actor: OWNER.into(),
                    now_ns: ns,
                },
                t.s.company_a,
            )
            .unwrap()
            .into_iter()
            .find(|m| m.person_id == t.bo)
            .unwrap()
        };
        let b = bo(now + 1);
        assert_eq!(b.method, Method::Deposit);
        assert_eq!(
            b.pending.as_ref().map(|p| (p.method, p.cash_cents)),
            Some((Method::Split, 30_000))
        );
        let b = bo(now + pm::WAIT_NS);
        assert_eq!(
            (b.method, b.cash_cents, b.pending.is_none()),
            (Method::Split, 30_000, true)
        );
        // Bo was told.
        let told: i64 = t
            .s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND title LIKE 'Your pay changes%'",
                [STAFF],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(told, 1);
        // A waiting change can be cancelled; nothing waiting can't.
        pm::set(&t.s.conn, &at(OWNER), t.s.company_a, t.bo, Method::Cash, 0).unwrap();
        pm::cancel(&t.s.conn, &at(OWNER), t.s.company_a, t.bo).unwrap();
        assert_eq!(bo(now + 1).method, Method::Deposit);
        assert!(pm::cancel(&t.s.conn, &at(OWNER), t.s.company_a, t.bo).is_err());

        // Posting a register with a cash part issues a receipt for Bo to sign.
        import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r.csv",
            SHA,
            &rows(),
        )
        .unwrap();
        post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-16").unwrap();
        let mine = pm::my_receipts(&t.s.conn, &at(STAFF)).unwrap();
        assert_eq!(mine.len(), 1);
        let r = &mine[0];
        assert_eq!(
            (
                r.amount_cents,
                r.status,
                r.location_name.as_str(),
                r.pay_date.as_str()
            ),
            (30_000, ReceiptStatus::Pending, "Location 1", "2026-12-16")
        );
        assert!(matches!(
            pm::sign(&t.s.conn, &at(OWNER), r.id),
            Err(CoreError::Denied(_))
        ));
        pm::sign(&t.s.conn, &at(STAFF), r.id).unwrap();
        assert!(matches!(
            pm::sign(&t.s.conn, &at(STAFF), r.id),
            Err(CoreError::Invalid(_))
        ));
        let open_tasks: i64 =
            t.s.conn
                .query_row(
                    "SELECT COUNT(*) FROM task WHERE record = ?1 AND done_at_ns IS NULL",
                    [format!("cash_receipt:{}", r.id)],
                    |x| x.get(0),
                )
                .unwrap();
        assert_eq!(open_tasks, 0);

        // A corrected register voids it and issues a new one; the owner records a paper signature.
        let mut fixed = rows();
        fixed[1].cash_pay_cents = 20_000;
        import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r2.csv",
            SHA,
            &fixed,
        )
        .unwrap();
        post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-17").unwrap();
        let all = pm::period_receipts(&t.s.conn, &at(HR), t.s.company_a, START).unwrap();
        assert_eq!(
            all.iter()
                .map(|x| (x.amount_cents, x.status))
                .collect::<Vec<_>>(),
            vec![
                (20_000, ReceiptStatus::Pending),
                (30_000, ReceiptStatus::Void)
            ]
        );
        assert!(matches!(
            pm::sign_on_paper(&t.s.conn, &at(HR), all[0].id),
            Err(CoreError::Denied(_))
        ));
        pm::sign_on_paper(&t.s.conn, &at(OWNER), all[0].id).unwrap();
        let mine = pm::my_receipts(&t.s.conn, &at(STAFF)).unwrap();
        assert_eq!(mine.len(), 1);
        assert!(mine[0].on_paper && mine[0].status == ReceiptStatus::Signed);
        assert!(matches!(
            pm::period_receipts(&t.s.conn, &at(STAFF), t.s.company_a, START),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn hostile_registers_never_unbalance_the_books() {
        let t = setup();
        let mut seed: u64 = 261;
        fn step(seed: &mut u64) -> u64 {
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *seed >> 33
        }
        let values = [
            0,
            1,
            99,
            100_001,
            MAX_CENTS,
            MAX_CENTS + 1,
            -1,
            i64::MAX,
            i64::MIN,
        ];
        let long = "x".repeat(41);
        let ids = ["G-1", "G-2", "G-3", "", " G-1 ", "G-\u{0}", long.as_str()];
        for round in 0u32..300 {
            let n = 1 + (step(&mut seed) % 3) as usize;
            let mut rows = Vec::new();
            for _ in 0..n {
                let mut v = Vec::new();
                for _ in 0..10 {
                    v.push(values[(step(&mut seed) % values.len() as u64) as usize]);
                }
                let mut r = RegisterRow {
                    provider_id: ids[(step(&mut seed) % ids.len() as u64) as usize].to_string(),
                    gross_cents: v[0],
                    cash_tips_cents: v[1],
                    paycheck_tips_cents: v[2],
                    reimbursement_cents: v[3],
                    employee_taxes_cents: v[4],
                    deductions_cents: v[5],
                    employer_taxes_cents: v[6],
                    net_cents: v[7],
                    cash_pay_cents: v[8],
                    minutes: Some(v[9]),
                    period_start: None,
                    period_end: None,
                };
                // Half the rows add up, so some imports get through.
                if step(&mut seed).is_multiple_of(2) {
                    r.cash_tips_cents = r.cash_tips_cents.clamp(0, 1_000);
                    r.paycheck_tips_cents = r.paycheck_tips_cents.clamp(0, 1_000);
                    r.reimbursement_cents = r.reimbursement_cents.clamp(0, 1_000);
                    r.employee_taxes_cents = r.employee_taxes_cents.clamp(0, 1_000);
                    r.deductions_cents = r.deductions_cents.clamp(0, 1_000);
                    r.employer_taxes_cents = r.employer_taxes_cents.clamp(0, 1_000);
                    r.gross_cents = r.gross_cents.clamp(10_000, MAX_CENTS / 4);
                    r.net_cents = r.gross_cents - r.cash_tips_cents + r.reimbursement_cents
                        - r.employee_taxes_cents
                        - r.deductions_cents;
                    r.cash_pay_cents = r.cash_pay_cents.clamp(0, r.net_cents);
                    r.minutes = Some(60);
                }
                rows.push(r);
            }
            let imported = import(
                &t.s.conn,
                &at(OWNER),
                t.s.company_a,
                START,
                "h.csv",
                SHA,
                &rows,
            );
            assert!(
                matches!(imported, Ok(_) | Err(CoreError::Invalid(_))),
                "{imported:?}"
            );
            if imported.is_ok() && round.is_multiple_of(3) {
                post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-16").unwrap();
            }
        }
        assert_eq!(ledger::imbalance_cents(&t.s.conn).unwrap(), 0);
        for place in [t.s.location_1, t.s.location_2] {
            assert_eq!(unit_total(&t, place), 0);
        }
        let posted: i64 = t
            .s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM payroll_import WHERE status IN ('posted', 'replaced') AND journal_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(posted > 1, "some hostile registers should post");
    }

    #[test]
    fn each_person_sees_only_their_own_stubs_and_hr_views_are_audited() {
        let t = setup();
        let ann_p = "ann-principal";
        t.s.conn
            .execute(
                "UPDATE person SET principal = ?1 WHERE id = ?2",
                params![ann_p, t.ann],
            )
            .unwrap();
        // Nothing before a payroll is posted.
        assert!(my_stubs(&t.s.conn, &at(ann_p)).unwrap().is_empty());
        import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r.csv",
            SHA,
            &rows(),
        )
        .unwrap();
        assert!(
            my_stubs(&t.s.conn, &at(ann_p)).unwrap().is_empty(),
            "drafts aren't stubs"
        );
        post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-16").unwrap();
        let mine = my_stubs(&t.s.conn, &at(ann_p)).unwrap();
        assert_eq!(mine.len(), 1);
        let s = &mine[0];
        assert_eq!(
            (
                s.gross_cents,
                s.net_cents,
                s.cash_tips_cents,
                s.pay_date.as_str(),
                s.corrected
            ),
            (100_000, 83_000, 2_000, "2026-12-16", false)
        );
        // Bo's stub splits deposit and cash.
        let bo = person_stubs(&t.s.conn, &at(HR), t.s.company_a, t.bo).unwrap();
        assert_eq!(
            (bo[0].deposit_cents, bo[0].cash_pay_cents),
            (50_000, 30_000)
        );
        let views: i64 =
            t.s.conn
                .query_row(
                    "SELECT COUNT(*) FROM audit_event WHERE action = 'payroll.stub_view'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
        assert_eq!(views, 1);
        // Staff can't read another person's stubs; a stranger has none.
        assert!(matches!(
            person_stubs(&t.s.conn, &at(STAFF), t.s.company_a, t.ann),
            Err(CoreError::Denied(_))
        ));
        assert!(my_stubs(&t.s.conn, &at(STAFF)).unwrap().is_empty());

        // A corrected register replaces the stub and says so.
        let mut fixed = rows();
        fixed[0].gross_cents += 1_000;
        fixed[0].net_cents += 1_000;
        import(
            &t.s.conn,
            &at(OWNER),
            t.s.company_a,
            START,
            "r2.csv",
            SHA,
            &fixed,
        )
        .unwrap();
        post(&t.s.conn, &at(OWNER), t.s.company_a, START, "2026-12-17").unwrap();
        let mine = my_stubs(&t.s.conn, &at(ann_p)).unwrap();
        assert_eq!(mine.len(), 1);
        assert_eq!((mine[0].gross_cents, mine[0].corrected), (101_000, true));
    }
}
