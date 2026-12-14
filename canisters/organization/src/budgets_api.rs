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
