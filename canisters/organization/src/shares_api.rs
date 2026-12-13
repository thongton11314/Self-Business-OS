//! Candid types for attachments and share links (#80).

use crate::files_api::FileView;
use bos_core::shares as s;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Journal,
    Invoice,
}

impl From<RecordKind> for s::RecordKind {
    fn from(k: RecordKind) -> Self {
        match k {
            RecordKind::Journal => s::RecordKind::Journal,
            RecordKind::Invoice => s::RecordKind::Invoice,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AttachmentView {
    pub id: u64,
    pub file: FileView,
    pub attached_by: String,
    pub attached_at_ns: u64,
}

impl From<s::Attachment> for AttachmentView {
    fn from(a: s::Attachment) -> Self {
        AttachmentView {
            id: a.id as u64,
            file: a.file.into(),
            attached_by: a.attached_by,
            attached_at_ns: a.attached_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewShareLink {
    pub legal_entity_id: u64,
    /// Like "2026 tax files".
    pub label: String,
    pub file_ids: Vec<u64>,
    /// 1 to 7; none is 7.
    pub days: Option<u32>,
    /// The app's address, for the link.
    pub app_origin: String,
}

/// The link is shown once.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShareLinkCreated {
    pub id: u64,
    pub link: String,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareLinkState {
    Active,
    Expired,
    Revoked,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SharedFileName {
    pub file_id: u64,
    pub name: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShareLinkView {
    pub id: u64,
    pub label: String,
    pub created_by: String,
    pub created_at_ns: u64,
    pub expires_at_ns: u64,
    pub state: ShareLinkState,
    pub files: Vec<SharedFileName>,
    pub downloads: u32,
    /// Attempts refused (expired, turned off, or a file not in the link).
    pub refused: u32,
}

impl From<s::Link> for ShareLinkView {
    fn from(l: s::Link) -> Self {
        ShareLinkView {
            id: l.id as u64,
            label: l.label,
            created_by: l.created_by,
            created_at_ns: l.created_at_ns,
            expires_at_ns: l.expires_at_ns,
            state: match l.state {
                s::LinkState::Active => ShareLinkState::Active,
                s::LinkState::Expired => ShareLinkState::Expired,
                s::LinkState::Revoked => ShareLinkState::Revoked,
            },
            files: l
                .files
                .into_iter()
                .map(|(id, name)| SharedFileName {
                    file_id: id as u64,
                    name,
                })
                .collect(),
            downloads: l.downloads,
            refused: l.refused,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareOutcome {
    Downloaded,
    Expired,
    Revoked,
    NotInLink,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShareAccessView {
    pub file_name: Option<String>,
    pub principal: String,
    pub outcome: ShareOutcome,
    pub at_ns: u64,
}

impl From<s::AccessRow> for ShareAccessView {
    fn from(a: s::AccessRow) -> Self {
        ShareAccessView {
            file_name: a.file_name,
            principal: a.principal,
            outcome: match a.outcome {
                s::Outcome::Downloaded => ShareOutcome::Downloaded,
                s::Outcome::Expired => ShareOutcome::Expired,
                s::Outcome::Revoked => ShareOutcome::Revoked,
                s::Outcome::NotInLink => ShareOutcome::NotInLink,
            },
            at_ns: a.at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SharedFile {
    pub file_id: u64,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

/// What the link's holder sees: no people or internal places.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SharedFilesView {
    pub company_name: String,
    pub label: String,
    pub expires_at_ns: u64,
    pub files: Vec<SharedFile>,
}

impl From<s::Shared> for SharedFilesView {
    fn from(v: s::Shared) -> Self {
        SharedFilesView {
            company_name: v.company_name,
            label: v.label,
            expires_at_ns: v.expires_at_ns,
            files: v
                .files
                .into_iter()
                .map(|f| SharedFile {
                    file_id: f.id as u64,
                    name: f.name,
                    mime: f.mime,
                    size: f.size,
                })
                .collect(),
        }
    }
}
