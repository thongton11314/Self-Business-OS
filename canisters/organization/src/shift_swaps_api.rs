//! Candid types for shift swaps and give-aways (#596, decision 0077).

use crate::api::{id, ApiError};
use bos_core::shift_swaps as w;
use candid::CandidType;
use serde::Deserialize;

/// Who gets the caller's shift.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ShiftSwapOffer {
    /// Trade for this coworker's shift.
    Swap { their_shift_id: u64 },
    /// Give it to this coworker, who accepts or declines.
    GiveTo { person_id: u64 },
    /// Give it to anyone at the place: posted as an open shift.
    Anyone,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftSwapInput {
    pub shift_id: u64,
    pub offer: ShiftSwapOffer,
    pub note: Option<String>,
}

impl ShiftSwapInput {
    pub fn to_core(&self) -> Result<w::Input, ApiError> {
        if self.note.as_ref().is_some_and(|n| n.len() > 2_000) {
            return Err(ApiError::Invalid("too long".into()));
        }
        Ok(w::Input {
            shift_id: id(self.shift_id)?,
            offer: match self.offer {
                ShiftSwapOffer::Swap { their_shift_id } => w::Offer::Swap {
                    their_shift_id: id(their_shift_id)?,
                },
                ShiftSwapOffer::GiveTo { person_id } => w::Offer::GiveTo {
                    person_id: id(person_id)?,
                },
                ShiftSwapOffer::Anyone => w::Offer::Anyone,
            },
            note: self.note.clone(),
        })
    }
}

/// What an approver does: approve, send back with a note, or offer the
/// person's shift to everyone at the place instead.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ShiftSwapDecision {
    Approve,
    SendBack(String),
    OfferToOthers,
}

impl ShiftSwapDecision {
    pub fn to_core(&self) -> Result<w::Decision, ApiError> {
        Ok(match self {
            ShiftSwapDecision::Approve => w::Decision::Approve,
            ShiftSwapDecision::SendBack(n) => {
                if n.len() > 2_000 {
                    return Err(ApiError::Invalid("too long".into()));
                }
                w::Decision::SendBack(n.clone())
            }
            ShiftSwapDecision::OfferToOthers => w::Decision::OfferToOthers,
        })
    }
}

/// Done, or closed because a shift changed or was removed while it waited.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftSwapOutcome {
    Done,
    OutOfDate,
}

impl From<w::Outcome> for ShiftSwapOutcome {
    fn from(o: w::Outcome) -> Self {
        match o {
            w::Outcome::Done => ShiftSwapOutcome::Done,
            w::Outcome::OutOfDate => ShiftSwapOutcome::OutOfDate,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftSwapKind {
    Swap,
    GiveAway,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShiftSwapStatus {
    /// Waiting on the coworker.
    Asking,
    Declined,
    /// Waiting on the approvers.
    Pending,
    /// Posted as an open shift; waiting for a taker.
    Offered,
    Approved,
    SentBack,
    Cancelled,
    OutOfDate,
    Expired,
}

impl From<w::Status> for ShiftSwapStatus {
    fn from(s: w::Status) -> Self {
        match s {
            w::Status::Asking => ShiftSwapStatus::Asking,
            w::Status::Declined => ShiftSwapStatus::Declined,
            w::Status::Pending => ShiftSwapStatus::Pending,
            w::Status::Offered => ShiftSwapStatus::Offered,
            w::Status::Approved => ShiftSwapStatus::Approved,
            w::Status::SentBack => ShiftSwapStatus::SentBack,
            w::Status::Cancelled => ShiftSwapStatus::Cancelled,
            w::Status::OutOfDate => ShiftSwapStatus::OutOfDate,
            w::Status::Expired => ShiftSwapStatus::Expired,
        }
    }
}

/// A shift in a swap: the place's local day and minutes.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SwapSlotView {
    pub shift_id: u64,
    pub day: String,
    pub start_min: u16,
    pub end_min: u16,
    pub start_ns: u64,
    pub end_ns: u64,
}

impl From<w::Slot> for SwapSlotView {
    fn from(s: w::Slot) -> Self {
        SwapSlotView {
            shift_id: s.shift_id as u64,
            day: s.day,
            start_min: s.start_min as u16,
            end_min: s.end_min as u16,
            start_ns: s.start_ns,
            end_ns: s.end_ns,
        }
    }
}

/// A person's week if the swap is approved (hours only).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SwapSideView {
    pub person_id: u64,
    pub name: String,
    pub week_min: u32,
    /// Minutes past 40 hours; 0 when none.
    pub overtime_min: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftSwapView {
    pub id: u64,
    pub kind: ShiftSwapKind,
    pub place_id: u64,
    pub place_name: String,
    pub from_person: u64,
    pub from_name: String,
    pub from: SwapSlotView,
    /// None: given to anyone.
    pub to_person: Option<u64>,
    pub to_name: Option<String>,
    /// The coworker's shift in a swap.
    pub to: Option<SwapSlotView>,
    pub note: Option<String>,
    pub status: ShiftSwapStatus,
    pub answer: Option<String>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
    /// When the person can remind again; none: now, or not waiting.
    pub remind_from_ns: Option<u64>,
    /// Who it waits on (waiting on approvers only).
    pub waiting_on: Vec<String>,
    /// The people who get a shift, with their week after it (approvers only).
    pub sides: Vec<SwapSideView>,
}

impl From<w::Swap> for ShiftSwapView {
    fn from(s: w::Swap) -> Self {
        ShiftSwapView {
            id: s.id as u64,
            kind: match s.kind {
                w::Kind::Swap => ShiftSwapKind::Swap,
                w::Kind::GiveAway => ShiftSwapKind::GiveAway,
            },
            place_id: s.place_id as u64,
            place_name: s.place_name,
            from_person: s.from_person as u64,
            from_name: s.from_name,
            from: s.from.into(),
            to_person: s.to_person.map(|v| v as u64),
            to_name: s.to_name,
            to: s.to.map(Into::into),
            note: s.note,
            status: s.status.into(),
            answer: s.answer,
            created_at_ns: s.created_at_ns,
            decided_at_ns: s.decided_at_ns,
            remind_from_ns: s.remind_from_ns,
            waiting_on: s.waiting_on,
            sides: s
                .sides
                .into_iter()
                .map(|x| SwapSideView {
                    person_id: x.person_id as u64,
                    name: x.name,
                    week_min: x.week_min,
                    overtime_min: x.overtime_min,
                })
                .collect(),
        }
    }
}

/// The caller's swaps: those they asked and those waiting on their answer.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyShiftSwapsView {
    pub asked: Vec<ShiftSwapView>,
    pub to_answer: Vec<ShiftSwapView>,
}

impl From<w::Mine> for MyShiftSwapsView {
    fn from(m: w::Mine) -> Self {
        MyShiftSwapsView {
            asked: m.asked.into_iter().map(Into::into).collect(),
            to_answer: m.to_answer.into_iter().map(Into::into).collect(),
        }
    }
}

/// A coworker to offer a shift to, with their shifts that week to swap for.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SwapCoworkerView {
    pub person_id: u64,
    pub name: String,
    pub shifts: Vec<SwapSlotView>,
}

impl From<w::Coworker> for SwapCoworkerView {
    fn from(c: w::Coworker) -> Self {
        SwapCoworkerView {
            person_id: c.person_id as u64,
            name: c.name,
            shifts: c.shifts.into_iter().map(Into::into).collect(),
        }
    }
}
