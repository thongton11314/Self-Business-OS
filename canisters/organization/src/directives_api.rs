//! Candid types for directives and correction requests (#316).

use bos_core::directives as d;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectiveKind {
    Directive,
    Correction,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectiveStatus {
    Open,
    Answered,
    Closed,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewDirectiveRequest {
    pub kind: DirectiveKind,
    pub recipient: String,
    pub node_id: u64,
    pub record: Option<String>,
    pub text: String,
    pub due_date: String,
}

impl NewDirectiveRequest {
    pub fn into_core(self, node_id: i64) -> d::NewDirective {
        d::NewDirective {
            kind: match self.kind {
                DirectiveKind::Directive => d::Kind::Directive,
                DirectiveKind::Correction => d::Kind::Correction,
            },
            recipient: self.recipient,
            node_id,
            record: self.record,
            text: self.text,
            due_date: self.due_date,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DirectiveView {
    pub id: u64,
    pub kind: DirectiveKind,
    pub sender: String,
    pub sender_name: Option<String>,
    pub recipient: String,
    pub recipient_name: Option<String>,
    pub node_id: u64,
    pub node_name: String,
    pub record: Option<String>,
    pub text: String,
    pub due_date: String,
    pub status: DirectiveStatus,
    pub answer: String,
    pub days_late: u32,
    pub escalation: u8,
    pub escalated_name: Option<String>,
    pub created_at_ns: u64,
    pub can_close: bool,
    pub can_answer: bool,
}

impl From<d::Directive> for DirectiveView {
    fn from(x: d::Directive) -> Self {
        DirectiveView {
            id: x.id as u64,
            kind: match x.kind {
                d::Kind::Directive => DirectiveKind::Directive,
                d::Kind::Correction => DirectiveKind::Correction,
            },
            sender: x.sender,
            sender_name: x.sender_name,
            recipient: x.recipient,
            recipient_name: x.recipient_name,
            node_id: x.node_id as u64,
            node_name: x.node_name,
            record: x.record,
            text: x.text,
            due_date: x.due_date,
            status: match x.status {
                d::Status::Open => DirectiveStatus::Open,
                d::Status::Answered => DirectiveStatus::Answered,
                d::Status::Closed => DirectiveStatus::Closed,
            },
            answer: x.answer,
            days_late: x.days_late.clamp(0, u32::MAX as i64) as u32,
            escalation: x.escalation,
            escalated_name: x
                .escalated_name
                .or(x.escalated_to.map(|p| p.chars().take(11).collect())),
            created_at_ns: x.created_at_ns,
            can_close: x.can_close,
            can_answer: x.can_answer,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DirectiveRecipientView {
    pub principal: String,
    pub name: Option<String>,
    pub role: String,
    pub node_id: u64,
    pub node_name: String,
}

impl From<d::Recipient> for DirectiveRecipientView {
    fn from(r: d::Recipient) -> Self {
        DirectiveRecipientView {
            principal: r.principal,
            name: r.name,
            role: r.role,
            node_id: r.node_id as u64,
            node_name: r.node_name,
        }
    }
}
