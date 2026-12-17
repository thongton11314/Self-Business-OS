//! Past years (#74 part 3; design doc "Insights and growth tools", decision 0013
//! amending 0004): monthly P&L totals per location from before go-live, so
//! trends show up to 3 years from day one. Owner only (`finance.plan`). Used for
//! charts only: nothing here ever posts to the books. An upload replaces every
//! saved month; the owner can delete them at any time.

use crate::loans::root_for_plan;
use crate::{audit, ledger, CoreError, CoreResult, Ctx};
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet};

/// Up to 3 years of months.
pub const MAX_MONTHS: usize = 36;
pub const MAX_ROWS: usize = 5_000;

/// One month at one location. Costs are positive amounts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonthRow {
    /// YYYYMM.
    pub period: u32,
    pub node_id: i64,
    pub revenue_cents: i64,
    pub labor_cents: i64,
    pub rent_cents: i64,
    pub other_costs_cents: i64,
    pub customers: Option<i64>,
    pub staff: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct YearTotals {
    pub year: u32,
    pub months: u32,
    pub revenue_cents: i64,
    pub labor_cents: i64,
    pub rent_cents: i64,
    pub other_costs_cents: i64,
}

impl YearTotals {
    pub fn profit_cents(&self) -> i64 {
        self.revenue_cents - self.labor_cents - self.rent_cents - self.other_costs_cents
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub months: u32,
    pub first: Option<u32>,
    pub last: Option<u32>,
    pub years: Vec<YearTotals>,
}

const LINES: [&str; 4] = ["revenue", "labor", "rent", "other_costs"];

/// YYYYMM of a time, in UTC (days-to-civil, Howard Hinnant's algorithm).
pub fn period_at(now_ns: u64) -> u32 {
    let days = (now_ns / 86_400_000_000_000) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y * 100 + m) as u32
}

fn check_period(p: u32) -> CoreResult<()> {
    ledger::period_of(&format!("{:04}-{:02}-01", p / 100, p % 100)).map(|_| ())
}

fn check_rows(conn: &Connection, rows: &[MonthRow], now_ns: u64) -> CoreResult<()> {
    if rows.len() > MAX_ROWS {
        return Err(CoreError::Invalid(format!(
            "up to {MAX_ROWS} rows at a time"
        )));
    }
    let this_month = period_at(now_ns);
    let mut months = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for (i, r) in rows.iter().enumerate() {
        let at = || format!("row {}", i + 1);
        check_period(r.period)
            .map_err(|_| CoreError::Invalid(format!("{}: months are YYYYMM", at())))?;
        if r.period >= this_month {
            return Err(CoreError::Invalid(format!(
                "{}: past years are months before this one",
                at()
            )));
        }
        let kind: Option<String> = conn
            .query_row("SELECT kind FROM node WHERE id = ?1", [r.node_id], |x| {
                x.get(0)
            })
            .ok();
        if !matches!(
            kind.as_deref(),
            Some("location" | "head_office" | "holding_office")
        ) {
            return Err(CoreError::Invalid(format!(
                "{}: pick a location or office",
                at()
            )));
        }
        for c in [
            r.revenue_cents,
            r.labor_cents,
            r.rent_cents,
            r.other_costs_cents,
        ] {
            if !(0..=ledger::MAX_LINE_CENTS).contains(&c) {
                return Err(CoreError::Invalid(format!(
                    "{}: amounts are $0 to $1,000,000,000",
                    at()
                )));
            }
        }
        if r.customers.is_some_and(|c| !(0..=10_000_000).contains(&c))
            || r.staff.is_some_and(|c| !(0..=100_000).contains(&c))
        {
            return Err(CoreError::Invalid(format!("{}: counts look wrong", at())));
        }
        if !seen.insert((r.period, r.node_id)) {
            return Err(CoreError::Invalid(format!(
                "{}: that month and location appear twice",
                at()
            )));
        }
        months.insert(r.period);
    }
    if months.len() > MAX_MONTHS {
        return Err(CoreError::Invalid(format!(
            "up to {MAX_MONTHS} months (3 years)"
        )));
    }
    Ok(())
}

/// Replaces every saved month with `rows`. Owner only; audited.
pub fn replace(conn: &Connection, ctx: &Ctx, rows: &[MonthRow]) -> CoreResult<Summary> {
    let root = root_for_plan(conn, ctx)?;
    check_rows(conn, rows, ctx.now_ns)?;
    let before = summarize(conn)?;
    conn.execute("DELETE FROM past_month", [])?;
    conn.execute("DELETE FROM past_month_counts", [])?;
    {
        let mut ins = conn.prepare_cached(
            "INSERT INTO past_month (period, node_id, line, amount_cents) VALUES (?1, ?2, ?3, ?4)",
        )?;
        let mut counts = conn.prepare_cached(
            "INSERT INTO past_month_counts (period, node_id, customers, staff) VALUES (?1, ?2, ?3, ?4)",
        )?;
        for r in rows {
            let amounts = [
                r.revenue_cents,
                r.labor_cents,
                r.rent_cents,
                r.other_costs_cents,
            ];
            for (line, a) in LINES.iter().zip(amounts) {
                ins.execute(rusqlite::params![r.period, r.node_id, line, a])?;
            }
            if r.customers.is_some() || r.staff.is_some() {
                counts.execute(rusqlite::params![r.period, r.node_id, r.customers, r.staff])?;
            }
        }
    }
    let after = summarize(conn)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("past_years.replace")
            .node(root)
            .record("past_years")
            .before(format!("{before:?}").as_bytes())
            .after(format!("{after:?}").as_bytes()),
    )?;
    Ok(after)
}

