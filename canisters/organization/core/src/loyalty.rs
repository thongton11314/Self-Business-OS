//! Loyalty measures and at-risk customers (#94; decisions 0014 and 0016, design
//! doc "Customers and sales, B2C", mockup board 16), and customers per year for
//! Insights (#99).
//!
//! Worked out from point-of-sale orders linked to customer records, once a day
//! by the hourly timer ([`refresh`]) for the organization, each company and each
//! office or location, and kept in `loyalty_*` tables, so a screen reads a few
//! rows instead of every sale. Before the first run a screen works it out live.
//! A visit is one customer on one business day at the places in scope. Managers
//! and the owner (`customers.contact` at the place, its company or the
//! organization). Erased customers are left out. The at-risk export carries
//! contact details and is audited.
//!
//! Definitions (design doc, "Loyalty measures"):
//! - Repeat rate: of customers who visited between 180 and 91 days ago, the share
//!   who came back within 90 days of that visit. The same figure a year earlier is
//!   returned for comparison.
//! - Visits per customer and average sale: the last 365 days.
//! - Lifetime value: average spend per customer since their first visit.
//! - At risk: at least 3 visits, and more than twice their usual gap (the median
//!   days between visits) since the last one, within the last year. Cancellations
//!   come with booking in Release 2.
//! - New versus returning: per month for the last 12, new means the first visit
//!   in scope was that month.

use crate::access::{self, cap};
use crate::reports::Scope;
use crate::{audit, localtime, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::BTreeMap;

/// Days a visit has to bring a customer back to count as a repeat.
pub const REPEAT_DAYS: i64 = 90;
/// At-risk customers listed on screen (the export has them all).
pub const AT_RISK_SHOWN: u32 = 200;
/// Visits needed before a customer has a usual gap.
const MIN_VISITS: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonthMix {
    /// YYYYMM.
    pub period: u32,
    pub new: u32,
    pub returning: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AtRisk {
    pub customer_id: i64,
    pub first_name: String,
    pub last_initial: String,
    pub home_unit_id: Option<i64>,
    pub last_visit: String,
    pub days_since: u32,
    pub usual_gap_days: u32,
    pub visits: u32,
    pub lifetime_cents: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Customers seen in the 90-day base window, and how many came back.
    pub repeat_base: u32,
    pub repeat_returned: u32,
    /// The same, a year earlier.
    pub repeat_base_prior: u32,
    pub repeat_returned_prior: u32,
    /// Last 365 days: customers with a visit, and their visits.
    pub customers_12m: u32,
    pub visits_12m: u32,
    /// Last 365 days: every sale in scope, with or without a customer.
    pub orders_12m: u32,
    pub sales_12m_cents: i64,
    /// All time: customers with a visit, and what they spent.
    pub customers_all: u32,
    pub lifetime_cents: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loyalty {
    /// The organization, company or place these are for.
    pub node_id: i64,
    /// The day the figures were worked out for.
    pub as_of: String,
    /// Worked out for this request (the timer hasn't run yet).
    pub live: bool,
    pub counts: Counts,
    pub months: Vec<MonthMix>,
    /// Every at-risk customer counted; `at_risk` lists the top by lifetime spend.
    pub at_risk_total: u32,
    pub at_risk: Vec<AtRisk>,
}

/// One at-risk customer with contact details, for the manager's export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtRiskContact {
    pub risk: AtRisk,
    pub last_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub consent_marketing: bool,
}

fn org_today(conn: &Connection, now_ns: u64) -> CoreResult<String> {
    let tz: Option<String> = conn
        .query_row(
            "SELECT time_zone FROM node WHERE kind = 'organization'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(localtime::local_date(
        now_ns,
        tz.as_deref().unwrap_or("UTC"),
    ))
}

/// The node a scope stands for and every office or location under it.
fn scope_units(conn: &Connection, scope: Scope) -> CoreResult<(i64, Vec<i64>)> {
    let ids = |sql: &str, p: Option<i64>| -> CoreResult<Vec<i64>> {
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map([p], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    };
    match scope {
        Scope::Organization => {
            let root =
                org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
            let units = ids(
                "SELECT id FROM node WHERE kind NOT IN ('organization', 'legal_entity')
                   AND ?1 IS NULL ORDER BY id",
                None,
            )?;
            Ok((root, units))
        }
        Scope::Company(id) => {
            let kind: Option<String> = conn
                .query_row("SELECT kind FROM node WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            if kind.as_deref() != Some("legal_entity") {
                return Err(CoreError::Invalid("pick a company".into()));
            }
            let units = ids(
                "SELECT id FROM node WHERE legal_entity_id = ?1
                   AND kind NOT IN ('organization', 'legal_entity') ORDER BY id",
                Some(id),
            )?;
            Ok((id, units))
        }
        Scope::Unit(id) => {
            let ok: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM node WHERE id = ?1
                   AND kind NOT IN ('organization', 'legal_entity'))",
                [id],
                |r| r.get(0),
            )?;
            if !ok {
                return Err(CoreError::Invalid("pick an office or location".into()));
            }
            Ok((id, vec![id]))
        }
    }
}

