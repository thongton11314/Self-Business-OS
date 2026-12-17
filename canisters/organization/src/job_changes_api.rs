//! Candid types for pay and job changes with an effective date (#589, board
//! 96). The rules live in `bos_core::job_changes`.

use crate::api::{id, ApiError, PayTypeKey};
use bos_core::job_changes as c;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKindKey {
    Pay,
    Title,
    PayType,
    /// A new title, with or without new pay.
    Promotion,
}

impl From<ChangeKindKey> for c::Kind {
    fn from(k: ChangeKindKey) -> Self {
        match k {
            ChangeKindKey::Pay => c::Kind::Pay,
            ChangeKindKey::Title => c::Kind::Title,
            ChangeKindKey::PayType => c::Kind::PayType,
            ChangeKindKey::Promotion => c::Kind::Promotion,
        }
    }
}

impl From<c::Kind> for ChangeKindKey {
    fn from(k: c::Kind) -> Self {
        match k {
            c::Kind::Pay => ChangeKindKey::Pay,
            c::Kind::Title => ChangeKindKey::Title,
            c::Kind::PayType => ChangeKindKey::PayType,
            c::Kind::Promotion => ChangeKindKey::Promotion,
        }
    }
}

/// Where new pay falls against the job title's range. Managers see this,
/// never the figures.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeBand {
    Inside,
    /// Above or below the range, or the title has none: the owner approves.
    Outside,
    /// Pay doesn't change.
    Unchanged,
}

