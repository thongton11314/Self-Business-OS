//! Candid types for cash drawers (#92) and the hourly deposit-bag reminders.

use crate::api::{id, ApiError};
use bos_core::cash as c;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashDrawerView {
    pub id: u64,
    pub unit_id: u64,
    pub unit_name: String,
    pub name: String,
    pub float_cents: i64,
}

impl From<c::Drawer> for CashDrawerView {
    fn from(d: c::Drawer) -> Self {
        Self {
            id: d.id as u64,
            unit_id: d.unit_id as u64,
            unit_name: d.unit_name,
            name: d.name,
            float_cents: d.float_cents,
        }
    }
}

/// A new drawer (no id) or a change to one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashDrawerInput {
    pub id: Option<u64>,
    pub unit_id: u64,
    pub name: String,
    pub float_cents: i64,
}

impl CashDrawerInput {
    pub fn to_core(&self) -> Result<c::DrawerInput, ApiError> {
        Ok(c::DrawerInput {
            id: self.id.map(id).transpose()?,
            unit_id: id(self.unit_id)?,
            name: self.name.clone(),
            float_cents: self.float_cents,
        })
    }
}

/// Cash taken out of today's drawer for an expense, with its receipt photo.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashPaidOutInput {
    pub drawer_id: u64,
    pub amount_cents: i64,
    pub description: String,
    /// An expense account of the location's company.
    pub account_id: u64,
    /// The caller's own upload from the files canister.
    pub receipt_file_id: u64,
}

impl CashPaidOutInput {
    pub fn to_core(&self) -> Result<c::PaidOutInput, ApiError> {
        Ok(c::PaidOutInput {
            drawer_id: id(self.drawer_id)?,
            amount_cents: self.amount_cents,
            description: self.description.clone(),
            account_id: id(self.account_id)?,
            receipt_file_id: id(self.receipt_file_id)?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashPaidOutView {
    pub id: u64,
    pub amount_cents: i64,
    pub description: String,
    pub account_id: u64,
    pub receipt_file_id: u64,
    pub created_by: String,
}

impl From<c::PaidOut> for CashPaidOutView {
    fn from(p: c::PaidOut) -> Self {
        Self {
            id: p.id as u64,
            amount_cents: p.amount_cents,
            description: p.description,
            account_id: p.account_id as u64,
            receipt_file_id: p.receipt_file_id as u64,
            created_by: p.created_by,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CashCloseStatus {
    Closed,
    Review,
    Reopened,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashBagView {
    pub id: u64,
    pub amount_cents: i64,
    /// Matched to a line in the bank inbox.
    pub deposited: bool,
    pub cancelled: bool,
}

/// A drawer's close, with what was expected (only ever shown after the count).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashCloseView {
    pub id: u64,
    pub drawer_id: u64,
    pub unit_id: u64,
    pub unit_name: String,
    pub day: String,
    pub float_cents: i64,
    pub cash_sales_cents: i64,
    pub cash_refunds_cents: i64,
    pub paid_out_cents: i64,
    pub expected_cents: i64,
    pub counted_cents: i64,
    /// Counted less expected: over when positive, short when negative.
    pub difference_cents: i64,
    pub note: Option<String>,
    pub status: CashCloseStatus,
    pub closed_by: String,
    pub reviewed_by: Option<String>,
    pub review_note: Option<String>,
    pub bag: Option<CashBagView>,
}

impl From<c::Close> for CashCloseView {
    fn from(v: c::Close) -> Self {
        Self {
            id: v.id as u64,
            drawer_id: v.drawer_id as u64,
            unit_id: v.unit_id as u64,
            unit_name: v.unit_name,
            day: v.day,
            float_cents: v.float_cents,
            cash_sales_cents: v.cash_sales_cents,
            cash_refunds_cents: v.cash_refunds_cents,
            paid_out_cents: v.paid_out_cents,
            expected_cents: v.expected_cents,
            counted_cents: v.counted_cents,
            difference_cents: v.difference_cents,
            note: v.note,
            status: match v.status {
                c::Status::Closed => CashCloseStatus::Closed,
                c::Status::Review => CashCloseStatus::Review,
                c::Status::Reopened => CashCloseStatus::Reopened,
            },
            closed_by: v.closed_by,
            reviewed_by: v.reviewed_by,
            review_note: v.review_note,
            bag: v.bag.map(|b| CashBagView {
                id: b.id as u64,
                amount_cents: b.amount_cents,
                deposited: b.deposited,
                cancelled: b.cancelled,
            }),
        }
    }
}

/// A drawer's business day. `close` is empty until the blind count is in.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashDayView {
    pub drawer: CashDrawerView,
    pub day: String,
    pub paid_outs: Vec<CashPaidOutView>,
    pub close: Option<CashCloseView>,
    pub can_close: bool,
}

impl From<c::Day> for CashDayView {
    fn from(d: c::Day) -> Self {
        Self {
            drawer: d.drawer.into(),
            day: d.day,
            paid_outs: d.paid_outs.into_iter().map(Into::into).collect(),
            close: d.close.map(Into::into),
            can_close: d.can_close,
        }
    }
}
