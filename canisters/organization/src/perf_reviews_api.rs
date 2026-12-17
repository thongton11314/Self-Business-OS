//! Candid types for performance reviews (#536). Written text travels as
//! vetKeys ciphertext only; see `bos_core::perf_reviews`.

use bos_core::perf_reviews as p;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfReviewStep {
    Open,
    Signed,
    Acknowledged,
}

impl From<p::Step> for PerfReviewStep {
    fn from(s: p::Step) -> Self {
        match s {
            p::Step::Open => PerfReviewStep::Open,
            p::Step::Signed => PerfReviewStep::Signed,
            p::Step::Acknowledged => PerfReviewStep::Acknowledged,
        }
    }
}

/// Which key opens the text in a `PerfReviewView`.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfReviewOpener {
    /// The company's HR key (`hr:<company>:v<sealed_hr_version>`).
    Hr,
    /// The caller's own key (`person:<id>`), as the person reviewed.
    Person,
    /// The caller's own key, as the reviewer.
    Reviewer,
    /// No text for this caller: the row and ratings only.
    Nothing,
}

impl From<p::Opener> for PerfReviewOpener {
    fn from(o: p::Opener) -> Self {
        match o {
            p::Opener::Hr => PerfReviewOpener::Hr,
            p::Opener::Person => PerfReviewOpener::Person,
            p::Opener::Reviewer => PerfReviewOpener::Reviewer,
            p::Opener::Nothing => PerfReviewOpener::Nothing,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfAreaView {
    pub id: u64,
    pub name: String,
}

impl From<p::Area> for PerfAreaView {
    fn from(a: p::Area) -> Self {
        PerfAreaView {
            id: a.id as u64,
            name: a.name,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfAreaInput {
    /// An existing area keeps its ratings; none adds one.
    pub id: Option<u64>,
    pub name: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfCycleInput {
    pub name: String,
    pub first_day: String,
    pub last_day: String,
    pub self_due: String,
    pub manager_due: String,
    /// Only this company (#618); none covers every company the caller manages
    /// people at.
    pub company_id: Option<u64>,
}

impl From<PerfCycleInput> for p::CycleInput {
    fn from(c: PerfCycleInput) -> Self {
        p::CycleInput {
            name: c.name,
            first_day: c.first_day,
            last_day: c.last_day,
            self_due: c.self_due,
            manager_due: c.manager_due,
            company_id: c.company_id.map(|v| v as i64),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfCycleView {
    pub id: u64,
    pub name: String,
    pub first_day: String,
    pub last_day: String,
    pub self_due: String,
    pub manager_due: String,
}

impl From<p::Cycle> for PerfCycleView {
    fn from(c: p::Cycle) -> Self {
        PerfCycleView {
            id: c.id as u64,
            name: c.name,
            first_day: c.first_day,
            last_day: c.last_day,
            self_due: c.self_due,
            manager_due: c.manager_due,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfCycleStarted {
    pub cycle_id: u64,
    pub reviews: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfReviewSummaryView {
    pub id: u64,
    pub cycle_id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub company_id: u64,
    pub place_id: Option<u64>,
    pub reviewer_id: Option<u64>,
    pub reviewer_name: Option<String>,
    pub step: PerfReviewStep,
    pub self_sent: bool,
    pub manager_drafted: bool,
    /// Average rating times 10 (42 is 4.2), once signed.
    pub rating_x10: Option<u32>,
    pub mine_to_write: bool,
}

impl From<p::Summary> for PerfReviewSummaryView {
    fn from(s: p::Summary) -> Self {
        PerfReviewSummaryView {
            id: s.id as u64,
            cycle_id: s.cycle_id as u64,
            person_id: s.person_id as u64,
            person_name: s.person_name,
            company_id: s.company_id as u64,
            place_id: s.place_id.map(|v| v as u64),
            reviewer_id: s.reviewer_id.map(|v| v as u64),
            reviewer_name: s.reviewer_name,
            step: s.step.into(),
            self_sent: s.self_sent,
            manager_drafted: s.manager_drafted,
            rating_x10: s.rating_x10,
            mine_to_write: s.mine_to_write,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfRatingView {
    pub area_id: u64,
    pub rating: u8,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfReviewView {
    pub summary: PerfReviewSummaryView,
    pub cycle: PerfCycleView,
    pub areas: Vec<PerfAreaView>,
    pub ratings: Vec<PerfRatingView>,
    pub opens_with: PerfReviewOpener,
    /// Seal new text to this HR key version.
    pub hr_version: u32,
    /// The HR key version stored copies are sealed to.
    pub sealed_hr_version: u32,
    pub self_text: Option<Vec<u8>>,
    pub manager_text: Option<Vec<u8>>,
    pub reply_text: Option<Vec<u8>>,
    pub signed_at_ns: Option<u64>,
    pub acknowledged_at_ns: Option<u64>,
}

impl From<p::Review> for PerfReviewView {
    fn from(r: p::Review) -> Self {
        PerfReviewView {
            summary: r.summary.into(),
            cycle: r.cycle.into(),
            areas: r.areas.into_iter().map(Into::into).collect(),
            ratings: r
                .ratings
                .into_iter()
                .map(|(a, v)| PerfRatingView {
                    area_id: a as u64,
                    rating: v,
                })
                .collect(),
            opens_with: r.opens_with.into(),
            hr_version: r.hr_version,
            sealed_hr_version: r.sealed_hr_version,
            self_text: r.self_text,
            manager_text: r.manager_text,
            reply_text: r.reply_text,
            signed_at_ns: r.signed_at_ns,
            acknowledged_at_ns: r.acknowledged_at_ns,
        }
    }
}

/// One text sealed three times: to HR, the person and the reviewer.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfSealed {
    pub hr: Vec<u8>,
    pub person: Vec<u8>,
    pub reviewer: Vec<u8>,
}

impl From<PerfSealed> for p::Sealed3 {
    fn from(s: PerfSealed) -> Self {
        p::Sealed3 {
            hr: s.hr,
            person: s.person,
            reviewer: s.reviewer,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PerfManagerInput {
    pub hr_version: u32,
    pub ratings: Vec<PerfRatingView>,
    pub text: PerfSealed,
    pub sign: bool,
    pub reason: Option<String>,
}
