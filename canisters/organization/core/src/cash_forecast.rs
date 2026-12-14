//! 13-week cash forecast (#313; decision 0035, mockup board 33).
//!
//! Week 1 starts on this Monday. Known money in and out are open client
//! invoices and unpaid bills by due date (overdue ones in week 1) and, for the
//! whole organization, loan payments. The approved budget fills the rest: each
//! month's budget is spread over its days in last year's daily pattern (or
//! evenly without history), and a week's budget-filled amount is that week's
//! budget less what is already known. Without an approved budget the forecast
//! is the Release 1 known-items outlook and says so. The range comes from how
//! far actual net cash strayed from the budget over the last 12 months. It
//! reads the books; it never changes them.

use crate::access::{self, cap};
use crate::{localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

pub const WEEKS: usize = 13;
/// Months of budget history needed before a range is shown.
pub const MIN_RANGE_MONTHS: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Week {
    /// The Monday that starts it (YYYY-MM-DD).
    pub start: String,
    pub known_in_cents: i64,
    pub budget_in_cents: i64,
    pub known_out_cents: i64,
    pub budget_out_cents: i64,
    pub cash_end_cents: i64,
    /// The range, when there is enough history.
    pub low_end_cents: Option<i64>,
    pub high_end_cents: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forecast {
    pub cash_today_cents: i64,
    pub weeks: Vec<Week>,
    /// False: no approved budget covers these weeks; known items only.
    pub with_budget: bool,
    /// Months of budget history behind the range; below `MIN_RANGE_MONTHS` there is no range.
    pub range_months: u32,
    pub floor_cents: Option<i64>,
    /// First week (0-based) whose low case (or expected, without a range) is under the floor.
    pub under_floor_week: Option<usize>,
    /// Lowest expected cash and its week.
    pub lowest_cents: i64,
    pub lowest_week: usize,
}

fn companies(conn: &Connection, ctx: &Ctx, company: Option<i64>) -> CoreResult<Vec<(i64, String)>> {
    let all: Vec<(i64, String)> = conn
        .prepare_cached(
            "SELECT id, time_zone FROM node WHERE kind = 'legal_entity' AND status = 'active' ORDER BY id",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let can = |id: i64| {
        access::allows(conn, ctx, cap::LEDGER_READ, id)
            || access::allows(conn, ctx, cap::BUDGET_APPROVE, id)
    };
    match company {
        Some(c) => {
            let row = all.into_iter().find(|(id, _)| *id == c);
            match row {
                Some(r) if can(c) => Ok(vec![r]),
                Some(_) => Err(CoreError::Denied(
                    "you can't see this company's cash".into(),
                )),
                None => Err(CoreError::Invalid("pick a company".into())),
            }
        }
        None => {
            let mine: Vec<_> = all.into_iter().filter(|(id, _)| can(*id)).collect();
            if mine.is_empty() {
                return Err(CoreError::Denied("you can't see any company's cash".into()));
            }
            Ok(mine)
        }
    }
}

fn period_of_day(day: i64) -> u32 {
    let (y, m, _) = localtime::civil_from_days(day);
    y as u32 * 100 + m
}

fn date_of(day: i64) -> String {
    let (y, m, d) = localtime::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn week_index(start: i64, day: Option<i64>) -> usize {
    match day {
        Some(d) if d > start => (((d - start) / 7) as usize).min(WEEKS - 1),
        _ => 0,
    }
}

/// Last year's daily revenue and expense activity, by day number.
fn daily_pattern(
    conn: &Connection,
    company: i64,
    from: i64,
    to: i64,
) -> CoreResult<BTreeMap<i64, (i64, i64)>> {
    let rows: Vec<(String, i64, i64)> = conn
        .prepare_cached(
            "SELECT j.entry_date,
                    COALESCE(SUM(CASE WHEN a.account_type = 'revenue' THEN l.credit_cents - l.debit_cents END), 0),
                    COALESCE(SUM(CASE WHEN a.account_type = 'expense' THEN l.debit_cents - l.credit_cents END), 0)
             FROM journal j JOIN journal_line l ON l.journal_id = j.id
             JOIN account a ON a.id = l.account_id
             WHERE j.legal_entity_id = ?1 AND j.status = 'posted'
               AND j.entry_date BETWEEN ?2 AND ?3
             GROUP BY j.entry_date",
        )?
        .query_map(params![company, date_of(from), date_of(to)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(d, i, o)| localtime::day_number(&d).map(|n| (n, (i.max(0), o.max(0)))))
        .collect())
}

/// Approved budget money in and out by month, over every place of a company.
fn budget_months(
    conn: &Connection,
    company: i64,
    from: u32,
    to: u32,
) -> CoreResult<BTreeMap<u32, (i64, i64)>> {
    let rows: Vec<(u32, i64, i64)> = conn
        .prepare_cached(
            "SELECT l.period,
                    COALESCE(SUM(CASE WHEN a.account_type = 'revenue' THEN l.amount_cents END), 0),
                    COALESCE(SUM(CASE WHEN a.account_type = 'expense' THEN l.amount_cents END), 0)
             FROM budget_line l JOIN budget b ON b.id = l.budget_id
             JOIN node n ON n.id = b.unit_id JOIN account a ON a.id = l.account_id
             WHERE n.legal_entity_id = ?1 AND b.status = 'approved' AND l.period BETWEEN ?2 AND ?3
             GROUP BY l.period",
        )?
        .query_map(params![company, from, to], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows.into_iter().map(|(p, i, o)| (p, (i, o))).collect())
}

/// Mean monthly gap between actual and budgeted net over the last 12 full
/// months that had an approved budget, and how many months there were.
fn history_error(conn: &Connection, company: i64, this_month: u32) -> CoreResult<(i64, u32)> {
    let to = prev_period(this_month);
    let mut from = this_month;
    for _ in 0..12 {
        from = prev_period(from);
    }
    let budget = budget_months(conn, company, from, to)?;
    let mut total = 0i128;
    let mut n = 0u32;
    for (period, (b_in, b_out)) in budget {
        let (a_in, a_out): (i64, i64) = conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN a.account_type = 'revenue' THEN b.credit_cents - b.debit_cents END), 0),
                    COALESCE(SUM(CASE WHEN a.account_type = 'expense' THEN b.debit_cents - b.credit_cents END), 0)
             FROM balance b JOIN account a ON a.id = b.account_id
             WHERE b.legal_entity_id = ?1 AND b.period = ?2",
            params![company, period],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        total += i128::from(((a_in - a_out) - (b_in - b_out)).abs());
        n += 1;
    }
    Ok(if n == 0 {
        (0, 0)
    } else {
        ((total / i128::from(n)) as i64, n)
    })
}

fn prev_period(p: u32) -> u32 {
    if p % 100 == 1 {
        (p / 100 - 1) * 100 + 12
    } else {
        p - 1
    }
}

/// The forecast for one company, or every company the caller may see.
pub fn forecast(conn: &Connection, ctx: &Ctx, company: Option<i64>) -> CoreResult<Forecast> {
    let cos = companies(conn, ctx, company)?;
    let tz = match company {
        Some(_) => cos[0].1.clone(),
        None => crate::home::org_time_zone(conn)?,
    };
    let today = localtime::local_date(ctx.now_ns, &tz);
    let today_n = localtime::day_number(&today).unwrap_or(0);
    let start = today_n - localtime::weekday(today_n);
    let end = start + 7 * WEEKS as i64 - 1;

    let mut cash = 0i64;
    let mut known_in = [0i64; WEEKS];
    let mut known_out = [0i64; WEEKS];
    let mut budget_in = [0i64; WEEKS];
    let mut budget_out = [0i64; WEEKS];
    let mut with_budget = false;
    let mut error = 0i64;
    let mut range_months = u32::MAX;
    let mut floor: Option<i64> = None;

    for (id, _) in &cos {
        cash += crate::home::cash_of(conn, *id)?;
        let f: Option<i64> = conn
            .query_row(
                "SELECT cash_floor_cents FROM home_target WHERE node_id = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        if let Some(f) = f {
            floor = Some(floor.unwrap_or(0) + f);
        }
        let invoices: Vec<(Option<String>, i64)> = conn
            .prepare_cached(
                "SELECT due_date, total_cents - paid_cents - credited_cents FROM invoice
                 WHERE legal_entity_id = ?1 AND status = 'sent'
                   AND total_cents - paid_cents - credited_cents > 0",
            )?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (due, amt) in invoices {
            let wk = week_index(start, due.as_deref().and_then(localtime::day_number));
            if due
                .as_deref()
                .and_then(localtime::day_number)
                .is_none_or(|d| d <= end)
            {
                known_in[wk] += amt;
            }
        }
        let bills: Vec<(String, i64)> = conn
            .prepare_cached(
                "SELECT due_date, CASE kind WHEN 'credit' THEN -(total_cents - paid_cents)
                                            ELSE total_cents - paid_cents END
                 FROM bill WHERE legal_entity_id = ?1 AND status IN ('submitted', 'posted')
                   AND total_cents - paid_cents > 0",
            )?
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (due, amt) in bills {
            let d = localtime::day_number(&due);
            if d.is_none_or(|d| d <= end) {
                known_out[week_index(start, d)] += amt;
            }
        }

        // The budget, spread over the days from today in last year's pattern.
        let months = budget_months(conn, *id, period_of_day(start), period_of_day(end))?;
        if !months.is_empty() {
            with_budget = true;
        }
        let first = {
            let (y, m, _) = localtime::civil_from_days(start);
            localtime::days_from_civil(y, m, 1)
        };
        let last = {
            let (y, m, _) = localtime::civil_from_days(end);
            let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
            localtime::days_from_civil(ny, nm, 1) - 1
        };
        let pattern = daily_pattern(conn, *id, first - 364, last - 364)?;
        let mut month_weight: BTreeMap<u32, (i64, i64, i64)> = BTreeMap::new();
        for d in first..=last {
            let (i, o) = pattern.get(&(d - 364)).copied().unwrap_or((0, 0));
            let e = month_weight.entry(period_of_day(d)).or_default();
            e.0 += i;
            e.1 += o;
            e.2 += 1;
        }
        let mut b_in = [0i64; WEEKS];
        let mut b_out = [0i64; WEEKS];
        for d in today_n.max(start)..=end {
            let p = period_of_day(d);
            let Some((m_in, m_out)) = months.get(&p).copied() else {
                continue;
            };
            let (w_in, w_out, days) = month_weight[&p];
            let (pi, po) = pattern.get(&(d - 364)).copied().unwrap_or((0, 0));
            let share = |amount: i64, w: i64, total: i64| -> i64 {
                if total > 0 {
                    (i128::from(amount) * i128::from(w) / i128::from(total)) as i64
                } else {
                    amount / days
                }
            };
            let wk = ((d - start) / 7) as usize;
            b_in[wk] += share(m_in, pi, w_in);
            b_out[wk] += share(m_out, po, w_out);
        }
        for wk in 0..WEEKS {
            budget_in[wk] += b_in[wk];
            budget_out[wk] += b_out[wk];
        }
        let this_month = period_of_day(today_n);
        let (e, n) = history_error(conn, *id, this_month)?;
        error += e;
        range_months = range_months.min(n);
    }

    // Loan payments, for viewers of the whole organization's plans.
    if company.is_none() {
        let root: Option<i64> = conn
            .query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
                r.get(0)
            })
            .optional()?;
        if root.is_some_and(|r| access::allows(conn, ctx, cap::FINANCE_PLAN, r)) {
            let loans: Vec<(i64, String)> = conn
                .prepare_cached(
                    "SELECT t.payment_cents, t.effective_on FROM loan l
                     JOIN loan_terms t ON t.loan_id = l.id
                     WHERE l.archived = 0 AND l.balance_cents > 0 AND t.payment_cents IS NOT NULL
                       AND t.effective_on = (SELECT max(effective_on) FROM loan_terms x
                                             WHERE x.loan_id = l.id AND x.effective_on <= ?1)",
                )?
                .query_map([&today], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (pay, from) in loans {
                let dom: u32 = from
                    .get(8..10)
                    .and_then(|d| d.parse().ok())
                    .unwrap_or(1)
                    .min(28);
                for d in today_n..=end {
                    if localtime::civil_from_days(d).2 == dom {
                        known_out[((d - start) / 7) as usize] += pay;
                    }
                }
            }
        }
    }

    let range_months = if range_months == u32::MAX {
        0
    } else {
        range_months
    };
    let ranged = with_budget && range_months >= MIN_RANGE_MONTHS;
    let mut weeks = Vec::with_capacity(WEEKS);
    let cash_today = cash;
    let mut lowest = (cash, 0usize);
    let mut under = None;
    for wk in 0..WEEKS {
        let from_in = (budget_in[wk] - known_in[wk]).max(0);
        let from_out = (budget_out[wk] - known_out[wk]).max(0);
        cash += known_in[wk] + from_in - known_out[wk] - from_out;
        if cash < lowest.0 {
            lowest = (cash, wk);
        }
        // The gap grows with the months elapsed since today.
        let spread = ranged.then(|| (i128::from(error) * (wk as i128 + 1) * 7 / 30) as i64);
        let low = spread.map(|s| cash - s);
        if let Some(f) = floor {
            if under.is_none() && low.unwrap_or(cash) < f {
                under = Some(wk);
            }
        }
        weeks.push(Week {
            start: date_of(start + 7 * wk as i64),
            known_in_cents: known_in[wk],
            budget_in_cents: if with_budget { from_in } else { 0 },
            known_out_cents: known_out[wk],
            budget_out_cents: if with_budget { from_out } else { 0 },
            cash_end_cents: cash,
            low_end_cents: low,
            high_end_cents: spread.map(|s| cash + s),
        });
    }
    Ok(Forecast {
        cash_today_cents: cash_today,
        weeks,
        with_budget,
        range_months,
        floor_cents: floor,
        under_floor_week: under,
        lowest_cents: lowest.0,
        lowest_week: lowest.1,
    })
}

/// Bills due in a week (start date given), for the digest: vendor, amount, due date.
pub fn bills_in_week(
    conn: &Connection,
    company: i64,
    week_start: &str,
) -> CoreResult<Vec<(String, i64, String)>> {
    let end = localtime::add_days(week_start, 6).unwrap_or_default();
    Ok(conn
        .prepare_cached(
            "SELECT v.name, b.total_cents - b.paid_cents, b.due_date FROM bill b
             JOIN vendor v ON v.id = b.vendor_id
             WHERE b.legal_entity_id = ?1 AND b.kind = 'bill' AND b.status IN ('submitted', 'posted')
               AND b.total_cents - b.paid_cents > 0 AND b.due_date BETWEEN ?2 AND ?3
             ORDER BY b.due_date, v.name LIMIT 10",
        )?
        .query_map(params![company, week_start, end], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budgets::{self, Cell};
    use crate::fixture::{sample, MANAGER, OWNER, STAFF};

    /// Wednesday 2027-11-10, noon UTC.
    const NOW: u64 = 1_825_848_000 * 1_000_000_000;
    fn at(who: &str) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: NOW,
        }
    }
    fn account(c: &Connection, company: i64, code: &str) -> i64 {
        c.query_row(
            "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = ?2",
            params![company, code],
            |r| r.get(0),
        )
        .unwrap()
    }
    fn balance(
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
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (legal_entity_id, period, unit_id, account_id) DO UPDATE
             SET debit_cents = debit_cents + excluded.debit_cents, credit_cents = credit_cents + excluded.credit_cents",
            params![company, unit, account, period, debit, credit],
        )
        .unwrap();
    }
    /// An approved budget for Location 1: $30,000 sales and $21,000 expenses a month.
    fn approve(c: &Connection, s: &crate::fixture::Sample, year: u32) {
        let id = budgets::start(c, &at(MANAGER), s.location_1, year).unwrap();
        let sales = account(c, s.company_a, "4000");
        let rent = c
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND account_type = 'expense' ORDER BY code LIMIT 1",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        let cells: Vec<Cell> = budgets::periods(year, 1)
            .into_iter()
            .flat_map(|p| {
                [
                    Cell {
                        account_id: sales,
                        period: p,
                        amount_cents: 3_000_000,
                    },
                    Cell {
                        account_id: rent,
                        period: p,
                        amount_cents: 2_100_000,
                    },
                ]
            })
            .collect();
        budgets::save(c, &at(MANAGER), id, &cells).unwrap();
        budgets::submit(c, &at(MANAGER), id).unwrap();
        budgets::decide(c, &at(OWNER), id, true, "").unwrap();
    }

    #[test]
    fn known_items_only_without_a_budget() {
        let s = sample();
        let c = &s.conn;
        let f = forecast(c, &at(OWNER), Some(s.company_a)).unwrap();
        assert!(!f.with_budget);
        assert_eq!(f.weeks.len(), WEEKS);
        assert_eq!(f.weeks[0].start, "2027-11-08");
        assert!(f
            .weeks
            .iter()
            .all(|w| w.budget_in_cents == 0 && w.low_end_cents.is_none()));
        assert!(forecast(c, &at(STAFF), Some(s.company_a)).is_err());
    }

    #[test]
    fn fills_from_the_budget_with_a_range_and_warns_under_the_floor() {
        let s = sample();
        let c = &s.conn;
        approve(c, &s, 2027);
        approve(c, &s, 2028);
        let cash = account(c, s.company_a, "1000");
        let sales = account(c, s.company_a, "4000");
        balance(c, s.company_a, s.location_1, cash, 202710, 4_000_000, 0);
        // Actuals for Jan to Oct 2027: $2,000 below the budgeted net each month.
        for m in 1..=10 {
            balance(
                c,
                s.company_a,
                s.location_1,
                sales,
                202700 + m,
                0,
                2_800_000,
            );
        }
        let f = forecast(c, &at(OWNER), Some(s.company_a)).unwrap();
        assert!(f.with_budget);
        assert_eq!(f.range_months, 10);
        assert_eq!(f.cash_today_cents, 4_000_000);
        // Budget net is $9,000 a month; spread evenly without last year's activity.
        let w2 = &f.weeks[1];
        assert_eq!(w2.budget_in_cents, 3_000_000 * 7 / 30);
        assert!(w2.low_end_cents.unwrap() < w2.cash_end_cents);
        assert!(f.weeks[12].cash_end_cents > f.cash_today_cents);
        assert!(f.under_floor_week.is_none());
        crate::home::set_target(
            c,
            &at(OWNER),
            &crate::home::Target {
                node_id: s.company_a,
                target_margin_bp: None,
                cash_floor_cents: Some(4_000_000),
            },
        )
        .unwrap();
        let f = forecast(c, &at(OWNER), Some(s.company_a)).unwrap();
        assert_eq!(f.floor_cents, Some(4_000_000));
        assert!(f.under_floor_week.is_some());
        let h = crate::home::home(c, &at(OWNER)).unwrap();
        assert!(
            h.alerts.iter().any(|a| a
                .text
                .contains("could dip under the $40,000.00 floor in week")),
            "{:?}",
            h.alerts
        );
    }

    #[test]
    fn known_money_reduces_the_budget_fill() {
        assert_eq!(week_index(100, Some(90)), 0);
        assert_eq!(week_index(100, Some(115)), 2);
        assert_eq!(week_index(100, Some(1_000)), WEEKS - 1);
        assert_eq!(prev_period(202701), 202612);
    }
}
