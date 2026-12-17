//! Candid types for Home (#100) and the daily metrics timer.

use crate::api::{id, ApiError};
use bos_core::home as h;
use candid::CandidType;
use serde::Deserialize;

/// How often today's daily metrics are refreshed.
pub const METRICS_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// The loyalty refresh starts another scope only below this many instructions
/// in the timer's message (the whole organization costs about 10B at
/// year-three size, so a step ends under the 40B message limit).
pub const LOYALTY_STEP_UNTIL: u64 = 15_000_000_000;

/// Starts the hourly metrics timer (on install and upgrade).
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(METRICS_INTERVAL, || async {
        // One cycles balance a day for hosting health (#73), frozen or not.
        let _ = crate::db::with_conn(|c| {
            bos_core::ops::sample(c, crate::now_ns(), ic_cdk::api::canister_cycle_balance())
        });
        if crate::frozen() {
            return;
        }
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::home::refresh_metrics(tx, crate::now_ns()))
        });
        // Over-budget categories this month (#312), once per month each.
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::budget_actual::check(tx, crate::now_ns()))
        });
        // Ownership handovers whose 72-hour wait ended, and offers that expired (#326).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::handover::run_due(tx, crate::now_ns()))
        });
        // Owner removals and step-downs whose 24-hour wait ended (decision 0050).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::owners::run_due(tx, crate::now_ns()))
        });
        // Late directives go up the tree (#316), each step once.
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::directives::check(tx, crate::now_ns()))
        });
        // This period's location reviews open; late ones go up the tree (#317).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::reviews::check(tx, crate::now_ns()))
        });
        // Companies whose bookkeeping checks turned on or off (decision 0083).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::self_approval::check(tx, crate::now_ns()))
        });
        // The quarterly access review reminder (#289), once per due date.
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::access_review::remind(tx, crate::now_ns()))
        });
        // Loyalty figures once a day, one scope at a time while this message has
        // room (a step stays well under the 40B limit; the rest waits an hour).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                bos_core::loyalty::refresh(tx, crate::now_ns(), &mut || {
                    ic_cdk::api::performance_counter(0) < LOYALTY_STEP_UNTIL
                })
            })
        });
    });
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthKey {
    Green,
    Amber,
    Red,
}

