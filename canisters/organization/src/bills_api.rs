//! Candid types for vendors and bills (#84).

use crate::api::{id, ApiError};
use bos_core::bills as b;
use candid::CandidType;
use serde::Deserialize;

fn opt_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

fn cents(v: u64) -> Result<i64, ApiError> {
    i64::try_from(v).map_err(|_| ApiError::Invalid("the amount is too large".into()))
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct VendorView {
    /// None to add a vendor.
    pub id: Option<u64>,
    pub legal_entity_id: u64,
    pub name: String,
    pub email: Option<String>,
    /// Days from the bill date to the due date.
    pub terms_days: u32,
    pub archived: bool,
}

impl VendorView {
    pub fn to_core(&self) -> Result<b::Vendor, ApiError> {
        Ok(b::Vendor {
            id: opt_id(self.id)?,
            legal_entity_id: id(self.legal_entity_id)?,
            name: self.name.clone(),
            email: self.email.clone(),
            terms_days: self.terms_days as i64,
            archived: self.archived,
        })
    }
}

impl From<b::Vendor> for VendorView {
    fn from(v: b::Vendor) -> Self {
        Self {
            id: v.id.map(|x| x as u64),
            legal_entity_id: v.legal_entity_id as u64,
            name: v.name,
            email: v.email,
            terms_days: v.terms_days.clamp(0, 365) as u32,
            archived: v.archived,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillKind {
    Bill,
    /// A vendor credit note.
    Credit,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillStatus {
    Draft,
    Submitted,
    Posted,
    Paid,
    Void,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BillLineView {
    pub account_id: u64,
    pub amount_cents: u64,
    pub memo: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BillInputView {
    pub legal_entity_id: u64,
    pub vendor_id: u64,
    pub kind: BillKind,
    /// The vendor's invoice number (a repeat warns).
    pub vendor_ref: Option<String>,
    /// YYYY-MM-DD.
    pub bill_date: String,
    /// None: the bill date plus the vendor's terms.
    pub due_date: Option<String>,
    /// The location the expense belongs to.
    pub unit_id: u64,
    pub memo: Option<String>,
    /// The receipt or bill from the files canister.
    pub file_id: Option<u64>,
    pub lines: Vec<BillLineView>,
}

impl BillInputView {
    pub fn to_core(&self) -> Result<b::BillInput, ApiError> {
        Ok(b::BillInput {
            legal_entity_id: id(self.legal_entity_id)?,
            vendor_id: id(self.vendor_id)?,
            kind: match self.kind {
                BillKind::Bill => b::Kind::Bill,
                BillKind::Credit => b::Kind::Credit,
            },
            vendor_ref: self.vendor_ref.clone(),
            bill_date: self.bill_date.clone(),
            due_date: self.due_date.clone(),
            unit_id: id(self.unit_id)?,
            memo: self.memo.clone(),
            file_id: opt_id(self.file_id)?,
            lines: self
                .lines
                .iter()
                .map(|l| {
                    Ok(b::Line {
                        account_id: id(l.account_id)?,
                        amount_cents: cents(l.amount_cents)?,
                        memo: l.memo.clone(),
                    })
                })
                .collect::<Result<_, ApiError>>()?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BillView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub vendor_id: u64,
    pub vendor_name: String,
    pub kind: BillKind,
    pub vendor_ref: Option<String>,
    pub bill_date: String,
    pub due_date: String,
    pub unit_id: u64,
    pub memo: Option<String>,
    pub file_id: Option<u64>,
    pub claim_id: Option<u64>,
    pub total_cents: u64,
    pub paid_cents: u64,
    pub status: BillStatus,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub journal_id: Option<u64>,
    pub lines: Vec<BillLineView>,
    /// Another bill from this vendor has the same invoice number.
    pub duplicate_of: Option<u64>,
}

impl From<b::Bill> for BillView {
    fn from(v: b::Bill) -> Self {
        Self {
            id: v.id as u64,
            legal_entity_id: v.legal_entity_id as u64,
            vendor_id: v.vendor_id as u64,
            vendor_name: v.vendor_name,
            kind: match v.kind {
                b::Kind::Bill => BillKind::Bill,
                b::Kind::Credit => BillKind::Credit,
            },
            vendor_ref: v.vendor_ref,
            bill_date: v.bill_date,
            due_date: v.due_date,
            unit_id: v.unit_id as u64,
            memo: v.memo,
            file_id: v.file_id.map(|x| x as u64),
            claim_id: v.claim_id.map(|x| x as u64),
            total_cents: v.total_cents.max(0) as u64,
            paid_cents: v.paid_cents.max(0) as u64,
            status: match v.status {
                b::Status::Draft => BillStatus::Draft,
                b::Status::Submitted => BillStatus::Submitted,
                b::Status::Posted => BillStatus::Posted,
                b::Status::Paid => BillStatus::Paid,
                b::Status::Void => BillStatus::Void,
            },
            created_by: v.created_by,
            approved_by: v.approved_by,
            journal_id: v.journal_id.map(|x| x as u64),
            lines: v
                .lines
                .into_iter()
                .map(|l| BillLineView {
                    account_id: l.account_id as u64,
                    amount_cents: l.amount_cents.max(0) as u64,
                    memo: l.memo,
                })
                .collect(),
            duplicate_of: v.duplicate_of.map(|x| x as u64),
        }
    }
}

/// What is owed to one vendor by days past due; negative is a credit.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BillAgingRow {
    pub vendor_id: u64,
    pub vendor_name: String,
    pub current_cents: i64,
    pub days_1_30_cents: i64,
    pub days_31_60_cents: i64,
    pub days_61_90_cents: i64,
    pub over_90_cents: i64,
}

impl From<b::AgingRow> for BillAgingRow {
    fn from(r: b::AgingRow) -> Self {
        Self {
            vendor_id: r.vendor_id as u64,
            vendor_name: r.vendor_name,
            current_cents: r.current_cents,
            days_1_30_cents: r.days_1_30_cents,
            days_31_60_cents: r.days_31_60_cents,
            days_61_90_cents: r.days_61_90_cents,
            over_90_cents: r.over_90_cents,
        }
    }
}

// ---------------------------------------------------------------- repeating bills (#299)

use bos_core::bill_repeats as rp;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatEvery {
    Week,
    Month,
    Quarter,
    Year,
}

impl From<RepeatEvery> for rp::Every {
    fn from(v: RepeatEvery) -> Self {
        match v {
            RepeatEvery::Week => rp::Every::Week,
            RepeatEvery::Month => rp::Every::Month,
            RepeatEvery::Quarter => rp::Every::Quarter,
            RepeatEvery::Year => rp::Every::Year,
        }
    }
}

impl From<rp::Every> for RepeatEvery {
    fn from(v: rp::Every) -> Self {
        match v {
            rp::Every::Week => RepeatEvery::Week,
            rp::Every::Month => RepeatEvery::Month,
            rp::Every::Quarter => RepeatEvery::Quarter,
            rp::Every::Year => RepeatEvery::Year,
        }
    }
}

/// When a repeating bill ends.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum RepeatEnds {
    Never,
    /// After this many bills.
    After(u32),
    /// On this date, YYYY-MM-DD.
    On(String),
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatState {
    Active,
    Paused,
    Stopped,
    Ended,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatAction {
    Pause,
    Resume,
    Stop,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewBillRepeat {
    pub legal_entity_id: u64,
    pub vendor_id: u64,
    pub unit_id: u64,
    pub memo: Option<String>,
    pub lines: Vec<BillLineView>,
    pub every: RepeatEvery,
    /// The first bill date, YYYY-MM-DD.
    pub start_on: String,
    pub ends: RepeatEnds,
}

impl NewBillRepeat {
    pub fn to_core(&self) -> Result<rp::RepeatInput, ApiError> {
        Ok(rp::RepeatInput {
            legal_entity_id: id(self.legal_entity_id)?,
            vendor_id: id(self.vendor_id)?,
            unit_id: id(self.unit_id)?,
            memo: self.memo.clone(),
            lines: self
                .lines
                .iter()
                .map(|l| {
                    Ok(b::Line {
                        account_id: id(l.account_id)?,
                        amount_cents: cents(l.amount_cents)?,
                        memo: l.memo.clone(),
                    })
                })
                .collect::<Result<_, ApiError>>()?,
            every: self.every.into(),
            start_on: self.start_on.clone(),
            ends: match &self.ends {
                RepeatEnds::Never => rp::Ends::Never,
                RepeatEnds::After(n) => rp::Ends::After(*n as i64),
                RepeatEnds::On(d) => rp::Ends::On(d.clone()),
            },
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BillRepeatView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub vendor_id: u64,
    pub vendor_name: String,
    pub unit_id: u64,
    pub memo: Option<String>,
    pub lines: Vec<BillLineView>,
    pub total_cents: u64,
    pub every: RepeatEvery,
    pub start_on: String,
    pub ends: RepeatEnds,
    /// Bills entered so far.
    pub made: u32,
    pub next_on: Option<String>,
    pub state: RepeatState,
    /// Why the app paused it, such as an archived vendor.
    pub paused_reason: Option<String>,
    pub last_bill_id: Option<u64>,
    pub created_by: String,
}

impl From<rp::Repeat> for BillRepeatView {
    fn from(r: rp::Repeat) -> Self {
        Self {
            id: r.id as u64,
            legal_entity_id: r.legal_entity_id as u64,
            vendor_id: r.vendor_id as u64,
            vendor_name: r.vendor_name,
            unit_id: r.unit_id as u64,
            memo: r.memo,
            lines: r
                .lines
                .into_iter()
                .map(|l| BillLineView {
                    account_id: l.account_id as u64,
                    amount_cents: l.amount_cents as u64,
                    memo: l.memo,
                })
                .collect(),
            total_cents: r.total_cents as u64,
            every: r.every.into(),
            start_on: r.start_on,
            ends: match r.ends {
                rp::Ends::Never => RepeatEnds::Never,
                rp::Ends::After(n) => RepeatEnds::After(n as u32),
                rp::Ends::On(d) => RepeatEnds::On(d),
            },
            made: r.made as u32,
            next_on: r.next_on,
            state: match r.state {
                rp::State::Active => RepeatState::Active,
                rp::State::Paused => RepeatState::Paused,
                rp::State::Stopped => RepeatState::Stopped,
                rp::State::Ended => RepeatState::Ended,
            },
            paused_reason: r.paused_reason,
            last_bill_id: r.last_bill_id.map(|b| b as u64),
            created_by: r.created_by,
        }
    }
}

impl From<RepeatAction> for rp::Action {
    fn from(a: RepeatAction) -> Self {
        match a {
            RepeatAction::Pause => rp::Action::Pause,
            RepeatAction::Resume => rp::Action::Resume,
            RepeatAction::Stop => rp::Action::Stop,
        }
    }
}
