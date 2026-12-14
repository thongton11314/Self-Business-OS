//! What-if scenarios (#314; decisions 0013 and 0035, mockup board 34).
//!
//! A scenario is a list of levers on top of the current pace (the average of
//! the last three complete months, held flat), projected for 36 months: cash,
//! profit, lowest cash against the floor, interest paid, loan still owed and
//! the month the change pays for itself. Scenarios are saved and compared and
//! can start a draft budget; they never change the books.

use crate::access::{self, cap};
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const MONTHS: usize = 36;
pub const MAX_LEVERS: usize = 12;
pub const MAX_NAME: usize = 80;
/// Most saved scenarios per place (a storage limit).
pub const MAX_SAVED: i64 = 50;
const MAX_CENTS: i64 = 100_000_000_000;

/// How a new location or line is paid for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Funding {
    /// Borrowed; the rest of the upfront cost is paid in cash.
    pub loan_cents: i64,
    /// Yearly rate in basis points (8.5% = 850).
    pub rate_bp: i64,
    pub term_months: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Lever {
    /// People hired under a job title: their monthly cost and the sales they add once ramped.
    Hire {
        title: String,
        count: u32,
        monthly_cost_cents: i64,
        monthly_revenue_cents: i64,
        start_month: u32,
        ramp_months: u32,
    },
    /// Prices up or down by a percentage (basis points) from a month on.
    ChangePrices { change_bp: i64, start_month: u32 },
    /// A new location: build-out paid up front, then sales and costs ramping up.
    OpenLocation {
        name: String,
        upfront_cents: i64,
        monthly_revenue_cents: i64,
        monthly_cost_cents: i64,
        start_month: u32,
        ramp_months: u32,
        funding: Funding,
    },
    /// Sales change by a percentage for some months, at a cost.
    Promotion {
        change_bp: i64,
        cost_cents: i64,
        start_month: u32,
        months: u32,
    },
    /// A client's monthly sales stop.
    LoseClient {
        name: String,
        monthly_revenue_cents: i64,
        start_month: u32,
    },
    /// A new business line, paid with cash, a loan or a mix.
    LaunchLine {
        name: String,
        upfront_cents: i64,
        monthly_revenue_cents: i64,
        monthly_cost_cents: i64,
        start_month: u32,
        ramp_months: u32,
        funding: Funding,
    },
}

impl Lever {
    fn start(&self) -> u32 {
        match self {
            Lever::Hire { start_month, .. }
            | Lever::ChangePrices { start_month, .. }
            | Lever::OpenLocation { start_month, .. }
            | Lever::Promotion { start_month, .. }
            | Lever::LoseClient { start_month, .. }
            | Lever::LaunchLine { start_month, .. } => *start_month,
        }
    }

    fn check(&self) -> CoreResult<()> {
        let money = |c: i64| (0..=MAX_CENTS).contains(&c);
        let bad = |m: &str| Err(CoreError::Invalid(m.into()));
        if !(1..=120).contains(&self.start()) {
            return bad("a lever starts in month 1 to 120");
        }
        let funding_ok = |upfront: i64, f: &Funding| {
            money(f.loan_cents)
                && f.loan_cents <= upfront
                && (0..=5_000).contains(&f.rate_bp)
                && (f.loan_cents == 0 || (1..=360).contains(&f.term_months))
        };
        let ok = match self {
            Lever::Hire {
                title,
                count,
                monthly_cost_cents,
                monthly_revenue_cents,
                ramp_months,
                ..
            } => {
                title.chars().count() <= MAX_NAME
                    && (1..=500).contains(count)
                    && money(*monthly_cost_cents)
                    && money(*monthly_revenue_cents)
                    && *ramp_months <= 36
            }
            Lever::ChangePrices { change_bp, .. } => (-9_000..=10_000).contains(change_bp),
            Lever::Promotion {
                change_bp,
                cost_cents,
                months,
                ..
            } => {
                (-9_000..=10_000).contains(change_bp)
                    && money(*cost_cents)
                    && (1..=36).contains(months)
            }
            Lever::LoseClient {
                name,
                monthly_revenue_cents,
                ..
            } => name.chars().count() <= MAX_NAME && money(*monthly_revenue_cents),
            Lever::OpenLocation {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                ramp_months,
                funding,
                ..
            }
            | Lever::LaunchLine {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                ramp_months,
                funding,
                ..
            } => {
                name.chars().count() <= MAX_NAME
                    && money(*upfront_cents)
                    && money(*monthly_revenue_cents)
                    && money(*monthly_cost_cents)
                    && *ramp_months <= 36
                    && funding_ok(*upfront_cents, funding)
            }
        };
        if ok {
            Ok(())
        } else {
            bad("a lever has an amount, rate or term out of range")
        }
    }
}

