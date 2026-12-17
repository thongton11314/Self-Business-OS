//! Candid types for onboarding documents signed on the phone (#588, board
//! 95). The rules live in `bos_core::hr_docs`.

use crate::api::{id, ApiError};
use bos_core::hr_docs as d;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HrDocKind {
    /// Read and sign: a policy, the handbook.
    Sign,
    /// The offer letter, filled from the approved hire.
    Offer,
    /// A photo or PDF (photo ID, work permit) for HR to review.
    Upload,
}

impl From<HrDocKind> for d::Kind {
    fn from(k: HrDocKind) -> Self {
        match k {
            HrDocKind::Sign => d::Kind::Sign,
            HrDocKind::Offer => d::Kind::Offer,
            HrDocKind::Upload => d::Kind::Upload,
        }
    }
}

impl From<d::Kind> for HrDocKind {
    fn from(k: d::Kind) -> Self {
        match k {
            d::Kind::Sign => HrDocKind::Sign,
            d::Kind::Offer => HrDocKind::Offer,
            d::Kind::Upload => HrDocKind::Upload,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HrDocState {
    ToDo,
    Signed,
    /// Signed an older version; the latest waits.
    NewVersion,
    /// Uploaded; HR hasn't reviewed it yet.
    WithHr,
    Reviewed,
}

impl From<d::State> for HrDocState {
    fn from(s: d::State) -> Self {
        match s {
            d::State::ToDo => HrDocState::ToDo,
            d::State::Signed => HrDocState::Signed,
            d::State::NewVersion => HrDocState::NewVersion,
            d::State::WithHr => HrDocState::WithHr,
            d::State::Reviewed => HrDocState::Reviewed,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HrDocInput {
    pub id: Option<u64>,
    pub company_id: u64,
    pub name: String,
    pub kind: HrDocKind,
    pub archived: bool,
    /// Job titles it is for; empty means every title.
    pub title_ids: Vec<u64>,
}

impl HrDocInput {
    pub fn to_core(&self) -> Result<d::DocInput, ApiError> {
        Ok(d::DocInput {
            id: self.id.map(id).transpose()?,
            company_id: id(self.company_id)?,
            name: self.name.clone(),
            kind: self.kind.into(),
            archived: self.archived,
            title_ids: self
                .title_ids
                .iter()
                .map(|v| id(*v))
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HrDocVersionView {
    pub id: u64,
    pub version: u64,
    pub body: String,
    /// Lowercase hex SHA-256 of the body.
    pub sha256: String,
    pub published_at_ns: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HrDocView {
    pub id: u64,
    pub company_id: u64,
    pub name: String,
    pub kind: HrDocKind,
    pub archived: bool,
    pub title_ids: Vec<u64>,
    pub latest: Option<HrDocVersionView>,
    /// People it is for, and how many signed the latest version (or had an
    /// upload reviewed).
    pub people: u32,
    pub done: u32,
}

impl From<d::Doc> for HrDocView {
    fn from(x: d::Doc) -> Self {
        Self {
            id: u(x.id),
            company_id: u(x.company_id),
            name: x.name,
            kind: x.kind.into(),
            archived: x.archived,
            title_ids: x.title_ids.into_iter().map(u).collect(),
            latest: x.latest.map(|v| HrDocVersionView {
                id: u(v.id),
                version: u(v.version),
                body: v.body,
                sha256: v.sha256,
                published_at_ns: v.published_at_ns,
            }),
            people: x.people,
            done: x.done,
        }
    }
}

/// One document for one person. Managers get the state alone; the person,
/// HR and the owner also get the signed copy and the upload.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PersonHrDocView {
    pub doc_id: u64,
    pub name: String,
    pub kind: HrDocKind,
    pub state: HrDocState,
    /// The version to sign now.
    pub version_id: Option<u64>,
    pub version: Option<u64>,
    pub signed_version: Option<u64>,
    pub done_at_ns: Option<u64>,
    pub signature_id: Option<u64>,
    pub upload_id: Option<u64>,
    pub file_id: Option<u64>,
    /// The text to read before signing; only in the caller's own list.
    pub body: Option<String>,
}

impl From<d::PersonDoc> for PersonHrDocView {
    fn from(x: d::PersonDoc) -> Self {
        Self {
            doc_id: u(x.doc_id),
            name: x.name,
            kind: x.kind.into(),
            state: x.state.into(),
            version_id: x.version_id.map(u),
            version: x.version.map(u),
            signed_version: x.signed_version.map(u),
            done_at_ns: x.done_at_ns,
            signature_id: x.signature_id.map(u),
            upload_id: x.upload_id.map(u),
            file_id: x.file_id.map(u),
            body: x.body,
        }
    }
}
