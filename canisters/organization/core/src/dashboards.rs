//! Dashboards and the Release 1 widget library (#101; design doc "Dashboards
//! and charts", mockup board 8).
//!
//! An admin builds a dashboard from widgets and assigns it to roles; four
//! templates (Owner, Location manager, Accountant, HR) come ready-made. Every
//! widget reads only the places the viewer's grants reach, so an Owner
//! dashboard shown to a location manager narrows to their location. Filters
//! (period, company, location, client) narrow it further; a widget can lock its
//! own period. Each widget leads with one sentence (its finding) and returns
//! rows the screen draws as a chart and a table, and exports as CSV or PNG.
//!
//! Widgets read running balances, the daily metrics table and small indexed
//! queries, never journals (review S4).

use crate::access::{self, cap, Cap, Grant, Role};
use crate::home::{self, allowed, cash_of, companies, org_time_zone, previous_period};
use crate::{audit, localtime, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Widgets one dashboard can hold.
pub const MAX_WIDGETS: usize = 24;
/// Rows a chart shows before the rest are grouped into "Other".
pub const MAX_ROWS: usize = 12;
const MAX_NAME: usize = 80;
const MAX_DASHBOARDS: i64 = 100;

// ---------------------------------------------------------------- library

/// What a widget's numbers measure, so the screen formats them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Money,
    Count,
    Minutes,
    Days,
    /// Basis points (1% = 100).
    Percent,
}

/// One entry in the Release 1 widget library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetInfo {
    pub key: &'static str,
    pub title: &'static str,
    pub chart: &'static str,
    pub measure: Measure,
    /// Names of the values in each row.
    pub series: &'static [&'static str],
}

pub const LIBRARY: &[WidgetInfo] = &[
    WidgetInfo {
        key: "cash_today",
        title: "Cash today",
        chart: "number",
        measure: Measure::Money,
        series: &["Cash"],
    },
    WidgetInfo {
        key: "cash_outlook",
        title: "Cash outlook",
        chart: "line",
        measure: Measure::Money,
        series: &["Expected cash", "Coming in", "Going out"],
    },
    WidgetInfo {
        key: "revenue_expenses",
        title: "Revenue and expenses",
        chart: "bars",
        measure: Measure::Money,
        series: &["Revenue", "Expenses"],
    },
    WidgetInfo {
        key: "profit_by_location",
        title: "Profit by location",
        chart: "hbars",
        measure: Measure::Percent,
        series: &["Margin", "Last period"],
    },
    WidgetInfo {
        key: "location_health",
        title: "Location health",
        chart: "tiles",
        measure: Measure::Percent,
        series: &["Margin", "Target"],
    },
    WidgetInfo {
        key: "spend_by_category",
        title: "Spend by category",
        chart: "hbars",
        measure: Measure::Money,
        series: &["This period", "Last period"],
    },
    WidgetInfo {
        key: "top_vendors",
        title: "Top vendors",
        chart: "hbars",
        measure: Measure::Money,
        series: &["Spend"],
    },
    WidgetInfo {
        key: "days_to_get_paid",
        title: "Days to get paid",
        chart: "hbars",
        measure: Measure::Days,
        series: &["Average days"],
    },
    WidgetInfo {
        key: "overdue_invoices",
        title: "Overdue invoices",
        chart: "stacked",
        measure: Measure::Money,
        series: &["0 to 30 days", "31 to 60 days", "Over 60 days"],
    },
    WidgetInfo {
        key: "new_vs_returning",
        title: "New vs returning customers",
        chart: "stacked",
        measure: Measure::Count,
        series: &["Returning", "New"],
    },
    WidgetInfo {
        key: "approvals_waiting",
        title: "Approvals waiting",
        chart: "list",
        measure: Measure::Count,
        series: &["Waiting", "Oldest, business days"],
    },
    WidgetInfo {
        key: "hours_this_week",
        title: "Hours this week",
        chart: "bars",
        measure: Measure::Minutes,
        series: &["Hours", "Overtime"],
    },
    WidgetInfo {
        key: "who_worked_today",
        title: "Who worked today",
        chart: "list",
        measure: Measure::Minutes,
        series: &["Worked today"],
    },
    WidgetInfo {
        key: "team_hours_week",
        title: "Team hours this week",
        chart: "list",
        measure: Measure::Minutes,
        series: &["Worked", "Scheduled"],
    },
    WidgetInfo {
        key: "unusual_activity",
        title: "Unusual activity",
        chart: "list",
        measure: Measure::Money,
        series: &["Amount"],
    },
    WidgetInfo {
        key: "headcount",
        title: "Headcount",
        chart: "line",
        measure: Measure::Count,
        series: &["Staff", "Joined", "Left"],
    },
];

pub fn info(key: &str) -> Option<&'static WidgetInfo> {
    LIBRARY.iter().find(|w| w.key == key)
}

/// A widget's own period, overriding the dashboard filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodLock {
    ThisMonth,
    LastMonth,
}

impl PeriodLock {
    fn key(self) -> &'static str {
        match self {
            PeriodLock::ThisMonth => "this_month",
            PeriodLock::LastMonth => "last_month",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        match k {
            "this_month" => Some(PeriodLock::ThisMonth),
            "last_month" => Some(PeriodLock::LastMonth),
            _ => None,
        }
    }
}

/// One widget placed on a dashboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub widget: String,
    /// Two columns wide on a computer.
    pub wide: bool,
    pub period_lock: Option<PeriodLock>,
}

fn slot(widget: &str, wide: bool) -> Slot {
    Slot {
        widget: widget.into(),
        wide,
        period_lock: None,
    }
}

/// A dashboard: saved by an admin, or a ready-made template (id 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dashboard {
    pub id: i64,
    /// Template it was made from, or that it is.
    pub template: Option<String>,
    pub name: String,
    pub roles: Vec<Role>,
    pub allow_personal: bool,
    pub widgets: Vec<Slot>,
}

pub const TEMPLATES: &[&str] = &["owner", "location_manager", "accountant", "hr"];

pub fn template(key: &str) -> Option<Dashboard> {
    let (name, roles, widgets) = match key {
        "owner" => (
            "Owner",
            vec![Role::Owner],
            vec![
                slot("cash_today", false),
                slot("location_health", false),
                slot("cash_outlook", true),
                slot("revenue_expenses", true),
                slot("profit_by_location", false),
                slot("overdue_invoices", false),
                slot("approvals_waiting", false),
                slot("unusual_activity", false),
            ],
        ),
        "location_manager" => (
            "Location manager",
            vec![Role::LocationManager],
            vec![
                slot("location_health", false),
                slot("approvals_waiting", false),
                slot("hours_this_week", true),
                slot("revenue_expenses", true),
                slot("spend_by_category", false),
                slot("new_vs_returning", false),
            ],
        ),
        "accountant" => (
            "Accountant",
            vec![Role::Accountant, Role::FinanceController],
            vec![
                slot("cash_today", false),
                slot("approvals_waiting", false),
                slot("cash_outlook", true),
                slot("overdue_invoices", false),
                slot("days_to_get_paid", false),
                slot("top_vendors", false),
                slot("spend_by_category", false),
                slot("unusual_activity", true),
            ],
        ),
        "hr" => (
            "HR",
            vec![Role::HrManager],
            vec![
                slot("headcount", true),
                slot("hours_this_week", true),
                slot("approvals_waiting", false),
            ],
        ),
        _ => return None,
    };
    Some(Dashboard {
        id: 0,
        template: Some(key.into()),
        name: name.into(),
        roles,
        allow_personal: true,
        widgets,
    })
}

// ---------------------------------------------------------------- results

/// Filters on every dashboard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// YYYYMM; defaults to this month in the organization's time zone.
    pub period: Option<u32>,
    pub company_id: Option<i64>,
    pub location_id: Option<i64>,
    pub client_id: Option<i64>,
}

/// One row of a widget: a label, the place or client behind it for drill-down
/// and cross-filtering, and one value per series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub node_id: Option<i64>,
    pub client_id: Option<i64>,
    pub values: Vec<i64>,
    /// Status color for tiles and lists: 0 none, 1 green, 2 amber, 3 red.
    pub status: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetData {
    pub widget: String,
    pub title: String,
    pub chart: String,
    pub measure: Measure,
    pub series: Vec<String>,
    /// The one sentence on top.
    pub finding: String,
    /// The period the numbers are for (YYYYMM).
    pub period: u32,
    pub wide: bool,
    pub rows: Vec<Row>,
}