/// Share of the full effect reached in month `m` (1-based), in parts per 1000.
fn ramp(m: u32, start: u32, months: u32) -> i64 {
    if m < start {
        0
    } else if months == 0 {
        1000
    } else {
        (i64::from(m - start + 1) * 1000 / i64::from(months)).min(1000)
    }
}

/// The level monthly payment of a loan.
pub fn payment(principal: i64, rate_bp: i64, months: u32) -> i64 {
    if principal == 0 || months == 0 {
        return 0;
    }
    if rate_bp == 0 {
        return (principal + i64::from(months) - 1) / i64::from(months);
    }
    let r = rate_bp as f64 / 10_000.0 / 12.0;
    let p = principal as f64 * r / (1.0 - (1.0 + r).powi(-(months as i32)));
    p.round() as i64
}

/// The current pace, cash today, the floor and existing loan payments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Base {
    pub monthly_revenue_cents: i64,
    pub monthly_expense_cents: i64,
    pub cash_cents: i64,
    pub floor_cents: Option<i64>,
    pub loan_payments_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Month {
    pub cash_cents: i64,
    pub pace_cash_cents: i64,
    pub profit_cents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub months: Vec<Month>,
    pub profit_year1_cents: i64,
    pub profit_3y_cents: i64,
    pub pace_profit_year1_cents: i64,
    pub pace_profit_3y_cents: i64,
    pub lowest_cash_cents: i64,
    /// 1-based.
    pub lowest_month: u32,
    pub floor_cents: Option<i64>,
    pub interest_cents: i64,
    pub loan_owed_cents: i64,
    /// First month the scenario's cash is back at or above the current pace
    /// after the change; None if it never is within 36 months.
    pub pays_back_month: Option<u32>,
    pub base: Base,
}

