//! Candid types for remote and virtual-office teams (#443, decision 0055).

use bos_core::work_style as w;
use candid::CandidType;
use serde::Deserialize;

/// How the whole business works.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkStyleKey {
    /// At its own offices, shops or sites.
    Places,
    /// Remote or a virtual office: any office is a mailing address.
    Remote,
    /// Some at its places, some remote.
    Mixed,
}

impl From<w::WorkStyle> for WorkStyleKey {
    fn from(v: w::WorkStyle) -> Self {
        match v {
            w::WorkStyle::Places => WorkStyleKey::Places,
            w::WorkStyle::Remote => WorkStyleKey::Remote,
            w::WorkStyle::Mixed => WorkStyleKey::Mixed,
        }
    }
}

impl From<WorkStyleKey> for w::WorkStyle {
    fn from(v: WorkStyleKey) -> Self {
        match v {
            WorkStyleKey::Places => w::WorkStyle::Places,
            WorkStyleKey::Remote => w::WorkStyle::Remote,
            WorkStyleKey::Mixed => w::WorkStyle::Mixed,
        }
    }
}

/// One group on the "Your team" card: remote people in a state, or the people
/// at one place.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TeamGroupView {
    /// Remote people: their US state code.
    pub state: Option<String>,
    pub place_id: Option<u64>,
    pub place_name: Option<String>,
    pub remote: bool,
    pub people: u32,
    /// Counted only where the caller reads time.
    pub clocked_in: u32,
}

/// The team the caller can see, by state and place. Counts only.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TeamView {
    pub style: WorkStyleKey,
    /// Largest first.
    pub groups: Vec<TeamGroupView>,
    pub people: u32,
    pub remote: u32,
    pub clocked_in: u32,
    pub states: u32,
}

impl From<w::Team> for TeamView {
    fn from(t: w::Team) -> Self {
        Self {
            style: t.style.into(),
            groups: t
                .groups
                .into_iter()
                .map(|g| TeamGroupView {
                    state: g.state,
                    place_id: g.place_id.map(|v| v as u64),
                    place_name: g.place_name,
                    remote: g.remote,
                    people: g.people,
                    clocked_in: g.clocked_in,
                })
                .collect(),
            people: t.people,
            remote: t.remote,
            clocked_in: t.clocked_in,
            states: t.states,
        }
    }
}
