//! Role-shaped Home (#100; design doc "Owner experience" and "Experience by
//! person", mockup boards 1, 3 and 7).
//!
//! One call answers what the caller's own grants reach: cash and this month for
//! companies whose books they read, what waits for their approval, alerts,
//! location health, what is coming up, who is clocked in and the bank inbox.
//! Every number is read from running balances, the daily metrics table or
//! small indexed tables, never from journal lines.
//!
//! Location health uses fixed rules: amber when margin is 5 points under the
//! target or a client invoice is 30 days overdue; red at 10 points or 60 days.
//! The owner sets targets per company or place (a place without one uses its
//! company's) and a cash floor per company.

use crate::access::{self, cap, Grant, Role};
use crate::{audit, bills, claims, localtime, timesheet, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Margin points under target (in basis points) for amber and red.
pub const AMBER_MARGIN_BP: i64 = 500;
pub const RED_MARGIN_BP: i64 = 1_000;
/// Days a client invoice is overdue for amber and red.
pub const AMBER_OVERDUE_DAYS: i64 = 30;
pub const RED_OVERDUE_DAYS: i64 = 60;
/// A bill this many times the vendor's usual amount is unusual.
pub const UNUSUAL_FACTOR: i64 = 3;
/// Earlier bills a vendor needs before "usual" means anything.
pub const UNUSUAL_MIN_HISTORY: i64 = 3;
/// Approvals older than this many business days raise an alert.
pub const WAITING_BUSINESS_DAYS: i64 = 2;
/// Bills due within this many days are "coming up".
pub const COMING_UP_DAYS: i64 = 14;
/// Most "coming up" rows returned.
pub const MAX_COMING_UP: usize = 10;
/// How far back the security alert looks.
const SECURITY_WINDOW_NS: u64 = 7 * 24 * 3_600 * 1_000_000_000;
/// Audit actions that count as security changes (design doc "Alerts").
const SECURITY_ACTIONS: &[&str] = &[
    "access.grant",
    "access.grant.delayed",
    "access.revoke",
    "access.bootstrap_owner",
    "integration.connect",
    "integration.connect.delayed",
    "integration.disconnect",
    "invite.create_owner",
    "invite.redeem_owner",
    "role.change",
    "role.change.delayed",
    "role.change.cancel",
    "role.reset",
    "role.create",
    "role.delete",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Health {
    Green,
    Amber,
    Red,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingKind {
    Claims,
    Timesheets,
    Bills,
    InvoiceCredits,
}

impl WaitingKind {
    pub fn words(self, n: usize) -> String {
        let (one, many) = match self {
            WaitingKind::Claims => ("expense claim", "expense claims"),
            WaitingKind::Timesheets => ("timesheet", "timesheets"),
            WaitingKind::Bills => ("bill", "bills"),
            WaitingKind::InvoiceCredits => ("invoice credit", "invoice credits"),
        };
        format!("{n} {}", if n == 1 { one } else { many })
    }
}

/// Approvals of one kind waiting for the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub kind: WaitingKind,
    pub count: u32,
    pub oldest_at_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    LowCash,
    OverdueClient,
    UnusualSpend,
    ApprovalWaiting,
    Security,
    OverBudget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub kind: AlertKind,
    /// Amber or red.
    pub level: Health,
    pub node_id: Option<i64>,
    /// A plain sentence.
    pub text: String,
    /// Where the alert is acted on: an app path with the tab, such as
    /// `/bills?tab=invoices` (#365, decision 0037).
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cash {
    pub total_cents: i64,
    /// From the daily metrics, the nearest day at least 7 days ago.
    pub week_ago_cents: Option<i64>,
    /// Sum of the floors set for these companies, if any.
    pub floor_cents: Option<i64>,
    /// Today's cash plus the change over the last 4 weeks.
    pub projected_cents: Option<i64>,
    pub companies: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Month {
    /// YYYYMM.
    pub period: u32,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub last_revenue_cents: i64,
    pub last_expense_cents: i64,
    /// Company-level margin target if exactly one is set, for "Target 20%".
    pub target_margin_bp: Option<i64>,
}

/// One location (or office) on Home.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub unit_id: i64,
    pub company_id: i64,
    pub name: String,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub labor_cents: i64,
    pub margin_bp: Option<i64>,
    pub target_margin_bp: Option<i64>,
    pub oldest_overdue_days: Option<i64>,
    pub health: Health,
    /// Why it isn't green.
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueKind {
    Bill,
    Invoice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub kind: DueKind,
    pub id: i64,
    pub company_id: i64,
    /// Vendor or client.
    pub name: String,
    pub amount_cents: i64,
    pub due_date: String,
    pub overdue: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub today: String,
    pub cash: Option<Cash>,
    pub month: Option<Month>,
    pub needs_you: Vec<Waiting>,
    pub alerts: Vec<Alert>,
    pub places: Vec<Place>,
    pub coming_up: Vec<Due>,
    /// People clocked in now at places the caller reaches; None without time.read.
    pub clocked_in: Option<u32>,
    /// New bank lines to review; None without bank.read.
    pub bank_inbox: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub node_id: i64,
    pub target_margin_bp: Option<i64>,
    pub cash_floor_cents: Option<i64>,
}

// ---------------------------------------------------------------- helpers

/// A list the caller may simply not have: denied or not found reads as empty.
pub(crate) fn soft<T: Default>(r: CoreResult<T>) -> CoreResult<T> {
    match r {
        Err(CoreError::Denied(_)) | Err(CoreError::NotFound(_)) => Ok(T::default()),
        other => other,
    }
}

pub(crate) fn org_time_zone(conn: &Connection) -> CoreResult<String> {
    Ok(conn
        .query_row(
            "SELECT time_zone FROM node WHERE kind = 'organization'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "UTC".into()))
}

/// Active companies with their time zones.
pub(crate) fn companies(conn: &Connection) -> CoreResult<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, time_zone FROM node WHERE kind = 'legal_entity' AND status = 'active'
         ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub(crate) fn allowed(
    conn: &Connection,
    grants: &[Grant],
    c: access::Cap,
    node: i64,
) -> CoreResult<bool> {
    Ok(access::grants_allow(
        grants,
        c,
        &access::ancestors(conn, node)?,
    ))
}

pub(crate) fn period_of(day: &str) -> u32 {
    crate::ledger::period_of(day).unwrap_or(0)
}

pub(crate) fn previous_period(p: u32) -> u32 {
    if p % 100 == 1 {
        (p / 100 - 1) * 100 + 12
    } else {
        p - 1
    }
}

/// Business days (Monday to Friday) after `from` up to and including `to`.
pub fn business_days_between(from: i64, to: i64) -> i64 {
    (from + 1..=to)
        .filter(|d| localtime::weekday(*d) < 5)
        .count() as i64
}

pub(crate) fn day_of_ns(ns: u64, tz: &str) -> i64 {
    localtime::day_number(&localtime::local_date(ns, tz)).unwrap_or(0)
}

/// Cash at a company now: every cash account, all periods.
pub(crate) fn cash_of(conn: &Connection, entity: i64) -> CoreResult<i64> {
    Ok(conn.query_row(
        "SELECT coalesce(sum(b.debit_cents - b.credit_cents), 0) FROM balance b
         JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id = ?1 AND a.code >= '1000' AND a.code < '1100'",
        [entity],
        |r| r.get(0),
    )?)
}

/// Revenue, expenses and labor for a period, at a company or one unit.
pub(crate) fn month_of(
    conn: &Connection,
    entity: i64,
    unit: Option<i64>,
    period: u32,
) -> CoreResult<(i64, i64, i64)> {
    Ok(conn.query_row(
        "SELECT
             coalesce(sum(CASE WHEN a.account_type = 'revenue' THEN b.credit_cents - b.debit_cents END), 0),
             coalesce(sum(CASE WHEN a.account_type = 'expense' THEN b.debit_cents - b.credit_cents END), 0),
             coalesce(sum(CASE WHEN a.account_type = 'expense' AND a.code >= '6000' AND a.code < '6030'
                          THEN b.debit_cents - b.credit_cents END), 0)
         FROM balance b JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id = ?1 AND b.period = ?2 AND (?3 IS NULL OR b.unit_id = ?3)",
        rusqlite::params![entity, period, unit],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?)
}

fn target_row(conn: &Connection, node: i64) -> CoreResult<(Option<i64>, Option<i64>)> {
    Ok(conn
        .query_row(
            "SELECT target_margin_bp, cash_floor_cents FROM home_target WHERE node_id = ?1",
            [node],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or((None, None)))
}

fn money(c: i64) -> String {
    crate::invoices::money(c)
}

fn percent(bp: i64) -> String {
    let sign = if bp < 0 { "-" } else { "" };
    let a = bp.abs();
    if a % 100 == 0 {
        format!("{sign}{}%", a / 100)
    } else {
        format!("{sign}{}.{}%", a / 100, (a % 100) / 10)
    }
}

/// Health of a place from its margin against target and its oldest overdue
/// client invoice.
pub fn health(
    margin_bp: Option<i64>,
    target_bp: Option<i64>,
    overdue_days: Option<i64>,
) -> (Health, Option<String>) {
    let mut level = Health::Green;
    let mut reasons = Vec::new();
    if let (Some(m), Some(t)) = (margin_bp, target_bp) {
        let under = t - m;
        let l = if under >= RED_MARGIN_BP {
            Health::Red
        } else if under >= AMBER_MARGIN_BP {
            Health::Amber
        } else {
            Health::Green
        };
        if l > Health::Green {
            reasons.push(format!(
                "Margin {} is {} points under the {} target",
                percent(m),
                under / 100,
                percent(t)
            ));
            level = level.max(l);
        }
    }
    if let Some(d) = overdue_days {
        let l = if d >= RED_OVERDUE_DAYS {
            Health::Red
        } else if d >= AMBER_OVERDUE_DAYS {
            Health::Amber
        } else {
            Health::Green
        };
        if l > Health::Green {
            reasons.push(format!("A client invoice is {d} days overdue"));
            level = level.max(l);
        }
    }
    (level, (!reasons.is_empty()).then(|| reasons.join("; ")))
}

// ---------------------------------------------------------------- Home

/// The caller's Home. An update call (amounts on approval counts are
/// consensus-backed; review S3).
pub fn home(conn: &Connection, ctx: &Ctx) -> CoreResult<Home> {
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
    let today_n = localtime::day_number(&today).unwrap_or(0);
    let period = period_of(&today);
    let all = companies(conn)?;
    let mut readable = Vec::new();
    for (id, name, ctz) in &all {
        if allowed(conn, &grants, cap::LEDGER_READ, *id)? {
            readable.push((*id, name.clone(), ctz.clone()));
        }
    }

    // Cash and this month.
    let (cash, month) = if readable.is_empty() {
        (None, None)
    } else {
        let mut total = 0;
        let mut week_ago = Some(0i64);
        let mut month_ago = Some(0i64);
        let mut floors: Option<i64> = None;
        let (mut rev, mut exp, mut lrev, mut lexp) = (0, 0, 0, 0);
        let mut targets = Vec::new();
        for (id, _, ctz) in &readable {
            let now = cash_of(conn, *id)?;
            total += now;
            let local = localtime::local_date(ctx.now_ns, ctz);
            let back = |days: i64| -> CoreResult<Option<i64>> {
                let day = localtime::add_days(&local, -days).unwrap_or_default();
                Ok(conn
                    .query_row(
                        "SELECT cash_cents FROM daily_metric WHERE legal_entity_id = ?1 AND day <= ?2
                         ORDER BY day DESC LIMIT 1",
                        rusqlite::params![id, day],
                        |r| r.get(0),
                    )
                    .optional()?)
            };
            week_ago = match (week_ago, back(7)?) {
                (Some(a), Some(b)) => Some(a + b),
                _ => None,
            };
            month_ago = match (month_ago, back(28)?) {
                (Some(a), Some(b)) => Some(a + b),
                _ => None,
            };
            let (t, f) = target_row(conn, *id)?;
            if let Some(f) = f {
                floors = Some(floors.unwrap_or(0) + f);
            }
            if t.is_some() {
                targets.push(t);
            }
            let (r, e, _) = month_of(conn, *id, None, period)?;
            let (lr, le, _) = month_of(conn, *id, None, previous_period(period))?;
            rev += r;
            exp += e;
            lrev += lr;
            lexp += le;
        }
        (
            Some(Cash {
                total_cents: total,
                week_ago_cents: week_ago,
                floor_cents: floors,
                projected_cents: month_ago.map(|m| total + (total - m)),
                companies: readable.len() as u32,
            }),
            Some(Month {
                period,
                revenue_cents: rev,
                expense_cents: exp,
                last_revenue_cents: lrev,
                last_expense_cents: lexp,
                target_margin_bp: if targets.len() == 1 { targets[0] } else { None },
            }),
        )
    };

    // Needs you.
    let mut needs_you = Vec::new();
    let claim_list = soft(claims::to_review(conn, ctx))?;
    if !claim_list.is_empty() {
        let mut oldest = u64::MAX;
        for c in &claim_list {
            let at: Option<i64> = conn.query_row(
                "SELECT submitted_at_ns FROM claim WHERE id = ?1",
                [c.id],
                |r| r.get(0),
            )?;
            oldest = oldest.min(at.unwrap_or(0) as u64);
        }
        needs_you.push(Waiting {
            kind: WaitingKind::Claims,
            count: claim_list.len() as u32,
            oldest_at_ns: oldest,
        });
    }
    let sheets = soft(timesheet::to_approve(conn, ctx))?;
    if !sheets.is_empty() {
        let mut oldest = u64::MAX;
        for s in &sheets {
            let at: i64 = conn.query_row(
                "SELECT submitted_at_ns FROM timesheet WHERE id = ?1",
                [s.sheet.id],
                |r| r.get(0),
            )?;
            oldest = oldest.min(at as u64);
        }
        needs_you.push(Waiting {
            kind: WaitingKind::Timesheets,
            count: sheets.len() as u32,
            oldest_at_ns: oldest,
        });
    }
    let mut bill_count = 0u32;
    let mut bill_oldest = u64::MAX;
    let mut credit_count = 0u32;
    let mut credit_oldest = u64::MAX;
    for (id, _, _) in &all {
        for b in soft(bills::list(conn, ctx, *id, true))? {
            bill_count += 1;
            let at: i64 = conn.query_row(
                "SELECT updated_at_ns FROM bill WHERE id = ?1",
                [b.id],
                |r| r.get(0),
            )?;
            bill_oldest = bill_oldest.min(at as u64);
        }
        if allowed(conn, &grants, cap::INVOICE_CREDIT_APPROVE, *id)? {
            let (n, at): (i64, Option<i64>) = conn.query_row(
                "SELECT count(*), min(c.at_ns) FROM invoice_credit c
                 JOIN invoice i ON i.id = c.invoice_id
                 WHERE i.legal_entity_id = ?1 AND c.status = 'waiting_owner'
                   AND c.requested_by != ?2",
                rusqlite::params![id, &ctx.actor],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            credit_count += n as u32;
            if let Some(at) = at {
                credit_oldest = credit_oldest.min(at as u64);
            }
        }
    }
    if bill_count > 0 {
        needs_you.push(Waiting {
            kind: WaitingKind::Bills,
            count: bill_count,
            oldest_at_ns: bill_oldest,
        });
    }
    if credit_count > 0 {
        needs_you.push(Waiting {
            kind: WaitingKind::InvoiceCredits,
            count: credit_count,
            oldest_at_ns: credit_oldest,
        });
    }

    // Alerts.
    let mut alerts = Vec::new();
    for w in &needs_you {
        let waited = business_days_between(day_of_ns(w.oldest_at_ns, &tz), today_n);
        if waited >= WAITING_BUSINESS_DAYS {
            alerts.push(Alert {
                kind: AlertKind::ApprovalWaiting,
                path: "/tasks".into(),
                level: Health::Amber,
                node_id: None,
                text: format!(
                    "{} waiting for you, the oldest for {waited} business days",
                    w.kind.words(w.count as usize)
                ),
            });
        }
    }
    for (id, name, ctz) in &readable {
        let local = localtime::local_date(ctx.now_ns, ctz);
        let local_n = localtime::day_number(&local).unwrap_or(0);
        // Low cash.
        let (_, floor) = target_row(conn, *id)?;
        if let Some(floor) = floor {
            let now = cash_of(conn, *id)?;
            let back = localtime::add_days(&local, -28).unwrap_or_default();
            let then: Option<i64> = conn
                .query_row(
                    "SELECT cash_cents FROM daily_metric WHERE legal_entity_id = ?1 AND day <= ?2
                     ORDER BY day DESC LIMIT 1",
                    rusqlite::params![id, back],
                    |r| r.get(0),
                )
                .optional()?;
            if now < floor {
                alerts.push(Alert {
                    kind: AlertKind::LowCash,
                    path: "/plans?tab=forecast".into(),
                    level: Health::Red,
                    node_id: Some(*id),
                    text: format!(
                        "{name}: cash is {}, under the {} floor",
                        money(now),
                        money(floor)
                    ),
                });
            } else if let Some((wk, f)) =
                soft(crate::cash_forecast::forecast(conn, ctx, Some(*id)).map(Some))?
                    .filter(|f| f.with_budget)
                    .and_then(|f| f.under_floor_week.map(|wk| (wk, f)))
            {
                let w = &f.weeks[wk];
                alerts.push(Alert {
                    kind: AlertKind::LowCash,
                    path: "/plans?tab=forecast".into(),
                    level: Health::Amber,
                    node_id: Some(*id),
                    text: format!(
                        "{name}: cash could dip under the {} floor in week {} (week of {}), to {} in the low case",
                        money(floor),
                        wk + 1,
                        w.start,
                        money(w.low_end_cents.unwrap_or(w.cash_end_cents))
                    ),
                });
            } else if let Some(p) = then.map(|t| now + (now - t)).filter(|p| *p < floor) {
                alerts.push(Alert {
                    kind: AlertKind::LowCash,
                    path: "/plans?tab=forecast".into(),
                    level: Health::Amber,
                    node_id: Some(*id),
                    text: format!(
                        "{name}: at the last 4 weeks' pace, cash drops to {} within 4 weeks, under the {} floor",
                        money(p),
                        money(floor)
                    ),
                });
            }
        }
        // Overdue clients.
        let cutoff = localtime::add_days(&local, -AMBER_OVERDUE_DAYS).unwrap_or_default();
        let (n, owed, oldest): (i64, i64, Option<String>) = conn.query_row(
            "SELECT count(*), coalesce(sum(total_cents - paid_cents - credited_cents), 0), min(due_date)
             FROM invoice WHERE legal_entity_id = ?1 AND status = 'sent'
               AND due_date <= ?2 AND total_cents - paid_cents - credited_cents > 0",
            rusqlite::params![id, cutoff],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if n > 0 {
            let days = oldest
                .and_then(|d| localtime::day_number(&d))
                .map(|d| local_n - d)
                .unwrap_or(AMBER_OVERDUE_DAYS);
            alerts.push(Alert {
                kind: AlertKind::OverdueClient,
                path: "/bills?tab=invoices".into(),
                level: if days >= RED_OVERDUE_DAYS { Health::Red } else { Health::Amber },
                node_id: Some(*id),
                text: format!(
                    "{name}: {n} client invoice{} more than {AMBER_OVERDUE_DAYS} days overdue ({} owed)",
                    if n == 1 { " is" } else { "s are" },
                    money(owed)
                ),
            });
        }
        // Unusual spend: a bill in the last 30 days far above the vendor's usual.
        let since = localtime::add_days(&local, -30).unwrap_or_default();
        let mut stmt = conn.prepare_cached(
            "SELECT b.id, v.name, b.total_cents, b.unit_id,
                    (SELECT avg(p.total_cents) FROM bill p
                      WHERE p.vendor_id = b.vendor_id AND p.kind = 'bill' AND p.id != b.id
                        AND p.status IN ('posted', 'paid') AND p.bill_date <= b.bill_date),
                    (SELECT count(*) FROM bill p
                      WHERE p.vendor_id = b.vendor_id AND p.kind = 'bill' AND p.id != b.id
                        AND p.status IN ('posted', 'paid') AND p.bill_date <= b.bill_date)
             FROM bill b JOIN vendor v ON v.id = b.vendor_id
             WHERE b.legal_entity_id = ?1 AND b.kind = 'bill' AND b.status IN ('posted', 'paid')
               AND b.bill_date >= ?2
             ORDER BY b.id",
        )?;
        let rows = stmt
            .query_map(rusqlite::params![id, since], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<f64>>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (_, vendor, total, unit, avg, history) in rows {
            if let Some(avg) = avg.filter(|_| history >= UNUSUAL_MIN_HISTORY) {
                let usual = avg.round() as i64;
                if usual > 0 && total > usual * UNUSUAL_FACTOR {
                    alerts.push(Alert {
                        kind: AlertKind::UnusualSpend,
                        path: "/bills?tab=bills".into(),
                        level: Health::Amber,
                        node_id: Some(unit),
                        text: format!(
                            "A {} bill from {vendor} is more than {UNUSUAL_FACTOR} times their usual {}",
                            money(total),
                            money(usual)
                        ),
                    });
                }
            }
        }
    }
    // Security.
    let root: Option<i64> = conn
        .query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(root) = root {
        if allowed(conn, &grants, cap::OWNER_ALERTS, root)? {
            let since = ctx.now_ns.saturating_sub(SECURITY_WINDOW_NS) as i64;
            let list = SECURITY_ACTIONS
                .iter()
                .map(|a| format!("'{a}'"))
                .collect::<Vec<_>>()
                .join(", ");
            let n: i64 = conn.query_row(
                &format!(
                    "SELECT count(*) FROM audit_event WHERE at_ns >= ?1 AND outcome = 'ok'
                       AND action IN ({list})"
                ),
                [since],
                |r| r.get(0),
            )?;
            // The quarterly access review (#289), for the owner.
            if crate::access_review::is_due(conn, ctx.now_ns)?
                && crate::ops::has_owner_powers(conn, ctx)?
            {
                alerts.push(Alert {
                    kind: AlertKind::Security,
                    level: Health::Amber,
                    node_id: None,
                    text: "Access review due: check who can do what in Admin, Access review".into(),
                    path: "/admin/access-review".into(),
                });
            }
            // Authenticator codes are off until turned on (#288); remind the
            // owner while the Owner role doesn't require them.
            if crate::ops::has_owner_powers(conn, ctx)?
                && !crate::mfa::required_roles(conn, ctx.now_ns)?.contains(&Role::Owner)
            {
                alerts.push(Alert {
                    kind: AlertKind::Security,
                    level: Health::Amber,
                    node_id: None,
                    text: "Authenticator codes are off: require them for Owner, Global Admin and HR in Admin, Operations".into(),
                    path: "/admin/operations".into(),
                });
            }
            if n > 0 {
                alerts.push(Alert {
                    kind: AlertKind::Security,
                    level: Health::Amber,
                    node_id: None,
                    path: "/admin/audit".into(),
                    text: format!(
                        "{n} access or connection change{} in the last 7 days; check them in the audit trail",
                        if n == 1 { "" } else { "s" }
                    ),
                });
            }
        }
    }
    // Over budget this month (#312), where the caller can see the budget.
    for o in soft(crate::budget_actual::current_overs(conn, ctx))? {
        alerts.push(Alert {
            kind: AlertKind::OverBudget,
            path: "/plans?tab=actual".into(),
            level: Health::Amber,
            node_id: Some(o.unit_id),
            text: o.sentence(),
        });
    }
    alerts.sort_by_key(|a| std::cmp::Reverse(a.level));

    // Places.
    let mut places = Vec::new();
    let mut stmt = conn.prepare_cached(
        "SELECT n.id, n.legal_entity_id, n.name, c.time_zone FROM node n
         JOIN node c ON c.id = n.legal_entity_id
         WHERE n.kind IN ('holding_office', 'head_office', 'location') AND n.status = 'active'
           AND c.status = 'active'
         ORDER BY n.legal_entity_id, n.name",
    )?;
    let units = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (unit, company, name, ctz) in units {
        let sees = allowed(conn, &grants, cap::REPORTS_READ, unit)?
            || allowed(conn, &grants, cap::LEDGER_READ, unit)?
            || allowed(conn, &grants, cap::LEDGER_READ, company)?;
        if !sees {
            continue;
        }
        let local = localtime::local_date(ctx.now_ns, &ctz);
        let local_n = localtime::day_number(&local).unwrap_or(0);
        let (revenue, expense, labor) = month_of(conn, company, Some(unit), period_of(&local))?;
        let margin = (revenue > 0).then(|| (revenue - expense) * 10_000 / revenue);
        let target = match target_row(conn, unit)?.0 {
            Some(t) => Some(t),
            None => target_row(conn, company)?.0,
        };
        let oldest: Option<String> = conn.query_row(
            "SELECT min(due_date) FROM invoice WHERE unit_id = ?1 AND status = 'sent'
               AND due_date < ?2 AND total_cents - paid_cents - credited_cents > 0",
            rusqlite::params![unit, local],
            |r| r.get(0),
        )?;
        let overdue = oldest
            .and_then(|d| localtime::day_number(&d))
            .map(|d| local_n - d);
        let (h, reason) = health(margin, target, overdue);
        places.push(Place {
            unit_id: unit,
            company_id: company,
            name,
            revenue_cents: revenue,
            expense_cents: expense,
            labor_cents: labor,
            margin_bp: margin,
            target_margin_bp: target,
            oldest_overdue_days: overdue,
            health: h,
            reason,
        });
    }

    // Coming up.
    let mut coming_up = Vec::new();
    for (id, _, ctz) in &readable {
        let local = localtime::local_date(ctx.now_ns, ctz);
        let until = localtime::add_days(&local, COMING_UP_DAYS).unwrap_or_default();
        let mut stmt = conn.prepare_cached(
            "SELECT i.id, c.name, i.total_cents - i.paid_cents - i.credited_cents, i.due_date
             FROM invoice i JOIN client c ON c.id = i.client_id
             WHERE i.legal_entity_id = ?1 AND i.status = 'sent' AND i.due_date < ?2
               AND i.total_cents - i.paid_cents - i.credited_cents > 0
             ORDER BY i.due_date, i.id LIMIT ?3",
        )?;
        for r in stmt.query_map(rusqlite::params![id, local, MAX_COMING_UP as i64], |r| {
            Ok(Due {
                kind: DueKind::Invoice,
                id: r.get(0)?,
                company_id: *id,
                name: r.get(1)?,
                amount_cents: r.get(2)?,
                due_date: r.get(3)?,
                overdue: true,
            })
        })? {
            coming_up.push(r?);
        }
        let mut stmt = conn.prepare_cached(
            "SELECT b.id, v.name, b.total_cents - b.paid_cents, b.due_date
             FROM bill b JOIN vendor v ON v.id = b.vendor_id
             WHERE b.legal_entity_id = ?1 AND b.kind = 'bill' AND b.status = 'posted'
               AND b.due_date <= ?2 AND b.total_cents > b.paid_cents
             ORDER BY b.due_date, b.id LIMIT ?3",
        )?;
        for r in stmt.query_map(rusqlite::params![id, until, MAX_COMING_UP as i64], |r| {
            let due: String = r.get(3)?;
            Ok(Due {
                kind: DueKind::Bill,
                id: r.get(0)?,
                company_id: *id,
                name: r.get(1)?,
                amount_cents: r.get(2)?,
                overdue: due < local,
                due_date: due,
            })
        })? {
            coming_up.push(r?);
        }
    }
    coming_up.sort_by(|a, b| b.overdue.cmp(&a.overdue).then(a.due_date.cmp(&b.due_date)));
    coming_up.truncate(MAX_COMING_UP);

    // Clocked in and the bank inbox.
    let clocked_in = if grants.iter().any(|g| g.has(cap::TIME_READ)) {
        Some(soft(crate::time::clocked_in(conn, ctx))?.len() as u32)
    } else {
        None
    };
    let mut bank_inbox = None;
    for (id, _, _) in &all {
        if allowed(conn, &grants, cap::BANK_READ, *id)? {
            let n: i64 = conn.query_row(
                "SELECT count(*) FROM bank_line l JOIN bank_account a ON a.id = l.bank_account_id
                 WHERE a.legal_entity_id = ?1 AND l.status = 'new'",
                [id],
                |r| r.get(0),
            )?;
            bank_inbox = Some(bank_inbox.unwrap_or(0) + n as u32);
        }
    }

    Ok(Home {
        today,
        cash,
        month,
        needs_you,
        alerts,
        places,
        coming_up,
        clocked_in,
        bank_inbox,
    })
}

// ---------------------------------------------------------------- targets

fn company_of(conn: &Connection, node: i64) -> CoreResult<i64> {
    let (kind, le): (String, Option<i64>) = conn
        .query_row(
            "SELECT kind, legal_entity_id FROM node WHERE id = ?1",
            [node],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("node {node}")))?;
    match kind.as_str() {
        "legal_entity" => Ok(node),
        "organization" => Err(CoreError::Invalid(
            "targets are set for a company or one of its places".into(),
        )),
        _ => le.ok_or_else(|| CoreError::Invalid("that place has no company".into())),
    }
}

/// Sets a company's or place's margin target and a company's cash floor.
/// Owner only (`limits.manage` at the company). `None` clears a value.
pub fn set_target(conn: &Connection, ctx: &Ctx, t: &Target) -> CoreResult<()> {
    let company = company_of(conn, t.node_id)?;
    access::authorize(conn, ctx, cap::LIMITS_MANAGE, company)?;
    if t.target_margin_bp
        .is_some_and(|m| !(-10_000..=10_000).contains(&m))
    {
        return Err(CoreError::Invalid(
            "a margin target is -100% to 100%".into(),
        ));
    }
    if let Some(f) = t.cash_floor_cents {
        if t.node_id != company {
            return Err(CoreError::Invalid(
                "a cash floor is set for a company".into(),
            ));
        }
        if !(0..=crate::ledger::MAX_LINE_CENTS).contains(&f) {
            return Err(CoreError::Invalid("that cash floor is out of range".into()));
        }
    }
    let before = target_row(conn, t.node_id)?;
    conn.execute(
        "INSERT INTO home_target (node_id, target_margin_bp, cash_floor_cents, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (node_id) DO UPDATE SET target_margin_bp = excluded.target_margin_bp,
             cash_floor_cents = excluded.cash_floor_cents, updated_by = excluded.updated_by,
             updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![
            t.node_id,
            t.target_margin_bp,
            t.cash_floor_cents,
            &ctx.actor,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("home.target")
            .node(t.node_id)
            .record(&format!("home_target:{}", t.node_id))
            .before(format!("{before:?}").as_bytes())
            .after(format!("{:?}", (t.target_margin_bp, t.cash_floor_cents)).as_bytes()),
    )
    .map(|_| ())
}

/// Targets set at places the caller reads.
pub fn targets(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Target>> {
    let mut stmt = conn.prepare_cached(
        "SELECT node_id, target_margin_bp, cash_floor_cents FROM home_target ORDER BY node_id",
    )?;
    let all = stmt
        .query_map([], |r| {
            Ok(Target {
                node_id: r.get(0)?,
                target_margin_bp: r.get(1)?,
                cash_floor_cents: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::new();
    for t in all {
        if crate::reports::authorize_unit(conn, ctx, t.node_id).is_ok()
            || access::allows(conn, ctx, cap::LEDGER_READ, t.node_id)
        {
            out.push(t);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- metrics

/// Refreshes today's row of the daily metrics for every active company (each
/// in its own time zone). Run by a canister timer; cheap (running balances).
pub fn refresh_metrics(conn: &Connection, now_ns: u64) -> CoreResult<u32> {
    let mut n = 0;
    for (id, _, tz) in companies(conn)? {
        let day = localtime::local_date(now_ns, &tz);
        let cash = cash_of(conn, id)?;
        let (rev, exp, labor) = month_of(conn, id, None, period_of(&day))?;
        conn.execute(
            "INSERT INTO daily_metric (legal_entity_id, day, cash_cents, revenue_cents, expense_cents,
                 labor_cents, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (legal_entity_id, day) DO UPDATE SET cash_cents = excluded.cash_cents,
                 revenue_cents = excluded.revenue_cents, expense_cents = excluded.expense_cents,
                 labor_cents = excluded.labor_cents, updated_at_ns = excluded.updated_at_ns",
            rusqlite::params![id, day, cash, rev, exp, labor, now_ns as i64],
        )?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Mode;
    use crate::fixture::{give, sample, Sample, ACCOUNTANT, CONTROLLER, MANAGER, OWNER, STAFF};
    use crate::ledger::{JournalInput, LineInput};

    /// 2026-12-11 (a Friday).
    const NOW: u64 = 1_797_000_000_000_000_000;
    const DAY: u64 = 86_400_000_000_000;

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

    /// Posts debit/credit pairs at Location 1 on 2026-12-05.
    fn post(s: &Sample, pairs: &[(&str, &str, i64)]) {
        let mut lines = Vec::new();
        for (dr, cr, c) in pairs {
            for (code, debit) in [(dr, true), (cr, false)] {
                lines.push(LineInput {
                    account_id: account(s, code),
                    unit_id: s.location_1,
                    debit_cents: if debit { *c } else { 0 },
                    credit_cents: if debit { 0 } else { *c },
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
                memo: "test".into(),
                lines,
                submit: true,
            },
            "test",
        )
        .unwrap();
    }

    #[test]
    fn health_rules() {
        assert_eq!(health(Some(1_500), Some(2_000), None).0, Health::Amber);
        assert_eq!(health(Some(1_600), Some(2_000), None).0, Health::Green);
        assert_eq!(health(Some(1_000), Some(2_000), None).0, Health::Red);
        assert_eq!(health(None, Some(2_000), None), (Health::Green, None));
        assert_eq!(health(None, None, Some(29)).0, Health::Green);
        assert_eq!(health(None, None, Some(30)).0, Health::Amber);
        let (h, why) = health(Some(1_900), Some(2_000), Some(60));
        assert_eq!(h, Health::Red);
        assert_eq!(why.as_deref(), Some("A client invoice is 60 days overdue"));
        assert_eq!(business_days_between(0, 4), 2); // Thu 1970-01-01 to Mon
    }

    #[test]
    fn a_location_10_points_under_target_is_red_with_the_reason() {
        let s = sample();
        // Revenue $1,000, costs $900 (wages $600): margin 10%.
        post(
            &s,
            &[
                ("1000", "4000", 100_000),
                ("6000", "1000", 60_000),
                ("6100", "1000", 30_000),
            ],
        );
        set_target(
            &s.conn,
            &at(OWNER),
            &Target {
                node_id: s.company_a,
                target_margin_bp: Some(2_000),
                cash_floor_cents: None,
            },
        )
        .unwrap();
        let h = home(&s.conn, &at(OWNER)).unwrap();
        let l1 = h.places.iter().find(|p| p.unit_id == s.location_1).unwrap();
        assert_eq!(
            (l1.revenue_cents, l1.expense_cents, l1.labor_cents),
            (100_000, 90_000, 60_000)
        );
        assert_eq!(l1.margin_bp, Some(1_000));
        assert_eq!(l1.health, Health::Red);
        assert_eq!(
            l1.reason.as_deref(),
            Some("Margin 10% is 10 points under the 20% target")
        );
        assert_eq!(h.cash.as_ref().unwrap().total_cents, 10_000);
        assert_eq!(h.month.as_ref().unwrap().target_margin_bp, Some(2_000));
        // A place-level target wins over the company's.
        set_target(
            &s.conn,
            &at(OWNER),
            &Target {
                node_id: s.location_1,
                target_margin_bp: Some(1_200),
                cash_floor_cents: None,
            },
        )
        .unwrap();
        let h = home(&s.conn, &at(OWNER)).unwrap();
        let l1 = h.places.iter().find(|p| p.unit_id == s.location_1).unwrap();
        assert_eq!(l1.health, Health::Green);
    }

    #[test]
    fn each_role_sees_its_own_grants() {
        let s = sample();
        post(&s, &[("1000", "4000", 50_000)]);
        // Staff: no money, no places.
        give(
            &s.conn,
            OWNER,
            STAFF,
            Role::Staff,
            s.location_1,
            Mode::Operate,
        );
        let h = home(&s.conn, &at(STAFF)).unwrap();
        assert!(h.cash.is_none() && h.month.is_none() && h.places.is_empty());
        // The manager sees only their location, without company cash.
        let h = home(&s.conn, &at(MANAGER)).unwrap();
        assert!(h.cash.is_none());
        assert_eq!(
            h.places.iter().map(|p| p.unit_id).collect::<Vec<_>>(),
            vec![s.location_1]
        );
        assert!(h.clocked_in.is_some());
        // The controller and the accountant see company A's cash.
        for who in [CONTROLLER, ACCOUNTANT] {
            let h = home(&s.conn, &at(who)).unwrap();
            assert_eq!(h.cash.unwrap().total_cents, 50_000);
        }
        assert!(matches!(
            home(&s.conn, &at(crate::fixture::STRANGER)),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn cash_floor_week_change_and_targets_are_the_owners() {
        let s = sample();
        post(&s, &[("1000", "4000", 300_000)]);
        // A week ago the books showed more cash; four weeks ago, more still.
        for (days, cash) in [(28u64, 900_000i64), (7, 400_000)] {
            refresh_metrics(&s.conn, NOW - days * DAY).unwrap();
            s.conn
                .execute(
                    "UPDATE daily_metric SET cash_cents = ?1 WHERE day = ?2 AND legal_entity_id = ?3",
                    rusqlite::params![
                        cash,
                        localtime::local_date(NOW - days * DAY, "America/Chicago"),
                        s.company_a
                    ],
                )
                .unwrap();
        }
        assert!(matches!(
            set_target(
                &s.conn,
                &at(ACCOUNTANT),
                &Target {
                    node_id: s.company_a,
                    target_margin_bp: None,
                    cash_floor_cents: Some(1)
                }
            ),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            set_target(
                &s.conn,
                &at(OWNER),
                &Target {
                    node_id: s.location_1,
                    target_margin_bp: None,
                    cash_floor_cents: Some(1)
                }
            ),
            Err(CoreError::Invalid(_))
        ));
        set_target(
            &s.conn,
            &at(OWNER),
            &Target {
                node_id: s.company_a,
                target_margin_bp: None,
                cash_floor_cents: Some(200_000),
            },
        )
        .unwrap();
        let h = home(&s.conn, &at(OWNER)).unwrap();
        let c = h.cash.unwrap();
        assert_eq!(
            (c.total_cents, c.week_ago_cents, c.floor_cents),
            (300_000, Some(400_000), Some(200_000))
        );
        // Down $6,000 in 4 weeks: projected -$3,000, under the floor.
        assert_eq!(c.projected_cents, Some(-300_000));
        let low = h
            .alerts
            .iter()
            .find(|a| a.kind == AlertKind::LowCash)
            .unwrap();
        assert_eq!(low.level, Health::Amber);
        // It opens the cash forecast, where the outlook is worked on (#365).
        assert_eq!(low.path, "/plans?tab=forecast");
        assert_eq!(
            targets(&s.conn, &at(OWNER)).unwrap(),
            vec![Target {
                node_id: s.company_a,
                target_margin_bp: None,
                cash_floor_cents: Some(200_000)
            }]
        );
    }
}
