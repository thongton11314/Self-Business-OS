//! Candid types for loyalty measures and at-risk customers (#94).

use bos_core::loyalty as l;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LoyaltyMonth {
    pub period: u32,
    pub new: u32,
    pub returning: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AtRiskCustomer {
    pub customer_id: u64,
    pub first_name: String,
    pub last_initial: String,
    pub home_unit_id: Option<u64>,
    pub last_visit: String,
    pub days_since: u32,
    pub usual_gap_days: u32,
    pub visits: u32,
    pub lifetime_cents: i64,
}

impl From<l::AtRisk> for AtRiskCustomer {
    fn from(a: l::AtRisk) -> Self {
        Self {
            customer_id: a.customer_id as u64,
            first_name: a.first_name,
            last_initial: a.last_initial,
            home_unit_id: a.home_unit_id.map(|u| u as u64),
            last_visit: a.last_visit,
            days_since: a.days_since,
            usual_gap_days: a.usual_gap_days,
            visits: a.visits,
            lifetime_cents: a.lifetime_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LoyaltyView {
    /// The organization, company or place these are for.
    pub node_id: u64,
    /// The day the figures were worked out for (once a day by a timer).
    pub as_of: String,
    /// Worked out for this request because the timer hasn't run yet.
    pub live: bool,
    pub repeat_base: u32,
    pub repeat_returned: u32,
    pub repeat_base_prior: u32,
    pub repeat_returned_prior: u32,
    pub customers_12m: u32,
    pub visits_12m: u32,
    pub orders_12m: u32,
    pub sales_12m_cents: i64,
    pub customers_all: u32,
    pub lifetime_cents: i64,
    pub months: Vec<LoyaltyMonth>,
    pub at_risk_total: u32,
    pub at_risk: Vec<AtRiskCustomer>,
}

impl From<l::Loyalty> for LoyaltyView {
    fn from(v: l::Loyalty) -> Self {
        let c = v.counts;
        Self {
            node_id: v.node_id as u64,
            as_of: v.as_of,
            live: v.live,
            repeat_base: c.repeat_base,
            repeat_returned: c.repeat_returned,
            repeat_base_prior: c.repeat_base_prior,
            repeat_returned_prior: c.repeat_returned_prior,
            customers_12m: c.customers_12m,
            visits_12m: c.visits_12m,
            orders_12m: c.orders_12m,
            sales_12m_cents: c.sales_12m_cents,
            customers_all: c.customers_all,
            lifetime_cents: c.lifetime_cents,
            months: v
                .months
                .into_iter()
                .map(|m| LoyaltyMonth {
                    period: m.period,
                    new: m.new,
                    returning: m.returning,
                })
                .collect(),
            at_risk_total: v.at_risk_total,
            at_risk: v.at_risk.into_iter().map(Into::into).collect(),
        }
    }
}

/// An at-risk customer with contact details, for the manager's export.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AtRiskContactView {
    pub customer: AtRiskCustomer,
    pub last_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub consent_marketing: bool,
}

impl From<l::AtRiskContact> for AtRiskContactView {
    fn from(c: l::AtRiskContact) -> Self {
        Self {
            customer: c.risk.into(),
            last_name: c.last_name,
            phone: c.phone,
            email: c.email,
            consent_marketing: c.consent_marketing,
        }
    }
}
