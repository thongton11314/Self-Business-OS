//! Candid types for what-if scenarios (#314).

use bos_core::scenarios as s;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FundingView {
    pub loan_cents: i64,
    pub rate_bp: i64,
    pub term_months: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum LeverView {
    Hire {
        title: String,
        count: u32,
        monthly_cost_cents: i64,
        monthly_revenue_cents: i64,
        start_month: u32,
        ramp_months: u32,
    },
    ChangePrices {
        change_bp: i64,
        start_month: u32,
    },
    OpenLocation {
        name: String,
        upfront_cents: i64,
        monthly_revenue_cents: i64,
        monthly_cost_cents: i64,
        start_month: u32,
        ramp_months: u32,
        funding: FundingView,
    },
    Promotion {
        change_bp: i64,
        cost_cents: i64,
        start_month: u32,
        months: u32,
    },
    LoseClient {
        name: String,
        monthly_revenue_cents: i64,
        start_month: u32,
    },
    LaunchLine {
        name: String,
        upfront_cents: i64,
        monthly_revenue_cents: i64,
        monthly_cost_cents: i64,
        start_month: u32,
        ramp_months: u32,
        funding: FundingView,
    },
}

fn f_in(f: FundingView) -> s::Funding {
    s::Funding {
        loan_cents: f.loan_cents,
        rate_bp: f.rate_bp,
        term_months: f.term_months,
    }
}
fn f_out(f: s::Funding) -> FundingView {
    FundingView {
        loan_cents: f.loan_cents,
        rate_bp: f.rate_bp,
        term_months: f.term_months,
    }
}

impl From<LeverView> for s::Lever {
    fn from(l: LeverView) -> Self {
        match l {
            LeverView::Hire {
                title,
                count,
                monthly_cost_cents,
                monthly_revenue_cents,
                start_month,
                ramp_months,
            } => s::Lever::Hire {
                title,
                count,
                monthly_cost_cents,
                monthly_revenue_cents,
                start_month,
                ramp_months,
            },
            LeverView::ChangePrices {
                change_bp,
                start_month,
            } => s::Lever::ChangePrices {
                change_bp,
                start_month,
            },
            LeverView::OpenLocation {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding,
            } => s::Lever::OpenLocation {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding: f_in(funding),
            },
            LeverView::Promotion {
                change_bp,
                cost_cents,
                start_month,
                months,
            } => s::Lever::Promotion {
                change_bp,
                cost_cents,
                start_month,
                months,
            },
            LeverView::LoseClient {
                name,
                monthly_revenue_cents,
                start_month,
            } => s::Lever::LoseClient {
                name,
                monthly_revenue_cents,
                start_month,
            },
            LeverView::LaunchLine {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding,
            } => s::Lever::LaunchLine {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding: f_in(funding),
            },
        }
    }
}

impl From<s::Lever> for LeverView {
    fn from(l: s::Lever) -> Self {
        match l {
            s::Lever::Hire {
                title,
                count,
                monthly_cost_cents,
                monthly_revenue_cents,
                start_month,
                ramp_months,
            } => LeverView::Hire {
                title,
                count,
                monthly_cost_cents,
                monthly_revenue_cents,
                start_month,
                ramp_months,
            },
            s::Lever::ChangePrices {
                change_bp,
                start_month,
            } => LeverView::ChangePrices {
                change_bp,
                start_month,
            },
            s::Lever::OpenLocation {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding,
            } => LeverView::OpenLocation {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding: f_out(funding),
            },
            s::Lever::Promotion {
                change_bp,
                cost_cents,
                start_month,
                months,
            } => LeverView::Promotion {
                change_bp,
                cost_cents,
                start_month,
                months,
            },
            s::Lever::LoseClient {
                name,
                monthly_revenue_cents,
                start_month,
            } => LeverView::LoseClient {
                name,
                monthly_revenue_cents,
                start_month,
            },
            s::Lever::LaunchLine {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding,
            } => LeverView::LaunchLine {
                name,
                upfront_cents,
                monthly_revenue_cents,
                monthly_cost_cents,
                start_month,
                ramp_months,
                funding: f_out(funding),
            },
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScenarioOutcomeView {
    /// Cash at the end of each of the 36 months, with the scenario.
    pub cash: Vec<i64>,
    /// The same at the current pace.
    pub pace_cash: Vec<i64>,
    pub profit_year1_cents: i64,
    pub profit_3y_cents: i64,
    pub pace_profit_year1_cents: i64,
    pub pace_profit_3y_cents: i64,
    pub lowest_cash_cents: i64,
    pub lowest_month: u32,
    pub floor_cents: Option<i64>,
    pub interest_cents: i64,
    pub loan_owed_cents: i64,
    pub pays_back_month: Option<u32>,
    /// The current pace it starts from.
    pub monthly_revenue_cents: i64,
    pub monthly_expense_cents: i64,
    pub cash_today_cents: i64,
}

impl From<s::Outcome> for ScenarioOutcomeView {
    fn from(o: s::Outcome) -> Self {
        Self {
            cash: o.months.iter().map(|m| m.cash_cents).collect(),
            pace_cash: o.months.iter().map(|m| m.pace_cash_cents).collect(),
            profit_year1_cents: o.profit_year1_cents,
            profit_3y_cents: o.profit_3y_cents,
            pace_profit_year1_cents: o.pace_profit_year1_cents,
            pace_profit_3y_cents: o.pace_profit_3y_cents,
            lowest_cash_cents: o.lowest_cash_cents,
            lowest_month: o.lowest_month,
            floor_cents: o.floor_cents,
            interest_cents: o.interest_cents,
            loan_owed_cents: o.loan_owed_cents,
            pays_back_month: o.pays_back_month,
            monthly_revenue_cents: o.base.monthly_revenue_cents,
            monthly_expense_cents: o.base.monthly_expense_cents,
            cash_today_cents: o.base.cash_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedScenarioView {
    pub id: u64,
    pub scope_id: u64,
    pub name: String,
    pub levers: Vec<LeverView>,
    pub updated_by: String,
    pub updated_at_ns: u64,
    pub outcome: ScenarioOutcomeView,
}

impl From<(s::Saved, s::Outcome)> for SavedScenarioView {
    fn from((x, o): (s::Saved, s::Outcome)) -> Self {
        Self {
            id: x.id as u64,
            scope_id: x.scope_id as u64,
            name: x.name,
            levers: x.levers.into_iter().map(Into::into).collect(),
            updated_by: x.updated_by,
            updated_at_ns: x.updated_at_ns,
            outcome: o.into(),
        }
    }
}
