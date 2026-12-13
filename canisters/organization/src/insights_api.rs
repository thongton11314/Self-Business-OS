//! Candid types for Insights (#99).

use bos_core::insights as i;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InsightMonth {
    pub period: u32,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub labor_cents: i64,
    /// From the past-years upload, not the books.
    pub imported: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InsightYear {
    pub year: u32,
    pub months: u32,
    pub revenue_cents: i64,
    pub profit_cents: i64,
    pub labor_cents: i64,
    pub customers: Option<i64>,
    pub staff: Option<i64>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsightKind {
    Location,
    BusinessLine,
}

impl From<i::GrowthKind> for InsightKind {
    fn from(k: i::GrowthKind) -> Self {
        match k {
            i::GrowthKind::Location => InsightKind::Location,
            i::GrowthKind::BusinessLine => InsightKind::BusinessLine,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GrowthView {
    pub kind: InsightKind,
    pub id: u64,
    pub name: String,
    pub last12_cents: i64,
    pub prior12_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RunRateView {
    pub revenue_cents: i64,
    pub profit_cents: i64,
    pub trailing12_revenue_cents: i64,
    pub trailing12_profit_cents: i64,
    pub prior12_revenue_cents: i64,
    pub prior12_profit_cents: i64,
    pub cash_cents: i64,
    pub loans_owed_cents: Option<i64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoiPoint {
    pub period: u32,
    pub invested_cents: i64,
    pub returned_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoiView {
    pub kind: InsightKind,
    pub id: u64,
    pub name: String,
    pub since: Option<u32>,
    pub invested_cents: i64,
    pub returned_cents: i64,
    pub paid_back: Option<u32>,
    pub curve: Vec<RoiPoint>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InsightsView {
    pub to_period: u32,
    pub months: Vec<InsightMonth>,
    pub years: Vec<InsightYear>,
    pub run_rate: RunRateView,
    pub growth: Vec<GrowthView>,
    pub roi: Vec<RoiView>,
}

impl From<i::Insights> for InsightsView {
    fn from(x: i::Insights) -> Self {
        let r = x.run_rate;
        InsightsView {
            to_period: x.to_period,
            months: x
                .months
                .into_iter()
                .map(|m| InsightMonth {
                    period: m.period,
                    revenue_cents: m.revenue_cents,
                    expense_cents: m.expense_cents,
                    labor_cents: m.labor_cents,
                    imported: m.imported,
                })
                .collect(),
            years: x
                .years
                .into_iter()
                .map(|y| InsightYear {
                    year: y.year,
                    months: y.months,
                    revenue_cents: y.revenue_cents,
                    profit_cents: y.profit_cents,
                    labor_cents: y.labor_cents,
                    customers: y.customers,
                    staff: y.staff,
                })
                .collect(),
            run_rate: RunRateView {
                revenue_cents: r.revenue_cents,
                profit_cents: r.profit_cents,
                trailing12_revenue_cents: r.trailing12_revenue_cents,
                trailing12_profit_cents: r.trailing12_profit_cents,
                prior12_revenue_cents: r.prior12_revenue_cents,
                prior12_profit_cents: r.prior12_profit_cents,
                cash_cents: r.cash_cents,
                loans_owed_cents: r.loans_owed_cents,
            },
            growth: x
                .growth
                .into_iter()
                .map(|g| GrowthView {
                    kind: g.kind.into(),
                    id: g.id as u64,
                    name: g.name,
                    last12_cents: g.last12_cents,
                    prior12_cents: g.prior12_cents,
                })
                .collect(),
            roi: x
                .roi
                .into_iter()
                .map(|r| RoiView {
                    kind: r.kind.into(),
                    id: r.id as u64,
                    name: r.name,
                    since: r.since,
                    invested_cents: r.invested_cents,
                    returned_cents: r.returned_cents,
                    paid_back: r.paid_back,
                    curve: r
                        .curve
                        .into_iter()
                        .map(|(period, invested_cents, returned_cents)| RoiPoint {
                            period,
                            invested_cents,
                            returned_cents,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}