impl From<h::Health> for HealthKey {
    fn from(v: h::Health) -> Self {
        match v {
            h::Health::Green => HealthKey::Green,
            h::Health::Amber => HealthKey::Amber,
            h::Health::Red => HealthKey::Red,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitingKindKey {
    Claims,
    Timesheets,
    Bills,
    InvoiceCredits,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WaitingView {
    pub kind: WaitingKindKey,
    pub count: u32,
    pub oldest_at_ns: u64,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKindKey {
    LowCash,
    OverdueClient,
    UnusualSpend,
    OverBudget,
    ApprovalWaiting,
    Security,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AlertView {
    pub kind: AlertKindKey,
    /// Amber or Red.
    pub level: HealthKey,
    pub node_id: Option<u64>,
    /// A plain sentence.
    pub text: String,
    /// Where it is acted on: an app path with the tab, such as `/bills?tab=invoices`.
    pub path: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashView {
    pub total_cents: i64,
    /// The nearest daily figure at least a week ago.
    pub week_ago_cents: Option<i64>,
    pub floor_cents: Option<i64>,
    /// Today plus the change over the last four weeks.
    pub projected_cents: Option<i64>,
    pub companies: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MonthView {
    /// YYYYMM.
    pub period: u32,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub last_revenue_cents: i64,
    pub last_expense_cents: i64,
    pub target_margin_bp: Option<i64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaceHealthView {
    pub unit_id: u64,
    pub company_id: u64,
    pub name: String,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub labor_cents: i64,
    /// Basis points (1% = 100); none without revenue this month.
    pub margin_bp: Option<i64>,
    pub target_margin_bp: Option<i64>,
    pub oldest_overdue_days: Option<i64>,
    pub health: HealthKey,
    /// Why it isn't green.
    pub reason: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueKindKey {
    Bill,
    Invoice,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DueView {
    pub kind: DueKindKey,
    pub id: u64,
    pub company_id: u64,
    /// Vendor or client.
    pub name: String,
    pub amount_cents: i64,
    pub due_date: String,
    pub overdue: bool,
}

/// What Home shows the caller; sections they have no access to are empty.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HomeView {
    pub today: String,
    pub cash: Option<CashView>,
    pub month: Option<MonthView>,
    pub needs_you: Vec<WaitingView>,
    pub alerts: Vec<AlertView>,
    pub places: Vec<PlaceHealthView>,
    pub coming_up: Vec<DueView>,
    /// People clocked in now at the caller's places; none without time.read.
    pub clocked_in: Option<u32>,
    /// New bank lines to review; none without bank.read.
    pub bank_inbox: Option<u32>,
}

impl From<h::Home> for HomeView {
    fn from(v: h::Home) -> Self {
        Self {
            today: v.today,
            cash: v.cash.map(|c| CashView {
                total_cents: c.total_cents,
                week_ago_cents: c.week_ago_cents,
                floor_cents: c.floor_cents,
                projected_cents: c.projected_cents,
                companies: c.companies,
            }),
            month: v.month.map(|m| MonthView {
                period: m.period,
                revenue_cents: m.revenue_cents,
                expense_cents: m.expense_cents,
                last_revenue_cents: m.last_revenue_cents,
                last_expense_cents: m.last_expense_cents,
                target_margin_bp: m.target_margin_bp,
            }),
            needs_you: v
                .needs_you
                .into_iter()
                .map(|w| WaitingView {
                    kind: match w.kind {
                        h::WaitingKind::Claims => WaitingKindKey::Claims,
                        h::WaitingKind::Timesheets => WaitingKindKey::Timesheets,
                        h::WaitingKind::Bills => WaitingKindKey::Bills,
                        h::WaitingKind::InvoiceCredits => WaitingKindKey::InvoiceCredits,
                    },
                    count: w.count,
                    oldest_at_ns: w.oldest_at_ns,
                })
                .collect(),
            alerts: v
                .alerts
                .into_iter()
                .map(|a| AlertView {
                    kind: match a.kind {
                        h::AlertKind::LowCash => AlertKindKey::LowCash,
                        h::AlertKind::OverdueClient => AlertKindKey::OverdueClient,
                        h::AlertKind::UnusualSpend => AlertKindKey::UnusualSpend,
                        h::AlertKind::OverBudget => AlertKindKey::OverBudget,
                        h::AlertKind::ApprovalWaiting => AlertKindKey::ApprovalWaiting,
                        h::AlertKind::Security => AlertKindKey::Security,
                    },
                    level: a.level.into(),
                    node_id: a.node_id.map(|x| x as u64),
                    text: a.text,
                    path: a.path,
                })
                .collect(),
            places: v
                .places
                .into_iter()
                .map(|p| PlaceHealthView {
                    unit_id: p.unit_id as u64,
                    company_id: p.company_id as u64,
                    name: p.name,
                    revenue_cents: p.revenue_cents,
                    expense_cents: p.expense_cents,
                    labor_cents: p.labor_cents,
                    margin_bp: p.margin_bp,
                    target_margin_bp: p.target_margin_bp,
                    oldest_overdue_days: p.oldest_overdue_days,
                    health: p.health.into(),
                    reason: p.reason,
                })
                .collect(),
            coming_up: v
                .coming_up
                .into_iter()
                .map(|d| DueView {
                    kind: match d.kind {
                        h::DueKind::Bill => DueKindKey::Bill,
                        h::DueKind::Invoice => DueKindKey::Invoice,
                    },
                    id: d.id as u64,
                    company_id: d.company_id as u64,
                    name: d.name,
                    amount_cents: d.amount_cents,
                    due_date: d.due_date,
                    overdue: d.overdue,
                })
                .collect(),
            clocked_in: v.clocked_in,
            bank_inbox: v.bank_inbox,
        }
    }
}

/// A company's or place's margin target, and a company's cash floor.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HomeTargetView {
    pub node_id: u64,
    /// Basis points (20% = 2000); none clears it.
    pub target_margin_bp: Option<i64>,
    /// Companies only; none clears it.
    pub cash_floor_cents: Option<i64>,
}

impl HomeTargetView {
    pub fn to_core(&self) -> Result<h::Target, ApiError> {
        Ok(h::Target {
            node_id: id(self.node_id)?,
            target_margin_bp: self.target_margin_bp,
            cash_floor_cents: self.cash_floor_cents,
        })
    }
}

impl From<h::Target> for HomeTargetView {
    fn from(t: h::Target) -> Self {
        Self {
            node_id: t.node_id as u64,
            target_margin_bp: t.target_margin_bp,
            cash_floor_cents: t.cash_floor_cents,
        }
    }
}