/// `customers.contact` at the scope (granted there or above it).
fn authorize(conn: &Connection, ctx: &Ctx, scope: Scope) -> CoreResult<(i64, Vec<i64>)> {
    let (node, units) = scope_units(conn, scope)?;
    access::authorize(conn, ctx, cap::CUSTOMERS_CONTACT, node)?;
    Ok((node, units))
}

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(", ")
}

/// Days of visits read one by one: the prior-year repeat window and a usual
/// gap need about 18 months; lifetime figures come from SQL totals instead.
const WINDOW_DAYS: i64 = 730;

/// Per customer: (day number, spend) per visit day in the window, oldest first.
type Visits = BTreeMap<i64, Vec<(i64, i64)>>;

/// Per customer, all time: (first visit day number, visit days, spend).
type Lifetimes = BTreeMap<i64, (i64, u32, i64)>;

const VISITS_FROM: &str = "FROM pos_order o
         JOIN customer_link l ON l.customer_ref = o.customer_ref
         JOIN customer c ON c.id = l.customer_id
         WHERE c.erased_at_ns IS NULL";

fn unit_values(units: &[i64]) -> impl Iterator<Item = rusqlite::types::Value> + '_ {
    units.iter().map(|u| rusqlite::types::Value::from(*u))
}

fn visits(conn: &Connection, units: &[i64], from: &str) -> CoreResult<Visits> {
    let sql = format!(
        "SELECT l.customer_id, o.business_day, SUM(o.total_cents) {VISITS_FROM}
           AND o.business_day >= ? AND o.unit_id IN ({})
         GROUP BY l.customer_id, o.business_day
         ORDER BY l.customer_id, o.business_day",
        placeholders(units.len())
    );
    let mut stmt = conn.prepare(&sql)?;
    let args =
        std::iter::once(rusqlite::types::Value::from(from.to_string())).chain(unit_values(units));
    let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut out: Visits = BTreeMap::new();
    for row in rows {
        let (id, day, cents) = row?;
        if let Some(n) = localtime::day_number(&day) {
            out.entry(id).or_default().push((n, cents));
        }
    }
    Ok(out)
}

fn lifetimes(conn: &Connection, units: &[i64]) -> CoreResult<Lifetimes> {
    let sql = format!(
        "SELECT l.customer_id, MIN(o.business_day), COUNT(DISTINCT o.business_day),
                SUM(o.total_cents) {VISITS_FROM} AND o.unit_id IN ({})
         GROUP BY l.customer_id",
        placeholders(units.len())
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(unit_values(units)), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, u32>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (id, first, n, cents) = row?;
        if let Some(f) = localtime::day_number(&first) {
            out.insert(id, (f, n, cents));
        }
    }
    Ok(out)
}

