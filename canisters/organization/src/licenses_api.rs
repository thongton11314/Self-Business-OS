//! Candid types for licenses and their expiry reminders (#587, board 94;
//! flexible types #706, decision 0096). The rules live in
//! `bos_core::licenses`. Fields added for #706 are optional on input so
//! older callers keep working; left out, they take the defaults (reminders at
//! 60, 30 and 7 days, a photo optional, it runs out).

use crate::api::{id, ApiError};
use bos_core::licenses as l;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

/// Whether a license type asks for a photo of the card.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicensePhoto {
    No,
    Optional,
    Required,
}

impl From<LicensePhoto> for l::Photo {
    fn from(p: LicensePhoto) -> Self {
        match p {
            LicensePhoto::No => l::Photo::No,
            LicensePhoto::Optional => l::Photo::Optional,
            LicensePhoto::Required => l::Photo::Required,
        }
    }
}

impl From<l::Photo> for LicensePhoto {
    fn from(p: l::Photo) -> Self {
        match p {
            l::Photo::No => LicensePhoto::No,
            l::Photo::Optional => LicensePhoto::Optional,
            l::Photo::Required => LicensePhoto::Required,
        }
    }
}

/// For a job title, the other person license types that also satisfy it
/// ("any one of").
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LicenseAnyOf {
    pub title_id: u64,
    pub type_ids: Vec<u64>,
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
    /// Places that require it (place licenses; the company for the business's).
    pub place_ids: Vec<u64>,
    /// Held by the business itself (the company is the only holder).
    pub for_business: Option<bool>,
    /// Titles in `title_ids` that any one of these other types also satisfies.
    pub any_of: Option<Vec<LicenseAnyOf>>,
    /// A group to sort it under, such as "Professional".
    pub group: Option<String>,
    /// Filled in as the issuer when someone adds this license.
    pub issuer: Option<String>,
    /// Up to 12 characters for tight places.
    pub short_name: Option<String>,
    /// False: it never runs out (no expiry, no reminders). Default true.
    pub expires: Option<bool>,
    /// Usually good for this many months (0 to 120), to suggest the next expiry.
    pub valid_months: Option<u32>,
    /// Reminder milestones in days before expiry, at most 4. Default 60, 30, 7.
    pub remind_days: Option<Vec<u32>>,
    /// Shown in each reminder, such as classes needed before renewing.
    pub renew_note: Option<String>,
    pub photo: Option<LicensePhoto>,
    pub ask_issued_on: Option<bool>,
}

impl LicenseTypeInput {
    pub fn to_core(&self) -> Result<l::TypeInput, ApiError> {
        let ids = |v: &[u64]| v.iter().map(|x| id(*x)).collect::<Result<Vec<_>, _>>();
        let mut any_of = Vec::new();
        for a in self.any_of.iter().flatten() {
            any_of.push((id(a.title_id)?, ids(&a.type_ids)?));
        }
        let d = l::TypeInput::default();
        Ok(l::TypeInput {
            id: self.id.map(id).transpose()?,
            company_id: id(self.company_id)?,
            name: self.name.clone(),
            for_place: self.for_place,
            for_business: self.for_business.unwrap_or(false),
            archived: self.archived,
            title_ids: ids(&self.title_ids)?,
            place_ids: ids(&self.place_ids)?,
            any_of,
            group: self.group.clone().unwrap_or_default(),
            issuer: self.issuer.clone().unwrap_or_default(),
            short_name: self.short_name.clone().unwrap_or_default(),
            expires: self.expires.unwrap_or(true),
            valid_months: i64::from(self.valid_months.unwrap_or(0)),
            remind_days: match &self.remind_days {
                Some(v) => v.iter().map(|x| i64::from(*x)).collect(),
                None => d.remind_days,
            },
            renew_note: self.renew_note.clone().unwrap_or_default(),
            photo: self.photo.map(Into::into).unwrap_or_default(),
            ask_issued_on: self.ask_issued_on.unwrap_or(false),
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
    pub for_business: bool,
    pub any_of: Vec<LicenseAnyOf>,
    pub group: String,
    pub issuer: String,
    pub short_name: String,
    pub expires: bool,
    pub valid_months: u32,
    /// Latest first.
    pub remind_days: Vec<u32>,
    pub renew_note: String,
    pub photo: LicensePhoto,
    pub ask_issued_on: bool,
    /// Made with "Something else" while adding a license; HR hasn't kept,
    /// renamed or folded it yet.
    pub review: bool,
    /// Archived by merging into this type.
    pub merged_into: Option<u64>,
    /// Licenses of this type on file.
    pub on_file: u32,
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
            for_business: t.for_business,
            any_of: t
                .any_of
                .into_iter()
                .map(|(title, types)| LicenseAnyOf {
                    title_id: u(title),
                    type_ids: types.into_iter().map(u).collect(),
                })
                .collect(),
            group: t.group,
            issuer: t.issuer,
            short_name: t.short_name,
            expires: t.expires,
            valid_months: t.valid_months.clamp(0, 120) as u32,
            remind_days: t
                .remind_days
                .into_iter()
                .map(|d| d.clamp(0, 365) as u32)
                .collect(),
            renew_note: t.renew_note,
            photo: t.photo.into(),
            ask_issued_on: t.ask_issued_on,
            review: t.review,
            merged_into: t.merged_into.map(u),
            on_file: t.on_file,
        }
    }
}

/// A license type nobody set up yet, named while adding a license
/// ("Something else"). It is made at once and marked for HR to review.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewLicenseType {
    pub company_id: u64,
    pub name: String,
    /// Held by the business itself (the license's place is the company).
    pub for_business: bool,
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
    /// YYYY-MM-DD, when the type asks for it.
    pub issued_on: Option<String>,
    /// "Something else": a type by name instead of `type_id` (then 0).
    pub new_type: Option<NewLicenseType>,
}

impl LicenseInput {
    pub fn to_core(&self) -> Result<l::LicenseInput, ApiError> {
        Ok(l::LicenseInput {
            type_id: if self.new_type.is_some() {
                0
            } else {
                id(self.type_id)?
            },
            person_id: self.person_id.map(id).transpose()?,
            place_id: self.place_id.map(id).transpose()?,
            issuer: self.issuer.clone(),
            number: self.number.clone(),
            expires_on: self.expires_on.clone(),
            file_id: self.file_id.map(id).transpose()?,
            issued_on: self.issued_on.clone(),
            new_type: match &self.new_type {
                Some(n) => Some(l::NewType {
                    company_id: id(n.company_id)?,
                    name: n.name.clone(),
                    for_business: n.for_business,
                }),
                None => None,
            },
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
    pub issued_on: Option<String>,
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
            issued_on: x.issued_on,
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
