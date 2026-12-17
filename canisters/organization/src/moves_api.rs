//! Candid types for moving a person to another place (#524, decision 0072).
//! The rules live in `bos_core::moves`.

use crate::api::{id, ApiError};
use bos_core::moves as m;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

/// Move a current job to another place from a first day.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MoveRequest {
    pub job_id: u64,
    pub company_id: u64,
    /// `None` for a company-wide job.
    pub location_id: Option<u64>,
    /// YYYY-MM-DD, the first day at the new place (its calendar).
    pub first_day: String,
    /// `None` keeps the current title.
    pub job_title_id: Option<u64>,
    pub manager_id: Option<u64>,
    /// Kept for HR and the owner only.
    pub reason: Option<String>,
}

impl MoveRequest {
    pub fn to_core(&self) -> Result<m::MoveInput, ApiError> {
        if self.first_day.len() > 20 || self.reason.as_ref().is_some_and(|r| r.len() > 2_000) {
            return Err(ApiError::Invalid("too long".into()));
        }
        Ok(m::MoveInput {
            job_id: id(self.job_id)?,
            company_id: id(self.company_id)?,
            location_id: self.location_id.map(id).transpose()?,
            first_day: self.first_day.clone(),
            job_title_id: self.job_title_id.map(id).transpose()?,
            manager_id: self.manager_id.map(id).transpose()?,
            reason: self.reason.clone(),
        })
    }
}

/// What a move will do, before it is saved.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MovePlanView {
    pub person_id: u64,
    pub from_place: u64,
    pub to_place: u64,
    pub last_day: String,
    pub first_day: String,
    /// When access switches, in nanoseconds since the epoch.
    pub moves_at_ns: u64,
    pub time_zone: String,
    pub new_employer: bool,
    /// Role keys that move with the person.
    pub access_moving: Vec<String>,
    /// Role keys left at the old place for the owner to review.
    pub access_left: Vec<String>,
    pub shifts_removed: u32,
    pub claims_waiting: u32,
    pub old_manager_id: Option<u64>,
    /// Items held at the old place (#586), to hand back or pass on.
    pub items_held: Vec<String>,
}

impl From<m::MovePlan> for MovePlanView {
    fn from(p: m::MovePlan) -> Self {
        Self {
            person_id: u(p.person_id),
            from_place: u(p.from_place),
            to_place: u(p.to_place),
            last_day: p.last_day,
            first_day: p.first_day,
            moves_at_ns: p.moves_at_ns,
            time_zone: p.time_zone,
            new_employer: p.new_employer,
            access_moving: p.access_moving,
            access_left: p.access_left,
            shifts_removed: p.shifts_removed,
            claims_waiting: p.claims_waiting,
            old_manager_id: p.old_manager_id.map(u),
            items_held: p.items_held,
        }
    }
}

/// A move on a person's page.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MoveView {
    pub id: u64,
    pub person_id: u64,
    pub from_job_id: u64,
    pub to_job_id: Option<u64>,
    pub from_place: u64,
    pub to_place: u64,
    pub first_day: String,
    pub moves_at_ns: u64,
    pub reason: Option<String>,
    pub cancelled: bool,
    pub can_cancel: bool,
    pub recorded_by: String,
    pub recorded_at_ns: u64,
}

impl From<m::Move> for MoveView {
    fn from(v: m::Move) -> Self {
        Self {
            id: u(v.id),
            person_id: u(v.person_id),
            from_job_id: u(v.from_job_id),
            to_job_id: v.to_job_id.map(u),
            from_place: u(v.from_place),
            to_place: u(v.to_place),
            first_day: v.first_day,
            moves_at_ns: v.moves_at_ns,
            reason: v.reason,
            cancelled: v.cancelled,
            can_cancel: v.can_cancel,
            recorded_by: v.recorded_by,
            recorded_at_ns: v.recorded_at_ns,
        }
    }
}