fn date_of(day: i64) -> String {
    let (y, m, d) = localtime::civil_from_days(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Of customers with a visit in `[from, to]`, (base, came back within 90 days).
fn repeat(all: &Visits, from: i64, to: i64) -> (u32, u32) {
    let (mut base, mut back) = (0, 0);
    for days in all.values() {
        let seen: Vec<i64> = days
            .iter()
            .map(|d| d.0)
            .filter(|d| (from..=to).contains(d))
            .collect();
        if seen.is_empty() {
            continue;
        }
        base += 1;
        if seen
            .iter()
            .any(|s| days.iter().any(|(d, _)| *d > *s && *d <= s + REPEAT_DAYS))
        {
            back += 1;
        }
    }
    (base, back)
}

/// Median days between visits, with at least `MIN_VISITS` visits.
fn usual_gap(days: &[(i64, i64)]) -> Option<i64> {
    if days.len() < MIN_VISITS {
        return None;
    }
    let mut gaps: Vec<i64> = days.windows(2).map(|w| w[1].0 - w[0].0).collect();
    gaps.sort_unstable();
    let m = gaps.len() / 2;
    let g = if gaps.len().is_multiple_of(2) {
        (gaps[m - 1] + gaps[m]) / 2
    } else {
        gaps[m]
    };
    Some(g.max(1))
}

fn period_of(day: i64) -> u32 {
    let (y, m, _) = localtime::civil_from_days(day);
    y as u32 * 100 + m
}

fn months_back(today: i64, n: u32) -> Vec<u32> {
    let (mut y, mut m, _) = localtime::civil_from_days(today);
    let mut out = Vec::new();
    for _ in 0..n {
        out.push(y as u32 * 100 + m);
        if m == 1 {
            y -= 1;
            m = 12;
        } else {
            m -= 1;
        }
    }
    out.reverse();
    out
}

/// Customers who are at risk (no names), biggest spenders first.
fn at_risk_of(all: &Visits, life: &Lifetimes, today: i64) -> Vec<AtRisk> {
    let mut out = Vec::new();
    for (id, days) in all {
        let Some(gap) = usual_gap(days) else { continue };
        let last = days.last().map(|d| d.0).unwrap_or(today);
        let since = today - last;
        if since <= 2 * gap || since > 365 {
            continue;
        }
        let (_, visits, spent) = life.get(id).copied().unwrap_or_default();
        out.push(AtRisk {
            customer_id: *id,
            last_visit: date_of(last),
            days_since: since as u32,
            usual_gap_days: gap as u32,
            visits: visits.max(days.len() as u32),
            lifetime_cents: spent,
            ..Default::default()
        });
    }
    out.sort_by(|a, b| {
        b.lifetime_cents
            .cmp(&a.lifetime_cents)
            .then(b.days_since.cmp(&a.days_since))
            .then(a.customer_id.cmp(&b.customer_id))
    });
    out
}

/// Everything for one scope, worked out from the sales.
struct Worked {
    counts: Counts,
    months: Vec<MonthMix>,
    at_risk: Vec<AtRisk>,
    /// (year, distinct point-of-sale customers).
    years: Vec<(u32, u32)>,
}

fn work_out(conn: &Connection, units: &[i64], today: &str) -> CoreResult<Worked> {
    let t = localtime::day_number(today).ok_or_else(|| CoreError::Invalid("bad date".into()))?;
    if units.is_empty() {
        return Ok(Worked {
            counts: Counts::default(),
            months: months_back(t, 12)
                .into_iter()
                .map(|period| MonthMix {
                    period,
                    ..Default::default()
                })
                .collect(),
            at_risk: Vec::new(),
            years: Vec::new(),
        });
    }
    let all = visits(conn, units, &date_of(t - WINDOW_DAYS))?;
    let life = lifetimes(conn, units)?;
    let (repeat_base, repeat_returned) = repeat(&all, t - 180, t - 91);
    let (repeat_base_prior, repeat_returned_prior) = repeat(&all, t - 545, t - 456);

    let mut customers_12m = 0;
    let mut visits_12m = 0;
    let mut mix: BTreeMap<u32, MonthMix> = months_back(t, 12)
        .into_iter()
        .map(|period| {
            (
                period,
                MonthMix {
                    period,
                    ..Default::default()
                },
            )
        })
        .collect();
    for (id, days) in &all {
        let recent = days.iter().filter(|d| d.0 > t - 365 && d.0 <= t).count();
        if recent > 0 {
            customers_12m += 1;
            visits_12m += recent as u32;
        }
        let first = life.get(id).map(|l| period_of(l.0));
        let mut seen = std::collections::BTreeSet::new();
        for (d, _) in days {
            let p = period_of(*d);
            if seen.insert(p) {
                if let Some(m) = mix.get_mut(&p) {
                    if Some(p) == first {
                        m.new += 1;
                    } else {
                        m.returning += 1;
                    }
                }
            }
        }
    }

    let list = placeholders(units.len());
    let (orders_12m, sales_12m_cents): (u32, i64) = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(total_cents), 0) FROM pos_order
             WHERE business_day BETWEEN ? AND ? AND unit_id IN ({list})"
        ),
        rusqlite::params_from_iter(
            [date_of(t - 364), today.to_string()]
                .into_iter()
                .map(rusqlite::types::Value::from)
                .chain(unit_values(units)),
        ),
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT CAST(substr(business_day, 1, 4) AS INTEGER), COUNT(DISTINCT customer_ref)
         FROM pos_order WHERE customer_ref IS NOT NULL AND unit_id IN ({list})
         GROUP BY 1 ORDER BY 1"
    ))?;
    let years = stmt
        .query_map(rusqlite::params_from_iter(unit_values(units)), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<Result<Vec<(u32, u32)>, _>>()?;

    Ok(Worked {
        counts: Counts {
            repeat_base,
            repeat_returned,
            repeat_base_prior,
            repeat_returned_prior,
            customers_12m,
            visits_12m,
            orders_12m,
            sales_12m_cents,
            customers_all: life.len() as u32,
            lifetime_cents: life.values().map(|l| l.2).sum(),
        },
        months: mix.into_values().collect(),
        at_risk: at_risk_of(&all, &life, t),
        years,
    })
}

