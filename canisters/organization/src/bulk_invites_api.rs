//! Candid types for inviting people from a spreadsheet (#325).

use crate::api::RoleKey;
use bos_core::bulk_invites as b;
use candid::CandidType;
use serde::Deserialize;

/// One row of the file, as text; the canister resolves place, role and date.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BulkInviteRow {
    /// Line number in the file, shown back with the result.
    pub line: u32,
    pub email: String,
    /// Role name as written, for example "Location manager" or "staff".
    pub role: String,
    /// Place name as written; matched to an active place, ignoring case.
    pub place: String,
    /// "Operate", "Oversee" or blank (the one the role allows).
    pub mode: String,
    /// End of access as YYYY-MM-DD, or blank. Required for a CPA.
    pub ends: String,
}

impl From<BulkInviteRow> for b::BulkRow {
    fn from(r: BulkInviteRow) -> Self {
        Self {
            line: r.line,
            email: r.email,
            role: r.role,
            place: r.place,
            mode: r.mode,
            ends: r.ends,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BulkInviteRequest {
    pub rows: Vec<BulkInviteRow>,
    /// Each invite waits for a second person's approval.
    pub needs_approval: bool,
    /// The app's address for the links.
    pub app_origin: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BulkInviteResult {
    pub line: u32,
    pub email: String,
    pub node_id: Option<u64>,
    pub role: Option<RoleKey>,
    /// Why the row can't go; none when it is ready or was sent.
    pub problem: Option<String>,
    /// The invite made when sending.
    pub invite_id: Option<u64>,
    pub awaiting_approval: bool,
}

impl From<b::RowResult> for BulkInviteResult {
    fn from(r: b::RowResult) -> Self {
        Self {
            line: r.line,
            email: r.email,
            node_id: r.node_id.map(|n| n as u64),
            role: r.role.map(Into::into),
            problem: r.problem,
            invite_id: r.invite_id.map(|n| n as u64),
            awaiting_approval: r.awaiting_approval,
        }
    }
}
