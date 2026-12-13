//! Insights (#99; design doc "Insights and growth tools", decision 0013, mockup
//! boards 13 to 15): monthly trends over up to 3 years with the year before for
//! comparison, a year-over-year table, run-rate figures, revenue growth by
//! location or business line, and return on investment for each location and
//! business line.
//!
//! Read-only. Months with posted books come from the running balances; months
//! before go-live come from the past-years upload (`past_month`) and are marked
//! imported. Who sees what follows the report scopes (`reports::resolve`): the
//! owner the whole organization, a controller their companies, a location
//! manager their location.

use crate::reports::{self, Scope};
use crate::{period, CoreError, CoreResult, Ctx};
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};

/// Months returned: 3 years plus the year before them, for the comparison line.
pub const MONTHS: usize = 48;

/// Equipment, furniture and leasehold improvements: what was invested.
const INVESTED_FROM: &str = "1500";
const INVESTED_TO: &str = "1590";
/// Wages, payroll taxes and benefits (as on Home).
const LABOR_FROM: &str = "6000";
const LABOR_TO: &str = "6030";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Month {
    /// YYYYMM.
    pub period: u32,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub labor_cents: i64,
    /// From the past-years upload, not the books.
    pub imported: bool,
}

impl Month {
    pub fn profit_cents(&self) -> i64 {
        self.revenue_cents - self.expense_cents
    }
    fn has_data(&self) -> bool {
        self.revenue_cents != 0 || self.expense_cents != 0
    }
}

/// One calendar year of the scope.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Year {
    pub year: u32,
    /// Months with data (books or imported).
    pub months: u32,
    pub revenue_cents: i64,
    pub profit_cents: i64,
    pub labor_cents: i64,
    /// Distinct point-of-sale customers; for imported years, the last
    /// uploaded month's count. `None` when nothing is known.
    pub customers: Option<i64>,
    /// People who clocked in during the year; for imported years, the last
    /// uploaded month's count.
    pub staff: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrowthKind {
    Location,
    BusinessLine,
}

/// Revenue in the last 12 complete months against the 12 before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Growth {
    pub kind: GrowthKind,
    pub id: i64,
    pub name: String,
    pub last12_cents: i64,
    pub prior12_cents: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunRate {
    /// The last 3 complete months × 4.
    pub revenue_cents: i64,
    pub profit_cents: i64,
    pub trailing12_revenue_cents: i64,
    pub trailing12_profit_cents: i64,
    pub prior12_revenue_cents: i64,
    pub prior12_profit_cents: i64,
    /// Cash in the bank, drawers and in transit at the end of `to`.
    pub cash_cents: i64,
    /// Open loans (the whole organization only).
    pub loans_owed_cents: Option<i64>,
}