/// Deletes every saved month. Owner only; audited.
pub fn clear(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    replace(conn, ctx, &[]).map(|_| ())
}

/// How many months are saved and the totals per calendar year.
pub fn summary(conn: &Connection, ctx: &Ctx) -> CoreResult<Summary> {
    root_for_plan(conn, ctx)?;
    summarize(conn)
}

fn summarize(conn: &Connection) -> CoreResult<Summary> {
    let mut stmt = conn.prepare_cached(
        "SELECT period, line, SUM(amount_cents) FROM past_month GROUP BY period, line ORDER BY period",
    )?;
    let mut years: BTreeMap<u32, YearTotals> = BTreeMap::new();
    let mut months = BTreeSet::new();
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, u32>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (period, line, sum) = row?;
        months.insert(period);
        let y = years.entry(period / 100).or_insert_with(|| YearTotals {
            year: period / 100,
            ..Default::default()
        });
        match line.as_str() {
            "revenue" => y.revenue_cents += sum,
            "labor" => y.labor_cents += sum,
            "rent" => y.rent_cents += sum,
            _ => y.other_costs_cents += sum,
        }
    }
    for y in years.values_mut() {
        y.months = months.iter().filter(|p| *p / 100 == y.year).count() as u32;
    }
    Ok(Summary {
        months: months.len() as u32,
        first: months.first().copied(),
        last: months.last().copied(),
        years: years.into_values().collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    /// 2026-12-11; the fixture's NOW is in 1970, before any valid month.
    const DEC_2026: u64 = 1_797_000_000_000_000_000;

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: DEC_2026,
        }
    }

    fn row(s: &Sample, period: u32) -> MonthRow {
        MonthRow {
            period,
            node_id: s.location_1,
            revenue_cents: 10_000_000,
            labor_cents: 4_000_000,
            rent_cents: 1_000_000,
            other_costs_cents: 2_000_000,
            customers: Some(400),
            staff: None,
        }
    }

    #[test]
    fn the_fixture_month_is_known() {
        assert_eq!(period_at(DEC_2026), 202612);
        assert_eq!(period_at(0), 197001);
        assert_eq!(period_at(NOW), 197001);
    }

    #[test]
    fn upload_replaces_months_and_never_touches_the_books() {
        let s = sample();
        let o = at(OWNER);
        let journals = |c: &Connection| -> i64 {
            c.query_row("SELECT COUNT(*) FROM journal", [], |r| r.get(0))
                .unwrap()
        };
        let before = journals(&s.conn);
        let sum = replace(
            &s.conn,
            &o,
            &[row(&s, 202512), row(&s, 202601), row(&s, 202602)],
        )
        .unwrap();
        assert_eq!(sum.months, 3);
        assert_eq!((sum.first, sum.last), (Some(202512), Some(202602)));
        assert_eq!(sum.years.len(), 2);
        assert_eq!(sum.years[1].revenue_cents, 20_000_000);
        assert_eq!(sum.years[1].profit_cents(), 6_000_000);
        assert_eq!(journals(&s.conn), before, "nothing posts to the books");
        // A second upload replaces the first.
        let sum = replace(&s.conn, &o, &[row(&s, 202605)]).unwrap();
        assert_eq!(sum.months, 1);
        clear(&s.conn, &o).unwrap();
        assert_eq!(summary(&s.conn, &o).unwrap().months, 0);
    }

    #[test]
    fn rows_are_checked() {
        let s = sample();
        let o = at(OWNER);
        assert!(
            replace(&s.conn, &o, &[row(&s, 202612)]).is_err(),
            "this month isn't past"
        );
        assert!(replace(&s.conn, &o, &[row(&s, 202613)]).is_err());
        let mut r = row(&s, 202601);
        r.node_id = s.company_a;
        assert!(
            replace(&s.conn, &o, &[r]).is_err(),
            "a company isn't a location"
        );
        assert!(replace(&s.conn, &o, &[row(&s, 202601), row(&s, 202601)]).is_err());
        let many: Vec<_> = (0..37)
            .map(|i| row(&s, 202301 + (i / 12) * 100 + i % 12))
            .collect();
        assert!(replace(&s.conn, &o, &many).is_err(), "more than 36 months");
        let mut r = row(&s, 202601);
        r.rent_cents = -1;
        assert!(replace(&s.conn, &o, &[r]).is_err());
    }

    #[test]
    fn only_the_owner() {
        let s = sample();
        // The owner and Global Admins (0088).
        assert!(summary(&s.conn, &at(ADMIN)).is_ok());
        assert!(matches!(
            summary(&s.conn, &at(MANAGER)),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            replace(&s.conn, &at(MANAGER), &[row(&s, 202601)]),
            Err(CoreError::Denied(_))
        ));
    }
}