/// A dashboard ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub dashboard: Dashboard,
    /// Widgets the viewer hid or added on their own copy.
    pub hidden: Vec<String>,
    pub added: Vec<String>,
    pub widgets: Vec<WidgetData>,
}

// ---------------------------------------------------------------- scope

/// A place the viewer can see, after filters.
#[derive(Clone, Debug)]
struct Unit {
    id: i64,
    company: i64,
    name: String,
}

struct Scope {
    grants: Vec<Grant>,
    units: Vec<Unit>,
    tz: String,
    today: String,
    this_period: u32,
}

impl Scope {
    /// Units where the viewer holds `c` (at the unit or above it).
    fn units_with(&self, conn: &Connection, c: Cap) -> CoreResult<Vec<Unit>> {
        let mut out = Vec::new();
        for u in &self.units {
            if allowed(conn, &self.grants, c, u.id)? {
                out.push(u.clone());
            }
        }
        Ok(out)
    }

    /// Companies where the viewer holds `c` at the company itself, after the
    /// company filter; a location filter leaves only that location's company.
    fn companies_with(
        &self,
        conn: &Connection,
        c: Cap,
        f: &Filter,
    ) -> CoreResult<Vec<(i64, String)>> {
        let mut out = Vec::new();
        for (id, name, _) in companies(conn)? {
            if f.company_id.is_some_and(|x| x != id) {
                continue;
            }
            if f.location_id.is_some() && !self.units.iter().any(|u| u.company == id) {
                continue;
            }
            if allowed(conn, &self.grants, c, id)? {
                out.push((id, name));
            }
        }
        Ok(out)
    }
}

