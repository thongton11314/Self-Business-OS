//! Candid types for admin operations (#73): freeze, retention, session length
//! and hosting health.

use crate::api::RoleKey;
use bos_core::ops as o;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FreezeView {
    pub frozen: bool,
    pub reason: Option<String>,
    pub at_ns: Option<u64>,
}

impl From<o::Freeze> for FreezeView {
    fn from(f: o::Freeze) -> Self {
        Self {
            frozen: f.frozen,
            reason: f.reason,
            at_ns: f.at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordTypeKey {
    Financial,
    Payroll,
    AuditTrail,
    Customers,
    Documents,
}

impl From<o::RecordType> for RecordTypeKey {
    fn from(t: o::RecordType) -> Self {
        match t {
            o::RecordType::Financial => Self::Financial,
            o::RecordType::Payroll => Self::Payroll,
            o::RecordType::AuditTrail => Self::AuditTrail,
            o::RecordType::Customers => Self::Customers,
            o::RecordType::Documents => Self::Documents,
        }
    }
}

impl From<RecordTypeKey> for o::RecordType {
    fn from(t: RecordTypeKey) -> Self {
        match t {
            RecordTypeKey::Financial => Self::Financial,
            RecordTypeKey::Payroll => Self::Payroll,
            RecordTypeKey::AuditTrail => Self::AuditTrail,
            RecordTypeKey::Customers => Self::Customers,
            RecordTypeKey::Documents => Self::Documents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RetentionView {
    pub record_type: RecordTypeKey,
    pub years: u32,
    /// The fewest years allowed (7 for financial and payroll records).
    pub floor_years: u32,
}

impl From<o::Retention> for RetentionView {
    fn from(r: o::Retention) -> Self {
        Self {
            record_type: r.record_type.into(),
            years: r.years,
            floor_years: r.floor_years,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SessionLengthView {
    pub role: RoleKey,
    pub hours: u32,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostingLevel {
    Ok,
    /// Under 90 days of cycles left.
    Watch,
    /// Under 30 days left.
    Urgent,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HostingView {
    pub cycles: candid::Nat,
    pub burn_per_day: Option<candid::Nat>,
    pub days_left: Option<u64>,
    pub level: HostingLevel,
    pub samples: u32,
    pub stable_bytes: u64,
    pub heap_bytes: u64,
    pub database_bytes: u64,
    pub freeze: FreezeView,
}

impl From<o::Hosting> for HostingView {
    fn from(h: o::Hosting) -> Self {
        Self {
            cycles: h.measured.cycles.into(),
            burn_per_day: h.burn_per_day.map(Into::into),
            days_left: h.days_left,
            level: match h.level {
                o::Level::Ok => HostingLevel::Ok,
                o::Level::Watch => HostingLevel::Watch,
                o::Level::Urgent => HostingLevel::Urgent,
            },
            samples: h.samples,
            stable_bytes: h.measured.stable_bytes,
            heap_bytes: h.measured.heap_bytes,
            database_bytes: h.measured.database_bytes,
            freeze: h.frozen.into(),
        }
    }
}

/// What the canister measures about itself now.
pub fn measure(conn: &bos_core::rusqlite::Connection) -> o::Measured {
    let database_bytes: i64 = conn
        .query_row(
            "SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    #[cfg(target_arch = "wasm32")]
    let (cycles, stable_bytes, heap_bytes) = (
        ic_cdk::api::canister_cycle_balance(),
        ic_cdk::stable::stable_size() * 65_536,
        core::arch::wasm32::memory_size(0) as u64 * 65_536,
    );
    #[cfg(not(target_arch = "wasm32"))]
    let (cycles, stable_bytes, heap_bytes) = (0u128, 0u64, 0u64);
    o::Measured {
        cycles,
        stable_bytes,
        heap_bytes,
        database_bytes: database_bytes.max(0) as u64,
    }
}
