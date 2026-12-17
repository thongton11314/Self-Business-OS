//! Candid types for shift requests and open shifts (#595, decision 0077).

use crate::api::{id, ApiError};
use bos_core::shift_requests as r;
use candid::CandidType;
use serde::Deserialize;

/// A shift slot at a place: `day` is YYYY-MM-DD there; minutes after local
/// midnight; an end at or before the start runs past midnight.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftSlotInput {
    pub place_id: u64,
    pub day: String,
    pub start_min: u16,
    pub end_min: u16,
    pub note: Option<String>,
}

impl ShiftSlotInput {
    pub fn to_core(&self) -> Result<r::SlotInput, ApiError> {
        if self.day.len() > 10 || self.note.as_ref().is_some_and(|n| n.len() > 2_000) {
            return Err(ApiError::Invalid("too long".into()));
        }
        Ok(r::SlotInput {
            place_id: id(self.place_id)?,
            day: self.day.clone(),
            start_min: u32::from(self.start_min),
            end_min: u32::from(self.end_min),
            note: self.note.clone(),
        })
    }
}

/// What a person asks for: an open shift, or a slot of their own.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ShiftAskInput {
    Open {
        open_shift_id: u64,
        note: Option<String>,
    },
    Slot(ShiftSlotInput),
}

impl ShiftAskInput {
    pub fn to_core(&self) -> Result<r::AskInput, ApiError> {
        Ok(match self {
            ShiftAskInput::Open {
                open_shift_id,
                note,
            } => {
                if note.as_ref().is_some_and(|n| n.len() > 2_000) {
                    return Err(ApiError::Invalid("too long".into()));
                }
                r::AskInput::Open {
                    open_shift_id: id(*open_shift_id)?,
                    note: note.clone(),
                }
            }
            ShiftAskInput::Slot(s) => r::AskInput::Slot(s.to_core()?),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftRequestStatus {
    Pending,
    Approved,
    SentBack,
    Cancelled,
    Expired,
    Filled,
}

impl From<r::Status> for ShiftRequestStatus {
    fn from(s: r::Status) -> Self {
        match s {
            r::Status::Pending => ShiftRequestStatus::Pending,
            r::Status::Approved => ShiftRequestStatus::Approved,
            r::Status::SentBack => ShiftRequestStatus::SentBack,
            r::Status::Cancelled => ShiftRequestStatus::Cancelled,
            r::Status::Expired => ShiftRequestStatus::Expired,
            r::Status::Filled => ShiftRequestStatus::Filled,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftRequestView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub place_id: u64,
    pub place_name: String,
    pub open_shift_id: Option<u64>,
    pub day: String,
    pub start_min: u16,
    pub end_min: u16,
    pub start_ns: u64,
    pub end_ns: u64,
    pub note: Option<String>,
    pub status: ShiftRequestStatus,
    pub answer: Option<String>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
    pub reminded_at_ns: Option<u64>,
    /// When the person can remind again; none: now, or not waiting.
    pub remind_from_ns: Option<u64>,
    /// Who it waits on (waiting only).
    pub waiting_on: Vec<String>,
    /// The person's scheduled minutes that week without this one (approvers).
    pub week_min: u32,
    /// Another of their shifts overlaps it (approvers).
    pub clash: bool,
    /// Outside when they said they can work (approvers, #597); a warning only.
    pub outside_availability: bool,
}

impl From<r::Request> for ShiftRequestView {
    fn from(q: r::Request) -> Self {
        ShiftRequestView {
            id: q.id as u64,
            person_id: q.person_id as u64,
            person_name: q.person_name,
            place_id: q.place_id as u64,
            place_name: q.place_name,
            open_shift_id: q.open_shift_id.map(|v| v as u64),
            day: q.day,
            start_min: q.start_min as u16,
            end_min: q.end_min as u16,
            start_ns: q.start_ns,
            end_ns: q.end_ns,
            note: q.note,
            status: q.status.into(),
            answer: q.answer,
            created_at_ns: q.created_at_ns,
            decided_at_ns: q.decided_at_ns,
            reminded_at_ns: q.reminded_at_ns,
            remind_from_ns: q.remind_from_ns,
            waiting_on: q.waiting_on,
            week_min: q.week_min,
            clash: q.clash,
            outside_availability: q.outside_availability,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenShiftView {
    pub id: u64,
    pub place_id: u64,
    pub place_name: String,
    pub day: String,
    pub start_min: u16,
    pub end_min: u16,
    pub start_ns: u64,
    pub end_ns: u64,
    pub note: Option<String>,
    /// People waiting for it.
    pub asked: u32,
    /// The caller asked for it and is waiting.
    pub asked_by_me: bool,
}

impl From<r::OpenShift> for OpenShiftView {
    fn from(o: r::OpenShift) -> Self {
        OpenShiftView {
            id: o.id as u64,
            place_id: o.place_id as u64,
            place_name: o.place_name,
            day: o.day,
            start_min: o.start_min as u16,
            end_min: o.end_min as u16,
            start_ns: o.start_ns,
            end_ns: o.end_ns,
            note: o.note,
            asked: o.asked,
            asked_by_me: o.asked_by_me,
        }
    }
}
