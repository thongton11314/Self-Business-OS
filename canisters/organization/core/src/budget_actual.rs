//! Budget versus actual (#312; decision 0035, mockup board 32).
//!
//! Compares posted actuals (the running `balance`) with the newest approved
//! budget, by category (account) and by location, for a month or a range. When
//! an expense category passes its monthly budget by the owner's threshold, the
//! daily check records it once for that month: Home and the Monday digest show
//! it, and the location's managers get one task to add a note.

use crate::access::{self, cap};
use crate::home::Health;
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection};
use std::collections::BTreeMap;

pub const MAX_NOTE: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// An expense category is over when actual passes budget by this percent.
    pub over_pct: u32,
    /// Margin under plan by this many points turns a location amber.
    pub amber_pts: u32,
    /// And by this many, red.
    pub red_pts: u32,
}

pub fn settings(conn: &Connection) -> CoreResult<Settings> {
    Ok(conn.query_row(
        "SELECT over_pct, amber_pts, red_pts FROM budget_alert_setting WHERE id = 1",
        [],
        |r| {
            Ok(Settings {
                over_pct: r.get(0)?,
                amber_pts: r.get(1)?,
                red_pts: r.get(2)?,
            })
        },
    )?)
}

/// The owner sets the thresholds once for every location.
pub fn set_settings(conn: &Connection, ctx: &Ctx, s: Settings) -> CoreResult<()> {
    if !crate::ops::has_owner_powers(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the owner or a Global Admin sets budget alerts".into(),
        ));
    }
    if !(1..=100).contains(&s.over_pct)
        || !(1..=50).contains(&s.amber_pts)
        || !(1..=100).contains(&s.red_pts)
        || s.red_pts <= s.amber_pts
    {
        return Err(CoreError::Invalid(
            "use 1 to 100% over budget, amber 1 to 50 points, and red above amber".into(),
        ));
    }
    let before = settings(conn)?;
    conn.execute(
        "UPDATE budget_alert_setting SET over_pct = ?1, amber_pts = ?2, red_pts = ?3,
                updated_by = ?4, updated_at_ns = ?5 WHERE id = 1",
        params![
            s.over_pct,
            s.amber_pts,
            s.red_pts,
            ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("budget.alert_settings")
            .before(
                format!(
                    "{}/{}/{}",
                    before.over_pct, before.amber_pts, before.red_pts
                )
                .as_bytes(),
            )
            .after(format!("{}/{}/{}", s.over_pct, s.amber_pts, s.red_pts).as_bytes()),
    )?;
    Ok(())
}

/// Is an expense actual over its budget by the threshold?
pub fn is_over(actual: i64, budget: i64, over_pct: u32) -> bool {
    budget > 0 && i128::from(actual) * 100 > i128::from(budget) * i128::from(100 + over_pct)
}

