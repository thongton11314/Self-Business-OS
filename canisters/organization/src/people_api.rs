//! Candid types for the team directory, job records and "Me" (#76). Kept apart
//! from `api.rs` so People can grow without touching the shared types.

use crate::api::{id, ApiError, PayTypeKey};
use bos_core::catalogs::PayType;
use bos_core::people as pp;
use candid::CandidType;
use serde::Deserialize;

fn pay_in(k: PayTypeKey) -> PayType {
    match k {
        PayTypeKey::Hourly => PayType::Hourly,
        PayTypeKey::Salary => PayType::Salary,
    }
}

fn pay_out(p: PayType) -> PayTypeKey {
    match p {
        PayType::Hourly => PayTypeKey::Hourly,
        PayType::Salary => PayTypeKey::Salary,
    }
}

fn opt_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

/// Legal name and emergency contact: HR and the person only.
#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonalView {
    pub legal_name: Option<String>,
    pub emergency_name: Option<String>,
    pub emergency_phone: Option<String>,
}

impl From<pp::Personal> for PersonalView {
    fn from(p: pp::Personal) -> Self {
        Self {
            legal_name: p.legal_name,
            emergency_name: p.emergency_name,
            emergency_phone: p.emergency_phone,
        }
    }
}

impl From<PersonalView> for pp::Personal {
    fn from(p: PersonalView) -> Self {
        Self {
            legal_name: p.legal_name,
            emergency_name: p.emergency_name,
            emergency_phone: p.emergency_phone,
        }
    }
}

/// A job: where someone works, as what, for whom, and since when.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobView {
    pub id: u64,
    pub person_id: u64,
    pub company_id: u64,
    /// None: works for the company as a whole.
    pub location_id: Option<u64>,
    pub job_title_id: Option<u64>,
    pub job_title: Option<String>,
    pub title_archived: bool,
    pub manager_id: Option<u64>,
    pub manager_name: Option<String>,
    /// YYYY-MM-DD.
    pub start_date: String,
    /// Last day worked.
    pub end_date: Option<String>,
    pub pay_type: PayTypeKey,
    pub current: bool,
    /// Works remotely from this state, in this time zone (0056). None: at the place.
    pub remote: Option<RemoteView>,
}

/// Where a remote job's person works from: a US state code and the time zone
/// their clock-ins, days and weeks are counted in.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RemoteView {
    pub state: String,
    pub time_zone: String,
}

/// A remote job as entered; a blank time zone takes the state's usual one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RemoteInputView {
    pub state: String,
    pub time_zone: Option<String>,
}

