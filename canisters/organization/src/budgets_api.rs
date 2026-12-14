//! Candid types for budgets by month (#311).

use bos_core::budgets as b;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetStatus {
    Draft,
    Submitted,
    Returned,
    Approved,
    Superseded,
}

impl From<b::Status> for BudgetStatus {
    fn from(s: b::Status) -> Self {
        match s {
            b::Status::Draft => Self::Draft,
            b::Status::Submitted => Self::Submitted,
            b::Status::Returned => Self::Returned,
            b::Status::Approved => Self::Approved,
            b::Status::Superseded => Self::Superseded,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetVersionView {
    pub id: u64,
    pub version: u32,
    pub status: BudgetStatus,
    /// The owner's note when sending back or approving.
    pub note: String,
    pub updated_by: String,
    pub updated_at_ns: u64,
    pub decided_by: Option<String>,
    pub decided_at_ns: Option<u64>,
    pub money_in_cents: i64,
    pub money_out_cents: i64,
}

impl From<b::Version> for BudgetVersionView {
    fn from(v: b::Version) -> Self {
        Self {
            id: v.id as u64,
            version: v.version,
            status: v.status.into(),
            note: v.note,
            updated_by: v.updated_by,
            updated_at_ns: v.updated_at_ns,
            decided_by: v.decided_by,
            decided_at_ns: v.decided_at_ns,
            money_in_cents: v.money_in_cents,
            money_out_cents: v.money_out_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetLineView {
    pub account_id: u64,
    pub code: String,
    pub name: String,
    pub revenue: bool,
    /// Twelve amounts, one per month of the fiscal year.
    pub months: Vec<i64>,
    /// The same months a year earlier, from the books.
    pub last_year: Vec<i64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetView {
    pub version: BudgetVersionView,
    pub unit_id: u64,
    pub unit_name: String,
    pub company_id: u64,
    pub year: u32,
    /// The twelve months (YYYYMM).
    pub periods: Vec<u32>,
    pub lines: Vec<BudgetLineView>,
    pub can_edit: bool,
    pub can_decide: bool,
}

impl From<b::Budget> for BudgetView {
    fn from(x: b::Budget) -> Self {
        Self {
            version: x.version.into(),
            unit_id: x.unit_id as u64,
            unit_name: x.unit_name,
            company_id: x.company_id as u64,
            year: x.year,
            periods: x.periods,
            lines: x
                .lines
                .into_iter()
                .map(|l| BudgetLineView {
                    account_id: l.account_id as u64,
                    code: l.code,
                    name: l.name,
                    revenue: l.revenue,
                    months: l.months,
                    last_year: l.last_year,
                })
                .collect(),
            can_edit: x.can_edit,
            can_decide: x.can_decide,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetCellInput {
    pub account_id: u64,
    pub period: u32,
    pub amount_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetUnitTotalsView {
    pub unit_id: u64,
    pub unit_name: String,
    pub version: Option<u32>,
    pub waiting: bool,
    pub money_in: Vec<i64>,
    pub money_out: Vec<i64>,
}

impl From<b::UnitTotals> for BudgetUnitTotalsView {
    fn from(u: b::UnitTotals) -> Self {
        Self {
            unit_id: u.unit_id as u64,
            unit_name: u.unit_name,
            version: u.version,
            waiting: u.waiting,
            money_in: u.money_in,
            money_out: u.money_out,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WaitingBudgetView {
    pub id: u64,
    pub unit_id: u64,
    pub unit_name: String,
    pub year_label: String,
    pub version: u32,
    pub sent_at_ns: u64,
}

impl From<b::Waiting> for WaitingBudgetView {
    fn from(w: b::Waiting) -> Self {
        Self {
            id: w.id as u64,
            unit_id: w.unit_id as u64,
            unit_name: w.unit_name,
            year_label: w.year_label,
            version: w.version,
            sent_at_ns: w.sent_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetVersionsView {
    pub versions: Vec<BudgetVersionView>,
    /// The caller may start or change a draft here.
    pub can_draft: bool,
}

impl From<b::VersionList> for BudgetVersionsView {
    fn from(l: b::VersionList) -> Self {
        Self {
            versions: l.versions.into_iter().map(Into::into).collect(),
            can_draft: l.can_draft,
        }
    }
}

// ---- budget versus actual (#312) ----

use bos_core::budget_actual as ba;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetAlertSettings {
    pub over_pct: u32,
    pub amber_pts: u32,
    pub red_pts: u32,
}

impl From<ba::Settings> for BudgetAlertSettings {
    fn from(s: ba::Settings) -> Self {
        Self {
            over_pct: s.over_pct,
            amber_pts: s.amber_pts,
            red_pts: s.red_pts,
        }
    }
}

impl From<BudgetAlertSettings> for ba::Settings {
    fn from(s: BudgetAlertSettings) -> Self {
        Self {
            over_pct: s.over_pct,
            amber_pts: s.amber_pts,
            red_pts: s.red_pts,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetCategoryView {
    pub account_id: u64,
    pub code: String,
    pub name: String,
    pub revenue: bool,
    pub budget_cents: i64,
    pub actual_cents: i64,
    pub over: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetUnitView {
    pub unit_id: u64,
    pub name: String,
    pub has_budget: bool,
    pub budget_profit_cents: i64,
    pub actual_profit_cents: i64,
    /// Actual margin minus planned margin, in basis points.
    pub margin_gap_bp: Option<i64>,
    pub health: Option<crate::home_api::HealthKey>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetOverView {
    pub unit_id: u64,
    pub unit_name: String,
    pub account_id: u64,
    pub account_name: String,
    pub period: u32,
    pub actual_cents: i64,
    pub budget_cents: i64,
    pub text: String,
    pub note: String,
    pub note_by: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BudgetComparisonView {
    pub settings: BudgetAlertSettings,
    pub categories: Vec<BudgetCategoryView>,
    pub units: Vec<BudgetUnitView>,
    pub alerts: Vec<BudgetOverView>,
}

impl From<ba::Comparison> for BudgetComparisonView {
    fn from(c: ba::Comparison) -> Self {
        Self {
            settings: c.settings.into(),
            categories: c
                .categories
                .into_iter()
                .map(|r| BudgetCategoryView {
                    account_id: r.account_id as u64,
                    code: r.code,
                    name: r.name,
                    revenue: r.revenue,
                    budget_cents: r.budget_cents,
                    actual_cents: r.actual_cents,
                    over: r.over,
                })
                .collect(),
            units: c
                .units
                .into_iter()
                .map(|u| BudgetUnitView {
                    unit_id: u.unit_id as u64,
                    name: u.name,
                    has_budget: u.has_budget,
                    budget_profit_cents: u.budget_profit_cents,
                    actual_profit_cents: u.actual_profit_cents,
                    margin_gap_bp: u.margin_gap_bp,
                    health: u.health.map(Into::into),
                })
                .collect(),
            alerts: c
                .alerts
                .into_iter()
                .map(|o| BudgetOverView {
                    text: o.sentence(),
                    unit_id: o.unit_id as u64,
                    unit_name: o.unit_name,
                    account_id: o.account_id as u64,
                    account_name: o.account_name,
                    period: o.period,
                    actual_cents: o.actual_cents,
                    budget_cents: o.budget_cents,
                    note: o.note,
                    note_by: o.note_by,
                })
                .collect(),
        }
    }
}

// ---- 13-week cash forecast (#313) ----

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ForecastWeekView {
    /// The Monday that starts it (YYYY-MM-DD).
    pub start: String,
    pub known_in_cents: i64,
    pub budget_in_cents: i64,
    pub known_out_cents: i64,
    pub budget_out_cents: i64,
    pub cash_end_cents: i64,
    pub low_end_cents: Option<i64>,
    pub high_end_cents: Option<i64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashForecastView {
    pub cash_today_cents: i64,
    pub weeks: Vec<ForecastWeekView>,
    /// False: no approved budget; known items only.
    pub with_budget: bool,
    /// Months of history behind the range (none below 3).
    pub range_months: u32,
    pub floor_cents: Option<i64>,
    /// First week (0-based) whose low case is under the floor.
    pub under_floor_week: Option<u32>,
    pub lowest_cents: i64,
    pub lowest_week: u32,
}

impl From<bos_core::cash_forecast::Forecast> for CashForecastView {
    fn from(f: bos_core::cash_forecast::Forecast) -> Self {
        Self {
            cash_today_cents: f.cash_today_cents,
            weeks: f
                .weeks
                .into_iter()
                .map(|w| ForecastWeekView {
                    start: w.start,
                    known_in_cents: w.known_in_cents,
                    budget_in_cents: w.budget_in_cents,
                    known_out_cents: w.known_out_cents,
                    budget_out_cents: w.budget_out_cents,
                    cash_end_cents: w.cash_end_cents,
                    low_end_cents: w.low_end_cents,
                    high_end_cents: w.high_end_cents,
                })
                .collect(),
            with_budget: f.with_budget,
            range_months: f.range_months,
            floor_cents: f.floor_cents,
            under_floor_week: f.under_floor_week.map(|w| w as u32),
            lowest_cents: f.lowest_cents,
            lowest_week: f.lowest_week as u32,
        }
    }
}
