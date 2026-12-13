//! Candid types for petty cash per location (#145).

use crate::api::{id, ApiError};
use bos_core::petty_cash as p;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PettyCashFundView {
    pub id: u64,
    pub unit_id: u64,
    pub unit_name: String,
    pub name: String,
    pub balance_cents: i64,
}

impl From<p::Fund> for PettyCashFundView {
    fn from(f: p::Fund) -> Self {
        Self {
            id: f.id as u64,
            unit_id: f.unit_id as u64,
            unit_name: f.unit_name,
            name: f.name,
            balance_cents: f.balance_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PettyCashEntryKind {
    Purchase,
    TopUp,
    Count,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PettyCashEntryView {
    pub id: u64,
    pub kind: PettyCashEntryKind,
    pub entry_date: String,
    /// The change to the balance: negative for a purchase.
    pub amount_cents: i64,
    pub description: String,
    pub account_id: Option<u64>,
    pub receipt_file_id: Option<u64>,
    pub bank_account_id: Option<u64>,
    pub counted_cents: Option<i64>,
    pub journal_id: Option<u64>,
    pub created_by: String,
    /// A count more than $10 off waiting for review: the difference it found.
    pub pending_cents: Option<i64>,
}

impl From<p::Entry> for PettyCashEntryView {
    fn from(e: p::Entry) -> Self {
        Self {
            id: e.id as u64,
            kind: match e.kind {
                p::EntryKind::Purchase => PettyCashEntryKind::Purchase,
                p::EntryKind::TopUp => PettyCashEntryKind::TopUp,
                p::EntryKind::Count => PettyCashEntryKind::Count,
            },
            entry_date: e.entry_date,
            amount_cents: e.amount_cents,
            description: e.description,
            account_id: e.account_id.map(|v| v as u64),
            receipt_file_id: e.receipt_file_id.map(|v| v as u64),
            bank_account_id: e.bank_account_id.map(|v| v as u64),
            counted_cents: e.counted_cents,
            journal_id: e.journal_id.map(|v| v as u64),
            created_by: e.created_by,
            pending_cents: e.pending_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PettyCashDetailView {
    pub fund: PettyCashFundView,
    /// The latest entries, newest first.
    pub entries: Vec<PettyCashEntryView>,
    /// The caller may record purchases (managers within their limit).
    pub can_purchase: bool,
    /// The caller may top up and count (accountants and the owner).
    pub can_manage: bool,
    /// The caller's largest purchase here; none means no limit.
    pub purchase_limit_cents: Option<i64>,
    /// The caller may accept counts waiting for review (not their own).
    pub can_review: bool,
}

impl From<p::FundDetail> for PettyCashDetailView {
    fn from(d: p::FundDetail) -> Self {
        Self {
            fund: d.fund.into(),
            entries: d.entries.into_iter().map(Into::into).collect(),
            can_purchase: d.can_purchase,
            can_manage: d.can_manage,
            purchase_limit_cents: d.purchase_limit_cents,
            can_review: d.can_review,
        }
    }
}

/// A cash purchase from petty cash, with its receipt photo.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PettyCashPurchaseInput {
    pub fund_id: u64,
    pub amount_cents: i64,
    pub description: String,
    /// An expense account of the location's company.
    pub account_id: u64,
    /// The caller's own upload from the files canister.
    pub receipt_file_id: u64,
}

impl PettyCashPurchaseInput {
    pub fn to_core(&self) -> Result<p::PurchaseInput, ApiError> {
        Ok(p::PurchaseInput {
            fund_id: id(self.fund_id)?,
            amount_cents: self.amount_cents,
            description: self.description.clone(),
            account_id: id(self.account_id)?,
            receipt_file_id: id(self.receipt_file_id)?,
        })
    }
}

/// Cash taken from a checking or savings account into the fund.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PettyCashTopUpInput {
    pub fund_id: u64,
    pub amount_cents: i64,
    pub bank_account_id: u64,
}

impl PettyCashTopUpInput {
    pub fn to_core(&self) -> Result<p::TopUpInput, ApiError> {
        Ok(p::TopUpInput {
            fund_id: id(self.fund_id)?,
            amount_cents: self.amount_cents,
            bank_account_id: id(self.bank_account_id)?,
        })
    }
}
