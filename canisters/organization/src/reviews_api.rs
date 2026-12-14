//! Candid types for periodic location reviews (#317).

use bos_core::reviews as r;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewFrequency {
    Monthly,
    Quarterly,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewCheckKind {
    Drawers,
    Receipts,
    Bank,
    Timesheets,
    Manual,
}

fn kind_out(k: r::CheckKind) -> ReviewCheckKind {
    match k {
        r::CheckKind::Drawers => ReviewCheckKind::Drawers,
        r::CheckKind::Receipts => ReviewCheckKind::Receipts,
        r::CheckKind::Bank => ReviewCheckKind::Bank,
        r::CheckKind::Timesheets => ReviewCheckKind::Timesheets,
        r::CheckKind::Manual => ReviewCheckKind::Manual,
    }
}

fn kind_in(k: ReviewCheckKind) -> r::CheckKind {
    match k {
        ReviewCheckKind::Drawers => r::CheckKind::Drawers,
        ReviewCheckKind::Receipts => r::CheckKind::Receipts,
        ReviewCheckKind::Bank => r::CheckKind::Bank,
        ReviewCheckKind::Timesheets => r::CheckKind::Timesheets,
        ReviewCheckKind::Manual => r::CheckKind::Manual,
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReviewCheckView {
    pub kind: ReviewCheckKind,
    pub label: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReviewTemplateView {
    pub frequency: ReviewFrequency,
    pub checks: Vec<ReviewCheckView>,
}

impl From<r::Template> for ReviewTemplateView {
    fn from(t: r::Template) -> Self {
        ReviewTemplateView {
            frequency: match t.frequency {
                r::Frequency::Monthly => ReviewFrequency::Monthly,
                r::Frequency::Quarterly => ReviewFrequency::Quarterly,
            },
            checks: t
                .checks
                .into_iter()
                .map(|c| ReviewCheckView {
                    kind: kind_out(c.kind),
                    label: c.label,
                })
                .collect(),
        }
    }
}

impl From<ReviewTemplateView> for r::Template {
    fn from(t: ReviewTemplateView) -> Self {
        r::Template {
            frequency: match t.frequency {
                ReviewFrequency::Monthly => r::Frequency::Monthly,
                ReviewFrequency::Quarterly => r::Frequency::Quarterly,
            },
            checks: t
                .checks
                .into_iter()
                .map(|c| r::Check {
                    kind: kind_in(c.kind),
                    label: c.label,
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReviewItemView {
    pub position: u32,
    pub kind: ReviewCheckKind,
    pub label: String,
    pub done: bool,
    pub detail: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReviewView {
    pub id: u64,
    pub unit_id: u64,
    pub unit_name: String,
    pub period: String,
    pub starts_on: String,
    pub due_date: String,
    pub signed: bool,
    pub signed_by: Option<String>,
    pub signed_at_ns: Option<u64>,
    pub notes: String,
    pub items: Vec<ReviewItemView>,
    pub can_review: bool,
}

impl From<r::Review> for ReviewView {
    fn from(x: r::Review) -> Self {
        ReviewView {
            id: x.id as u64,
            unit_id: x.unit_id as u64,
            unit_name: x.unit_name,
            period: x.period,
            starts_on: x.starts_on,
            due_date: x.due_date,
            signed: x.signed,
            signed_by: x.signed_by,
            signed_at_ns: x.signed_at_ns,
            notes: x.notes,
            items: x
                .items
                .into_iter()
                .map(|i| ReviewItemView {
                    position: i.position,
                    kind: kind_out(i.kind),
                    label: i.label,
                    done: i.done,
                    detail: i.detail,
                })
                .collect(),
            can_review: x.can_review,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReviewSummaryView {
    pub id: u64,
    pub unit_id: u64,
    pub unit_name: String,
    pub period: String,
    pub due_date: String,
    pub signed: bool,
    pub signed_at_ns: Option<u64>,
    pub done: u32,
    pub total: u32,
}

impl From<r::Summary> for ReviewSummaryView {
    fn from(s: r::Summary) -> Self {
        ReviewSummaryView {
            id: s.id as u64,
            unit_id: s.unit_id as u64,
            unit_name: s.unit_name,
            period: s.period,
            due_date: s.due_date,
            signed: s.signed,
            signed_at_ns: s.signed_at_ns,
            done: s.done,
            total: s.total,
        }
    }
}
