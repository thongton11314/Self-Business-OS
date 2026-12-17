//! Candid types for handing over ownership (#326).

use bos_core::handover as h;
use candid::{CandidType, Principal};
use serde::Deserialize;

fn principal(text: &str) -> Principal {
    Principal::from_text(text).unwrap_or(Principal::anonymous())
}

/// What the old owner keeps after the handover.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoverKeepAs {
    /// Stays on as Admin.
    Admin,
    /// Leaves the organization.
    Leave,
}

impl From<HandoverKeepAs> for h::KeepAs {
    fn from(k: HandoverKeepAs) -> Self {
        match k {
            HandoverKeepAs::Admin => h::KeepAs::Admin,
            HandoverKeepAs::Leave => h::KeepAs::Leave,
        }
    }
}

impl From<h::KeepAs> for HandoverKeepAs {
    fn from(k: h::KeepAs) -> Self {
        match k {
            h::KeepAs::Admin => HandoverKeepAs::Admin,
            h::KeepAs::Leave => HandoverKeepAs::Leave,
            // A co-owner offer keeps the old owner as Owner; `co_owner` says so.
            // Reported as Admin so the Candid variant stays unchanged.
            h::KeepAs::Owner => HandoverKeepAs::Admin,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoverStatus {
    Offered,
    Accepted,
    Done,
    Cancelled,
    Declined,
    Expired,
}

impl From<h::Status> for HandoverStatus {
    fn from(s: h::Status) -> Self {
        match s {
            h::Status::Offered => Self::Offered,
            h::Status::Accepted => Self::Accepted,
            h::Status::Done => Self::Done,
            h::Status::Cancelled => Self::Cancelled,
            h::Status::Declined => Self::Declined,
            h::Status::Expired => Self::Expired,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HandoverView {
    pub id: u64,
    pub from: Principal,
    pub from_name: String,
    pub to: Principal,
    pub to_name: String,
    pub keep_as: HandoverKeepAs,
    pub status: HandoverStatus,
    pub started_at_ns: u64,
    /// The new owner must accept before this.
    pub offer_ends_ns: u64,
    pub accepted_at_ns: Option<u64>,
    /// When the Owner role moves (72 hours after acceptance, 24 for a co-owner).
    pub effective_at_ns: Option<u64>,
    pub closed_at_ns: Option<u64>,
    /// True when the owner stays on and the new person becomes a co-owner
    /// (decision 0050); `keep_as` is then not used.
    pub co_owner: Option<bool>,
}

impl From<h::Handover> for HandoverView {
    fn from(v: h::Handover) -> Self {
        Self {
            id: v.id as u64,
            from: principal(&v.from),
            from_name: v.from_name,
            to: principal(&v.to),
            to_name: v.to_name,
            co_owner: Some(v.keep_as == h::KeepAs::Owner),
            keep_as: v.keep_as.into(),
            status: v.status.into(),
            started_at_ns: v.started_at_ns,
            offer_ends_ns: v.offer_ends_ns,
            accepted_at_ns: v.accepted_at_ns,
            effective_at_ns: v.effective_at_ns,
            closed_at_ns: v.closed_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HandoverCandidate {
    pub principal: Principal,
    pub name: String,
    pub email: Option<String>,
    /// Whether they have confirmed their work email; a handover needs it.
    pub email_confirmed: bool,
}

impl From<h::Candidate> for HandoverCandidate {
    fn from(c: h::Candidate) -> Self {
        Self {
            principal: principal(&c.principal),
            name: c.name,
            email: c.email,
            email_confirmed: c.email_confirmed,
        }
    }
}

/// The caller's confirmed email and any link waiting to be opened (#369).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyEmailView {
    /// The address they confirmed, if any.
    pub confirmed: Option<String>,
    /// Where an unused link was sent.
    pub pending: Option<String>,
    /// When that link stops working.
    pub link_expires_at_ns: Option<u64>,
    /// Their work email from the directory, suggested on Me.
    pub work_email: Option<String>,
}

impl From<bos_core::email_confirm::EmailStatus> for MyEmailView {
    fn from(s: bos_core::email_confirm::EmailStatus) -> Self {
        Self {
            confirmed: s.confirmed,
            pending: s.pending,
            link_expires_at_ns: s.link_expires_at_ns,
            work_email: s.work_email,
        }
    }
}

/// A move of a lost sign-in the owner just started (#376).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SignInMoveStarted {
    /// The one-time link, to text or show as a QR code.
    pub link: String,
    pub expires_at_ns: u64,
    /// Where it was emailed, if anywhere.
    pub emailed_to: Option<String>,
}

impl From<bos_core::signin_move::Started> for SignInMoveStarted {
    fn from(s: bos_core::signin_move::Started) -> Self {
        Self {
            link: s.link,
            expires_at_ns: s.expires_at_ns,
            emailed_to: s.emailed_to,
        }
    }
}

/// What the new sign-in now has.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SignInMoved {
    pub organization: String,
    pub grants: u32,
    /// Grants that wait 24 hours before they start (Admin).
    pub waiting: u32,
    /// The new sign-in didn't prove the person's email, so nothing moved yet:
    /// the owner or a Global Admin lets it in (decision 0099).
    pub held: bool,
}

impl From<bos_core::signin_move::Moved> for SignInMoved {
    fn from(m: bos_core::signin_move::Moved) -> Self {
        Self {
            organization: m.organization,
            grants: m.grants,
            waiting: m.waiting,
            held: m.held,
        }
    }
}

/// A move waiting for someone to let the new sign-in in (decision 0099).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HeldSignInMove {
    pub id: u64,
    /// The person whose sign-in is moving.
    pub name: String,
    /// The new sign-in that opened the link.
    pub to: Principal,
    pub held_at_ns: u64,
    pub started_by: String,
}

impl From<bos_core::signin_move::Held> for HeldSignInMove {
    fn from(h: bos_core::signin_move::Held) -> Self {
        Self {
            id: h.id as u64,
            name: h.name,
            to: principal(&h.to),
            held_at_ns: h.held_at_ns,
            started_by: h.started_by,
        }
    }
}

/// An owner or admin (decision 0050).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnerMember {
    pub principal: Principal,
    pub name: String,
    pub email_confirmed: bool,
}

impl From<bos_core::owners::Member> for OwnerMember {
    fn from(m: bos_core::owners::Member) -> Self {
        Self {
            principal: principal(&m.principal),
            name: m.name,
            email_confirmed: m.email_confirmed,
        }
    }
}

// What a removed owner keeps reuses `HandoverKeepAs` (Admin or Leave), so the
// Candid interface gains no look-alike type.
impl From<HandoverKeepAs> for bos_core::owners::ThenRole {
    fn from(r: HandoverKeepAs) -> Self {
        match r {
            HandoverKeepAs::Admin => Self::Admin,
            HandoverKeepAs::Leave => Self::Leave,
        }
    }
}

impl From<bos_core::owners::ThenRole> for HandoverKeepAs {
    fn from(r: bos_core::owners::ThenRole) -> Self {
        match r {
            bos_core::owners::ThenRole::Admin => Self::Admin,
            bos_core::owners::ThenRole::Leave => Self::Leave,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerRemovalStatus {
    Waiting,
    Done,
    Cancelled,
}

/// Removing an owner, or an owner stepping down, after 24 hours.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnerRemovalView {
    pub id: u64,
    pub target: Principal,
    pub target_name: String,
    pub by: Principal,
    pub by_name: String,
    pub then_role: HandoverKeepAs,
    pub status: OwnerRemovalStatus,
    pub started_at_ns: u64,
    pub effective_at_ns: u64,
    pub closed_at_ns: Option<u64>,
    /// True when it takes away Admin rather than Owner (decision 0051).
    pub removes_admin: Option<bool>,
    /// When the owner being removed objected (decision 0094).
    pub objected_at_ns: Option<u64>,
}

impl From<bos_core::owners::Removal> for OwnerRemovalView {
    fn from(r: bos_core::owners::Removal) -> Self {
        use bos_core::owners::RemovalStatus as S;
        Self {
            id: r.id as u64,
            target: principal(&r.target),
            target_name: r.target_name,
            by: principal(&r.by),
            by_name: r.by_name,
            then_role: r.then_role.into(),
            status: match r.status {
                S::Waiting => OwnerRemovalStatus::Waiting,
                S::Done => OwnerRemovalStatus::Done,
                S::Cancelled => OwnerRemovalStatus::Cancelled,
            },
            started_at_ns: r.started_at_ns,
            effective_at_ns: r.effective_at_ns,
            closed_at_ns: r.closed_at_ns,
            removes_admin: Some(r.role == bos_core::owners::RemovedRole::Admin),
            objected_at_ns: r.objected_at_ns,
        }
    }
}

/// Owners, admins and waiting removals, for Admin, Owner.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnersView {
    pub owners: Vec<OwnerMember>,
    pub admins: Vec<OwnerMember>,
    pub waiting: Vec<OwnerRemovalView>,
}

impl From<bos_core::owners::Overview> for OwnersView {
    fn from(o: bos_core::owners::Overview) -> Self {
        Self {
            owners: o.owners.into_iter().map(Into::into).collect(),
            admins: o.admins.into_iter().map(Into::into).collect(),
            waiting: o.waiting.into_iter().map(Into::into).collect(),
        }
    }
}