impl From<pp::Job> for JobView {
    fn from(j: pp::Job) -> Self {
        Self {
            id: j.id as u64,
            person_id: j.person_id as u64,
            company_id: j.company_id as u64,
            location_id: j.location_id.map(|v| v as u64),
            job_title_id: j.job_title_id.map(|v| v as u64),
            job_title: j.job_title,
            title_archived: j.title_archived,
            manager_id: j.manager_id.map(|v| v as u64),
            manager_name: j.manager_name,
            start_date: j.start_date,
            end_date: j.end_date,
            pay_type: pay_out(j.pay_type),
            current: j.current,
            remote: j.remote.map(|r| RemoteView {
                state: r.state,
                time_zone: r.time_zone,
            }),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PersonView {
    pub id: u64,
    pub display_name: String,
    pub work_email: Option<String>,
    pub work_phone: Option<String>,
    /// The person's sign-in, once linked.
    pub principal: Option<String>,
    /// The jobs the caller can see, current first.
    pub jobs: Vec<JobView>,
    /// Only for HR and the person; never in the directory list.
    pub personal: Option<PersonalView>,
    pub can_manage: bool,
    /// Their profile picture's file (#389); none shows initials.
    pub picture_file_id: Option<u64>,
}

impl From<pp::Person> for PersonView {
    fn from(p: pp::Person) -> Self {
        Self {
            id: p.id as u64,
            display_name: p.display_name,
            work_email: p.work_email,
            work_phone: p.work_phone,
            principal: p.principal,
            jobs: p.jobs.into_iter().map(Into::into).collect(),
            personal: p.personal.map(Into::into),
            can_manage: p.can_manage,
            picture_file_id: p.picture_file_id.map(|f| f as u64),
        }
    }
}

/// A job to add (no `id`) or change. Ending a job is setting `end_date`.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobInputView {
    pub id: Option<u64>,
    /// Ignored when the job comes with a new person.
    pub person_id: u64,
    pub company_id: u64,
    pub location_id: Option<u64>,
    pub job_title_id: Option<u64>,
    pub manager_id: Option<u64>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub pay_type: PayTypeKey,
    /// Remote with a state and time zone (0056); none works at the place.
    pub remote: Option<RemoteInputView>,
}

impl JobInputView {
    pub fn to_core(&self) -> Result<pp::JobInput, ApiError> {
        Ok(pp::JobInput {
            id: opt_id(self.id)?,
            person_id: id(self.person_id)?,
            company_id: id(self.company_id)?,
            location_id: opt_id(self.location_id)?,
            job_title_id: opt_id(self.job_title_id)?,
            manager_id: opt_id(self.manager_id)?,
            start_date: self.start_date.clone(),
            end_date: self.end_date.clone(),
            pay_type: pay_in(self.pay_type),
            remote: self.remote.as_ref().map(|r| pp::RemoteInput {
                state: r.state.clone(),
                time_zone: r.time_zone.clone(),
            }),
        })
    }
}

/// A person to add (no `id`, with `first_job`) or whose work details change.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PersonInputView {
    pub id: Option<u64>,
    pub display_name: String,
    pub work_email: Option<String>,
    pub work_phone: Option<String>,
    /// Their sign-in; empty text unlinks, none leaves it.
    pub principal: Option<String>,
    /// None leaves personal fields as they are.
    pub personal: Option<PersonalView>,
    pub first_job: Option<JobInputView>,
}

impl PersonInputView {
    pub fn to_core(&self) -> Result<(pp::PersonInput, Option<pp::JobInput>), ApiError> {
        Ok((
            pp::PersonInput {
                id: opt_id(self.id)?,
                display_name: self.display_name.clone(),
                work_email: self.work_email.clone(),
                work_phone: self.work_phone.clone(),
                principal: self.principal.clone(),
                personal: self.personal.clone().map(Into::into),
            },
            self.first_job
                .as_ref()
                .map(|j| {
                    // The person does not exist yet; save_person fills in the id.
                    JobInputView {
                        person_id: 0,
                        ..j.clone()
                    }
                    .to_core()
                })
                .transpose()?,
        ))
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanguageKey {
    English,
    Vietnamese,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKey {
    System,
    Light,
    Dark,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PrefsView {
    pub language: LanguageKey,
    pub theme: ThemeKey,
    /// None: each place's own time zone.
    pub time_zone: Option<String>,
}

impl From<pp::Prefs> for PrefsView {
    fn from(p: pp::Prefs) -> Self {
        Self {
            language: match p.language {
                pp::Language::English => LanguageKey::English,
                pp::Language::Vietnamese => LanguageKey::Vietnamese,
            },
            theme: match p.theme {
                pp::Theme::System => ThemeKey::System,
                pp::Theme::Light => ThemeKey::Light,
                pp::Theme::Dark => ThemeKey::Dark,
            },
            time_zone: p.time_zone,
        }
    }
}

impl From<PrefsView> for pp::Prefs {
    fn from(p: PrefsView) -> Self {
        Self {
            language: match p.language {
                LanguageKey::English => pp::Language::English,
                LanguageKey::Vietnamese => pp::Language::Vietnamese,
            },
            theme: match p.theme {
                ThemeKey::System => pp::Theme::System,
                ThemeKey::Light => pp::Theme::Light,
                ThemeKey::Dark => pp::Theme::Dark,
            },
            time_zone: p.time_zone,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyProfileView {
    /// None until HR adds the caller to the directory.
    pub person: Option<PersonView>,
    pub prefs: PrefsView,
}

impl From<pp::MyProfile> for MyProfileView {
    fn from(m: pp::MyProfile) -> Self {
        Self {
            person: m.person.map(Into::into),
            prefs: m.prefs.into(),
        }
    }
}

/// What the caller may change about themselves.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyProfileUpdate {
    pub display_name: Option<String>,
    pub work_phone: Option<String>,
    pub personal: Option<PersonalView>,
    pub prefs: PrefsView,
}

impl From<MyProfileUpdate> for pp::SelfUpdate {
    fn from(u: MyProfileUpdate) -> Self {
        Self {
            display_name: u.display_name,
            work_phone: u.work_phone,
            personal: u.personal.map(Into::into),
            prefs: u.prefs.into(),
        }
    }
}

/// A pinned screen (#391): an address inside the app and its name.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PinView {
    pub path: String,
    pub title: String,
}

impl From<bos_core::pins::Pin> for PinView {
    fn from(p: bos_core::pins::Pin) -> Self {
        Self {
            path: p.path,
            title: p.title,
        }
    }
}

impl From<PinView> for bos_core::pins::Pin {
    fn from(p: PinView) -> Self {
        Self {
            path: p.path,
            title: p.title,
        }
    }
}