/// Stores one scope's figures, replacing the old ones.
fn store(conn: &Connection, node: i64, day: &str, w: &Worked, now_ns: u64) -> CoreResult<()> {
    let c = &w.counts;
    conn.execute(
        "INSERT OR REPLACE INTO loyalty_metric (node_id, day, repeat_base, repeat_returned,
             repeat_base_prior, repeat_returned_prior, customers_12m, visits_12m, orders_12m,
             sales_12m_cents, customers_all, lifetime_cents, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        rusqlite::params![
            node,
            day,
            c.repeat_base,
            c.repeat_returned,
            c.repeat_base_prior,
            c.repeat_returned_prior,
            c.customers_12m,
            c.visits_12m,
            c.orders_12m,
            c.sales_12m_cents,
            c.customers_all,
            c.lifetime_cents,
            now_ns as i64
        ],
    )?;
    for table in ["loyalty_month", "loyalty_at_risk", "customer_year"] {
        conn.execute(&format!("DELETE FROM {table} WHERE node_id = ?1"), [node])?;
    }
    let mut m = conn.prepare_cached(
        "INSERT INTO loyalty_month (node_id, period, new_customers, returning_customers) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for x in &w.months {
        m.execute(rusqlite::params![node, x.period, x.new, x.returning])?;
    }
    let mut a = conn.prepare_cached(
        "INSERT INTO loyalty_at_risk (node_id, customer_id, last_visit, days_since,
             usual_gap_days, visits, lifetime_cents)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for r in &w.at_risk {
        a.execute(rusqlite::params![
            node,
            r.customer_id,
            r.last_visit,
            r.days_since,
            r.usual_gap_days,
            r.visits,
            r.lifetime_cents
        ])?;
    }
    let mut y = conn.prepare_cached(
        "INSERT INTO customer_year (node_id, year, customers) VALUES (?1, ?2, ?3)",
    )?;
    for (year, n) in &w.years {
        y.execute(rusqlite::params![node, year, n])?;
    }
    Ok(())
}

/// Works out today's figures for every scope that doesn't have them yet: the
/// organization, then each company, then each active office or location. Run by
/// the hourly timer; `more` says whether there is budget for another scope, so a
/// big organization finishes over a few runs. Returns the scopes refreshed.
pub fn refresh(conn: &Connection, now_ns: u64, more: &mut dyn FnMut() -> bool) -> CoreResult<u32> {
    let today = org_today(conn, now_ns)?;
    let Some(root) = org::root(conn)? else {
        return Ok(0);
    };
    let mut scopes = vec![Scope::Organization];
    let mut stmt = conn.prepare_cached(
        "SELECT id, kind FROM node WHERE kind <> 'organization' AND status = 'active'
         ORDER BY kind = 'legal_entity' DESC, id",
    )?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    for (id, kind) in rows {
        scopes.push(if kind == "legal_entity" {
            Scope::Company(id)
        } else {
            Scope::Unit(id)
        });
    }
    let mut n = 0;
    for scope in scopes {
        let node = match scope {
            Scope::Organization => root,
            Scope::Company(id) | Scope::Unit(id) => id,
        };
        let day: Option<String> = conn
            .query_row(
                "SELECT day FROM loyalty_metric WHERE node_id = ?1",
                [node],
                |r| r.get(0),
            )
            .optional()?;
        if day.as_deref() == Some(today.as_str()) {
            continue;
        }
        if !more() {
            break;
        }
        let (_, units) = scope_units(conn, scope)?;
        let w = work_out(conn, &units, &today)?;
        store(conn, node, &today, &w, now_ns)?;
        n += 1;
    }
    Ok(n)
}