/// Percent over budget, rounded down.
pub fn pct_over(actual: i64, budget: i64) -> i64 {
    if budget <= 0 {
        return 0;
    }
    ((i128::from(actual) - i128::from(budget)) * 100 / i128::from(budget)) as i64
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryRow {
    pub account_id: i64,
    pub code: String,
    pub name: String,
    pub revenue: bool,
    pub budget_cents: i64,
    pub actual_cents: i64,
    /// An expense past its budget by the threshold.
    pub over: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitRow {
    pub unit_id: i64,
    pub name: String,
    /// False: no approved budget covers this range.
    pub has_budget: bool,
    pub budget_profit_cents: i64,
    pub actual_profit_cents: i64,
    /// Actual margin minus planned margin, in basis points (100 = one point).
    pub margin_gap_bp: Option<i64>,
    /// None without a budget or without revenue to compare margins.
    pub health: Option<Health>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverRow {
    pub unit_id: i64,
    pub unit_name: String,
    pub account_id: i64,
    pub account_name: String,
    pub period: u32,
    pub actual_cents: i64,
    pub budget_cents: i64,
    pub note: String,
    pub note_by: Option<String>,
}

impl OverRow {
    /// "Westside is 18% over budget on Supplies this month ($3,540 against $3,000)".
    pub fn sentence(&self) -> String {
        format!(
            "{} is {}% over budget on {} in {} ({} against {})",
            self.unit_name,
            pct_over(self.actual_cents, self.budget_cents),
            self.account_name,
            month_name(self.period),
            crate::invoices::money(self.actual_cents),
            crate::invoices::money(self.budget_cents)
        )
    }
}

fn month_name(period: u32) -> String {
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
    format!(
        "{} {}",
        M[(period % 100).clamp(1, 12) as usize - 1],
        period / 100
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub settings: Settings,
    pub categories: Vec<CategoryRow>,
    pub units: Vec<UnitRow>,
    /// Over-budget months recorded in this range, with any notes.
    pub alerts: Vec<OverRow>,
}

fn check_period(p: u32) -> CoreResult<()> {
    if !(200001..=210012).contains(&p) || !(1..=12).contains(&(p % 100)) {
        return Err(CoreError::Invalid(format!("{p} isn't a month")));
    }
    Ok(())
}

/// Budget and actual cents per account.
type Figures = BTreeMap<i64, (i64, i64)>;

/// Per account, the approved budget and the actual for one unit over a range.
fn unit_figures(
    conn: &Connection,
    company: i64,
    unit: i64,
    from: u32,
    to: u32,
) -> CoreResult<(bool, Figures)> {
    let mut out: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    let has_budget: bool = conn.query_row(
        "SELECT COUNT(*) FROM budget b WHERE b.unit_id = ?1 AND b.status = 'approved'
           AND EXISTS (SELECT 1 FROM budget_line l WHERE l.budget_id = b.id
                         AND l.period BETWEEN ?2 AND ?3)",
        params![unit, from, to],
        |r| r.get::<_, i64>(0).map(|n| n > 0),
    )?;
    let budget: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT l.account_id, SUM(l.amount_cents) FROM budget_line l
             JOIN budget b ON b.id = l.budget_id
             WHERE b.unit_id = ?1 AND b.status = 'approved' AND l.period BETWEEN ?2 AND ?3
             GROUP BY l.account_id",
        )?
        .query_map(params![unit, from, to], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (a, c) in budget {
        out.entry(a).or_default().0 = c;
    }
    let actual: Vec<(i64, i64)> = conn
        .prepare_cached(
            "SELECT b.account_id,
                    CASE WHEN a.account_type = 'revenue' THEN SUM(b.credit_cents - b.debit_cents)
                         ELSE SUM(b.debit_cents - b.credit_cents) END
             FROM balance b JOIN account a ON a.id = b.account_id
             WHERE b.legal_entity_id = ?1 AND b.unit_id = ?2 AND b.period BETWEEN ?3 AND ?4
               AND a.account_type IN ('revenue', 'expense')
             GROUP BY b.account_id",
        )?
        .query_map(params![company, unit, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<_, _>>()?;
    for (a, c) in actual {
        out.entry(a).or_default().1 = c;
    }
    Ok((has_budget, out))
}

/// One unit's month against its approved budget, for Compare (#315): the
/// budgeted sales and the health the owner's margin-gap rules give. None
/// without an approved budget for that month.
pub(crate) fn unit_plan(
    conn: &Connection,
    company: i64,
    unit: i64,
    period: u32,
) -> CoreResult<Option<(i64, Option<Health>)>> {
    let (has_budget, figures) = unit_figures(conn, company, unit, period, period)?;
    if !has_budget {
        return Ok(None);
    }
    let s = settings(conn)?;
    let revenue: std::collections::BTreeSet<i64> = conn
        .prepare_cached(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'revenue'",
        )?
        .query_map([company], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    let (mut b_in, mut b_out, mut a_in, mut a_out) = (0i64, 0i64, 0i64, 0i64);
    for (acct, (b, a)) in &figures {
        if revenue.contains(acct) {
            b_in += b;
            a_in += a;
        } else {
            b_out += b;
            a_out += a;
        }
    }
    let health = match (margin_bp(b_in - b_out, b_in), margin_bp(a_in - a_out, a_in)) {
        (Some(plan), Some(actual)) => {
            let g = actual - plan;
            Some(if g <= -(i64::from(s.red_pts) * 100) {
                Health::Red
            } else if g <= -(i64::from(s.amber_pts) * 100) {
                Health::Amber
            } else {
                Health::Green
            })
        }
        _ => None,
    };
    Ok(Some((b_in, health)))
}

fn margin_bp(profit: i64, revenue: i64) -> Option<i64> {
    (revenue > 0).then(|| (i128::from(profit) * 10_000 / i128::from(revenue)) as i64)
}

/// Budget versus actual for a company, or one of its units, from `from` to `to`
/// (YYYYMM). The location table lists every unit the caller may read.
pub fn compare(
    conn: &Connection,
    ctx: &Ctx,
    company: i64,
    unit: Option<i64>,
    from: u32,
    to: u32,
) -> CoreResult<Comparison> {
    check_period(from)?;
    check_period(to)?;
    if from > to {
        return Err(CoreError::Invalid("the range starts after it ends".into()));
    }
    let units: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT id, name FROM node WHERE legal_entity_id = ?1 AND status = 'active'
               AND kind IN ('holding_office', 'head_office', 'location') ORDER BY kind, name",
        )?
        .query_map([company], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let units: Vec<(i64, String)> = units
        .into_iter()
        .filter(|(u, _)| crate::budgets::authorize_read(conn, ctx, *u).is_ok())
        .collect();
    if let Some(u) = unit {
        if !units.iter().any(|(id, _)| *id == u) {
            return Err(CoreError::Denied(
                "you can't see this place's budget".into(),
            ));
        }
    }
    if units.is_empty() {
        return Err(CoreError::Denied(
            "you can't see this company's budgets".into(),
        ));
    }
    let s = settings(conn)?;
    let accounts: BTreeMap<i64, (String, String, bool)> = conn
        .prepare_cached(
            "SELECT id, code, name, account_type = 'revenue' FROM account
             WHERE legal_entity_id = ?1 AND account_type IN ('revenue', 'expense')",
        )?
        .query_map([company], |r| {
            Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
        })?
        .collect::<Result<_, _>>()?;
    let mut categories: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    let mut rows = Vec::new();
    for (id, name) in &units {
        let (has_budget, figures) = unit_figures(conn, company, *id, from, to)?;
        let (mut b_in, mut b_out, mut a_in, mut a_out) = (0i64, 0i64, 0i64, 0i64);
        for (acct, (b, a)) in &figures {
            let Some((_, _, revenue)) = accounts.get(acct) else {
                continue;
            };
            if *revenue {
                b_in += b;
                a_in += a;
            } else {
                b_out += b;
                a_out += a;
            }
            if unit.is_none_or(|u| u == *id) {
                let e = categories.entry(*acct).or_default();
                e.0 += b;
                e.1 += a;
            }
        }
        let gap = match (margin_bp(b_in - b_out, b_in), margin_bp(a_in - a_out, a_in)) {
            (Some(plan), Some(actual)) if has_budget => Some(actual - plan),
            _ => None,
        };
        let health = gap.map(|g| {
            if g <= -(i64::from(s.red_pts) * 100) {
                Health::Red
            } else if g <= -(i64::from(s.amber_pts) * 100) {
                Health::Amber
            } else {
                Health::Green
            }
        });
        rows.push(UnitRow {
            unit_id: *id,
            name: name.clone(),
            has_budget,
            budget_profit_cents: b_in - b_out,
            actual_profit_cents: a_in - a_out,
            margin_gap_bp: gap,
            health,
        });
    }
    let mut cats: Vec<CategoryRow> = categories
        .into_iter()
        .filter(|(_, (b, a))| *b != 0 || *a != 0)
        .filter_map(|(acct, (b, a))| {
            accounts
                .get(&acct)
                .map(|(code, name, revenue)| CategoryRow {
                    account_id: acct,
                    code: code.clone(),
                    name: name.clone(),
                    revenue: *revenue,
                    budget_cents: b,
                    actual_cents: a,
                    over: !*revenue && is_over(a, b, s.over_pct),
                })
        })
        .collect();
    cats.sort_by(|x, y| y.revenue.cmp(&x.revenue).then_with(|| x.code.cmp(&y.code)));
    let mut alerts = Vec::new();
    for (id, _) in &units {
        if unit.is_some_and(|u| u != *id) {
            continue;
        }
        alerts.extend(over_rows(conn, Some(*id), from, to)?);
    }
    Ok(Comparison {
        settings: s,
        categories: cats,
        units: rows,
        alerts,
    })
}

fn over_rows(conn: &Connection, unit: Option<i64>, from: u32, to: u32) -> CoreResult<Vec<OverRow>> {
    let rows = conn
        .prepare_cached(
            "SELECT x.unit_id, n.name, x.account_id, a.name, x.period, x.actual_cents,
                    x.budget_cents, x.note, x.note_by
             FROM budget_alert x JOIN node n ON n.id = x.unit_id
             JOIN account a ON a.id = x.account_id
             WHERE (?1 IS NULL OR x.unit_id = ?1) AND x.period BETWEEN ?2 AND ?3
             ORDER BY x.period DESC, n.name, a.code",
        )?
        .query_map(params![unit, from, to], |r| {
            Ok(OverRow {
                unit_id: r.get(0)?,
                unit_name: r.get(1)?,
                account_id: r.get(2)?,
                account_name: r.get(3)?,
                period: r.get(4)?,
                actual_cents: r.get(5)?,
                budget_cents: r.get(6)?,
                note: r.get(7)?,
                note_by: r.get(8)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// Over-budget rows for this month that the caller may read: Home and the digest.
pub fn current_overs(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<OverRow>> {
    let tz = crate::home::org_time_zone(conn)?;
    let today = localtime::local_date(ctx.now_ns, &tz);
    let period = period_of(&today);
    Ok(over_rows(conn, None, period, period)?
        .into_iter()
        .filter(|r| crate::budgets::authorize_read(conn, ctx, r.unit_id).is_ok())
        .collect())
}

fn period_of(date: &str) -> u32 {
    let y: u32 = date.get(0..4).and_then(|s| s.parse().ok()).unwrap_or(0);
    let m: u32 = date.get(5..7).and_then(|s| s.parse().ok()).unwrap_or(0);
    y * 100 + m
}

/// The location manager (or anyone who drafts its budget) explains an overrun.
pub fn add_note(
    conn: &Connection,
    ctx: &Ctx,
    unit: i64,
    account: i64,
    period: u32,
    note: &str,
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::BUDGET_DRAFT, unit)?;
    let note = note.trim();
    if note.is_empty() || note.chars().count() > MAX_NOTE {
        return Err(CoreError::Invalid(format!(
            "write a note of up to {MAX_NOTE} characters"
        )));
    }
    let n = conn.execute(
        "UPDATE budget_alert SET note = ?4, note_by = ?5, note_at_ns = ?6
         WHERE unit_id = ?1 AND account_id = ?2 AND period = ?3",
        params![unit, account, period, note, ctx.actor, ctx.now_ns as i64],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound("over-budget alert".into()));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("budget.alert_note")
            .node(unit)
            .record(&format!("budget_alert:{unit}:{account}:{period}")),
    )?;
    Ok(())
}

/// The daily check: for this month in each company, records every expense
/// category over its budget by the threshold, once, and gives the location's
/// managers one task each. Returns how many it recorded.
pub fn check(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let ctx = Ctx::system(now_ns);
    let s = settings(conn)?;
    let mut recorded = 0;
    for (company, _, tz) in crate::home::companies(conn)? {
        let period = period_of(&localtime::local_date(now_ns, &tz));
        let lines: Vec<(i64, String, i64, String, i64)> = conn
            .prepare_cached(
                "SELECT b.unit_id, n.name, l.account_id, a.name, l.amount_cents
                 FROM budget_line l JOIN budget b ON b.id = l.budget_id
                 JOIN node n ON n.id = b.unit_id JOIN account a ON a.id = l.account_id
                 WHERE n.legal_entity_id = ?1 AND n.status = 'active' AND b.status = 'approved'
                   AND l.period = ?2 AND a.account_type = 'expense'
                   AND NOT EXISTS (SELECT 1 FROM budget_alert x WHERE x.unit_id = b.unit_id
                                     AND x.account_id = l.account_id AND x.period = l.period)",
            )?
            .query_map(params![company, period], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<Result<_, _>>()?;
        for (unit, unit_name, account, account_name, budget) in lines {
            let actual: i64 = conn.query_row(
                "SELECT COALESCE(SUM(debit_cents - credit_cents), 0) FROM balance
                 WHERE legal_entity_id = ?1 AND unit_id = ?2 AND account_id = ?3 AND period = ?4",
                params![company, unit, account, period],
                |r| r.get(0),
            )?;
            if !is_over(actual, budget, s.over_pct) {
                continue;
            }
            conn.execute(
                "INSERT INTO budget_alert (unit_id, account_id, period, actual_cents, budget_cents, at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![unit, account, period, actual, budget, now_ns as i64],
            )?;
            recorded += 1;
            let row = OverRow {
                unit_id: unit,
                unit_name,
                account_id: account,
                account_name,
                period,
                actual_cents: actual,
                budget_cents: budget,
                note: String::new(),
                note_by: None,
            };
            let title = format!("{}: add a note in Plans, Budget vs actual", row.sentence());
            let managers: Vec<String> = conn
                .prepare_cached(
                    "SELECT DISTINCT principal FROM access_grant
                     WHERE node_id = ?1 AND role = 'location_manager' AND revoked_at_ns IS NULL
                       AND valid_from_ns <= ?2 AND (valid_to_ns IS NULL OR valid_to_ns > ?2)",
                )?
                .query_map(params![unit, now_ns as i64], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for who in managers {
                conn.execute(
                    "INSERT INTO task (assignee, kind, title, due_date, record, node_id, created_by, created_at_ns)
                     VALUES (?1, 'reminder', ?2, NULL, ?3, ?4, 'system', ?5)",
                    params![
                        who,
                        &title,
                        format!("budget_alert:{unit}:{account}:{period}"),
                        unit,
                        now_ns as i64
                    ],
                )?;
            }
            audit::record(
                conn,
                &ctx,
                &audit::Event::ok("budget.over")
                    .node(unit)
                    .record(&format!("budget_alert:{unit}:{account}:{period}")),
            )?;
        }
    }
    Ok(recorded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budgets::{self, Cell};
    use crate::fixture::{ctx, sample, MANAGER, OWNER, STAFF};

    fn account(c: &Connection, company: i64, kind: &str) -> i64 {
        c.query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = ?2
             ORDER BY code LIMIT 1",
            params![company, kind],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn actual(
        c: &Connection,
        company: i64,
        unit: i64,
        account: i64,
        period: u32,
        debit: i64,
        credit: i64,
    ) {
        c.execute(
            "INSERT INTO balance (legal_entity_id, unit_id, account_id, period, debit_cents, credit_cents)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![company, unit, account, period, debit, credit],
        )
        .unwrap();
    }

    /// Location 1 budget for the current year: $10,000 sales and $3,000
    /// supplies a month, approved.
    fn approved(c: &Connection, s: &crate::fixture::Sample, year: u32) -> (i64, i64) {
        let sales = account(c, s.company_a, "revenue");
        let supplies = account(c, s.company_a, "expense");
        let id = budgets::start(c, &ctx(MANAGER), s.location_1, year).unwrap();
        let cells: Vec<Cell> = budgets::periods(year, 1)
            .into_iter()
            .flat_map(|p| {
                [
                    Cell {
                        account_id: sales,
                        period: p,
                        amount_cents: 1_000_000,
                    },
                    Cell {
                        account_id: supplies,
                        period: p,
                        amount_cents: 300_000,
                    },
                ]
            })
            .collect();
        budgets::save(c, &ctx(MANAGER), id, &cells).unwrap();
        budgets::submit(c, &ctx(MANAGER), id).unwrap();
        budgets::decide(c, &ctx(OWNER), id, true, "").unwrap();
        (sales, supplies)
    }

    #[test]
    fn over_rule() {
        assert!(!is_over(330_000, 300_000, 10));
        assert!(is_over(330_001, 300_000, 10));
        assert!(!is_over(5, 0, 10));
        assert_eq!(pct_over(354_000, 300_000), 18);
    }

    #[test]
    fn compares_by_category_and_location() {
        let s = sample();
        let c = &s.conn;
        let (sales, supplies) = approved(c, &s, 2027);
        actual(c, s.company_a, s.location_1, sales, 202711, 0, 900_000);
        actual(c, s.company_a, s.location_1, supplies, 202711, 354_000, 0);
        let cmp = compare(c, &ctx(OWNER), s.company_a, None, 202711, 202711).unwrap();
        let sup = cmp
            .categories
            .iter()
            .find(|r| r.account_id == supplies)
            .unwrap();
        assert_eq!(
            (sup.budget_cents, sup.actual_cents, sup.over),
            (300_000, 354_000, true)
        );
        assert!(
            !cmp.categories
                .iter()
                .find(|r| r.account_id == sales)
                .unwrap()
                .over
        );
        let l1 = cmp
            .units
            .iter()
            .find(|u| u.unit_id == s.location_1)
            .unwrap();
        // Plan 70% margin, actual 60.66%: 9.34 points under, amber.
        assert_eq!(l1.margin_gap_bp, Some(-934));
        assert_eq!(l1.health, Some(Health::Amber));
        let l2 = cmp
            .units
            .iter()
            .find(|u| u.unit_id == s.location_2)
            .unwrap();
        assert!(!l2.has_budget && l2.health.is_none());
        // The owner tightens red to 9 points: now red.
        set_settings(
            c,
            &ctx(OWNER),
            Settings {
                over_pct: 15,
                amber_pts: 5,
                red_pts: 9,
            },
        )
        .unwrap();
        let cmp = compare(c, &ctx(OWNER), s.company_a, None, 202711, 202711).unwrap();
        assert_eq!(
            cmp.units
                .iter()
                .find(|u| u.unit_id == s.location_1)
                .unwrap()
                .health,
            Some(Health::Red)
        );
        assert!(
            cmp.categories
                .iter()
                .find(|r| r.account_id == supplies)
                .unwrap()
                .over
        );
        assert!(set_settings(c, &ctx(MANAGER), cmp.settings).is_err());
        assert!(set_settings(
            c,
            &ctx(OWNER),
            Settings {
                over_pct: 10,
                amber_pts: 8,
                red_pts: 8
            }
        )
        .is_err());
        // The manager sees only their location; staff see nothing.
        let mine = compare(c, &ctx(MANAGER), s.company_a, None, 202711, 202711).unwrap();
        assert_eq!(mine.units.len(), 1);
        assert!(compare(
            c,
            &ctx(MANAGER),
            s.company_a,
            Some(s.location_2),
            202711,
            202711
        )
        .is_err());
        assert!(compare(c, &ctx(STAFF), s.company_a, None, 202711, 202711).is_err());
    }

    #[test]
    fn alerts_once_a_month_with_a_task_and_a_note() {
        let s = sample();
        let c = &s.conn;
        // 2027-11-11 in the organization's time zone.
        let now: u64 = 1_826_000_000 * 1_000_000_000;
        let at = |who: &str| Ctx {
            actor: who.into(),
            now_ns: now,
        };
        let period = period_of(&localtime::local_date(
            now,
            &crate::home::org_time_zone(c).unwrap(),
        ));
        assert_eq!(period, 202711);
        let (_, supplies) = approved(c, &s, 2027);
        actual(c, s.company_a, s.location_1, supplies, period, 354_000, 0);
        assert_eq!(check(c, now).unwrap(), 1);
        assert_eq!(check(c, now + 86_400_000_000_000).unwrap(), 0);
        let tasks: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task WHERE assignee = ?1 AND title LIKE '%18% over budget%'",
                [MANAGER],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tasks, 1);
        let overs = current_overs(c, &at(OWNER)).unwrap();
        assert_eq!(overs.len(), 1);
        assert!(
            overs[0]
                .sentence()
                .starts_with("Location 1 is 18% over budget"),
            "{}",
            overs[0].sentence()
        );
        assert!(current_overs(c, &at(STAFF)).unwrap().is_empty());
        add_note(
            c,
            &ctx(MANAGER),
            s.location_1,
            supplies,
            period,
            "Restocked for the holidays",
        )
        .unwrap();
        assert!(add_note(c, &ctx(STAFF), s.location_1, supplies, period, "x").is_err());
        assert_eq!(
            current_overs(c, &at(OWNER)).unwrap()[0].note,
            "Restocked for the holidays"
        );
    }
}
