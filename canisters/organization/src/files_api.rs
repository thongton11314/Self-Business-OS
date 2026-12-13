//! Candid types for files and their tickets (#79). The bytes live in the files
//! canister; this canister keeps the record and issues the tickets.

use crate::api::{id, ApiError};
use bos_core::files as f;
use candid::{CandidType, Principal};
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Receipt,
    Document,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilePurpose {
    Upload,
    Download,
}

impl From<FilePurpose> for f::Purpose {
    fn from(p: FilePurpose) -> Self {
        match p {
            FilePurpose::Upload => f::Purpose::Upload,
            FilePurpose::Download => f::Purpose::Download,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileUploadRequest {
    /// The place the file belongs to (the uploader's location, say).
    pub node_id: u64,
    pub kind: FileKind,
    pub name: String,
    /// image/jpeg, image/png, image/webp (at most 400 KB) or application/pdf (10 MB).
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
}

impl FileUploadRequest {
    pub fn to_core(&self) -> Result<f::UploadRequest, ApiError> {
        Ok(f::UploadRequest {
            node_id: id(self.node_id)?,
            kind: match self.kind {
                FileKind::Receipt => f::Kind::Receipt,
                FileKind::Document => f::Kind::Document,
            },
            name: self.name.clone(),
            mime: self.mime.clone(),
            size: self.size,
            sha256: self.sha256.clone(),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileTicket {
    pub file_id: u64,
    /// Hand this to the files canister within five minutes; it works once.
    /// Empty when the same file is already stored.
    pub ticket: Vec<u8>,
    pub expires_at_ns: u64,
    pub already_stored: bool,
    /// Where to send it.
    pub files_canister: Option<Principal>,
    pub chunk_bytes: u64,
}

impl FileTicket {
    pub fn new(t: f::Ticket, files: Option<String>) -> Self {
        Self {
            file_id: t.file_id as u64,
            ticket: t.ticket,
            expires_at_ns: t.expires_at_ns,
            already_stored: t.already_stored,
            files_canister: files.and_then(|p| Principal::from_text(p).ok()),
            chunk_bytes: f::CHUNK_BYTES,
        }
    }
}

/// What the files canister learns from a redeemed ticket.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileGrant {
    pub file_id: u64,
    pub owner: Principal,
    pub mime: String,
    pub size: u64,
    pub sha256: Vec<u8>,
}

impl From<f::Redeemed> for FileGrant {
    fn from(r: f::Redeemed) -> Self {
        Self {
            file_id: r.file_id as u64,
            owner: Principal::from_text(&r.owner).unwrap_or(Principal::anonymous()),
            mime: r.mime,
            size: r.size,
            sha256: r.sha256,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileView {
    pub id: u64,
    pub node_id: u64,
    pub kind: FileKind,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub stored: bool,
    pub created_at_ns: u64,
}

impl From<f::FileRecord> for FileView {
    fn from(r: f::FileRecord) -> Self {
        Self {
            id: r.id as u64,
            node_id: r.node_id as u64,
            kind: match r.kind {
                f::Kind::Receipt => FileKind::Receipt,
                f::Kind::Document => FileKind::Document,
            },
            name: r.name,
            mime: r.mime,
            size: r.size,
            stored: r.stored,
            created_at_ns: r.created_at_ns,
        }
    }
}