/// Fills in names (and drops erased customers) for at-risk rows.
fn named(conn: &Connection, rows: Vec<AtRisk>) -> CoreResult<Vec<AtRisk>> {
    let mut stmt = conn.prepare_cached(
        "SELECT first_name, last_name, home_unit_id FROM customer
         WHERE id = ?1 AND erased_at_ns IS NULL",
    )?;
    let mut out = Vec::with_capacity(rows.len());
    for mut r in rows {
        let found: Option<(String, String, Option<i64>)> = stmt
            .query_row([r.customer_id], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))
            .optional()?;
        let Some((first, last, home)) = found else {
            continue;
        };
        r.first_name = first;
        r.last_initial = last
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        r.home_unit_id = home;
        out.push(r);
    }
    Ok(out)
}

/// The stored at-risk rows for a node, biggest spenders first (`limit` rows).
fn stored_at_risk(conn: &Connection, node: i64, limit: u32) -> CoreResult<Vec<AtRisk>> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.customer_id, a.last_visit, a.days_since, a.usual_gap_days, a.visits,
                a.lifetime_cents
         FROM loyalty_at_risk a JOIN customer c ON c.id = a.customer_id
         WHERE a.node_id = ?1 AND c.erased_at_ns IS NULL
         ORDER BY a.lifetime_cents DESC, a.days_since DESC, a.customer_id
         LIMIT ?2",
    )?;
    let rows = stmt.query_map((node, limit), |r| {
        Ok(AtRisk {
            customer_id: r.get(0)?,
            last_visit: r.get(1)?,
            days_since: r.get(2)?,
            usual_gap_days: r.get(3)?,
            visits: r.get(4)?,
            lifetime_cents: r.get(5)?,
            ..Default::default()
        })
    })?;
    named(conn, rows.collect::<Result<_, _>>()?)
}

