//! Candid types for regions, districts and Compare (#315).

use crate::api::NodeKindKey;
use crate::home_api::HealthKey;
use bos_core::groups as g;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GroupView {
    pub id: u64,
    pub kind: NodeKindKey,
    pub name: String,
    pub parent_group_id: Option<u64>,
    pub unit_ids: Vec<u64>,
    pub can_compare: bool,
}

impl From<g::Group> for GroupView {
    fn from(x: g::Group) -> Self {
        GroupView {
            id: x.id as u64,
            kind: x.kind.into(),
            name: x.name,
            parent_group_id: x.parent_group_id.map(|i| i as u64),
            unit_ids: x.unit_ids.into_iter().map(|i| i as u64).collect(),
            can_compare: x.can_compare,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OverseerView {
    pub principal: String,
    pub name: Option<String>,
    pub role: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CompareRowView {
    pub unit_id: u64,
    pub name: String,
    pub company_id: u64,
    pub company_name: String,
    pub sales_cents: i64,
    pub budget_sales_cents: Option<i64>,
    pub expense_cents: i64,
    pub labor_cents: i64,
    pub cash_cents: i64,
    pub health: HealthKey,
    pub reason: Option<String>,
    pub open_items: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ComparisonView {
    pub group_id: Option<u64>,
    pub name: String,
    pub period: u32,
    pub rows: Vec<CompareRowView>,
    pub companies: u32,
    pub overseers: Vec<OverseerView>,
    pub needs_look: Option<String>,
}

impl From<g::Comparison> for ComparisonView {
    fn from(c: g::Comparison) -> Self {
        ComparisonView {
            group_id: c.group_id.map(|i| i as u64),
            name: c.name,
            period: c.period,
            rows: c
                .rows
                .into_iter()
                .map(|r| CompareRowView {
                    unit_id: r.unit_id as u64,
                    name: r.name,
                    company_id: r.company_id as u64,
                    company_name: r.company_name,
                    sales_cents: r.sales_cents,
                    budget_sales_cents: r.budget_sales_cents,
                    expense_cents: r.expense_cents,
                    labor_cents: r.labor_cents,
                    cash_cents: r.cash_cents,
                    health: r.health.into(),
                    reason: r.reason,
                    open_items: r.open_items.max(0) as u64,
                })
                .collect(),
            companies: c.companies,
            overseers: c
                .overseers
                .into_iter()
                .map(|o| OverseerView {
                    principal: o.principal,
                    name: o.name,
                    role: o.role,
                })
                .collect(),
            needs_look: c.needs_look,
        }
    }
}
