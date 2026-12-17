//! Candid types for licenses and their expiry reminders (#587, board 94).
//! The rules live in `bos_core::licenses`.

use crate::api::{id, ApiError};
use bos_core::licenses as l;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LicenseTypeInput {
    pub id: Option<u64>,
    pub company_id: u64,
    pub name: String,
    /// Held by a place (a salon license), not a person.
    pub for_place: bool,
    pub archived: bool,
    /// Job titles that require it (person licenses).
    pub title_ids: Vec<u64>,
    /// Places that require it (place licenses).
    pub place_ids: Vec<u64>,
}

impl LicenseTypeInput {
    pub fn to_core(&self) -> Result<l::TypeInput, ApiError> {
        Ok(l::TypeInput {
            id: self.id.map(id).transpose()?,
            company_id: id(self.company_id)?,
            name: self.name.clone(),
            for_place: self.for_place,
            archived: self.archived,
            title_ids: self
                .title_ids
                .iter()
                .map(|v| id(*v))
                .collect::<Result<_, _>>()?,
            place_ids: self
                .place_ids
                .iter()
                .map(|v| id(*v))
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LicenseTypeView {
    pub id: u64,
    pub company_id: u64,
    pub name: String,
    pub for_place: bool,
    pub archived: bool,
    pub title_ids: Vec<u64>,
    pub place_ids: Vec<u64>,
}

impl From<l::LicenseType> for LicenseTypeView {
    fn from(t: l::LicenseType) -> Self {
        Self {
            id: u(t.id),
            company_id: u(t.company_id),
            name: t.name,
            for_place: t.for_place,
            archived: t.archived,
            title_ids: t.title_ids.into_iter().map(u).collect(),
            place_ids: t.place_ids.into_iter().map(u).collect(),
        }
    }
}

/// A new license for a person or a place. Only the number's last 4
/// characters are kept.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LicenseInput {
    pub type_id: u64,
    pub person_id: Option<u64>,
    pub place_id: Option<u64>,
    pub issuer: String,
    pub number: String,
    /// YYYY-MM-DD; none for a license that doesn't expire.
    pub expires_on: Option<String>,
    /// The card's photo in the files canister.
    pub file_id: Option<u64>,
}

impl LicenseInput {
    pub fn to_core(&self) -> Result<l::LicenseInput, ApiError> {
        Ok(l::LicenseInput {
            type_id: id(self.type_id)?,
            person_id: self.person_id.map(id).transpose()?,
            place_id: self.place_id.map(id).transpose()?,
            issuer: self.issuer.clone(),
            number: self.number.clone(),
            expires_on: self.expires_on.clone(),
            file_id: self.file_id.map(id).transpose()?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LicenseView {
    pub id: u64,
    pub type_id: u64,
    pub type_name: String,
    pub person_id: Option<u64>,
    /// The person's name, or the place's for a place license.
    pub holder: String,
    pub place_id: Option<u64>,
    pub place: Option<String>,
    pub issuer: String,
    /// The last 4 characters of the number; the rest is never kept.
    pub number_last4: String,
    pub expires_on: Option<String>,
    /// Negative once expired.
    pub days_left: Option<i64>,
    pub file_id: Option<u64>,
    /// HR or the owner checked it against the card.
    pub checked: bool,
    pub added_at_ns: u64,
}

impl From<l::License> for LicenseView {
    fn from(x: l::License) -> Self {
        Self {
            id: u(x.id),
            type_id: u(x.type_id),
            type_name: x.type_name,
            person_id: x.person_id.map(u),
            holder: x.holder,
            place_id: x.place_id.map(u),
            place: x.place,
            issuer: x.issuer,
            number_last4: x.number_last4,
            expires_on: x.expires_on,
            days_left: x.days_left,
            file_id: x.file_id.map(u),
            checked: x.checked,
            added_at_ns: x.added_at_ns,
        }
    }
}

/// Someone or somewhere without a license their title or place requires.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MissingLicenseView {
    pub type_id: u64,
    pub type_name: String,
    pub person_id: Option<u64>,
    pub holder: String,
    pub place_id: u64,
    pub place: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LicensesView {
    /// Current licenses, soonest expiry first.
    pub licenses: Vec<LicenseView>,
    pub missing: Vec<MissingLicenseView>,
}

impl From<l::Listing> for LicensesView {
    fn from(x: l::Listing) -> Self {
        Self {
            licenses: x.licenses.into_iter().map(Into::into).collect(),
            missing: x
                .missing
                .into_iter()
                .map(|m| MissingLicenseView {
                    type_id: u(m.type_id),
                    type_name: m.type_name,
                    person_id: m.person_id.map(u),
                    holder: m.holder,
                    place_id: u(m.place_id),
                    place: m.place,
                })
                .collect(),
        }
    }
}