/// Projects levers on top of the base. Pure.
pub fn project(base: &Base, levers: &[Lever]) -> Outcome {
    let mut cash = base.cash_cents;
    let mut pace = base.cash_cents;
    let mut loans: Vec<(i64, i64, i64, u32)> = Vec::new(); // balance, rate, payment, start
    let mut interest_total = 0i64;
    let mut months = Vec::with_capacity(MONTHS);
    let (mut p1, mut p3, mut pace1, mut pace3) = (0, 0, 0, 0);
    let first_start = levers.iter().map(Lever::start).min().unwrap_or(1);
    for m in 1..=MONTHS as u32 {
        let pace_profit = base.monthly_revenue_cents - base.monthly_expense_cents;
        let mut revenue = base.monthly_revenue_cents;
        let mut expense = base.monthly_expense_cents;
        let mut upfront = 0i64;
        let mut drawn = 0i64;
        let mut price_bp = 0i64;
        for l in levers {
            match l {
                Lever::Hire {
                    count,
                    monthly_cost_cents,
                    monthly_revenue_cents,
                    start_month,
                    ramp_months,
                    ..
                } => {
                    if m >= *start_month {
                        expense += monthly_cost_cents * i64::from(*count);
                        revenue += monthly_revenue_cents
                            * i64::from(*count)
                            * ramp(m, *start_month, *ramp_months)
                            / 1000;
                    }
                }
                Lever::ChangePrices {
                    change_bp,
                    start_month,
                } => {
                    if m >= *start_month {
                        price_bp += change_bp;
                    }
                }
                Lever::Promotion {
                    change_bp,
                    cost_cents,
                    start_month,
                    months: n,
                } => {
                    if m >= *start_month && m < start_month + n {
                        price_bp += change_bp;
                        expense += cost_cents;
                    }
                }
                Lever::LoseClient {
                    monthly_revenue_cents,
                    start_month,
                    ..
                } => {
                    if m >= *start_month {
                        revenue -= monthly_revenue_cents;
                    }
                }
                Lever::OpenLocation {
                    upfront_cents,
                    monthly_revenue_cents,
                    monthly_cost_cents,
                    start_month,
                    ramp_months,
                    funding,
                    ..
                }
                | Lever::LaunchLine {
                    upfront_cents,
                    monthly_revenue_cents,
                    monthly_cost_cents,
                    start_month,
                    ramp_months,
                    funding,
                    ..
                } => {
                    if m == *start_month {
                        upfront += upfront_cents;
                        drawn += funding.loan_cents;
                        if funding.loan_cents > 0 {
                            loans.push((
                                funding.loan_cents,
                                funding.rate_bp,
                                payment(funding.loan_cents, funding.rate_bp, funding.term_months),
                                m,
                            ));
                        }
                    }
                    if m >= *start_month {
                        let r = ramp(m, *start_month, *ramp_months);
                        revenue += monthly_revenue_cents * r / 1000;
                        expense += monthly_cost_cents * r / 1000;
                    }
                }
            }
        }
        revenue += base.monthly_revenue_cents * price_bp / 10_000;
        // New loans: interest is an expense, principal only cash.
        let mut principal = 0i64;
        let mut interest = 0i64;
        for (balance, rate, pay, start) in loans.iter_mut() {
            if m <= *start || *balance <= 0 {
                continue;
            }
            let i = *balance * *rate / 10_000 / 12;
            let p = (*pay - i).clamp(0, *balance);
            *balance -= p;
            interest += i;
            principal += p;
        }
        interest_total += interest;
        let profit = revenue - expense - interest;
        cash += profit - principal - upfront + drawn - base.loan_payments_cents;
        pace += pace_profit - base.loan_payments_cents;
        if m <= 12 {
            p1 += profit;
            pace1 += pace_profit;
        }
        p3 += profit;
        pace3 += pace_profit;
        months.push(Month {
            cash_cents: cash,
            pace_cash_cents: pace,
            profit_cents: profit,
        });
    }
    // Pays for itself: the first month from which cash stays at or above the pace.
    let pays_back = if levers.is_empty() {
        None
    } else {
        let mut since = None;
        for (i, mo) in months.iter().enumerate().skip(first_start as usize - 1) {
            if mo.cash_cents >= mo.pace_cash_cents {
                since.get_or_insert(i as u32 + 1);
            } else {
                since = None;
            }
        }
        since
    };
    let lowest = months
        .iter()
        .enumerate()
        .min_by_key(|(_, mo)| mo.cash_cents)
        .map(|(i, mo)| (mo.cash_cents, i as u32 + 1))
        .unwrap_or((base.cash_cents, 1));
    Outcome {
        months,
        profit_year1_cents: p1,
        profit_3y_cents: p3,
        pace_profit_year1_cents: pace1,
        pace_profit_3y_cents: pace3,
        lowest_cash_cents: lowest.0,
        lowest_month: lowest.1,
        floor_cents: base.floor_cents,
        interest_cents: interest_total,
        loan_owed_cents: loans.iter().map(|l| l.0).sum(),
        pays_back_month: pays_back,
        base: base.clone(),
    }
}