/// Invested and returned for a location or business line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roi {
    pub kind: GrowthKind,
    pub id: i64,
    pub name: String,
    /// First month with activity.
    pub since: Option<u32>,
    /// Equipment, furniture and leasehold improvements bought for it.
    pub invested_cents: i64,
    /// Profit since it started (books, plus imported months for locations).
    pub returned_cents: i64,
    /// The month cumulative profit first covered what was invested.
    pub paid_back: Option<u32>,
    /// Cumulative invested and returned at the end of each month, from `since`.
    pub curve: Vec<(u32, i64, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Insights {
    /// The last month shown (YYYYMM).
    pub to_period: u32,
    /// `MONTHS` months ending at `to`, oldest first.
    pub months: Vec<Month>,
    /// Calendar years with data, oldest first.
    pub years: Vec<Year>,
    pub run_rate: RunRate,
    pub growth: Vec<Growth>,
    pub roi: Vec<Roi>,
}

fn back(mut p: u32, n: usize) -> u32 {
    for _ in 0..n {
        p = period::previous(p);
    }
    p
}

fn in_list(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// Revenue, expenses and labor per (period, unit) from the books.
type UnitMonths = BTreeMap<(u32, i64), (i64, i64, i64)>;
/// The same with whether each figure was imported.
type PlaceMonths = BTreeMap<(u32, i64), (i64, i64, i64, bool)>;
/// Invested and profit per month, per location or line.
type Ledgers = BTreeMap<i64, BTreeMap<u32, (i64, i64)>>;

fn book_months(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
    from: u32,
    to: u32,
) -> CoreResult<UnitMonths> {
    let sql = format!(
        "SELECT b.period, b.unit_id,
             coalesce(sum(CASE WHEN a.account_type = 'revenue' THEN b.credit_cents - b.debit_cents END), 0),
             coalesce(sum(CASE WHEN a.account_type = 'expense' THEN b.debit_cents - b.credit_cents END), 0),
             coalesce(sum(CASE WHEN a.account_type = 'expense' AND a.code >= '{LABOR_FROM}' AND a.code < '{LABOR_TO}'
                          THEN b.debit_cents - b.credit_cents END), 0)
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id IN ({}) AND b.period BETWEEN ?1 AND ?2
           AND (?3 IS NULL OR b.unit_id = ?3)
           AND a.account_type IN ('revenue', 'expense')
         GROUP BY b.period, b.unit_id",
        in_list(entities)
    );
    let mut out = BTreeMap::new();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params![from, to, unit], |r| {
        Ok((
            (r.get::<_, u32>(0)?, r.get::<_, i64>(1)?),
            (r.get(2)?, r.get(3)?, r.get(4)?),
        ))
    })?;
    for row in rows {
        let (k, v) = row?;
        out.insert(k, v);
    }
    Ok(out)
}

/// Imported revenue, costs and labor per (period, node).
fn imported_months(conn: &Connection, nodes: &[i64], from: u32, to: u32) -> CoreResult<UnitMonths> {
    let sql = format!(
        "SELECT period, node_id,
             coalesce(sum(CASE WHEN line = 'revenue' THEN amount_cents END), 0),
             coalesce(sum(CASE WHEN line <> 'revenue' THEN amount_cents END), 0),
             coalesce(sum(CASE WHEN line = 'labor' THEN amount_cents END), 0)
         FROM past_month WHERE node_id IN ({}) AND period BETWEEN ?1 AND ?2
         GROUP BY period, node_id",
        in_list(nodes)
    );
    let mut out = BTreeMap::new();
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map((from, to), |r| {
        Ok((
            (r.get::<_, u32>(0)?, r.get::<_, i64>(1)?),
            (r.get(2)?, r.get(3)?, r.get(4)?),
        ))
    })?;
    for row in rows {
        let (k, v) = row?;
        out.insert(k, v);
    }
    Ok(out)
}

/// Offices and locations the scope covers, with their names.
fn units(
    conn: &Connection,
    entities: &[i64],
    unit: Option<i64>,
) -> CoreResult<Vec<(i64, String, String)>> {
    let sql = format!(
        "SELECT id, name, kind FROM node
         WHERE legal_entity_id IN ({}) AND kind NOT IN ('organization', 'legal_entity')
           AND (?1 IS NULL OR id = ?1)
         ORDER BY lower(name)",
        in_list(entities)
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([unit], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Each month's figures for the scope: books where a month has books for that
/// place, the upload otherwise.
fn merge(periods: &[u32], books: &UnitMonths, imported: &UnitMonths) -> (Vec<Month>, PlaceMonths) {
    let mut per_unit: PlaceMonths = BTreeMap::new();
    for (k, v) in imported {
        per_unit.insert(*k, (v.0, v.1, v.2, true));
    }
    for (k, v) in books {
        if v.0 != 0 || v.1 != 0 {
            per_unit.insert(*k, (v.0, v.1, v.2, false));
        }
    }
    let months = periods
        .iter()
        .map(|&p| {
            let mut m = Month {
                period: p,
                ..Default::default()
            };
            let mut any_books = false;
            let mut any_import = false;
            for (_, v) in per_unit.range((p, i64::MIN)..=(p, i64::MAX)) {
                m.revenue_cents += v.0;
                m.expense_cents += v.1;
                m.labor_cents += v.2;
                if v.3 {
                    any_import = true;
                } else {
                    any_books = true;
                }
            }
            m.imported = any_import && !any_books;
            m
        })
        .collect();
    (months, per_unit)
}

fn year_counts(
    conn: &Connection,
    node: i64,
    unit_ids: &[i64],
    year: u32,
    imported: bool,
) -> CoreResult<(Option<i64>, Option<i64>)> {
    if unit_ids.is_empty() {
        return Ok((None, None));
    }
    let list = in_list(unit_ids);
    if imported {
        // The last uploaded month of the year, added up over places.
        let sql = format!(
            "SELECT sum(customers), sum(staff) FROM past_month_counts
             WHERE node_id IN ({list}) AND period = (
                 SELECT max(period) FROM past_month_counts
                 WHERE node_id IN ({list}) AND period BETWEEN ?1 AND ?2)"
        );
        return Ok(
            conn.query_row(&sql, (year * 100 + 1, year * 100 + 12), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?,
        );
    }
    // From the daily loyalty figures (#94); counted here only before the timer
    // has run, as every sale is read.
    let customers: i64 = match crate::loyalty::stored_customers_in_year(conn, node, year)? {
        Some(n) => n.unwrap_or(0),
        None => {
            let (first, last) = (format!("{year:04}-01-01"), format!("{year:04}-12-31"));
            conn.query_row(
                &format!(
                    "SELECT count(DISTINCT customer_ref) FROM pos_order
                     WHERE unit_id IN ({list}) AND business_day BETWEEN ?1 AND ?2 AND customer_ref IS NOT NULL"
                ),
                (&first, &last),
                |r| r.get(0),
            )?
        }
    };
    let start = crate::localtime::days_from_civil(year as i64, 1, 1) * 86_400 * 1_000_000_000;
    let end = crate::localtime::days_from_civil(year as i64 + 1, 1, 1) * 86_400 * 1_000_000_000;
    let staff: i64 = conn.query_row(
        &format!(
            "SELECT count(DISTINCT person_id) FROM time_entry
             WHERE place_id IN ({list}) AND started_at_ns >= ?1 AND started_at_ns < ?2"
        ),
        (start, end),
        |r| r.get(0),
    )?;
    Ok((
        (customers > 0).then_some(customers),
        (staff > 0).then_some(staff),
    ))
}

fn cash_at(conn: &Connection, entities: &[i64], unit: Option<i64>, to: u32) -> CoreResult<i64> {
    let sql = format!(
        "SELECT coalesce(sum(b.debit_cents - b.credit_cents), 0)
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id IN ({}) AND b.period <= ?1 AND (?2 IS NULL OR b.unit_id = ?2)
           AND a.code >= '1000' AND a.code < '1100'",
        in_list(entities)
    );
    Ok(conn.query_row(&sql, rusqlite::params![to, unit], |r| r.get(0))?)
}

/// Monthly invested (asset purchases) and profit per key, from the books.
fn roi_rows(conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> CoreResult<Ledgers> {
    let mut out: Ledgers = BTreeMap::new();
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, u32>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    for row in rows {
        let (key, p, invested, profit) = row?;
        let e = out.entry(key).or_default().entry(p).or_default();
        e.0 += invested;
        e.1 += profit;
    }
    Ok(out)
}

fn roi_of(kind: GrowthKind, id: i64, name: String, months: &BTreeMap<u32, (i64, i64)>) -> Roi {
    let mut curve = Vec::new();
    let (mut inv, mut ret) = (0i64, 0i64);
    let mut paid_back = None;
    let mut since = None;
    for (&p, &(i, r)) in months {
        if since.is_none() && i == 0 && r == 0 {
            continue;
        }
        since.get_or_insert(p);
        inv += i;
        ret += r;
        if paid_back.is_none() && inv > 0 && ret >= inv {
            paid_back = Some(p);
        }
        curve.push((p, inv, ret));
    }
    Roi {
        kind,
        id,
        name,
        since,
        invested_cents: inv,
        returned_cents: ret,
        paid_back,
        curve,
    }
}

const PROFIT_SQL: &str = "coalesce(sum(CASE WHEN a.account_type = 'revenue' THEN b.credit_cents - b.debit_cents
                             WHEN a.account_type = 'expense' THEN b.credit_cents - b.debit_cents END), 0)";

/// Insights for a scope, with `to` (YYYYMM) as the current month: charts end
/// there, and run-rate figures use the complete months before it.
pub fn insights(conn: &Connection, ctx: &Ctx, scope: Scope, to: u32) -> CoreResult<Insights> {
    period::valid_period(to)?;
    let (entities, unit) = reports::resolve(conn, ctx, scope)?;
    if entities.is_empty() {
        return Err(CoreError::NotFound("no company yet".into()));
    }
    let first = back(to, MONTHS - 1);
    let periods: Vec<u32> = {
        let mut v = Vec::with_capacity(MONTHS);
        let mut p = to;
        for _ in 0..MONTHS {
            v.push(p);
            p = period::previous(p);
        }
        v.reverse();
        v
    };
    let places = units(conn, &entities, unit)?;
    let node = match scope {
        Scope::Organization => crate::org::root(conn)?.unwrap_or_default(),
        Scope::Company(id) | Scope::Unit(id) => id,
    };
    let place_ids: Vec<i64> = places.iter().map(|p| p.0).collect();
    let books = book_months(conn, &entities, unit, first, to)?;
    let imported = if place_ids.is_empty() {
        BTreeMap::new()
    } else {
        imported_months(conn, &place_ids, first, to)?
    };
    let (months, per_unit) = merge(&periods, &books, &imported);

    // Years with data.
    let mut by_year: BTreeMap<u32, Year> = BTreeMap::new();
    let mut imported_years: BTreeSet<u32> = BTreeSet::new();
    let mut book_years: BTreeSet<u32> = BTreeSet::new();
    for m in months.iter().filter(|m| m.has_data()) {
        let y = by_year.entry(m.period / 100).or_insert(Year {
            year: m.period / 100,
            ..Default::default()
        });
        y.months += 1;
        y.revenue_cents += m.revenue_cents;
        y.profit_cents += m.profit_cents();
        y.labor_cents += m.labor_cents;
        if m.imported {
            imported_years.insert(m.period / 100);
        } else {
            book_years.insert(m.period / 100);
        }
    }
    for y in by_year.values_mut() {
        let only_imported = imported_years.contains(&y.year) && !book_years.contains(&y.year);
        let (c, s) = year_counts(conn, node, &place_ids, y.year, only_imported)?;
        y.customers = c;
        y.staff = s;
    }

    // Run rate from complete months before `to`.
    let complete: Vec<&Month> = months.iter().filter(|m| m.period < to).collect();
    let sum = |ms: &[&Month]| -> (i64, i64) {
        ms.iter().fold((0, 0), |(r, p), m| {
            (r + m.revenue_cents, p + m.profit_cents())
        })
    };
    let n = complete.len();
    let last3 = sum(&complete[n.saturating_sub(3)..]);
    let last12 = sum(&complete[n.saturating_sub(12)..]);
    let prior12 = sum(&complete[n.saturating_sub(24)..n.saturating_sub(12)]);
    let loans_owed_cents = if matches!(scope, Scope::Organization) {
        Some(conn.query_row(
            "SELECT coalesce(sum(balance_cents), 0) FROM loan WHERE archived = 0",
            [],
            |r| r.get(0),
        )?)
    } else {
        None
    };
    let run_rate = RunRate {
        revenue_cents: last3.0 * 4,
        profit_cents: last3.1 * 4,
        trailing12_revenue_cents: last12.0,
        trailing12_profit_cents: last12.1,
        prior12_revenue_cents: prior12.0,
        prior12_profit_cents: prior12.1,
        cash_cents: cash_at(conn, &entities, unit, to)?,
        loans_owed_cents,
    };

    // Growth by location: revenue in the last 12 complete months against the 12 before.
    let last12_from = back(to, 12);
    let prior12_from = back(to, 24);
    let mut growth = Vec::new();
    for (id, name, kind) in &places {
        if kind != "location" && places.len() > 1 {
            continue;
        }
        let rev = |a: u32, b: u32| -> i64 {
            per_unit
                .iter()
                .filter(|((p, u), _)| u == id && *p >= a && *p <= b)
                .map(|(_, v)| v.0)
                .sum()
        };
        let last = rev(last12_from, period::previous(to));
        let prior = rev(prior12_from, back(to, 13));
        if last != 0 || prior != 0 {
            growth.push(Growth {
                kind: GrowthKind::Location,
                id: *id,
                name: name.clone(),
                last12_cents: last,
                prior12_cents: prior,
            });
        }
    }
    // Growth by business line (books only; lines are tagged on journal lines).
    let lines: Vec<(i64, String)> = conn
        .prepare("SELECT id, name FROM business_line ORDER BY lower(name)")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let line_rev = |line: i64, a: u32, b: u32| -> CoreResult<i64> {
        let sql = format!(
            "SELECT coalesce(sum(t.credit_cents - t.debit_cents), 0)
             FROM tag_balance t JOIN account a ON a.id = t.account_id
             WHERE t.legal_entity_id IN ({}) AND t.tag_kind = 'line' AND t.tag_id = ?1
               AND t.period BETWEEN ?2 AND ?3 AND a.account_type = 'revenue'",
            in_list(&entities)
        );
        Ok(conn.query_row(&sql, (line, a, b), |r| r.get(0))?)
    };
    if unit.is_none() {
        for (id, name) in &lines {
            let last = line_rev(*id, last12_from, period::previous(to))?;
            let prior = line_rev(*id, prior12_from, back(to, 13))?;
            if last != 0 || prior != 0 {
                growth.push(Growth {
                    kind: GrowthKind::BusinessLine,
                    id: *id,
                    name: name.clone(),
                    last12_cents: last,
                    prior12_cents: prior,
                });
            }
        }
    }

    // ROI over the whole history, not just the chart window.
    let list = in_list(&entities);
    let invested = format!(
        "coalesce(sum(CASE WHEN a.code >= '{INVESTED_FROM}' AND a.code < '{INVESTED_TO}'
                       THEN b.debit_cents - b.credit_cents END), 0)"
    );
    let by_unit = roi_rows(
        conn,
        &format!(
            "SELECT b.unit_id, b.period, {invested}, {PROFIT_SQL}
             FROM balance b JOIN account a ON a.id = b.account_id
             WHERE b.legal_entity_id IN ({list}) AND b.period <= ?1 AND (?2 IS NULL OR b.unit_id = ?2)
             GROUP BY b.unit_id, b.period"
        ),
        &[&to, &unit],
    )?;
    let mut roi = Vec::new();
    for (id, name, kind) in &places {
        if kind != "location" {
            continue;
        }
        let mut months: BTreeMap<u32, (i64, i64)> = by_unit.get(id).cloned().unwrap_or_default();
        // Imported months count as profit before go-live.
        for ((p, u), v) in &per_unit {
            if u == id && v.3 {
                months.entry(*p).or_default().1 += v.0 - v.1;
            }
        }
        let r = roi_of(GrowthKind::Location, *id, name.clone(), &months);
        if r.since.is_some() {
            roi.push(r);
        }
    }
    if unit.is_none() {
        let b = "t";
        let by_line = roi_rows(
            conn,
            &format!(
                "SELECT t.tag_id, t.period, {}, {}
                 FROM tag_balance t JOIN account a ON a.id = t.account_id
                 WHERE t.legal_entity_id IN ({list}) AND t.tag_kind = 'line' AND t.period <= ?1
                 GROUP BY t.tag_id, t.period",
                invested.replace("b.", &format!("{b}.")),
                PROFIT_SQL.replace("b.", &format!("{b}."))
            ),
            &[&to],
        )?;
        for (id, name) in &lines {
            if let Some(m) = by_line.get(id) {
                let r = roi_of(GrowthKind::BusinessLine, *id, name.clone(), m);
                if r.since.is_some() {
                    roi.push(r);
                }
            }
        }
    }

    Ok(Insights {
        to_period: to,
        months,
        years: by_year.into_values().collect(),
        run_rate,
        growth,
        roi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;
    use crate::ledger::{approve_journal, create_journal, JournalInput, LineInput};

    fn acct(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                (s.company_a, code),
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Debit `dr`, credit `cr` at a unit on a date, optionally tagged with a line.
    fn post(s: &Sample, unit: i64, date: &str, dr: &str, cr: &str, cents: i64, line: Option<i64>) {
        let l = |code: &str, d: i64, c: i64| LineInput {
            account_id: acct(s, code),
            unit_id: unit,
            debit_cents: d,
            credit_cents: c,
            memo: String::new(),
            business_line_id: line,
            program_id: None,
        };
        let id = create_journal(
            &s.conn,
            &ctx(ACCOUNTANT),
            &JournalInput {
                legal_entity_id: s.company_a,
                entry_date: date.into(),
                memo: String::new(),
                lines: vec![l(dr, cents, 0), l(cr, 0, cents)],
                submit: true,
            },
        )
        .unwrap();
        approve_journal(&s.conn, &ctx(OWNER), id, "").unwrap();
    }

    fn import(s: &Sample, period: u32, node: i64, revenue: i64, labor: i64) {
        for (line, v) in [("revenue", revenue), ("labor", labor)] {
            s.conn
                .execute(
                    "INSERT INTO past_month (period, node_id, line, amount_cents) VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![period, node, line, v],
                )
                .unwrap();
        }
    }

    fn line(s: &Sample, name: &str) -> i64 {
        s.conn
            .execute(
                "INSERT INTO business_line (name, planned, updated_by, updated_at_ns) VALUES (?1, 0, 'x', 0)",
                [name],
            )
            .unwrap();
        s.conn.last_insert_rowid()
    }

    /// Location 1 imported for 2025 ($1,000 revenue, $600 labor a month), then
    /// books from Jan 2026: $1,500 revenue and $500 rent a month, $5,000 of
    /// equipment in Jan. Location 2 starts in books in Sep 2026.
    fn sample_books() -> (Sample, i64) {
        let s = sample();
        let classes = line(&s, "Classes");
        for m in 1..=12 {
            import(&s, 202_500 + m, s.location_1, 100_000, 60_000);
        }
        post(
            &s,
            s.location_1,
            "2026-01-03",
            "1500",
            "1000",
            500_000,
            None,
        );
        for m in 1..=11u32 {
            let d = format!("2026-{m:02}-10");
            post(&s, s.location_1, &d, "1000", "4000", 150_000, Some(classes));
            post(&s, s.location_1, &d, "6100", "1000", 50_000, None);
        }
        for m in 9..=11u32 {
            post(
                &s,
                s.location_2,
                &format!("2026-{m:02}-12"),
                "1000",
                "4000",
                30_000,
                None,
            );
        }
        (s, classes)
    }

    #[test]
    fn imported_months_are_marked_and_books_win() {
        let (s, _) = sample_books();
        let i = insights(&s.conn, &ctx(OWNER), Scope::Company(s.company_a), 202_612).unwrap();
        assert_eq!(i.months.len(), MONTHS);
        let m = |p: u32| i.months.iter().find(|m| m.period == p).unwrap().clone();
        assert!(m(202_506).imported);
        assert_eq!(
            (m(202_506).revenue_cents, m(202_506).labor_cents),
            (100_000, 60_000)
        );
        assert!(!m(202_606).imported);
        assert_eq!(m(202_606).profit_cents(), 100_000);
        assert!(!m(202_401).imported && !m(202_401).has_data());
        let years: Vec<(u32, u32)> = i.years.iter().map(|y| (y.year, y.months)).collect();
        assert_eq!(years, vec![(2025, 12), (2026, 11)]);
        assert_eq!(i.years[0].profit_cents, 12 * 40_000);
    }

    #[test]
    fn run_rate_uses_complete_months() {
        let (s, _) = sample_books();
        let i = insights(&s.conn, &ctx(OWNER), Scope::Company(s.company_a), 202_612).unwrap();
        let r = &i.run_rate;
        // Sep to Nov: $1,500 + $300 revenue a month at the two places.
        assert_eq!(r.revenue_cents, 3 * 180_000 * 4);
        assert_eq!(r.profit_cents, 3 * 130_000 * 4);
        // Dec 2025 (imported) to Nov 2026.
        assert_eq!(
            r.trailing12_revenue_cents,
            100_000 + 11 * 150_000 + 3 * 30_000
        );
        assert_eq!(r.prior12_revenue_cents, 11 * 100_000);
        // Cash: 11 × $1,000 net, $900 at L2, less $5,000 equipment.
        assert_eq!(r.cash_cents, 11 * 100_000 + 90_000 - 500_000);
        assert_eq!(
            r.loans_owed_cents, None,
            "loans show for the whole organization only"
        );
    }

    #[test]
    fn growth_and_roi_by_location_and_line() {
        let (s, classes) = sample_books();
        let i = insights(&s.conn, &ctx(OWNER), Scope::Organization, 202_612).unwrap();
        assert!(i.run_rate.loans_owed_cents.is_some());
        let l1 = i
            .growth
            .iter()
            .find(|g| g.kind == GrowthKind::Location && g.id == s.location_1)
            .unwrap();
        assert_eq!(
            (l1.last12_cents, l1.prior12_cents),
            (100_000 + 11 * 150_000, 11 * 100_000)
        );
        let l2 = i.growth.iter().find(|g| g.id == s.location_2).unwrap();
        assert_eq!(l2.prior12_cents, 0, "new location");
        assert!(i.growth.iter().any(|g| g.kind == GrowthKind::BusinessLine
            && g.id == classes
            && g.last12_cents == 11 * 150_000));

        let roi = i
            .roi
            .iter()
            .find(|r| r.kind == GrowthKind::Location && r.id == s.location_1)
            .unwrap();
        assert_eq!(roi.since, Some(202_501));
        assert_eq!(roi.invested_cents, 500_000);
        assert_eq!(roi.returned_cents, 12 * 40_000 + 11 * 100_000);
        // $4,800 imported profit plus $1,000 in Jan 2026 covers $5,000 by Jan.
        assert_eq!(roi.paid_back, Some(202_601));
        assert_eq!(roi.curve.last().unwrap().0, 202_611);
        let line = i
            .roi
            .iter()
            .find(|r| r.kind == GrowthKind::BusinessLine)
            .unwrap();
        assert_eq!(
            (line.invested_cents, line.returned_cents),
            (0, 11 * 150_000)
        );
        assert_eq!(line.paid_back, None);
    }

    #[test]
    fn a_manager_sees_their_location_only() {
        let (s, _) = sample_books();
        let i = insights(&s.conn, &ctx(MANAGER), Scope::Unit(s.location_1), 202_612).unwrap();
        assert_eq!(i.roi.len(), 1);
        assert!(i.growth.iter().all(|g| g.id == s.location_1));
        assert!(insights(&s.conn, &ctx(MANAGER), Scope::Company(s.company_a), 202_612).is_err());
        assert!(insights(&s.conn, &ctx(MANAGER), Scope::Unit(s.location_2), 202_612).is_err());
        assert!(insights(&s.conn, &ctx(STRANGER), Scope::Organization, 202_612).is_err());
    }

    #[test]
    fn less_than_a_year_of_data_works() {
        let s = sample();
        post(&s, s.location_1, "2026-11-02", "1000", "4000", 10_000, None);
        let i = insights(&s.conn, &ctx(OWNER), Scope::Company(s.company_a), 202_612).unwrap();
        assert_eq!(i.years.len(), 1);
        assert_eq!(i.run_rate.revenue_cents, 40_000);
        assert_eq!(i.run_rate.prior12_revenue_cents, 0);
        assert!(insights(&s.conn, &ctx(OWNER), Scope::Company(s.company_a), 202_613).is_err());
    }
}
