//! Candid types for the keys, cards and equipment each person holds (#586,
//! board 93). The rules live in `bos_core::holdings`.

use crate::api::{id, ApiError};
use bos_core::holdings as h;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldItemKind {
    Key,
    Card,
    Equipment,
    CashDrawer,
    Uniform,
    Other,
}

impl HeldItemKind {
    fn key(self) -> &'static str {
        match self {
            HeldItemKind::Key => "key",
            HeldItemKind::Card => "card",
            HeldItemKind::Equipment => "equipment",
            HeldItemKind::CashDrawer => "cash_drawer",
            HeldItemKind::Uniform => "uniform",
            HeldItemKind::Other => "other",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "key" => HeldItemKind::Key,
            "card" => HeldItemKind::Card,
            "equipment" => HeldItemKind::Equipment,
            "cash_drawer" => HeldItemKind::CashDrawer,
            "uniform" => HeldItemKind::Uniform,
            _ => HeldItemKind::Other,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldingStatus {
    Held,
    Returned,
    NotReturned,
    WrittenOff,
}

fn status(k: &str) -> HoldingStatus {
    match k {
        "returned" => HoldingStatus::Returned,
        "not_returned" => HoldingStatus::NotReturned,
        "written_off" => HoldingStatus::WrittenOff,
        _ => HoldingStatus::Held,
    }
}

/// How a holding closes.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandBack {
    Returned,
    /// They kept it; say what happened.
    NotReturned,
    /// Gone for good; the item leaves the place's list. A card or equipment
    /// gives the owner a task.
    WriteOff,
}

impl HandBack {
    pub fn to_core(self) -> h::Outcome {
        match self {
            HandBack::Returned => h::Outcome::Returned,
            HandBack::NotReturned => h::Outcome::NotReturned,
            HandBack::WriteOff => h::Outcome::WrittenOff,
        }
    }
}

/// A new item (no id) or a change to one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HeldItemInput {
    pub id: Option<u64>,
    pub place_id: u64,
    pub kind: HeldItemKind,
    pub label: String,
    pub value_cents: Option<u64>,
    pub serial: Option<String>,
    /// Company cards only: the last 4 digits, never more.
    pub card_last4: Option<String>,
}

impl HeldItemInput {
    pub fn to_core(&self) -> Result<h::ItemInput, ApiError> {
        Ok(h::ItemInput {
            id: self.id.map(id).transpose()?,
            place_id: id(self.place_id)?,
            kind: self.kind.key().into(),
            label: self.label.clone(),
            value_cents: self.value_cents.map(id).transpose()?,
            serial: self.serial.clone(),
            card_last4: self.card_last4.clone(),
        })
    }
}

/// One person having one item.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HoldingView {
    pub id: u64,
    pub item_id: u64,
    pub kind: HeldItemKind,
    pub label: String,
    pub card_last4: Option<String>,
    pub place_id: u64,
    pub place: String,
    pub person_id: u64,
    pub person: String,
    pub given_by: String,
    pub given_at_ns: u64,
    /// The local date it is handed over (a start date for someone not started).
    pub given_on: String,
    /// The person said on their phone that they have it.
    pub confirmed_at_ns: Option<u64>,
    pub status: HoldingStatus,
    pub closed_by: Option<String>,
    pub closed_at_ns: Option<u64>,
    pub note: Option<String>,
}

impl From<h::Holding> for HoldingView {
    fn from(x: h::Holding) -> Self {
        Self {
            id: u(x.id),
            item_id: u(x.item_id),
            kind: HeldItemKind::from_key(&x.kind),
            label: x.label,
            card_last4: x.card_last4,
            place_id: u(x.place_id),
            place: x.place,
            person_id: u(x.person_id),
            person: x.person,
            given_by: x.given_by,
            given_at_ns: x.given_at_ns,
            given_on: x.given_on,
            confirmed_at_ns: x.confirmed_at_ns,
            status: status(&x.status),
            closed_by: x.closed_by,
            closed_at_ns: x.closed_at_ns,
            note: x.note,
        }
    }
}

/// An item at a place, with who holds it now.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HeldItemView {
    pub id: u64,
    pub place_id: u64,
    pub place: String,
    pub kind: HeldItemKind,
    pub label: String,
    pub value_cents: Option<u64>,
    pub serial: Option<String>,
    pub card_last4: Option<String>,
    /// Written off.
    pub archived: bool,
    pub holding: Option<HoldingView>,
    /// When nobody has it: how the last holding closed, and who had it.
    pub last_status: Option<HoldingStatus>,
    pub last_holder: Option<String>,
}

impl From<h::Item> for HeldItemView {
    fn from(x: h::Item) -> Self {
        Self {
            id: u(x.id),
            place_id: u(x.place_id),
            place: x.place,
            kind: HeldItemKind::from_key(&x.kind),
            label: x.label,
            value_cents: x.value_cents.map(u),
            serial: x.serial,
            card_last4: x.card_last4,
            archived: x.archived,
            holding: x.holding.map(Into::into),
            last_status: x.last_outcome.as_deref().map(status),
            last_holder: x.last_holder,
        }
    }
}