/// The scope a scenario is about: a company, or the whole organization.
fn authorize(conn: &Connection, ctx: &Ctx, scope: i64) -> CoreResult<Vec<i64>> {
    let kind: Option<String> = conn
        .query_row(
            "SELECT kind FROM node WHERE id = ?1 AND status = 'active'",
            [scope],
            |r| r.get(0),
        )
        .optional()?;
    access::authorize(conn, ctx, cap::SCENARIO_PLAN, scope)?;
    match kind.as_deref() {
        Some("legal_entity") => Ok(vec![scope]),
        Some("organization") => Ok(conn
            .prepare_cached(
                "SELECT id FROM node WHERE kind = 'legal_entity' AND status = 'active' ORDER BY id",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?),
        _ => Err(CoreError::Invalid(
            "pick a company or the whole organization".into(),
        )),
    }
}

fn this_period(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let tz = crate::home::org_time_zone(conn)?;
    let d = localtime::local_date(now_ns, &tz);
    Ok(d[0..4].parse::<u32>().unwrap_or(0) * 100 + d[5..7].parse::<u32>().unwrap_or(0))
}

/// The month (YYYYMM) that is month 1 of a scenario: next month in the
/// organization's time zone. Ask uses it to turn "next spring" into a month.
pub fn first_month(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    Ok(next(this_period(conn, now_ns)?))
}

fn prev(p: u32) -> u32 {
    if p % 100 == 1 {
        (p / 100 - 1) * 100 + 12
    } else {
        p - 1
    }
}

fn next(p: u32) -> u32 {
    if p % 100 == 12 {
        (p / 100 + 1) * 100 + 1
    } else {
        p + 1
    }
}

/// The current pace for a scope: last three complete months, averaged.
pub fn base(conn: &Connection, ctx: &Ctx, scope: i64) -> CoreResult<Base> {
    let cos = authorize(conn, ctx, scope)?;
    let to = prev(this_period(conn, ctx.now_ns)?);
    let from = prev(prev(to));
    let mut b = Base::default();
    for id in &cos {
        let (rev, exp): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN a.account_type = 'revenue' THEN b.credit_cents - b.debit_cents END), 0),
                    COALESCE(SUM(CASE WHEN a.account_type = 'expense' THEN b.debit_cents - b.credit_cents END), 0)
             FROM balance b JOIN account a ON a.id = b.account_id
             WHERE b.legal_entity_id = ?1 AND b.period BETWEEN ?2 AND ?3",
            params![id, from, to],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        b.monthly_revenue_cents += rev / 3;
        b.monthly_expense_cents += exp / 3;
        b.cash_cents += crate::home::cash_of(conn, *id)?;
        let f: Option<i64> = conn
            .query_row(
                "SELECT cash_floor_cents FROM home_target WHERE node_id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(f) = f {
            b.floor_cents = Some(b.floor_cents.unwrap_or(0) + f);
        }
    }
    // Existing loans belong to the whole organization (decision 0013).
    if cos.len() > 1
        || conn.query_row(
            "SELECT kind = 'organization' FROM node WHERE id = ?1",
            [scope],
            |r| r.get::<_, bool>(0),
        )?
    {
        let tz = crate::home::org_time_zone(conn)?;
        let today = localtime::local_date(ctx.now_ns, &tz);
        b.loan_payments_cents = conn.query_row(
            "SELECT COALESCE(SUM(t.payment_cents), 0) FROM loan l JOIN loan_terms t ON t.loan_id = l.id
             WHERE l.archived = 0 AND l.balance_cents > 0 AND t.payment_cents IS NOT NULL
               AND t.effective_on = (SELECT max(effective_on) FROM loan_terms x
                                     WHERE x.loan_id = l.id AND x.effective_on <= ?1)",
            [&today],
            |r| r.get(0),
        )?;
    }
    Ok(b)
}

fn check_levers(levers: &[Lever]) -> CoreResult<()> {
    if levers.len() > MAX_LEVERS {
        return Err(CoreError::Invalid(format!(
            "use at most {MAX_LEVERS} levers"
        )));
    }
    levers.iter().try_for_each(Lever::check)
}