fn scope(conn: &Connection, ctx: &Ctx, f: &Filter) -> CoreResult<Scope> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if grants.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    let tz = org_time_zone(conn)?;
    let today = localtime::local_date(ctx.now_ns, &tz);
    let this_period = home::period_of(&today);
    let mut stmt = conn.prepare_cached(
        "SELECT n.id, n.legal_entity_id, n.name FROM node n
         JOIN node c ON c.id = n.legal_entity_id
         WHERE n.kind IN ('holding_office', 'head_office', 'location') AND n.status = 'active'
           AND c.status = 'active'
         ORDER BY n.legal_entity_id, n.name",
    )?;
    let all = stmt
        .query_map([], |r| {
            Ok(Unit {
                id: r.get(0)?,
                company: r.get(1)?,
                name: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let units = all
        .into_iter()
        .filter(|u| {
            f.company_id.is_none_or(|c| c == u.company) && f.location_id.is_none_or(|l| l == u.id)
        })
        .collect();
    Ok(Scope {
        grants,
        units,
        tz,
        today,
        this_period,
    })
}

/// Units whose numbers the viewer may read: reports or ledger access.
fn readable(conn: &Connection, s: &Scope) -> CoreResult<Vec<Unit>> {
    let mut out = Vec::new();
    for u in &s.units {
        if allowed(conn, &s.grants, cap::REPORTS_READ, u.id)?
            || allowed(conn, &s.grants, cap::LEDGER_READ, u.id)?
        {
            out.push(u.clone());
        }
    }
    Ok(out)
}

fn in_list(ids: impl IntoIterator<Item = i64>) -> String {
    let v: Vec<String> = ids.into_iter().map(|i| i.to_string()).collect();
    if v.is_empty() {
        "NULL".into()
    } else {
        v.join(",")
    }
}

fn money(c: i64) -> String {
    crate::invoices::money(c)
}

fn pct(bp: i64) -> String {
    let sign = if bp < 0 { "-" } else { "" };
    let a = bp.abs();
    format!("{sign}{}.{}%", a / 100, (a % 100) / 10)
}

fn period_label(p: u32) -> String {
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
    format!("{} {}", M[((p % 100).clamp(1, 12) - 1) as usize], p / 100)
}

fn short_period(p: u32) -> String {
    const M: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {}", M[((p % 100).clamp(1, 12) - 1) as usize], p / 100)
}

fn first_day(p: u32) -> String {
    format!("{:04}-{:02}-01", p / 100, p % 100)
}

fn last_day(p: u32) -> String {
    let next = if p % 100 == 12 {
        (p / 100 + 1) * 100 + 1
    } else {
        p + 1
    };
    localtime::add_days(&first_day(next), -1).unwrap_or_else(|| first_day(p))
}

fn row(label: impl Into<String>, values: Vec<i64>) -> Row {
    Row {
        label: label.into(),
        node_id: None,
        client_id: None,
        values,
        status: 0,
    }
}

/// Keeps the top rows and folds the rest into "Other" (summing values).
fn fold_other(mut rows: Vec<Row>) -> Vec<Row> {
    if rows.len() <= MAX_ROWS {
        return rows;
    }
    let rest = rows.split_off(MAX_ROWS - 1);
    let n = rest.first().map_or(0, |r| r.values.len());
    let mut sum = vec![0; n];
    for r in &rest {
        for (i, v) in r.values.iter().enumerate() {
            sum[i] += v;
        }
    }
    rows.push(row(format!("Other ({})", rest.len()), sum));
    rows
}

/// Revenue and expenses over `units` for a period, by unit.
fn unit_month(
    conn: &Connection,
    units: &[Unit],
    period: u32,
) -> CoreResult<HashMap<i64, (i64, i64)>> {
    let sql = format!(
        "SELECT b.unit_id,
             coalesce(sum(CASE WHEN a.account_type = 'revenue' THEN b.credit_cents - b.debit_cents END), 0),
             coalesce(sum(CASE WHEN a.account_type = 'expense' THEN b.debit_cents - b.credit_cents END), 0)
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE b.period = ?1 AND b.unit_id IN ({}) GROUP BY b.unit_id",
        in_list(units.iter().map(|u| u.id))
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([period], |r| {
        Ok((r.get::<_, i64>(0)?, (r.get(1)?, r.get(2)?)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

// ---------------------------------------------------------------- widgets

/// Computes one widget for the viewer.
pub fn widget(
    conn: &Connection,
    ctx: &Ctx,
    slot: &Slot,
    filter: &Filter,
) -> CoreResult<WidgetData> {
    let w = info(&slot.widget)
        .ok_or_else(|| CoreError::Invalid(format!("unknown widget {}", slot.widget)))?;
    let s = scope(conn, ctx, filter)?;
    let period = match slot.period_lock {
        Some(PeriodLock::ThisMonth) => s.this_period,
        Some(PeriodLock::LastMonth) => previous_period(s.this_period),
        None => filter
            .period
            .filter(|p| p % 100 >= 1 && p % 100 <= 12)
            .unwrap_or(s.this_period),
    };
    let (finding, rows) = match w.key {
        "cash_today" => cash_today(conn, ctx, &s, filter)?,
        "cash_outlook" => cash_outlook(conn, &s, filter)?,
        "revenue_expenses" => revenue_expenses(conn, &s, period)?,
        "profit_by_location" => profit_by_location(conn, &s, period)?,
        "location_health" => location_health(conn, ctx, &s)?,
        "spend_by_category" => spend_by_category(conn, &s, period)?,
        "top_vendors" => top_vendors(conn, &s, period)?,
        "days_to_get_paid" => days_to_get_paid(conn, &s, filter)?,
        "overdue_invoices" => overdue_invoices(conn, &s, filter)?,
        "new_vs_returning" => new_vs_returning(conn, &s, period)?,
        "approvals_waiting" => approvals_waiting(conn, ctx, &s)?,
        "hours_this_week" => hours_this_week(conn, ctx, &s)?,
        "who_worked_today" => who_worked_today(conn, ctx, &s, filter)?,
        "team_hours_week" => team_hours_week(conn, ctx, &s, filter)?,
        "unusual_activity" => unusual_activity(conn, ctx, &s, period)?,
        "headcount" => headcount(conn, &s, period)?,
        _ => unreachable!("every library widget is handled"),
    };
    Ok(WidgetData {
        widget: w.key.into(),
        title: w.title.into(),
        chart: w.chart.into(),
        measure: w.measure,
        series: w.series.iter().map(|x| x.to_string()).collect(),
        finding,
        period,
        wide: slot.wide,
        rows,
    })
}

const NOTHING: &str = "Nothing here you have access to.";

fn cash_today(
    conn: &Connection,
    ctx: &Ctx,
    s: &Scope,
    f: &Filter,
) -> CoreResult<(String, Vec<Row>)> {
    let cos = s.companies_with(conn, cap::LEDGER_READ, f)?;
    if cos.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let mut total = 0;
    for (id, _) in &cos {
        total += cash_of(conn, *id)?;
    }
    // A 90-day line: one point a week from the daily metrics, then today.
    let mut rows = Vec::new();
    for back in (1..=13).rev() {
        let day = localtime::add_days(&s.today, -7 * back).unwrap_or_default();
        let sql = format!(
            "SELECT coalesce(sum(m.cash_cents), 0), count(*) FROM daily_metric m
             WHERE m.legal_entity_id IN ({}) AND m.day = (
                 SELECT max(day) FROM daily_metric x WHERE x.legal_entity_id = m.legal_entity_id AND x.day <= ?1)",
            in_list(cos.iter().map(|c| c.0))
        );
        let (cash, n): (i64, i64) = conn.query_row(&sql, [&day], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if n > 0 {
            rows.push(row(day, vec![cash]));
        }
    }
    let first = rows.first().map(|r| r.values[0]);
    rows.push(row(s.today.clone(), vec![total]));
    let _ = ctx;
    let finding = match first {
        Some(then) if then != 0 => {
            let ch = (total - then) * 10_000 / then.abs();
            format!(
                "Cash is {}, {} {} since {}.",
                money(total),
                if ch >= 0 { "up" } else { "down" },
                pct(ch.abs()),
                rows[0].label
            )
        }
        _ => format!(
            "Cash is {} across {} {}.",
            money(total),
            cos.len(),
            if cos.len() == 1 {
                "company"
            } else {
                "companies"
            }
        ),
    };
    Ok((finding, rows))
}

fn week_of(start: i64, day: Option<i64>) -> usize {
    match day {
        Some(d) if d > start => (((d - start) / 7) as usize).min(12),
        _ => 0,
    }
}

fn cash_outlook(conn: &Connection, s: &Scope, f: &Filter) -> CoreResult<(String, Vec<Row>)> {
    let cos = s.companies_with(conn, cap::LEDGER_READ, f)?;
    if cos.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let start = localtime::day_number(&s.week_start()).unwrap_or(0);
    let ids = in_list(cos.iter().map(|c| c.0));
    let mut cash = 0;
    for (id, _) in &cos {
        cash += cash_of(conn, *id)?;
    }
    let mut inflow = [0i64; 13];
    let mut outflow = [0i64; 13];
    let mut stmt = conn.prepare(&format!(
        "SELECT due_date, total_cents - paid_cents - credited_cents FROM invoice
         WHERE legal_entity_id IN ({ids}) AND status = 'sent' AND total_cents - paid_cents - credited_cents > 0
           AND (?1 IS NULL OR client_id = ?1)"
    ))?;
    for r in stmt.query_map([f.client_id], |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (due, amt) = r?;
        inflow[week_of(start, due.as_deref().and_then(localtime::day_number))] += amt;
    }
    let mut stmt = conn.prepare(&format!(
        "SELECT due_date, CASE kind WHEN 'credit' THEN -(total_cents - paid_cents) ELSE total_cents - paid_cents END
         FROM bill WHERE legal_entity_id IN ({ids}) AND status IN ('submitted', 'posted') AND total_cents - paid_cents > 0"
    ))?;
    for r in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (due, amt) = r?;
        outflow[week_of(start, localtime::day_number(&due))] += amt;
    }
    // Loan payments, for viewers who see the whole organization's plans.
    let all_companies = f.company_id.is_none() && f.location_id.is_none();
    let root: Option<i64> = conn
        .query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(root) = root.filter(|_| all_companies) {
        if allowed(conn, &s.grants, cap::FINANCE_PLAN, root)? {
            let mut stmt = conn.prepare(
                "SELECT t.payment_cents, t.effective_on FROM loan l
                 JOIN loan_terms t ON t.loan_id = l.id
                 WHERE l.archived = 0 AND l.balance_cents > 0 AND t.payment_cents IS NOT NULL
                   AND t.effective_on = (SELECT max(effective_on) FROM loan_terms x
                                         WHERE x.loan_id = l.id AND x.effective_on <= ?1)",
            )?;
            for r in stmt.query_map([&s.today], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })? {
                let (pay, from) = r?;
                let dom = from
                    .get(8..10)
                    .and_then(|d| d.parse::<i64>().ok())
                    .unwrap_or(1)
                    .min(28);
                // A monthly payment on the same day of each month.
                for wk in 0..13i64 {
                    for d in 0..7 {
                        let day = localtime::civil_from_days(start + wk * 7 + d);
                        if i64::from(day.2) == dom {
                            outflow[wk as usize] += pay;
                        }
                    }
                }
            }
        }
    }
    let mut rows = Vec::new();
    let mut low = (cash, 0usize);
    for wk in 0..13 {
        cash += inflow[wk] - outflow[wk];
        if cash < low.0 {
            low = (cash, wk);
        }
        let label = localtime::add_days(&s.week_start(), 7 * wk as i64).unwrap_or_default();
        rows.push(row(
            format!("Week of {label}"),
            vec![cash, inflow[wk], outflow[wk]],
        ));
    }
    let finding = if low.0 < 0 {
        format!(
            "Cash could run short in the {} ({}).",
            rows[low.1].label.to_lowercase(),
            money(low.0)
        )
    } else {
        format!(
            "Cash is expected to be {} in 13 weeks; the lowest point is {}.",
            money(cash),
            money(low.0)
        )
    };
    Ok((finding, rows))
}

impl Scope {
    fn week_start(&self) -> String {
        let d = localtime::day_number(&self.today).unwrap_or(0);
        localtime::add_days(&self.today, -localtime::weekday(d))
            .unwrap_or_else(|| self.today.clone())
    }
}

fn revenue_expenses(conn: &Connection, s: &Scope, period: u32) -> CoreResult<(String, Vec<Row>)> {
    let units = readable(conn, s)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let mut periods = vec![period];
    for _ in 0..11 {
        periods.push(previous_period(*periods.last().unwrap_or(&period)));
    }
    periods.reverse();
    let mut rows = Vec::new();
    for p in &periods {
        let m = unit_month(conn, &units, *p)?;
        let (r, e) = m.values().fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
        rows.push(row(short_period(*p), vec![r, e]));
    }
    let last = &rows[rows.len() - 1].values;
    let finding = if last[0] == 0 && last[1] == 0 {
        format!(
            "No revenue or expenses posted for {} yet.",
            period_label(period)
        )
    } else if last[0] >= last[1] {
        format!(
            "{} brought in {} more than it spent.",
            period_label(period),
            money(last[0] - last[1])
        )
    } else {
        format!(
            "{} spent {} more than it brought in.",
            period_label(period),
            money(last[1] - last[0])
        )
    };
    Ok((finding, rows))
}

fn margin(r: i64, e: i64) -> Option<i64> {
    (r > 0).then(|| (r - e) * 10_000 / r)
}

fn profit_by_location(conn: &Connection, s: &Scope, period: u32) -> CoreResult<(String, Vec<Row>)> {
    let units = readable(conn, s)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let now = unit_month(conn, &units, period)?;
    let before = unit_month(conn, &units, previous_period(period))?;
    let mut rows = Vec::new();
    let mut worst: Option<(String, i64)> = None;
    for u in &units {
        let (r, e) = now.get(&u.id).copied().unwrap_or((0, 0));
        let Some(m) = margin(r, e) else { continue };
        let (pr, pe) = before.get(&u.id).copied().unwrap_or((0, 0));
        let pm = margin(pr, pe).unwrap_or(0);
        if margin(pr, pe).is_some() && worst.as_ref().is_none_or(|w| m - pm < w.1) {
            worst = Some((u.name.clone(), m - pm));
        }
        rows.push(Row {
            node_id: Some(u.id),
            ..row(u.name.clone(), vec![m, pm])
        });
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.values[0]));
    let finding = match (&worst, rows.first()) {
        (Some((name, d)), _) if *d < 0 => format!(
            "{name} margin fell {} points in {}.",
            (-d) / 100,
            period_label(period)
        ),
        (_, Some(top)) => format!(
            "{} leads with a {} margin in {}.",
            top.label,
            pct(top.values[0]),
            period_label(period)
        ),
        _ => format!("No revenue posted for {} yet.", period_label(period)),
    };
    Ok((finding, fold_other(rows)))
}

fn location_health(conn: &Connection, ctx: &Ctx, s: &Scope) -> CoreResult<(String, Vec<Row>)> {
    let ids: BTreeSet<i64> = s.units.iter().map(|u| u.id).collect();
    let places = home::home(conn, ctx)?.places;
    let mut rows = Vec::new();
    let (mut red, mut amber) = (0, 0);
    for p in places.into_iter().filter(|p| ids.contains(&p.unit_id)) {
        let status = match p.health {
            home::Health::Green => 1,
            home::Health::Amber => {
                amber += 1;
                2
            }
            home::Health::Red => {
                red += 1;
                3
            }
        };
        let label = match &p.reason {
            Some(r) => format!("{}: {r}", p.name),
            None => p.name.clone(),
        };
        rows.push(Row {
            label,
            node_id: Some(p.unit_id),
            client_id: None,
            values: vec![p.margin_bp.unwrap_or(0), p.target_margin_bp.unwrap_or(0)],
            status,
        });
    }
    let finding = if rows.is_empty() {
        NOTHING.into()
    } else if red + amber == 0 {
        format!("All {} on track.", rows.len())
    } else {
        format!(
            "{} on track, {red} in trouble, {amber} to look at.",
            rows.len() - red - amber
        )
    };
    Ok((finding, rows))
}

fn spend_by_category(conn: &Connection, s: &Scope, period: u32) -> CoreResult<(String, Vec<Row>)> {
    let units = readable(conn, s)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let sql = format!(
        "SELECT a.name, sum(CASE WHEN b.period = ?1 THEN b.debit_cents - b.credit_cents ELSE 0 END),
                sum(CASE WHEN b.period = ?2 THEN b.debit_cents - b.credit_cents ELSE 0 END)
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE a.account_type = 'expense' AND b.period IN (?1, ?2) AND b.unit_id IN ({})
         GROUP BY a.name ORDER BY 2 DESC",
        in_list(units.iter().map(|u| u.id))
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt
        .query_map([period, previous_period(period)], |r| {
            Ok(row(r.get::<_, String>(0)?, vec![r.get(1)?, r.get(2)?]))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.retain(|r| r.values[0] != 0 || r.values[1] != 0);
    rows.truncate(10);
    let finding = match rows.first() {
        Some(top) => {
            let ch = if top.values[1] > 0 {
                format!(
                    ", {} vs last period",
                    signed_pct(top.values[0], top.values[1])
                )
            } else {
                String::new()
            };
            format!(
                "{} is the biggest cost at {}{ch}.",
                top.label,
                money(top.values[0])
            )
        }
        None => format!("No spending posted for {} yet.", period_label(period)),
    };
    Ok((finding, rows))
}

fn signed_pct(now: i64, before: i64) -> String {
    let ch = (now - before) * 10_000 / before.abs().max(1);
    format!("{} {}", if ch >= 0 { "up" } else { "down" }, pct(ch.abs()))
}

fn top_vendors(conn: &Connection, s: &Scope, period: u32) -> CoreResult<(String, Vec<Row>)> {
    let units = readable(conn, s)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let sql = format!(
        "SELECT v.name, sum(CASE b.kind WHEN 'credit' THEN -b.total_cents ELSE b.total_cents END)
         FROM bill b JOIN vendor v ON v.id = b.vendor_id
         WHERE b.status IN ('posted', 'paid') AND b.bill_date BETWEEN ?1 AND ?2 AND b.unit_id IN ({})
         GROUP BY v.id ORDER BY 2 DESC LIMIT 10",
        in_list(units.iter().map(|u| u.id))
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map([first_day(period), last_day(period)], |r| {
            Ok(row(r.get::<_, String>(0)?, vec![r.get(1)?]))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let total: i64 = rows.iter().map(|r| r.values[0]).sum();
    let finding = match rows.first() {
        Some(top) if total > 0 => format!(
            "{} took {} of vendor spend in {}.",
            top.label,
            pct(top.values[0] * 10_000 / total),
            period_label(period)
        ),
        _ => format!("No vendor bills for {} yet.", period_label(period)),
    };
    Ok((finding, rows))
}

fn invoice_units(conn: &Connection, s: &Scope) -> CoreResult<Vec<Unit>> {
    // Client invoices are ledger data: reports or ledger access at the unit.
    readable(conn, s)
}

fn days_to_get_paid(conn: &Connection, s: &Scope, f: &Filter) -> CoreResult<(String, Vec<Row>)> {
    let units = invoice_units(conn, s)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let since = localtime::add_days(&s.today, -365).unwrap_or_default();
    let sql = format!(
        "SELECT c.id, c.name, i.issue_date, (SELECT max(paid_on) FROM invoice_payment p WHERE p.invoice_id = i.id)
         FROM invoice i JOIN client c ON c.id = i.client_id
         WHERE i.status = 'paid' AND i.issue_date >= ?1 AND i.unit_id IN ({}) AND (?2 IS NULL OR i.client_id = ?2)",
        in_list(units.iter().map(|u| u.id))
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut by: BTreeMap<i64, (String, i64, i64)> = BTreeMap::new();
    for r in stmt.query_map(rusqlite::params![since, f.client_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })? {
        let (id, name, issued, paid) = r?;
        if let (Some(a), Some(b)) = (
            issued.as_deref().and_then(localtime::day_number),
            paid.as_deref().and_then(localtime::day_number),
        ) {
            let e = by.entry(id).or_insert((name, 0, 0));
            e.1 += (b - a).max(0);
            e.2 += 1;
        }
    }
    let mut rows: Vec<Row> = by
        .into_iter()
        .map(|(id, (name, days, n))| Row {
            client_id: Some(id),
            ..row(name, vec![days / n])
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.values[0]));
    let finding = match rows.first() {
        Some(slow) => format!(
            "{} takes longest to pay, {} days on average.",
            slow.label, slow.values[0]
        ),
        None => "No paid invoices in the last 12 months yet.".into(),
    };
    Ok((finding, fold_other(rows)))
}

fn overdue_invoices(conn: &Connection, s: &Scope, f: &Filter) -> CoreResult<(String, Vec<Row>)> {
    let units = invoice_units(conn, s)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let today = localtime::day_number(&s.today).unwrap_or(0);
    let sql = format!(
        "SELECT i.unit_id, i.due_date, i.total_cents - i.paid_cents - i.credited_cents FROM invoice i
         WHERE i.status = 'sent' AND i.due_date < ?1 AND i.total_cents - i.paid_cents - i.credited_cents > 0
           AND i.unit_id IN ({}) AND (?2 IS NULL OR i.client_id = ?2)",
        in_list(units.iter().map(|u| u.id))
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut by: HashMap<i64, [i64; 3]> = HashMap::new();
    for r in stmt.query_map(rusqlite::params![&s.today, f.client_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (unit, due, amt) = r?;
        let age = today - localtime::day_number(&due).unwrap_or(today);
        let band = if age <= 30 {
            0
        } else if age <= 60 {
            1
        } else {
            2
        };
        by.entry(unit).or_insert([0; 3])[band] += amt;
    }
    let mut rows: Vec<Row> = units
        .iter()
        .filter_map(|u| {
            by.get(&u.id).map(|b| Row {
                node_id: Some(u.id),
                ..row(u.name.clone(), b.to_vec())
            })
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.values.iter().sum::<i64>()));
    let total: i64 = rows.iter().flat_map(|r| r.values.iter()).sum();
    let over60: i64 = rows.iter().map(|r| r.values[2]).sum();
    let finding = if total == 0 {
        "No client invoices are overdue.".into()
    } else if over60 > 0 {
        format!(
            "{} is overdue, {} of it over 60 days.",
            money(total),
            money(over60)
        )
    } else {
        format!("{} is overdue, none over 60 days.", money(total))
    };
    Ok((finding, fold_other(rows)))
}

fn new_vs_returning(conn: &Connection, s: &Scope, period: u32) -> CoreResult<(String, Vec<Row>)> {
    let units = s.units_with(conn, cap::SALES_READ)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let mut periods = vec![period];
    for _ in 0..11 {
        periods.push(previous_period(*periods.last().unwrap_or(&period)));
    }
    periods.reverse();
    let ids = in_list(units.iter().map(|u| u.id));
    // First visit per customer at these places, then visitors per month.
    let sql = format!(
        "WITH v AS (
             SELECT DISTINCT l.customer_id AS cust, substr(o.business_day, 1, 7) AS month
             FROM pos_order o JOIN customer_link l ON l.customer_ref = o.customer_ref
             WHERE o.unit_id IN ({ids}) AND l.customer_id IS NOT NULL AND o.business_day <= ?2),
         f AS (SELECT cust, min(month) AS first FROM v GROUP BY cust)
         SELECT v.month, sum(v.month > f.first), sum(v.month = f.first)
         FROM v JOIN f ON f.cust = v.cust WHERE v.month >= ?1 GROUP BY v.month"
    );
    let mut stmt = conn.prepare(&sql)?;
    let start = &first_day(periods[0])[..7];
    let found: HashMap<String, (i64, i64)> = stmt
        .query_map([start.to_string(), last_day(period)], |r| {
            Ok((r.get::<_, String>(0)?, (r.get(1)?, r.get(2)?)))
        })?
        .collect::<Result<_, _>>()?;
    let rows: Vec<Row> = periods
        .iter()
        .map(|p| {
            let key = &first_day(*p)[..7];
            let (ret, new) = found.get(key).copied().unwrap_or((0, 0));
            row(short_period(*p), vec![ret, new])
        })
        .collect();
    let last = &rows[rows.len() - 1].values;
    let all = last[0] + last[1];
    let finding = if all == 0 {
        format!(
            "No known customers visited in {} yet.",
            period_label(period)
        )
    } else {
        format!(
            "{} of {} customers in {} came back (repeat rate {}).",
            last[0],
            all,
            period_label(period),
            pct(last[0] * 10_000 / all)
        )
    };
    Ok((finding, rows))
}

fn approvals_waiting(conn: &Connection, ctx: &Ctx, s: &Scope) -> CoreResult<(String, Vec<Row>)> {
    let list = tasks::approvals(conn, ctx)?;
    let tz = &s.tz;
    let today = home::day_of_ns(ctx.now_ns, tz);
    let mut by: BTreeMap<tasks::Kind, (i64, i64)> = BTreeMap::new();
    for t in &list {
        let waited = home::business_days_between(home::day_of_ns(t.since_ns, tz), today);
        let e = by.entry(t.kind).or_insert((0, 0));
        e.0 += 1;
        e.1 = e.1.max(waited);
    }
    let mut rows: Vec<Row> = by
        .into_iter()
        .map(|(k, (n, oldest))| {
            let label = match k {
                tasks::Kind::Claim => "Expense claims",
                tasks::Kind::Timesheet => "Timesheets",
                tasks::Kind::Bill => "Bills",
                tasks::Kind::InvoiceCredit => "Invoice credits",
                tasks::Kind::Budget => "Budgets",
                tasks::Kind::Reminder | tasks::Kind::Mention => "Other",
            };
            Row {
                status: if oldest >= tasks::LATE_BUSINESS_DAYS {
                    2
                } else {
                    0
                },
                ..row(label, vec![n, oldest])
            }
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.values[1]));
    let total: i64 = rows.iter().map(|r| r.values[0]).sum();
    let finding = match rows.first() {
        None => "Nothing is waiting for your approval.".into(),
        Some(o) => format!(
            "{total} waiting for you; the oldest ({}) for {} business days.",
            o.label.to_lowercase(),
            o.values[1]
        ),
    };
    Ok((finding, rows))
}

/// Today's timeline (#390), through the Time screen's own read: each person's
/// time today, red for a missed clock-out, amber for a manager's edit, green
/// while clocked in.
fn who_worked_today(
    conn: &Connection,
    ctx: &Ctx,
    s: &Scope,
    f: &Filter,
) -> CoreResult<(String, Vec<Row>)> {
    if s.units_with(conn, cap::TIME_READ)?.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let from = local_midnight_ns(&s.today, &s.tz);
    let to = ctx.now_ns.max(from + 1);
    let t = crate::timeline::timeline(conn, ctx, f.location_id.or(f.company_id), from, to)?;
    let rows: Vec<Row> = t
        .rows
        .iter()
        .take(MAX_ROWS)
        .map(|r| {
            let status = if r.bars.iter().any(|b| b.forgotten) {
                3
            } else if r.bars.iter().any(|b| b.edited_by.is_some()) {
                2
            } else if r.bars.iter().any(|b| b.ended_at_ns.is_none()) {
                1
            } else {
                0
            };
            Row {
                status,
                ..row(r.person_name.clone(), vec![r.minutes as i64])
            }
        })
        .collect();
    let now_in = t
        .rows
        .iter()
        .filter(|r| {
            r.bars
                .iter()
                .any(|b| b.ended_at_ns.is_none() && !b.forgotten)
        })
        .count();
    let missed = t
        .rows
        .iter()
        .filter(|r| r.bars.iter().any(|b| b.forgotten))
        .count();
    let finding = match (t.rows.len(), missed) {
        (0, _) => "Nobody has clocked in today yet.".into(),
        (n, 0) => format!("{n} worked today; {now_in} clocked in now."),
        (n, m) => format!("{n} worked today; {now_in} clocked in now, {m} missed a clock-out."),
    };
    Ok((finding, rows))
}

/// This week's Team hours (#535), through the Time screen's own read: each
/// person's worked and scheduled minutes, red for a no-show, amber for a late
/// start or less than 2 hours to overtime.
fn team_hours_week(
    conn: &Connection,
    ctx: &Ctx,
    s: &Scope,
    f: &Filter,
) -> CoreResult<(String, Vec<Row>)> {
    if s.units_with(conn, cap::TIME_READ)?.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let from = local_midnight_ns(&s.week_start(), &s.tz);
    let to = from + 7 * 86_400 * 1_000_000_000;
    let t = crate::team_hours::team_hours(conn, ctx, f.location_id.or(f.company_id), from, to)?;
    let near = crate::team_hours::WEEK_MINUTES - 120;
    let rows: Vec<Row> = t
        .rows
        .iter()
        .take(MAX_ROWS)
        .map(|r| {
            let status = if r.no_shows > 0 {
                3
            } else if r.late > 0 || r.last_week_minutes >= near {
                2
            } else if r.clocked_in_now {
                1
            } else {
                0
            };
            Row {
                status,
                ..row(
                    r.person_name.clone(),
                    vec![r.minutes as i64, r.scheduled_minutes as i64],
                )
            }
        })
        .collect();
    let (on, all) = t.rows.iter().fold((0, 0), |(on, all), r| {
        (on + r.on_time, all + r.on_time + r.late + r.no_shows)
    });
    let over = t.rows.iter().filter(|r| r.overtime_minutes > 0).count();
    let rate = (on * 100 + all / 2).checked_div(all);
    let finding = match rate {
        _ if t.rows.is_empty() => "Nobody has worked or been scheduled this week yet.".into(),
        None => format!(
            "{} people this week; no published shifts to check.",
            t.rows.len()
        ),
        Some(p) => format!("{p}% of shifts started on time; {over} over 40 hours."),
    };
    Ok((finding, rows))
}

fn hours_this_week(conn: &Connection, ctx: &Ctx, s: &Scope) -> CoreResult<(String, Vec<Row>)> {
    let units = s.units_with(conn, cap::TIME_READ)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let week = s.week_start();
    let from_ns = local_midnight_ns(&week, &s.tz);
    let sql = format!(
        "SELECT person_id, place_id, started_at_ns, coalesce(ended_at_ns, ?2) FROM time_entry
         WHERE place_id IN ({}) AND started_at_ns >= ?1 ORDER BY person_id, started_at_ns",
        in_list(units.iter().map(|u| u.id))
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut by: HashMap<i64, (i64, i64)> = HashMap::new();
    let mut so_far: HashMap<i64, i64> = HashMap::new();
    for r in stmt.query_map([from_ns as i64, ctx.now_ns as i64], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })? {
        let (person, place, a, b) = r?;
        let mins = ((b - a).max(0) / 60_000_000_000).max(0);
        let before = *so_far.get(&person).unwrap_or(&0);
        let after = before + mins;
        let over = (after - 2_400).max(0) - (before - 2_400).max(0);
        so_far.insert(person, after);
        let e = by.entry(place).or_insert((0, 0));
        e.0 += mins;
        e.1 += over;
    }
    let rows: Vec<Row> = units
        .iter()
        .map(|u| {
            let (m, o) = by.get(&u.id).copied().unwrap_or((0, 0));
            Row {
                node_id: Some(u.id),
                ..row(u.name.clone(), vec![m, o])
            }
        })
        .collect();
    let total: i64 = rows.iter().map(|r| r.values[0]).sum();
    let over: i64 = rows.iter().map(|r| r.values[1]).sum();
    let finding = if total == 0 {
        "No hours clocked this week yet.".into()
    } else if over > 0 {
        format!(
            "{} hours this week, {} of them overtime.",
            total / 60,
            over / 60
        )
    } else {
        format!("{} hours this week, no overtime.", total / 60)
    };
    Ok((finding, fold_other(rows)))
}

fn local_midnight_ns(date: &str, tz: &str) -> u64 {
    let day = localtime::day_number(date).unwrap_or(0);
    let utc = day * 86_400;
    let off = localtime::offset_secs(tz, utc);
    ((utc - off).max(0) as u64) * 1_000_000_000
}

fn unusual_activity(
    conn: &Connection,
    ctx: &Ctx,
    s: &Scope,
    period: u32,
) -> CoreResult<(String, Vec<Row>)> {
    let units = readable(conn, s)?;
    let ids: BTreeSet<i64> = units.iter().map(|u| u.id).collect();
    let companies: BTreeSet<i64> = units.iter().map(|u| u.company).collect();
    let mut rows = Vec::new();
    // Odd spend, from Home's alerts.
    if let Ok(h) = home::home(conn, ctx) {
        for a in h
            .alerts
            .into_iter()
            .filter(|a| a.kind == home::AlertKind::UnusualSpend)
        {
            if a.node_id
                .is_none_or(|n| companies.contains(&n) || ids.contains(&n))
            {
                rows.push(Row {
                    node_id: a.node_id,
                    status: 2,
                    ..row(a.text, vec![0])
                });
            }
        }
    }
    if !units.is_empty() {
        // The same vendor, amount and date on two open bills.
        let sql = format!(
            "SELECT v.name, b.total_cents, b.bill_date, b.unit_id, count(*) FROM bill b JOIN vendor v ON v.id = b.vendor_id
             WHERE b.status != 'void' AND b.kind = 'bill' AND b.unit_id IN ({}) AND b.bill_date >= ?1
             GROUP BY b.vendor_id, b.total_cents, b.bill_date HAVING count(*) > 1 LIMIT 10",
            in_list(ids.iter().copied())
        );
        let since = localtime::add_days(&s.today, -90).unwrap_or_default();
        let mut stmt = conn.prepare(&sql)?;
        for r in stmt.query_map([since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })? {
            let (vendor, cents, date, unit, n) = r?;
            rows.push(Row {
                node_id: Some(unit),
                status: 2,
                ..row(
                    format!(
                        "{n} bills from {vendor} for {} on {date}: possible duplicate",
                        money(cents)
                    ),
                    vec![cents],
                )
            });
        }
        // Revenue down by a quarter or more on the period before.
        let last = previous_period(period);
        let now = unit_month(conn, &units, last)?;
        let before = unit_month(conn, &units, previous_period(last))?;
        for u in &units {
            let r = now.get(&u.id).map_or(0, |v| v.0);
            let p = before.get(&u.id).map_or(0, |v| v.0);
            if p > 0 && r * 4 <= p * 3 {
                rows.push(Row {
                    node_id: Some(u.id),
                    status: 2,
                    ..row(
                        format!(
                            "{} revenue fell {} in {}",
                            u.name,
                            pct((p - r) * 10_000 / p),
                            period_label(last)
                        ),
                        vec![r - p],
                    )
                });
            }
        }
    }
    let finding = match rows.len() {
        0 => "Nothing unusual found.".into(),
        1 => "1 thing to look at.".into(),
        n => format!("{n} things to look at."),
    };
    Ok((finding, rows.into_iter().take(MAX_ROWS).collect()))
}

fn headcount(conn: &Connection, s: &Scope, period: u32) -> CoreResult<(String, Vec<Row>)> {
    let units = s.units_with(conn, cap::PEOPLE_READ)?;
    if units.is_empty() {
        return Ok((NOTHING.into(), vec![]));
    }
    let mut periods = vec![period];
    for _ in 0..11 {
        periods.push(previous_period(*periods.last().unwrap_or(&period)));
    }
    periods.reverse();
    let ids = in_list(units.iter().map(|u| u.id));
    let sql = format!(
        "SELECT
             (SELECT count(DISTINCT person_id) FROM job WHERE location_id IN ({ids}) AND start_date <= ?2 AND (end_date IS NULL OR end_date >= ?2)),
             (SELECT count(DISTINCT person_id) FROM job WHERE location_id IN ({ids}) AND start_date BETWEEN ?1 AND ?2),
             (SELECT count(DISTINCT person_id) FROM job WHERE location_id IN ({ids}) AND end_date BETWEEN ?1 AND ?2)"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = Vec::new();
    for p in &periods {
        let end = if *p == s.this_period {
            s.today.clone()
        } else {
            last_day(*p)
        };
        let v: (i64, i64, i64) = stmt.query_row([first_day(*p), end], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        rows.push(row(short_period(*p), vec![v.0, v.1, v.2]));
    }
    let first = rows[0].values[0];
    let last = &rows[rows.len() - 1].values;
    let finding = format!(
        "{} staff now, {} in 12 months; {} joined and {} left in {}.",
        last[0],
        match last[0] - first {
            0 => "no change".to_string(),
            d if d > 0 => format!("up {d}"),
            d => format!("down {}", -d),
        },
        last[1],
        last[2],
        period_label(period)
    );
    Ok((finding, rows))
}

// ---------------------------------------------------------------- storage

fn org_root(conn: &Connection) -> CoreResult<i64> {
    conn.query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound("organization".into()))
}

/// Builders: admins and the owner (organization management at the top).
fn can_build(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    Ok(access::allows(conn, ctx, cap::ORG_MANAGE, org_root(conn)?))
}

fn roles_of(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Role>> {
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .into_iter()
        .map(|g| g.role)
        .collect())
}

fn load(conn: &Connection, id: i64) -> CoreResult<Option<Dashboard>> {
    let row: Option<(String, Option<String>, String, bool)> = conn
        .query_row(
            "SELECT name, template, roles, allow_personal FROM dashboard WHERE id = ?1 AND archived = 0",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((name, template, roles, allow_personal)) = row else {
        return Ok(None);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT widget, wide, period_lock FROM dashboard_widget WHERE dashboard_id = ?1 ORDER BY position",
    )?;
    let widgets = stmt
        .query_map([id], |r| {
            let lock: Option<String> = r.get(2)?;
            Ok(Slot {
                widget: r.get(0)?,
                wide: r.get(1)?,
                period_lock: lock.as_deref().and_then(PeriodLock::from_key),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(Dashboard {
        id,
        template,
        name,
        roles: roles.split(',').filter_map(Role::from_key).collect(),
        allow_personal,
        widgets,
    }))
}

/// Dashboards the caller can open: those assigned to one of their roles, and
/// for builders every saved one and the templates. When no saved dashboard is
/// assigned to a role of theirs, that role's template is offered instead.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Dashboard>> {
    let roles = roles_of(conn, ctx)?;
    if roles.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    let builder = can_build(conn, ctx)?;
    let mut stmt =
        conn.prepare_cached("SELECT id FROM dashboard WHERE archived = 0 ORDER BY id")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    let mut covered: Vec<Role> = Vec::new();
    for id in ids {
        if let Some(d) = load(conn, id)? {
            let mine = d.roles.iter().any(|r| roles.contains(r));
            if mine {
                covered.extend(d.roles.iter().copied().filter(|r| roles.contains(r)));
            }
            if mine || builder {
                out.push(d);
            }
        }
    }
    for key in TEMPLATES {
        let t = template(key).expect("template");
        let for_me = t
            .roles
            .iter()
            .any(|r| roles.contains(r) && !covered.contains(r));
        if builder || for_me {
            out.push(t);
        }
    }
    Ok(out)
}

/// A new or changed dashboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardInput {
    pub id: Option<i64>,
    pub template: Option<String>,
    pub name: String,
    pub roles: Vec<Role>,
    pub allow_personal: bool,
    pub widgets: Vec<Slot>,
}

fn check_widgets(widgets: &[Slot]) -> CoreResult<()> {
    if widgets.len() > MAX_WIDGETS {
        return Err(CoreError::Invalid(format!(
            "a dashboard holds up to {MAX_WIDGETS} widgets; split it into two"
        )));
    }
    let mut seen = BTreeSet::new();
    for w in widgets {
        if info(&w.widget).is_none() {
            return Err(CoreError::Invalid(format!("unknown widget {}", w.widget)));
        }
        if !seen.insert(w.widget.as_str()) {
            return Err(CoreError::Invalid(format!(
                "{} is on the dashboard twice",
                w.widget
            )));
        }
    }
    Ok(())
}

/// Saves a dashboard (builders only). Returns its id.
pub fn save(conn: &Connection, ctx: &Ctx, d: &DashboardInput) -> CoreResult<i64> {
    if !can_build(conn, ctx)? {
        return Err(CoreError::Denied("only admins build dashboards".into()));
    }
    let name = d.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(CoreError::Invalid(
            "the name must be 1 to 80 characters".into(),
        ));
    }
    if d.template
        .as_deref()
        .is_some_and(|t| !TEMPLATES.contains(&t))
    {
        return Err(CoreError::Invalid("unknown template".into()));
    }
    check_widgets(&d.widgets)?;
    let roles: Vec<&str> = Role::ALL
        .iter()
        .filter(|r| d.roles.contains(r))
        .map(|r| r.key())
        .collect();
    let roles = roles.join(",");
    let id = match d.id {
        Some(id) => {
            let before =
                load(conn, id)?.ok_or_else(|| CoreError::NotFound(format!("dashboard {id}")))?;
            conn.execute(
                "UPDATE dashboard SET name = ?2, roles = ?3, allow_personal = ?4, updated_by = ?5, updated_at_ns = ?6 WHERE id = ?1",
                rusqlite::params![id, name, roles, d.allow_personal, &ctx.actor, ctx.now_ns as i64],
            )?;
            conn.execute("DELETE FROM dashboard_widget WHERE dashboard_id = ?1", [id])?;
            let _ = before;
            id
        }
        None => {
            let n: i64 = conn.query_row(
                "SELECT count(*) FROM dashboard WHERE archived = 0",
                [],
                |r| r.get(0),
            )?;
            if n >= MAX_DASHBOARDS {
                return Err(CoreError::Invalid(format!(
                    "up to {MAX_DASHBOARDS} dashboards"
                )));
            }
            conn.execute(
                "INSERT INTO dashboard (name, template, roles, allow_personal, archived, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
                rusqlite::params![name, &d.template, roles, d.allow_personal, &ctx.actor, ctx.now_ns as i64],
            )?;
            conn.last_insert_rowid()
        }
    };
    for (i, w) in d.widgets.iter().enumerate() {
        conn.execute(
            "INSERT INTO dashboard_widget (dashboard_id, position, widget, wide, period_lock) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, i as i64, &w.widget, w.wide, w.period_lock.map(|l| l.key())],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("dashboard.save")
            .record(&format!("dashboard:{id}"))
            .after(format!("{name}|{roles}|{}", d.widgets.len()).as_bytes()),
    )?;
    Ok(id)
}

/// Removes a dashboard from every menu (builders only); it is kept, archived.
pub fn archive(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    if !can_build(conn, ctx)? {
        return Err(CoreError::Denied("only admins build dashboards".into()));
    }
    let n = conn.execute(
        "UPDATE dashboard SET archived = 1, updated_by = ?2, updated_at_ns = ?3 WHERE id = ?1 AND archived = 0",
        rusqlite::params![id, &ctx.actor, ctx.now_ns as i64],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound(format!("dashboard {id}")));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("dashboard.archive").record(&format!("dashboard:{id}")),
    )?;
    Ok(())
}

/// Which dashboard to open: a saved one by id, or a template by key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    Saved(i64),
    Template(String),
}

pub(crate) fn key_of(which: &Which) -> String {
    match which {
        Which::Saved(id) => format!("saved:{id}"),
        Which::Template(t) => format!("template:{t}"),
    }
}

pub(crate) fn open(conn: &Connection, ctx: &Ctx, which: &Which) -> CoreResult<Dashboard> {
    let d = match which {
        Which::Saved(id) => load(conn, *id)?,
        Which::Template(t) => template(t),
    };
    let available = list(conn, ctx)?;
    match d {
        Some(d)
            if available
                .iter()
                .any(|a| a.id == d.id && a.template == d.template && a.name == d.name) =>
        {
            Ok(d)
        }
        _ => Err(CoreError::NotFound("dashboard".into())),
    }
}

/// Hides or adds widgets on the caller's own view, if the dashboard allows it.
pub fn save_personal(
    conn: &Connection,
    ctx: &Ctx,
    which: &Which,
    hidden: &[String],
    added: &[String],
) -> CoreResult<()> {
    let d = open(conn, ctx, which)?;
    if !d.allow_personal {
        return Err(CoreError::Denied(
            "this dashboard can't be changed for one person".into(),
        ));
    }
    let extra: Vec<Slot> = added.iter().map(|w| slot(w, false)).collect();
    let mut all = d.widgets.clone();
    all.extend(extra.iter().cloned());
    check_widgets(&all)?;
    if hidden
        .iter()
        .any(|h| !d.widgets.iter().any(|w| &w.widget == h))
    {
        return Err(CoreError::Invalid(
            "only widgets on the dashboard can be hidden".into(),
        ));
    }
    conn.execute(
        "INSERT INTO dashboard_personal (principal, dashboard, hidden, added, updated_at_ns) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (principal, dashboard) DO UPDATE SET hidden = excluded.hidden, added = excluded.added,
             updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![&ctx.actor, key_of(which), hidden.join(","), added.join(","), ctx.now_ns as i64],
    )?;
    Ok(())
}

fn personal(conn: &Connection, ctx: &Ctx, which: &Which) -> CoreResult<(Vec<String>, Vec<String>)> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT hidden, added FROM dashboard_personal WHERE principal = ?1 AND dashboard = ?2",
            rusqlite::params![&ctx.actor, key_of(which)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let split = |s: &str| {
        s.split(',')
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect::<Vec<_>>()
    };
    Ok(row.map(|(h, a)| (split(&h), split(&a))).unwrap_or_default())
}

/// Opens a dashboard with every widget computed for the caller and filters.
pub fn view(conn: &Connection, ctx: &Ctx, which: &Which, filter: &Filter) -> CoreResult<View> {
    let d = open(conn, ctx, which)?;
    let (hidden, added) = if d.allow_personal {
        personal(conn, ctx, which)?
    } else {
        (vec![], vec![])
    };
    let mut slots: Vec<Slot> = d
        .widgets
        .iter()
        .filter(|w| !hidden.contains(&w.widget))
        .cloned()
        .collect();
    for a in &added {
        if info(a).is_some() && !slots.iter().any(|s| &s.widget == a) {
            slots.push(slot(a, false));
        }
    }
    let mut widgets = Vec::new();
    for s in slots.iter().take(MAX_WIDGETS) {
        widgets.push(widget(conn, ctx, s, filter)?);
    }
    Ok(View {
        dashboard: d,
        hidden,
        added,
        widgets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Mode;
    use crate::fixture::{give, sample, Sample, ADMIN, MANAGER, OWNER, STAFF, STRANGER};
    use crate::ledger::{JournalInput, LineInput};

    /// 2026-12-11 (a Friday).
    const NOW: u64 = 1_797_000_000_000_000_000;

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: NOW,
        }
    }

    fn account(s: &Sample, code: &str) -> i64 {
        s.conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
                rusqlite::params![s.company_a, code],
                |r| r.get(0),
            )
            .unwrap()
    }

    /// Posts a sale and a cost at a unit on 2026-12-05.
    fn post(s: &Sample, unit: i64, revenue: i64, cost: i64) {
        let mut lines = Vec::new();
        for (dr, cr, c) in [("1000", "4000", revenue), ("6100", "1000", cost)] {
            for (code, debit) in [(dr, true), (cr, false)] {
                lines.push(LineInput {
                    account_id: account(s, code),
                    unit_id: unit,
                    debit_cents: if debit { c } else { 0 },
                    credit_cents: if debit { 0 } else { c },
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                });
            }
        }
        crate::ledger::post_approved_journal(
            &s.conn,
            &at(OWNER),
            &JournalInput {
                legal_entity_id: s.company_a,
                entry_date: "2026-12-05".into(),
                memo: "day".into(),
                lines,
                submit: true,
            },
            "test",
        )
        .unwrap();
    }

    fn units_of(v: &View, key: &str) -> Vec<Option<i64>> {
        v.widgets
            .iter()
            .find(|w| w.widget == key)
            .unwrap()
            .rows
            .iter()
            .map(|r| r.node_id)
            .collect()
    }

    #[test]
    fn an_owner_dashboard_shown_to_a_manager_narrows_to_their_location() {
        let s = sample();
        post(&s, s.location_1, 100_000, 60_000);
        post(&s, s.location_2, 200_000, 50_000);
        let owner = view(
            &s.conn,
            &at(OWNER),
            &Which::Template("owner".into()),
            &Filter::default(),
        )
        .unwrap();
        let mut both = units_of(&owner, "profit_by_location");
        both.sort();
        assert_eq!(both, vec![Some(s.location_1), Some(s.location_2)]);
        // The admin assigns the Owner dashboard to location managers too.
        let mut d = template("owner").unwrap();
        d.roles.push(Role::LocationManager);
        let id = save(
            &s.conn,
            &at(ADMIN),
            &DashboardInput {
                id: None,
                template: d.template.clone(),
                name: d.name,
                roles: d.roles,
                allow_personal: true,
                widgets: d.widgets,
            },
        )
        .unwrap();
        let mgr = view(&s.conn, &at(MANAGER), &Which::Saved(id), &Filter::default()).unwrap();
        assert_eq!(
            units_of(&mgr, "profit_by_location"),
            vec![Some(s.location_1)]
        );
        let health: Vec<_> = units_of(&mgr, "location_health");
        assert!(health.iter().all(|u| *u == Some(s.location_1)));
        let cash = mgr
            .widgets
            .iter()
            .find(|w| w.widget == "cash_today")
            .unwrap();
        assert!(cash.rows.is_empty(), "company cash is not the manager's");
        assert_eq!(cash.finding, NOTHING);
        let rev = mgr
            .widgets
            .iter()
            .find(|w| w.widget == "revenue_expenses")
            .unwrap();
        assert_eq!(rev.rows.last().unwrap().values, vec![100_000, 60_000]);
        let rev = owner
            .widgets
            .iter()
            .find(|w| w.widget == "revenue_expenses")
            .unwrap();
        assert_eq!(rev.rows.last().unwrap().values, vec![300_000, 110_000]);
    }

    #[test]
    fn filters_and_period_locks_narrow_widgets() {
        let s = sample();
        post(&s, s.location_1, 100_000, 60_000);
        post(&s, s.location_2, 200_000, 50_000);
        let f = Filter {
            location_id: Some(s.location_2),
            ..Filter::default()
        };
        let w = widget(&s.conn, &at(OWNER), &slot("profit_by_location", false), &f).unwrap();
        assert_eq!(w.rows.len(), 1);
        assert_eq!(w.rows[0].values[0], 7_500);
        assert_eq!(w.period, 202612);
        let locked = Slot {
            period_lock: Some(PeriodLock::LastMonth),
            ..slot("revenue_expenses", false)
        };
        let w = widget(
            &s.conn,
            &at(OWNER),
            &locked,
            &Filter {
                period: Some(202612),
                ..Filter::default()
            },
        )
        .unwrap();
        assert_eq!(w.period, 202611);
        assert_eq!(w.rows.last().unwrap().values, vec![0, 0]);
        assert_eq!(w.rows.len(), 12);
    }

    #[test]
    fn templates_follow_roles_until_a_saved_dashboard_replaces_them() {
        let s = sample();
        let names = |who: &str| {
            list(&s.conn, &at(who))
                .unwrap()
                .into_iter()
                .map(|d| d.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(MANAGER), vec!["Location manager"]);
        assert_eq!(names(OWNER).len(), 4, "builders see every template");
        let id = save(
            &s.conn,
            &at(ADMIN),
            &DashboardInput {
                id: None,
                template: None,
                name: "Floor".into(),
                roles: vec![Role::LocationManager],
                allow_personal: false,
                widgets: vec![slot("hours_this_week", true)],
            },
        )
        .unwrap();
        assert_eq!(names(MANAGER), vec!["Floor"]);
        assert!(view(
            &s.conn,
            &at(MANAGER),
            &Which::Template("location_manager".into()),
            &Filter::default()
        )
        .is_err());
        assert!(matches!(
            save_personal(
                &s.conn,
                &at(MANAGER),
                &Which::Saved(id),
                &["hours_this_week".into()],
                &[]
            ),
            Err(CoreError::Denied(_))
        ));
        archive(&s.conn, &at(ADMIN), id).unwrap();
        assert_eq!(names(MANAGER), vec!["Location manager"]);
        assert!(list(&s.conn, &at(STRANGER)).is_err());
    }

    #[test]
    fn only_builders_save_and_too_many_widgets_are_refused() {
        let s = sample();
        let mut d = DashboardInput {
            id: None,
            template: None,
            name: "All".into(),
            roles: vec![Role::Owner],
            allow_personal: true,
            widgets: LIBRARY.iter().map(|w| slot(w.key, false)).collect(),
        };
        assert!(matches!(
            save(&s.conn, &at(MANAGER), &d),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            save(&s.conn, &at(STAFF), &d),
            Err(CoreError::Denied(_))
        ));
        save(&s.conn, &at(ADMIN), &d).unwrap();
        d.widgets.push(slot("cash_today", false));
        assert!(
            matches!(save(&s.conn, &at(ADMIN), &d), Err(CoreError::Invalid(_))),
            "twice"
        );
        d.widgets = (0..=MAX_WIDGETS)
            .map(|_| slot("cash_today", false))
            .collect();
        let err = save(&s.conn, &at(ADMIN), &d).unwrap_err();
        assert!(matches!(err, CoreError::Invalid(m) if m.contains("up to 24")));
        d.widgets = vec![slot("payroll", false)];
        assert!(matches!(
            save(&s.conn, &at(ADMIN), &d),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn a_personal_copy_hides_and_adds_widgets() {
        let s = sample();
        let which = Which::Template("location_manager".into());
        save_personal(
            &s.conn,
            &at(MANAGER),
            &which,
            &["new_vs_returning".into()],
            &["top_vendors".into()],
        )
        .unwrap();
        let v = view(&s.conn, &at(MANAGER), &which, &Filter::default()).unwrap();
        let keys: Vec<_> = v.widgets.iter().map(|w| w.widget.as_str()).collect();
        assert!(!keys.contains(&"new_vs_returning"));
        assert_eq!(keys.last(), Some(&"top_vendors"));
        // Someone else's view is untouched.
        let other = view(&s.conn, &at(OWNER), &which, &Filter::default()).unwrap();
        assert!(other.widgets.iter().any(|w| w.widget == "new_vs_returning"));
    }

    #[test]
    fn every_widget_runs_for_every_role_without_error() {
        let s = sample();
        post(&s, s.location_1, 100_000, 60_000);
        for who in [OWNER, ADMIN, MANAGER, STAFF] {
            for w in LIBRARY {
                let r = widget(&s.conn, &at(who), &slot(w.key, false), &Filter::default());
                assert!(r.is_ok(), "{who} {}: {r:?}", w.key);
                assert!(!r.unwrap().finding.is_empty());
            }
        }
        let _ = give;
        let _ = Mode::Operate;
    }

    #[test]
    fn fold_other_keeps_charts_readable() {
        let rows: Vec<Row> = (0..20).map(|i| row(format!("r{i}"), vec![1])).collect();
        let out = fold_other(rows);
        assert_eq!(out.len(), MAX_ROWS);
        assert_eq!(out.last().unwrap().label, "Other (9)");
        assert_eq!(out.last().unwrap().values, vec![9]);
    }
}