/// The stored figures for a node, if the timer has worked them out.
fn stored(conn: &Connection, node: i64) -> CoreResult<Option<Loyalty>> {
    let row = conn
        .query_row(
            "SELECT day, repeat_base, repeat_returned, repeat_base_prior, repeat_returned_prior,
                    customers_12m, visits_12m, orders_12m, sales_12m_cents, customers_all,
                    lifetime_cents
             FROM loyalty_metric WHERE node_id = ?1",
            [node],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    Counts {
                        repeat_base: r.get(1)?,
                        repeat_returned: r.get(2)?,
                        repeat_base_prior: r.get(3)?,
                        repeat_returned_prior: r.get(4)?,
                        customers_12m: r.get(5)?,
                        visits_12m: r.get(6)?,
                        orders_12m: r.get(7)?,
                        sales_12m_cents: r.get(8)?,
                        customers_all: r.get(9)?,
                        lifetime_cents: r.get(10)?,
                    },
                ))
            },
        )
        .optional()?;
    let Some((as_of, counts)) = row else {
        return Ok(None);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT period, new_customers, returning_customers FROM loyalty_month WHERE node_id = ?1 ORDER BY period",
    )?;
    let months = stmt
        .query_map([node], |r| {
            Ok(MonthMix {
                period: r.get(0)?,
                new: r.get(1)?,
                returning: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let at_risk_total: u32 = conn.query_row(
        "SELECT COUNT(*) FROM loyalty_at_risk a JOIN customer c ON c.id = a.customer_id
         WHERE a.node_id = ?1 AND c.erased_at_ns IS NULL",
        [node],
        |r| r.get(0),
    )?;
    Ok(Some(Loyalty {
        node_id: node,
        as_of,
        live: false,
        counts,
        months,
        at_risk_total,
        at_risk: stored_at_risk(conn, node, AT_RISK_SHOWN)?,
    }))
}

/// Loyalty measures for a scope: the timer's figures, or worked out now if it
/// hasn't run since the organization started.
pub fn measures(conn: &Connection, ctx: &Ctx, scope: Scope) -> CoreResult<Loyalty> {
    let (node, units) = authorize(conn, ctx, scope)?;
    if let Some(l) = stored(conn, node)? {
        return Ok(l);
    }
    let today = org_today(conn, ctx.now_ns)?;
    let w = work_out(conn, &units, &today)?;
    let total = w.at_risk.len() as u32;
    let at_risk = named(
        conn,
        w.at_risk.into_iter().take(AT_RISK_SHOWN as usize).collect(),
    )?;
    Ok(Loyalty {
        node_id: node,
        as_of: today,
        live: true,
        counts: w.counts,
        months: w.months,
        at_risk_total: total,
        at_risk,
    })
}

/// Every at-risk customer with contact details, for a manager to call. Audited
/// with the count (no contact values).
pub fn export_at_risk(
    conn: &Connection,
    ctx: &Ctx,
    scope: Scope,
) -> CoreResult<Vec<AtRiskContact>> {
    let (node, units) = authorize(conn, ctx, scope)?;
    let has_stored: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM loyalty_metric WHERE node_id = ?1)",
        [node],
        |r| r.get(0),
    )?;
    let risk = if has_stored {
        stored_at_risk(conn, node, u32::MAX)?
    } else {
        let today = org_today(conn, ctx.now_ns)?;
        named(conn, work_out(conn, &units, &today)?.at_risk)?
    };
    let mut stmt = conn.prepare_cached(
        "SELECT last_name, phone, email, consent_marketing FROM customer WHERE id = ?1",
    )?;
    let mut out = Vec::with_capacity(risk.len());
    for r in risk {
        let (last_name, phone, email, consent) = stmt.query_row([r.customer_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
        })?;
        out.push(AtRiskContact {
            risk: r,
            last_name,
            phone,
            email,
            consent_marketing: consent,
        });
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("customers.at_risk_export")
            .node(node)
            .record(&format!("at_risk:{}", out.len())),
    )?;
    Ok(out)
}

/// Distinct point-of-sale customers in `year` for a scope's node, from the
/// timer's figures; None when the timer hasn't worked them out.
pub fn stored_customers_in_year(
    conn: &Connection,
    node: i64,
    year: u32,
) -> CoreResult<Option<Option<i64>>> {
    let has: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM loyalty_metric WHERE node_id = ?1)",
        [node],
        |r| r.get(0),
    )?;
    if !has {
        return Ok(None);
    }
    Ok(Some(
        conn.query_row(
            "SELECT customers FROM customer_year WHERE node_id = ?1 AND year = ?2",
            (node, year),
            |r| r.get(0),
        )
        .optional()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, Sample, CONTROLLER, MANAGER, OWNER, STAFF};

    const TODAY: &str = "2026-12-13";

    /// Noon on TODAY in Chicago.
    fn now() -> u64 {
        let day = localtime::day_number(TODAY).unwrap() as u64;
        day * 86_400_000_000_000 + 18 * 3_600_000_000_000
    }

    fn at(actor: &str) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns: now(),
        }
    }

    fn customer(s: &Sample, id: i64, first: &str, home: i64) {
        s.conn
            .execute(
                "INSERT INTO customer (id, first_name, last_name, phone, home_unit_id, created_at_ns, updated_at_ns)
                 VALUES (?1, ?2, 'Smith', '13125550101', ?3, 0, 0)",
                rusqlite::params![id, first, home],
            )
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO customer_link (customer_ref, customer_id) VALUES (?1, ?2)",
                rusqlite::params![format!("SQ-{id}"), id],
            )
            .unwrap();
    }

    /// A visit `ago` days before TODAY.
    fn visit(s: &Sample, unit: i64, id: i64, ago: i64, cents: i64) {
        let day = localtime::add_days(TODAY, -ago).unwrap();
        let n: i64 = s
            .conn
            .query_row("SELECT COUNT(*) FROM pos_order", [], |r| r.get(0))
            .unwrap();
        s.conn
            .execute(
                "INSERT INTO pos_order (unit_id, external_id, business_day, customer_ref, total_cents)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![unit, format!("O{n}"), day, format!("SQ-{id}"), cents],
            )
            .unwrap();
    }

    fn regular(s: &Sample, unit: i64, id: i64, name: &str) {
        customer(s, id, name, unit);
        for ago in [82, 68, 54, 40] {
            visit(s, unit, id, ago, 6000);
        }
    }

    fn all() -> impl FnMut() -> bool {
        || true
    }

    #[test]
    fn repeat_rate_uses_the_90_day_definition() {
        let s = sample();
        let l1 = s.location_1;
        // Came back 60 days later: a repeat.
        customer(&s, 1, "Anna", l1);
        visit(&s, l1, 1, 150, 5000);
        visit(&s, l1, 1, 90, 5000);
        // Came back 100 days later: not a repeat.
        customer(&s, 2, "Ben", l1);
        visit(&s, l1, 2, 120, 4000);
        visit(&s, l1, 2, 20, 4000);
        // Only visited once, 100 days ago.
        customer(&s, 3, "Cara", l1);
        visit(&s, l1, 3, 100, 3000);
        // Outside the base window (last 90 days only).
        customer(&s, 4, "Dan", l1);
        visit(&s, l1, 4, 10, 2000);
        // An anonymous sale counts toward the average sale only.
        s.conn
            .execute(
                "INSERT INTO pos_order (unit_id, external_id, business_day, total_cents)
                 VALUES (?1, 'X', ?2, 1000)",
                rusqlite::params![l1, localtime::add_days(TODAY, -5).unwrap()],
            )
            .unwrap();

        let m = measures(&s.conn, &at(OWNER), Scope::Organization).unwrap();
        assert!(m.live);
        assert_eq!(m.as_of, TODAY);
        let c = &m.counts;
        assert_eq!((c.repeat_base, c.repeat_returned), (3, 1));
        assert_eq!(c.customers_12m, 4);
        assert_eq!(c.visits_12m, 6);
        assert_eq!(c.orders_12m, 7);
        assert_eq!(c.sales_12m_cents, 24_000);
        assert_eq!(c.customers_all, 4);
        assert_eq!(c.lifetime_cents, 23_000);
        assert_eq!(m.months.len(), 12);
        let dec = m.months.last().unwrap();
        assert_eq!(dec.period, 202612);
        assert_eq!((dec.new, dec.returning), (1, 0), "Dan is new in December");
        assert_eq!(m.months.iter().map(|x| x.new).sum::<u32>(), 4);
    }

    #[test]
    fn at_risk_is_twice_the_usual_gap_overdue() {
        let s = sample();
        let l1 = s.location_1;
        // Every 14 days, last seen 40 days ago: at risk.
        regular(&s, l1, 1, "Anna");
        // Every 30 days, last seen 45 days ago: not yet (needs over 60).
        customer(&s, 2, "Ben", l1);
        for ago in [105, 75, 45] {
            visit(&s, l1, 2, ago, 5000);
        }
        // Two visits only: no usual gap yet.
        customer(&s, 3, "Cara", l1);
        visit(&s, l1, 3, 200, 5000);
        visit(&s, l1, 3, 190, 5000);
        // Gone for over a year: lost, not at risk.
        customer(&s, 4, "Dan", l1);
        for ago in [420, 410, 400] {
            visit(&s, l1, 4, ago, 5000);
        }
        let m = measures(&s.conn, &at(OWNER), Scope::Unit(l1)).unwrap();
        assert_eq!(m.at_risk_total, 1);
        let a = &m.at_risk[0];
        assert_eq!(
            (
                a.customer_id,
                a.first_name.as_str(),
                a.last_initial.as_str()
            ),
            (1, "Anna", "S")
        );
        assert_eq!((a.days_since, a.usual_gap_days, a.visits), (40, 14, 4));
        assert_eq!(a.lifetime_cents, 24_000);
    }

    #[test]
    fn the_timer_stores_every_scope_once_a_day_and_screens_read_it() {
        let s = sample();
        regular(&s, s.location_1, 1, "Anna");
        let live = measures(&s.conn, &at(OWNER), Scope::Unit(s.location_1)).unwrap();
        let n = refresh(&s.conn, now(), &mut all()).unwrap();
        assert!(n >= 4, "organization, companies and places: {n}");
        assert_eq!(
            refresh(&s.conn, now(), &mut all()).unwrap(),
            0,
            "once a day"
        );
        let stored = measures(&s.conn, &at(OWNER), Scope::Unit(s.location_1)).unwrap();
        assert!(!stored.live);
        assert_eq!(stored.counts, live.counts);
        assert_eq!(stored.months, live.months);
        assert_eq!(stored.at_risk, live.at_risk);
        // New sales show the next day, not before.
        visit(&s, s.location_1, 1, 1, 6000);
        let same = measures(&s.conn, &at(OWNER), Scope::Unit(s.location_1)).unwrap();
        assert_eq!(same.at_risk_total, 1);
        // An erased customer drops out at once.
        s.conn
            .execute("UPDATE customer SET erased_at_ns = 1 WHERE id = 1", [])
            .unwrap();
        let gone = measures(&s.conn, &at(OWNER), Scope::Organization).unwrap();
        assert_eq!((gone.at_risk_total, gone.at_risk.len()), (0, 0));
        // Customers per year for Insights.
        assert_eq!(
            stored_customers_in_year(&s.conn, s.location_1, 2026).unwrap(),
            Some(Some(1))
        );
        assert_eq!(
            stored_customers_in_year(&s.conn, s.location_1, 2025).unwrap(),
            Some(None)
        );
        assert_eq!(
            stored_customers_in_year(&s.conn, s.location_2 + 1000, 2026).unwrap(),
            None
        );
    }

    #[test]
    fn the_timer_stops_when_out_of_budget() {
        let s = sample();
        let mut left = 2;
        let mut more = move || {
            left -= 1;
            left >= 0
        };
        assert_eq!(refresh(&s.conn, now(), &mut more).unwrap(), 2);
        let n = refresh(&s.conn, now(), &mut all()).unwrap();
        assert!(n > 0, "the rest next run");
        assert_eq!(refresh(&s.conn, now(), &mut all()).unwrap(), 0);
    }

    #[test]
    fn managers_see_their_location_and_others_are_denied() {
        let s = sample();
        regular(&s, s.location_1, 1, "Anna");
        regular(&s, s.location_2, 2, "Zoe");
        let m = measures(&s.conn, &at(MANAGER), Scope::Unit(s.location_1)).unwrap();
        assert_eq!(m.counts.customers_all, 1);
        let o = measures(&s.conn, &at(OWNER), Scope::Organization).unwrap();
        assert_eq!(o.counts.customers_all, 2);
        for (who, scope) in [
            (MANAGER, Scope::Unit(s.location_2)),
            (MANAGER, Scope::Organization),
            (MANAGER, Scope::Company(s.company_a)),
            (STAFF, Scope::Unit(s.location_1)),
            (CONTROLLER, Scope::Company(s.company_a)),
        ] {
            assert!(
                matches!(
                    measures(&s.conn, &at(who), scope),
                    Err(CoreError::Denied(_))
                ),
                "{who} {scope:?}"
            );
            assert!(matches!(
                export_at_risk(&s.conn, &at(who), scope),
                Err(CoreError::Denied(_))
            ));
        }
    }

    #[test]
    fn export_has_contact_details_and_is_audited() {
        let s = sample();
        let l1 = s.location_1;
        regular(&s, l1, 1, "Anna");
        for stored in [false, true] {
            if stored {
                refresh(&s.conn, now(), &mut all()).unwrap();
            }
            let rows = export_at_risk(&s.conn, &at(MANAGER), Scope::Unit(l1)).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].risk.first_name, "Anna");
            assert_eq!(rows[0].last_name, "Smith");
            assert_eq!(rows[0].phone.as_deref(), Some("13125550101"));
        }
        let recs: Vec<(String, i64)> = s
            .conn
            .prepare(
                "SELECT record, node_id FROM audit_event WHERE action = 'customers.at_risk_export'",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(recs, vec![("at_risk:1".to_string(), l1); 2]);
    }

    #[test]
    fn a_new_location_with_no_history_shows_zeros() {
        let s = sample();
        let m = measures(&s.conn, &at(OWNER), Scope::Unit(s.location_2)).unwrap();
        assert_eq!(m.counts, Counts::default());
        assert_eq!(m.at_risk_total, 0);
        assert!(m.months.iter().all(|x| x.new == 0 && x.returning == 0));
    }
}
