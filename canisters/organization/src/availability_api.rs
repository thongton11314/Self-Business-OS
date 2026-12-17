//! Candid types for when each person can work (#597, decision 0077).

use crate::api::ApiError;
use bos_core::availability as a;
use candid::CandidType;
use serde::Deserialize;

/// One weekday: any time, can't work, or hours (minutes after local midnight;
/// an end at or before the start runs past midnight).
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvailabilityDay {
    Any,
    Off,
    Hours { start_min: u16, end_min: u16 },
}

impl From<AvailabilityDay> for a::Day {
    fn from(d: AvailabilityDay) -> Self {
        match d {
            AvailabilityDay::Any => a::Day::Any,
            AvailabilityDay::Off => a::Day::Off,
            AvailabilityDay::Hours { start_min, end_min } => a::Day::Hours {
                start_min: u32::from(start_min),
                end_min: u32::from(end_min),
            },
        }
    }
}

impl From<a::Day> for AvailabilityDay {
    fn from(d: a::Day) -> Self {
        match d {
            a::Day::Any => AvailabilityDay::Any,
            a::Day::Off => AvailabilityDay::Off,
            a::Day::Hours { start_min, end_min } => AvailabilityDay::Hours {
                start_min: start_min as u16,
                end_min: end_min as u16,
            },
        }
    }
}

/// A change from a date: Monday to Sunday, the most hours a week (minutes),
/// open-shift alerts, and an optional note for the approvers.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityInput {
    pub effective_from: String,
    pub days: Vec<AvailabilityDay>,
    pub max_week_min: Option<u32>,
    pub open_alerts: bool,
    pub note: Option<String>,
}

impl AvailabilityInput {
    pub fn to_core(&self) -> Result<a::Input, ApiError> {
        if self.effective_from.len() > 10 || self.note.as_ref().is_some_and(|n| n.len() > 2_000) {
            return Err(ApiError::Invalid("too long".into()));
        }
        let days: [AvailabilityDay; 7] = self
            .days
            .clone()
            .try_into()
            .map_err(|_| ApiError::Invalid("seven days, Monday first".into()))?;
        Ok(a::Input {
            effective_from: self.effective_from.clone(),
            days: days.map(Into::into),
            max_week_min: self.max_week_min,
            open_alerts: self.open_alerts,
            note: self.note.clone(),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvailabilityStatus {
    Pending,
    Approved,
    SentBack,
    Cancelled,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AvailabilityView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub effective_from: String,
    pub days: Vec<AvailabilityDay>,
    pub max_week_min: Option<u32>,
    pub open_alerts: bool,
    /// Shown only to the person and their approvers.
    pub note: Option<String>,
    pub status: AvailabilityStatus,
    pub answer: Option<String>,
    pub created_at_ns: u64,
    pub decided_at_ns: Option<u64>,
    /// When the person can remind again; none: now, or not waiting.
    pub remind_from_ns: Option<u64>,
    /// Who it waits on (waiting only).
    pub waiting_on: Vec<String>,
}

impl From<a::Version> for AvailabilityView {
    fn from(v: a::Version) -> Self {
        AvailabilityView {
            id: v.id as u64,
            person_id: v.person_id as u64,
            person_name: v.person_name,
            effective_from: v.effective_from,
            days: v.days.iter().map(|d| (*d).into()).collect(),
            max_week_min: v.max_week_min,
            open_alerts: v.open_alerts,
            note: v.note,
            status: match v.status {
                a::Status::Pending => AvailabilityStatus::Pending,
                a::Status::Approved => AvailabilityStatus::Approved,
                a::Status::SentBack => AvailabilityStatus::SentBack,
                a::Status::Cancelled => AvailabilityStatus::Cancelled,
            },
            answer: v.answer,
            created_at_ns: v.created_at_ns,
            decided_at_ns: v.decided_at_ns,
            remind_from_ns: v.remind_from_ns,
            waiting_on: v.waiting_on,
        }
    }
}

/// The caller's own availability.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyAvailabilityView {
    pub in_force: Option<AvailabilityView>,
    pub upcoming: Vec<AvailabilityView>,
    pub pending: Option<AvailabilityView>,
    pub sent_back: Option<AvailabilityView>,
}

impl From<a::Mine> for MyAvailabilityView {
    fn from(m: a::Mine) -> Self {
        MyAvailabilityView {
            in_force: m.in_force.map(Into::into),
            upcoming: m.upcoming.into_iter().map(Into::into).collect(),
            pending: m.pending.map(Into::into),
            sent_back: m.sent_back.map(Into::into),
        }
    }
}

/// One person's week at a place, for the planner; a day with nothing set is
/// none ("Any time").
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PersonAvailabilityView {
    pub person_id: u64,
    pub person_name: String,
    pub days: Vec<Option<AvailabilityDay>>,
    pub max_week_min: Option<u32>,
}

impl From<a::PersonWeek> for PersonAvailabilityView {
    fn from(w: a::PersonWeek) -> Self {
        PersonAvailabilityView {
            person_id: w.person_id as u64,
            person_name: w.person_name,
            days: w.days.iter().map(|d| d.map(Into::into)).collect(),
            max_week_min: w.max_week_min,
        }
    }
}
