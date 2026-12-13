//! Candid types for customer records (#93). Re-exported from `api`, so callers
//! see one interface. Contact details have their own type, returned only by the
//! calls that log the view.

use crate::api::{id, ApiError};
use bos_core::customers;
use candid::CandidType;
use serde::Deserialize;

/// What staff see: first name, last initial and visits.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CustomerSummaryView {
    pub id: u64,
    pub first_name: String,
    pub last_initial: String,
    pub home_unit_id: Option<u64>,
    pub visits: u32,
    pub first_visit: Option<String>,
    pub last_visit: Option<String>,
    pub has_phone: bool,
    pub has_email: bool,
    pub consent_marketing: bool,
    pub consent_reminders: bool,
    /// Deleted on request: no name or contact, visits kept.
    pub erased: bool,
}

impl From<customers::Summary> for CustomerSummaryView {
    fn from(s: customers::Summary) -> Self {
        Self {
            id: s.id as u64,
            first_name: s.first_name,
            last_initial: s.last_initial,
            home_unit_id: s.home_unit_id.map(|u| u as u64),
            visits: s.visits,
            first_visit: s.first_visit,
            last_visit: s.last_visit,
            has_phone: s.has_phone,
            has_email: s.has_email,
            consent_marketing: s.consent_marketing,
            consent_reminders: s.consent_reminders,
            erased: s.erased,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CustomerVisitView {
    pub unit_id: u64,
    pub day: String,
    pub total_cents: i64,
}

impl From<customers::Visit> for CustomerVisitView {
    fn from(v: customers::Visit) -> Self {
        Self {
            unit_id: v.unit_id as u64,
            day: v.day,
            total_cents: v.total_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CustomerView {
    pub summary: CustomerSummaryView,
    /// Newest first, up to 100.
    pub visits: Vec<CustomerVisitView>,
}

/// Full contact details (managers and the owner; each view is logged).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CustomerContactView {
    pub id: u64,
    pub first_name: String,
    pub last_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
}

impl From<customers::Contact> for CustomerContactView {
    fn from(c: customers::Contact) -> Self {
        Self {
            id: c.id as u64,
            first_name: c.first_name,
            last_name: c.last_name,
            phone: c.phone,
            email: c.email,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomerFilter {
    pub home_unit_id: Option<u64>,
    /// First-name prefix.
    pub name: Option<String>,
    pub limit: u32,
    pub offset: u32,
}

impl CustomerFilter {
    pub fn to_core(&self) -> Result<customers::Filter, ApiError> {
        Ok(customers::Filter {
            home_unit_id: self.home_unit_id.map(id).transpose()?,
            name: self.name.clone(),
            limit: self.limit,
            offset: self.offset,
        })
    }
}

/// A new customer (`id` empty) or changed details.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SaveCustomer {
    pub id: Option<u64>,
    pub first_name: String,
    pub last_name: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub home_unit_id: u64,
    pub consent_marketing: bool,
    pub consent_reminders: bool,
}

impl SaveCustomer {
    pub fn to_core(&self) -> Result<customers::Input, ApiError> {
        Ok(customers::Input {
            id: self.id.map(id).transpose()?,
            first_name: self.first_name.clone(),
            last_name: self.last_name.clone(),
            phone: self.phone.clone(),
            email: self.email.clone(),
            home_unit_id: Some(id(self.home_unit_id)?),
            consent_marketing: self.consent_marketing,
            consent_reminders: self.consent_reminders,
        })
    }
}

/// Everything kept about a customer, for a request to see their data.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CustomerExport {
    pub contact: CustomerContactView,
    pub summary: CustomerSummaryView,
    pub visits: Vec<CustomerVisitView>,
}

impl From<customers::Export> for CustomerExport {
    fn from(e: customers::Export) -> Self {
        Self {
            contact: e.contact.into(),
            summary: e.summary.into(),
            visits: e.visits.into_iter().map(Into::into).collect(),
        }
    }
}

/// Marketing (texts and email) or appointment reminders (#186).
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentKindKey {
    Marketing,
    Reminders,
}

impl From<ConsentKindKey> for customers::ConsentKind {
    fn from(k: ConsentKindKey) -> Self {
        match k {
            ConsentKindKey::Marketing => customers::ConsentKind::Marketing,
            ConsentKindKey::Reminders => customers::ConsentKind::Reminders,
        }
    }
}

impl From<customers::ConsentKind> for ConsentKindKey {
    fn from(k: customers::ConsentKind) -> Self {
        match k {
            customers::ConsentKind::Marketing => ConsentKindKey::Marketing,
            customers::ConsentKind::Reminders => ConsentKindKey::Reminders,
        }
    }
}

/// How a consent was given or withdrawn.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentSourceKey {
    Staff,
    Booking,
    StopReply,
    Unsubscribe,
    DeletedOnRequest,
}

impl From<customers::ConsentSource> for ConsentSourceKey {
    fn from(s: customers::ConsentSource) -> Self {
        use customers::ConsentSource as S;
        match s {
            S::Staff => ConsentSourceKey::Staff,
            S::Booking => ConsentSourceKey::Booking,
            S::StopReply => ConsentSourceKey::StopReply,
            S::Unsubscribe => ConsentSourceKey::Unsubscribe,
            S::DeletedOnRequest => ConsentSourceKey::DeletedOnRequest,
        }
    }
}

/// One change of a customer's consent. No contact details.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConsentEventView {
    pub kind: ConsentKindKey,
    pub given: bool,
    pub source: ConsentSourceKey,
    pub at_ns: u64,
    pub recorded_by: String,
}

impl From<customers::ConsentEvent> for ConsentEventView {
    fn from(e: customers::ConsentEvent) -> Self {
        Self {
            kind: e.kind.into(),
            given: e.given,
            source: e.source.into(),
            at_ns: e.at_ns,
            recorded_by: e.recorded_by,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SetConsentRequest {
    pub customer_id: u64,
    pub kind: ConsentKindKey,
    pub given: bool,
}
