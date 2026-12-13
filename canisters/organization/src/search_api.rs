//! Candid types for audit search, comments and search everything (#72).

use bos_core::{comments as cm, search as s};
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct AuditSearch {
    pub node_id: Option<u64>,
    pub actor: Option<String>,
    pub action: Option<String>,
    pub record: Option<String>,
    pub from_ns: Option<u64>,
    pub to_ns: Option<u64>,
    pub denied_only: bool,
    pub before_id: Option<u64>,
    pub limit: u32,
}

impl AuditSearch {
    pub fn into_core(self) -> Result<s::AuditQuery, crate::api::ApiError> {
        let opt = |v: Option<u64>| v.map(crate::api::id).transpose();
        let blank = |v: Option<String>| v.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        Ok(s::AuditQuery {
            node_id: opt(self.node_id)?,
            actor: blank(self.actor),
            action: blank(self.action),
            record: blank(self.record),
            from_ns: self.from_ns,
            to_ns: self.to_ns,
            denied_only: self.denied_only,
            before_id: opt(self.before_id)?,
            limit: self.limit,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AuditRowView {
    pub id: u64,
    pub at_ns: u64,
    pub actor: String,
    pub actor_name: Option<String>,
    pub node_id: Option<u64>,
    pub node_name: Option<String>,
    pub action: String,
    pub record: Option<String>,
    pub denied: bool,
    pub changed: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AuditPageView {
    pub rows: Vec<AuditRowView>,
    pub next: Option<u64>,
}

impl From<s::AuditPage> for AuditPageView {
    fn from(p: s::AuditPage) -> Self {
        Self {
            next: p.next.map(|v| v as u64),
            rows: p
                .rows
                .into_iter()
                .map(|r| AuditRowView {
                    id: r.id as u64,
                    at_ns: r.at_ns,
                    actor: r.actor,
                    actor_name: r.actor_name,
                    node_id: r.node_id.map(|v| v as u64),
                    node_name: r.node_name,
                    action: r.action,
                    record: r.record,
                    denied: r.denied,
                    changed: r.changed,
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKindKey {
    Person,
    Customer,
    Vendor,
    Client,
    Bill,
    Invoice,
    Claim,
    File,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub kind: HitKindKey,
    pub id: u64,
    pub title: String,
    pub detail: String,
    pub node_id: Option<u64>,
}

impl From<s::Hit> for SearchHit {
    fn from(h: s::Hit) -> Self {
        let kind = match h.kind {
            s::HitKind::Person => HitKindKey::Person,
            s::HitKind::Customer => HitKindKey::Customer,
            s::HitKind::Vendor => HitKindKey::Vendor,
            s::HitKind::Client => HitKindKey::Client,
            s::HitKind::Bill => HitKindKey::Bill,
            s::HitKind::Invoice => HitKindKey::Invoice,
            s::HitKind::Claim => HitKindKey::Claim,
            s::HitKind::File => HitKindKey::File,
        };
        Self {
            kind,
            id: h.id as u64,
            title: h.title,
            detail: h.detail,
            node_id: h.node_id.map(|v| v as u64),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CommentView {
    pub id: u64,
    pub record: String,
    pub author_name: String,
    pub body: String,
    pub at_ns: u64,
    pub mine: bool,
}

impl From<cm::Comment> for CommentView {
    fn from(c: cm::Comment) -> Self {
        Self {
            id: c.id as u64,
            record: c.record,
            author_name: c.author_name,
            body: c.body,
            at_ns: c.at_ns,
            mine: c.mine,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CommentAdded {
    pub comment: CommentView,
    /// How many of the people named were told.
    pub told: u32,
}
