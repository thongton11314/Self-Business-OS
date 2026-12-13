//! Candid types for expense claims (#83).

use crate::api::{id, ApiError};
use bos_core::claims as c;
use candid::{CandidType, Principal};
use serde::Deserialize;

fn opt_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimStatus {
    Draft,
    Submitted,
    SentBack,
    Approved,
    Rejected,
    Reimbursed,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClaimInputView {
    /// None for a new draft.
    pub id: Option<u64>,
    /// One of the places the claimant works.
    pub location_id: u64,
    /// YYYY-MM-DD.
    pub spent_on: String,
    pub vendor: String,
    /// US dollars, in cents.
    pub amount_cents: u64,
    /// An expense account from claim_categories.
    pub account_id: u64,
    pub client_id: Option<u64>,
    pub note: Option<String>,
    /// The receipt from the files canister (required over $75 to submit).
    pub file_id: Option<u64>,
}

impl ClaimInputView {
    pub fn to_core(&self) -> Result<c::ClaimInput, ApiError> {
        Ok(c::ClaimInput {
            id: opt_id(self.id)?,
            location_id: id(self.location_id)?,
            spent_on: self.spent_on.clone(),
            vendor: self.vendor.clone(),
            amount_cents: i64::try_from(self.amount_cents)
                .map_err(|_| ApiError::Invalid("the amount is too large".into()))?,
            account_id: id(self.account_id)?,
            client_id: opt_id(self.client_id)?,
            note: self.note.clone(),
            file_id: opt_id(self.file_id)?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClaimView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub company_id: u64,
    pub location_id: u64,
    pub spent_on: String,
    pub vendor: String,
    pub amount_cents: u64,
    pub account_id: u64,
    pub account_name: String,
    pub client_id: Option<u64>,
    pub note: Option<String>,
    pub file_id: Option<u64>,
    pub status: ClaimStatus,
    /// Why it was sent back.
    pub decision_note: Option<String>,
    /// Another open claim uses the same receipt.
    pub duplicate_receipt_of: Option<u64>,
    /// The caller's own claim.
    pub mine: bool,
    /// Approvals so far; one over the approver's limit waits for a higher one.
    pub approvals: Vec<ClaimApprovalView>,
    /// The reimbursement bill, once approved.
    pub bill_id: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClaimApprovalView {
    pub by: Principal,
    /// Their expense limit then; None is no limit.
    pub limit_cents: Option<u64>,
    pub at_ns: u64,
}

impl From<c::Claim> for ClaimView {
    fn from(v: c::Claim) -> Self {
        Self {
            id: v.id as u64,
            person_id: v.person_id as u64,
            person_name: v.person_name,
            company_id: v.company_id as u64,
            location_id: v.location_id as u64,
            spent_on: v.spent_on,
            vendor: v.vendor,
            amount_cents: v.amount_cents.max(0) as u64,
            account_id: v.account_id as u64,
            account_name: v.account_name,
            client_id: v.client_id.map(|x| x as u64),
            note: v.note,
            file_id: v.file_id.map(|x| x as u64),
            status: match v.status {
                c::Status::Draft => ClaimStatus::Draft,
                c::Status::Submitted => ClaimStatus::Submitted,
                c::Status::SentBack => ClaimStatus::SentBack,
                c::Status::Approved => ClaimStatus::Approved,
                c::Status::Rejected => ClaimStatus::Rejected,
                c::Status::Reimbursed => ClaimStatus::Reimbursed,
            },
            decision_note: v.decision_note,
            duplicate_receipt_of: v.duplicate_receipt_of.map(|x| x as u64),
            mine: v.mine,
            approvals: v
                .approvals
                .into_iter()
                .map(|a| ClaimApprovalView {
                    by: Principal::from_text(&a.by).unwrap_or(Principal::anonymous()),
                    limit_cents: a.limit_cents.map(|l| l.max(0) as u64),
                    at_ns: a.at_ns,
                })
                .collect(),
            bill_id: v.bill_id.map(|x| x as u64),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClaimCategoryView {
    pub account_id: u64,
    pub code: String,
    pub name: String,
}

impl From<c::Category> for ClaimCategoryView {
    fn from(v: c::Category) -> Self {
        Self {
            account_id: v.account_id as u64,
            code: v.code,
            name: v.name,
        }
    }
}