/// Runs levers for a scope without saving.
pub fn run(conn: &Connection, ctx: &Ctx, scope: i64, levers: &[Lever]) -> CoreResult<Outcome> {
    check_levers(levers)?;
    let b = base(conn, ctx, scope)?;
    Ok(project(&b, levers))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub id: i64,
    pub scope_id: i64,
    pub name: String,
    pub levers: Vec<Lever>,
    pub updated_by: String,
    pub updated_at_ns: u64,
}

fn load(conn: &Connection, id: i64) -> CoreResult<Saved> {
    let (scope_id, name, json, by, at): (i64, String, String, String, i64) = conn
        .query_row(
            "SELECT scope_id, name, levers_json, updated_by, updated_at_ns FROM scenario WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound("scenario".into()))?;
    let levers = serde_json::from_str(&json)
        .map_err(|e| CoreError::Invalid(format!("stored scenario: {e}")))?;
    Ok(Saved {
        id,
        scope_id,
        name,
        levers,
        updated_by: by,
        updated_at_ns: at as u64,
    })
}

/// Saves a new scenario or replaces one.
pub fn save(
    conn: &Connection,
    ctx: &Ctx,
    id: Option<i64>,
    scope: i64,
    name: &str,
    levers: &[Lever],
) -> CoreResult<i64> {
    authorize(conn, ctx, scope)?;
    check_levers(levers)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(CoreError::Invalid(format!(
            "name the scenario in up to {MAX_NAME} characters"
        )));
    }
    let json = serde_json::to_string(levers).map_err(|e| CoreError::Invalid(e.to_string()))?;
    let id = match id {
        Some(id) => {
            let old = load(conn, id)?;
            authorize(conn, ctx, old.scope_id)?;
            conn.execute(
                "UPDATE scenario SET scope_id = ?2, name = ?3, levers_json = ?4, updated_by = ?5, updated_at_ns = ?6
                 WHERE id = ?1",
                params![id, scope, name, json, ctx.actor, ctx.now_ns as i64],
            )?;
            id
        }
        None => {
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM scenario WHERE scope_id = ?1",
                [scope],
                |r| r.get(0),
            )?;
            if n >= MAX_SAVED {
                return Err(CoreError::Invalid(format!(
                    "keep at most {MAX_SAVED} scenarios; delete one first"
                )));
            }
            conn.execute(
                "INSERT INTO scenario (scope_id, name, levers_json, created_by, created_at_ns, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?4, ?5)",
                params![scope, name, json, ctx.actor, ctx.now_ns as i64],
            )?;
            conn.last_insert_rowid()
        }
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("scenario.save")
            .node(scope)
            .record(&format!("scenario:{id}")),
    )?;
    Ok(id)
}

pub fn delete(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let s = load(conn, id)?;
    authorize(conn, ctx, s.scope_id)?;
    conn.execute("DELETE FROM scenario WHERE id = ?1", [id])?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("scenario.delete")
            .node(s.scope_id)
            .record(&format!("scenario:{id}")),
    )?;
    Ok(())
}