impl From<c::Band> for ChangeBand {
    fn from(b: c::Band) -> Self {
        match b {
            c::Band::Inside => ChangeBand::Inside,
            c::Band::Outside => ChangeBand::Outside,
            c::Band::None => ChangeBand::Unchanged,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeStatus {
    Waiting,
    Approved,
    Rejected,
    Cancelled,
    Applied,
    /// A last day came before the date.
    Dropped,
}

impl From<c::Status> for ChangeStatus {
    fn from(s: c::Status) -> Self {
        match s {
            c::Status::Waiting => ChangeStatus::Waiting,
            c::Status::Approved => ChangeStatus::Approved,
            c::Status::Rejected => ChangeStatus::Rejected,
            c::Status::Cancelled => ChangeStatus::Cancelled,
            c::Status::Applied => ChangeStatus::Applied,
            c::Status::Dropped => ChangeStatus::Dropped,
        }
    }
}

fn pay_type(p: PayTypeKey) -> bos_core::catalogs::PayType {
    match p {
        PayTypeKey::Hourly => bos_core::catalogs::PayType::Hourly,
        PayTypeKey::Salary => bos_core::catalogs::PayType::Salary,
    }
}

fn pay_type_key(p: bos_core::catalogs::PayType) -> PayTypeKey {
    match p {
        bos_core::catalogs::PayType::Hourly => PayTypeKey::Hourly,
        bos_core::catalogs::PayType::Salary => PayTypeKey::Salary,
    }
}

/// New pay: the amount only to place it in the range (never stored), and the
/// same sealed to the company's HR key.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewPayInput {
    /// Cents per hour, or per year for a salary.
    pub cents: u64,
    pub hr_version: u32,
    /// `{pay_cents, pay_per}` sealed to `hr:<company>:v<hr_version>`.
    pub ciphertext: Vec<u8>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobChangeInput {
    pub job_id: u64,
    pub kind: ChangeKindKey,
    /// YYYY-MM-DD, in the place's time zone.
    pub effective_date: String,
    pub reason: String,
    pub new_title_id: Option<u64>,
    pub new_pay_type: Option<PayTypeKey>,
    pub new_pay: Option<NewPayInput>,
}

impl JobChangeInput {
    pub fn to_core(&self) -> Result<c::ChangeInput, ApiError> {
        Ok(c::ChangeInput {
            job_id: id(self.job_id)?,
            kind: self.kind.into(),
            effective_date: self.effective_date.clone(),
            reason: self.reason.clone(),
            new_title_id: self.new_title_id.map(id).transpose()?,
            new_pay_type: self.new_pay_type.map(pay_type),
            new_pay: match &self.new_pay {
                Some(p) => Some(c::NewPay {
                    cents: i64::try_from(p.cents)
                        .map_err(|_| ApiError::Invalid("enter the new pay".into()))?,
                    hr_version: p.hr_version,
                    ciphertext: p.ciphertext.clone(),
                }),
                None => None,
            },
        })
    }
}

/// The person's full sealed record with the new pay, sealed by the approver's
/// browser, and `{from, to}` for the history.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ApplySealedInput {
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    pub self_ciphertext: Vec<u8>,
    /// `updated_at_ns` of the record it was built on; 0 for none.
    pub base_ns: u64,
    pub history_ciphertext: Vec<u8>,
}

impl From<ApplySealedInput> for c::ApplySealed {
    fn from(s: ApplySealedInput) -> Self {
        c::ApplySealed {
            hr_version: s.hr_version,
            hr_ciphertext: s.hr_ciphertext,
            self_ciphertext: s.self_ciphertext,
            base_ns: s.base_ns,
            history_ciphertext: s.history_ciphertext,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobChangeRequestView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub job_id: u64,
    pub company_id: u64,
    pub place_id: u64,
    pub place: String,
    pub kind: ChangeKindKey,
    pub effective_date: String,
    pub reason: String,
    pub title_now: Option<String>,
    pub new_title_id: Option<u64>,
    pub new_title: Option<String>,
    pub new_pay_type: Option<PayTypeKey>,
    pub has_pay: bool,
    pub band: ChangeBand,
    pub needs_owner: bool,
    pub backdated: bool,
    pub status: ChangeStatus,
    pub requested_by: String,
    pub requested_at_ns: u64,
    pub decided_by: Option<String>,
    pub decided_at_ns: Option<u64>,
    pub note: Option<String>,
    pub applied_at_ns: Option<u64>,
    pub can_decide: bool,
    pub can_cancel: bool,
    /// Sealed copies, only for callers who open pay with the HR key.
    pub pay_hr_version: Option<u32>,
    pub pay_ciphertext: Option<Vec<u8>>,
    pub history_ciphertext: Option<Vec<u8>>,
}

impl From<c::Change> for JobChangeRequestView {
    fn from(x: c::Change) -> Self {
        Self {
            id: u(x.id),
            person_id: u(x.person_id),
            person_name: x.person_name,
            job_id: u(x.job_id),
            company_id: u(x.company_id),
            place_id: u(x.place_id),
            place: x.place,
            kind: x.kind.into(),
            effective_date: x.effective_date,
            reason: x.reason,
            title_now: x.title_now,
            new_title_id: x.new_title_id.map(u),
            new_title: x.new_title,
            new_pay_type: x.new_pay_type.map(pay_type_key),
            has_pay: x.has_pay,
            band: x.band.into(),
            needs_owner: x.needs_owner,
            backdated: x.backdated,
            status: x.status.into(),
            requested_by: x.requested_by,
            requested_at_ns: x.requested_at_ns,
            decided_by: x.decided_by,
            decided_at_ns: x.decided_at_ns,
            note: x.note,
            applied_at_ns: x.applied_at_ns,
            can_decide: x.can_decide,
            can_cancel: x.can_cancel,
            pay_hr_version: x.pay_hr_version,
            pay_ciphertext: x.pay_ciphertext,
            history_ciphertext: x.history_ciphertext,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryEventKind {
    Hired,
    Started,
    Moved,
    PayChange,
    TitleChange,
    PayTypeChange,
    Promotion,
    Review,
    LastDay,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HistoryEventView {
    pub date: String,
    pub kind: HistoryEventKind,
    /// A plain line without pay figures.
    pub text: String,
    pub by: Option<String>,
    pub change_id: Option<u64>,
    /// `{from, to}` sealed to the HR key, for HR's browser.
    pub history_ciphertext: Option<Vec<u8>>,
    pub hr_version: Option<u32>,
}

impl From<c::Event> for HistoryEventView {
    fn from(e: c::Event) -> Self {
        Self {
            date: e.date,
            kind: match e.kind {
                c::EventKind::Hired => HistoryEventKind::Hired,
                c::EventKind::Started => HistoryEventKind::Started,
                c::EventKind::Moved => HistoryEventKind::Moved,
                c::EventKind::PayChange => HistoryEventKind::PayChange,
                c::EventKind::TitleChange => HistoryEventKind::TitleChange,
                c::EventKind::PayTypeChange => HistoryEventKind::PayTypeChange,
                c::EventKind::Promotion => HistoryEventKind::Promotion,
                c::EventKind::Review => HistoryEventKind::Review,
                c::EventKind::LastDay => HistoryEventKind::LastDay,
            },
            text: e.text,
            by: e.by,
            change_id: e.change_id.map(u),
            history_ciphertext: e.history_ciphertext,
            hr_version: e.hr_version,
        }
    }
}

/// Hours before and from a pay change dated inside a pay period.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RateSplitView {
    pub change_id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub date: String,
    pub minutes_before: u64,
    pub minutes_from: u64,
}

impl From<c::RateSplit> for RateSplitView {
    fn from(r: c::RateSplit) -> Self {
        Self {
            change_id: u(r.change_id),
            person_id: u(r.person_id),
            person_name: r.person_name,
            date: r.date,
            minutes_before: u(r.minutes_before),
            minutes_from: u(r.minutes_from),
        }
    }
}
