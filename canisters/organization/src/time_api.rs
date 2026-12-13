//! Candid types for clock in and out (#81). Kept apart from `api.rs` so Time can
//! grow without touching the shared types.

use crate::api::{id, ApiError};
use bos_core::time as t;
use candid::CandidType;
use serde::Deserialize;

fn opt_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub job_id: u64,
    pub place_id: u64,
    pub started_at_ns: u64,
    pub ended_at_ns: Option<u64>,
    pub client_id: Option<u64>,
    pub project: Option<String>,
    pub cash_tips_cents: u64,
    /// The start or end came from an offline phone's clock.
    pub offline: bool,
    pub note: Option<String>,
    /// Still clocked in 16 hours later.
    pub forgotten: bool,
}

impl From<t::Entry> for TimeEntryView {
    fn from(e: t::Entry) -> Self {
        Self {
            id: e.id as u64,
            person_id: e.person_id as u64,
            person_name: e.person_name,
            job_id: e.job_id as u64,
            place_id: e.place_id as u64,
            started_at_ns: e.started_at_ns,
            ended_at_ns: e.ended_at_ns,
            client_id: e.client_id.map(|v| v as u64),
            project: e.project,
            cash_tips_cents: e.cash_tips_cents.max(0) as u64,
            offline: e.offline,
            note: e.note,
            forgotten: e.forgotten,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockPlaceView {
    pub job_id: u64,
    pub place_id: u64,
    pub job_title: Option<String>,
    pub tag_required: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyTimeView {
    /// False until HR adds the caller to the team and links their sign-in.
    pub in_directory: bool,
    pub places: Vec<ClockPlaceView>,
    pub open: Option<TimeEntryView>,
    pub recent: Vec<TimeEntryView>,
}

impl From<t::MyTime> for MyTimeView {
    fn from(m: t::MyTime) -> Self {
        Self {
            in_directory: m.in_directory,
            places: m
                .places
                .into_iter()
                .map(|p| ClockPlaceView {
                    job_id: p.job_id as u64,
                    place_id: p.place_id as u64,
                    job_title: p.job_title,
                    tag_required: p.tag_required,
                })
                .collect(),
            open: m.open.map(Into::into),
            recent: m.recent.into_iter().map(Into::into).collect(),
        }
    }
}

/// A client or project for the time.
#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeTag {
    pub client_id: Option<u64>,
    pub project: Option<String>,
}

impl TimeTag {
    pub fn to_core(&self) -> Result<t::Tag, ApiError> {
        Ok(t::Tag {
            client_id: opt_id(self.client_id)?,
            project: self.project.clone(),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockOutRequest {
    pub tag: TimeTag,
    pub cash_tips_cents: u64,
    pub note: Option<String>,
    /// The phone's clock, when it was offline.
    pub device_time_ns: Option<u64>,
}

impl ClockOutRequest {
    pub fn to_core(&self) -> Result<t::ClockOut, ApiError> {
        Ok(t::ClockOut {
            tag: self.tag.to_core()?,
            cash_tips_cents: i64::try_from(self.cash_tips_cents).unwrap_or(i64::MAX),
            note: self.note.clone(),
            device_time_ns: self.device_time_ns,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagRuleScope {
    Place,
    JobTitle,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TagRuleView {
    pub scope: TagRuleScope,
    pub scope_id: u64,
}

impl From<t::TagRule> for TagRuleView {
    fn from(r: t::TagRule) -> Self {
        Self {
            scope: match r.scope {
                t::RuleScope::Place => TagRuleScope::Place,
                t::RuleScope::JobTitle => TagRuleScope::JobTitle,
            },
            scope_id: r.scope_id as u64,
        }
    }
}

impl TagRuleView {
    pub fn to_core(&self) -> Result<t::TagRule, ApiError> {
        Ok(t::TagRule {
            scope: match self.scope {
                TagRuleScope::Place => t::RuleScope::Place,
                TagRuleScope::JobTitle => t::RuleScope::JobTitle,
            },
            scope_id: id(self.scope_id)?,
        })
    }
}