/// Saved scenarios for a scope, each with its outcome, newest first.
pub fn list(conn: &Connection, ctx: &Ctx, scope: i64) -> CoreResult<Vec<(Saved, Outcome)>> {
    let b = base(conn, ctx, scope)?;
    let ids: Vec<i64> = conn
        .prepare_cached(
            "SELECT id FROM scenario WHERE scope_id = ?1 ORDER BY updated_at_ns DESC, id DESC",
        )?
        .query_map([scope], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    ids.into_iter()
        .map(|id| {
            let s = load(conn, id)?;
            let o = project(&b, &s.levers);
            Ok((s, o))
        })
        .collect()
}

/// Starts a draft budget for a place from a scenario: last year's actuals at
/// the place, with revenue and expense accounts scaled month by month by the
/// scenario against the current pace. It still needs the owner's approval.
pub fn to_budget(conn: &Connection, ctx: &Ctx, id: i64, unit: i64, year: u32) -> CoreResult<i64> {
    let s = load(conn, id)?;
    let cos = authorize(conn, ctx, s.scope_id)?;
    let company: Option<i64> = conn
        .query_row(
            "SELECT legal_entity_id FROM node WHERE id = ?1",
            [unit],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if !company.is_some_and(|c| cos.contains(&c)) {
        return Err(CoreError::Invalid(
            "pick a place in the scenario's company".into(),
        ));
    }
    let b = base(conn, ctx, s.scope_id)?;
    let o = project(&b, &s.levers);
    let budget = crate::budgets::start(conn, ctx, unit, year)?;
    crate::budgets::fill_from_last_year(conn, ctx, budget, 0)?;
    // Month 1 of the scenario is next month.
    let mut p = next(this_period(conn, ctx.now_ns)?);
    let mut month_of = std::collections::BTreeMap::new();
    for m in 0..MONTHS {
        month_of.insert(p, m);
        p = next(p);
    }
    let pace_rev = b.monthly_revenue_cents.max(1);
    let pace_exp = b.monthly_expense_cents.max(1);
    let lines: Vec<(i64, u32, i64, bool)> = conn
        .prepare_cached(
            "SELECT l.account_id, l.period, l.amount_cents, a.account_type = 'revenue'
             FROM budget_line l JOIN account a ON a.id = l.account_id WHERE l.budget_id = ?1",
        )?
        .query_map([budget], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    // Scenario revenue and expense for a month, from profit change against pace.
    let single = project(&b, &[]);
    let mut cells = Vec::new();
    for (account, period, amount, revenue) in lines {
        let Some(&m) = month_of.get(&period) else {
            continue;
        };
        let delta = o.months[m].profit_cents - single.months[m].profit_cents;
        // Put a profit gain on revenue and a loss on expenses, in proportion.
        let factor_bp = if revenue {
            10_000 + (delta.max(0) as i128 * 10_000 / pace_rev as i128) as i64
        } else {
            10_000 + ((-delta).max(0) as i128 * 10_000 / pace_exp as i128) as i64
        };
        let scaled = (i128::from(amount) * i128::from(factor_bp) / 10_000 / 100 * 100) as i64;
        cells.push(crate::budgets::Cell {
            account_id: account,
            period,
            amount_cents: scaled.clamp(0, crate::budgets::MAX_CENTS),
        });
    }
    crate::budgets::save(conn, ctx, budget, &cells)?;
    conn.execute(
        "UPDATE budget SET note = ?2 WHERE id = ?1",
        params![
            budget,
            format!("Started from the what-if scenario \"{}\"", s.name)
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("scenario.to_budget")
            .node(unit)
            .record(&format!("scenario:{id}"))
            .after(format!("budget:{budget}").as_bytes()),
    )?;
    Ok(budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, ACCOUNTANT, CONTROLLER, MANAGER, OWNER};

    fn base0() -> Base {
        Base {
            monthly_revenue_cents: 10_000_000,
            monthly_expense_cents: 8_000_000,
            cash_cents: 5_000_000,
            floor_cents: Some(2_500_000),
            loan_payments_cents: 0,
        }
    }

    #[test]
    fn current_pace_is_flat() {
        let o = project(&base0(), &[]);
        assert_eq!(o.months[35].cash_cents, 5_000_000 + 36 * 2_000_000);
        assert_eq!(o.profit_year1_cents, 24_000_000);
        assert_eq!(o.pays_back_month, None);
    }

    #[test]
    fn loan_payment_amortizes() {
        assert_eq!(payment(9_000_000, 850, 60), 184_649);
        assert_eq!(payment(1_200, 0, 12), 100);
    }

    #[test]
    fn a_third_location_half_on_a_loan() {
        let lever = Lever::OpenLocation {
            name: "Third".into(),
            upfront_cents: 18_000_000,
            monthly_revenue_cents: 6_000_000,
            monthly_cost_cents: 4_500_000,
            start_month: 4,
            ramp_months: 18,
            funding: Funding {
                loan_cents: 9_000_000,
                rate_bp: 850,
                term_months: 60,
            },
        };
        let o = project(&base0(), &[lever]);
        // The build-out dips cash below the pace, then it catches up.
        assert!(o.lowest_cash_cents < o.months[2].cash_cents);
        assert!(o.interest_cents > 0);
        assert!(o.loan_owed_cents > 0 && o.loan_owed_cents < 9_000_000);
        assert!(o.months[3].cash_cents < o.months[3].pace_cash_cents);
        assert!(o.profit_3y_cents > o.pace_profit_3y_cents);
        match o.pays_back_month {
            Some(m) => assert!(m > 4, "{m}"),
            None => assert!(o.months[35].cash_cents < o.months[35].pace_cash_cents),
        }
    }

    #[test]
    fn a_price_rise_pays_back_at_once() {
        let o = project(
            &base0(),
            &[Lever::ChangePrices {
                change_bp: 420,
                start_month: 2,
            }],
        );
        assert_eq!(o.pays_back_month, Some(2));
        assert_eq!(o.months[1].profit_cents, 2_000_000 + 420_000);
    }

    #[test]
    fn rejects_bad_levers() {
        let bad = Lever::LaunchLine {
            name: "x".into(),
            upfront_cents: 100,
            monthly_revenue_cents: 0,
            monthly_cost_cents: 0,
            start_month: 1,
            ramp_months: 0,
            funding: Funding {
                loan_cents: 200,
                rate_bp: 500,
                term_months: 12,
            },
        };
        assert!(bad.check().is_err());
        assert!(Lever::ChangePrices {
            change_bp: 0,
            start_month: 0
        }
        .check()
        .is_err());
    }

    #[test]
    fn save_compare_and_start_a_budget() {
        let s = sample();
        let c = &s.conn;
        let levers = vec![Lever::ChangePrices {
            change_bp: 500,
            start_month: 1,
        }];
        let id = save(c, &ctx(OWNER), None, s.company_a, "Prices up 5%", &levers).unwrap();
        // The finance controller plans too; the accountant and manager don't.
        save(
            c,
            &ctx(CONTROLLER),
            None,
            s.company_a,
            "Hire two",
            &[Lever::Hire {
                title: "Therapist".into(),
                count: 2,
                monthly_cost_cents: 500_000,
                monthly_revenue_cents: 900_000,
                start_month: 2,
                ramp_months: 3,
            }],
        )
        .unwrap();
        assert!(save(c, &ctx(ACCOUNTANT), None, s.company_a, "x", &levers).is_err());
        assert!(list(c, &ctx(MANAGER), s.company_a).is_err());
        let all = list(c, &ctx(OWNER), s.company_a).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            all.iter().find(|(x, _)| x.id == id).unwrap().0.levers,
            levers
        );
        // Starting a budget makes a draft and never touches the books.
        let journals_before: i64 = c
            .query_row("SELECT COUNT(*) FROM journal", [], |r| r.get(0))
            .unwrap();
        let later = Ctx {
            actor: OWNER.into(),
            now_ns: 1_825_848_000 * 1_000_000_000,
        };
        let b = to_budget(c, &later, id, s.location_1, 2028).unwrap();
        let v = crate::budgets::get(c, &later, b).unwrap();
        assert_eq!(v.version.status, crate::budgets::Status::Draft);
        assert!(v.version.note.contains("Prices up 5%"));
        let journals_after: i64 = c
            .query_row("SELECT COUNT(*) FROM journal", [], |r| r.get(0))
            .unwrap();
        assert_eq!(journals_before, journals_after);
        delete(c, &ctx(OWNER), id).unwrap();
        assert_eq!(list(c, &ctx(OWNER), s.company_a).unwrap().len(), 1);
        // The budget stays.
        assert!(crate::budgets::get(c, &later, b).is_ok());
    }
}
