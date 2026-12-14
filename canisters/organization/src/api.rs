//! Candid types for the organization canister's public interface.
//!
//! Every screen action is a typed method with a plain description, so the AI
//! assistant and a later connector can use the same methods (decision 0015).

use bos_core::access::{Grant, Mode, Role};
use bos_core::org::{Basis, EntityType, Node, NodeKind};
use bos_core::CoreError;
use candid::{CandidType, Principal};
use serde::Deserialize;

/// Why a call failed. Messages are safe to show the user.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// Your access doesn't allow this. Denied changes are recorded in the audit trail.
    Denied(String),
    NotFound(String),
    /// The request breaks a rule; the message says which.
    Invalid(String),
    /// Something went wrong inside the canister; details are not exposed.
    Internal,
}

impl From<CoreError> for ApiError {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::Denied(m) => ApiError::Denied(m),
            CoreError::NotFound(m) => ApiError::NotFound(m),
            CoreError::Invalid(m) => ApiError::Invalid(m),
            CoreError::Db(m) => {
                ic_cdk::println!("database error: {m}");
                ApiError::Internal
            }
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

pub use crate::cash_api::*;
pub use crate::customers_api::*;
pub use crate::metrics_api::{
    EmailStatusView, FeedStatusView, InvariantsView, MethodStatView, MetricsView, TableRowsView,
    UnbalancedView,
};
pub use crate::money_in::*;
pub use crate::petty_cash_api::*;
pub use crate::roles_api::*;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleKey {
    Owner,
    Admin,
    FinanceController,
    Accountant,
    HrManager,
    LocationManager,
    Staff,
    Cpa,
}

impl From<RoleKey> for Role {
    fn from(r: RoleKey) -> Self {
        match r {
            RoleKey::Owner => Role::Owner,
            RoleKey::Admin => Role::Admin,
            RoleKey::FinanceController => Role::FinanceController,
            RoleKey::Accountant => Role::Accountant,
            RoleKey::HrManager => Role::HrManager,
            RoleKey::LocationManager => Role::LocationManager,
            RoleKey::Staff => Role::Staff,
            RoleKey::Cpa => Role::Cpa,
        }
    }
}

impl From<Role> for RoleKey {
    fn from(r: Role) -> Self {
        match r {
            Role::Owner => RoleKey::Owner,
            Role::Admin => RoleKey::Admin,
            Role::FinanceController => RoleKey::FinanceController,
            Role::Accountant => RoleKey::Accountant,
            Role::HrManager => RoleKey::HrManager,
            Role::LocationManager => RoleKey::LocationManager,
            Role::Staff => RoleKey::Staff,
            Role::Cpa => RoleKey::Cpa,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessMode {
    /// Do the work, at this exact place.
    Operate,
    /// Read and review this place and everything under it.
    Oversee,
}

impl From<AccessMode> for Mode {
    fn from(m: AccessMode) -> Self {
        match m {
            AccessMode::Operate => Mode::Operate,
            AccessMode::Oversee => Mode::Oversee,
        }
    }
}

impl From<Mode> for AccessMode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::Operate => AccessMode::Operate,
            Mode::Oversee => AccessMode::Oversee,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GrantView {
    pub id: u64,
    pub principal: Principal,
    pub role: RoleKey,
    pub node_id: u64,
    pub mode: AccessMode,
    pub valid_from_ns: u64,
    pub valid_to_ns: Option<u64>,
    /// The custom role this grant gives, copied from `role` (#242).
    pub custom_role_id: Option<u64>,
}

impl From<Grant> for GrantView {
    fn from(g: Grant) -> Self {
        GrantView {
            id: g.id as u64,
            principal: Principal::from_text(&g.principal).unwrap_or(Principal::anonymous()),
            role: g.role.into(),
            node_id: g.node_id as u64,
            mode: g.mode.into(),
            valid_from_ns: g.valid_from_ns,
            valid_to_ns: g.valid_to_ns,
            custom_role_id: g.custom_role_id.map(|c| c as u64),
        }
    }
}

/// The caller and their grants in force.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Me {
    pub principal: Principal,
    pub grants: Vec<GrantView>,
    /// How long the browser keeps this person signed in (shortest of their roles).
    pub session_hours: u32,
    /// The owner froze changes; everything is read-only.
    pub frozen: bool,
    pub frozen_reason: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct GrantRequest {
    pub principal: Principal,
    pub role: RoleKey,
    pub node_id: u64,
    pub mode: AccessMode,
    /// Start time; now if empty (a hire's start date).
    pub valid_from_ns: Option<u64>,
    /// End time; required for the CPA role.
    pub valid_to_ns: Option<u64>,
    /// A custom role copied from `role` (#242).
    pub custom_role_id: Option<u64>,
}

/// A role change for someone already on the team (0048): the new role ends
/// the old grant when it starts.
#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct ChangeRoleRequest {
    /// The grant being replaced.
    pub grant_id: u64,
    pub role: RoleKey,
    /// The same place when empty.
    pub node_id: Option<u64>,
    pub mode: AccessMode,
    /// A custom role copied from `role` (#242).
    pub custom_role_id: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct BootstrapRequest {
    pub owner: Principal,
    pub organization_name: String,
    pub time_zone: String,
}

/// What an approval limit applies to.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKindKey {
    /// Manual journal entries.
    Journal,
    /// Expense claims and vendor bills.
    Expense,
}

impl From<LimitKindKey> for bos_core::limits::LimitKind {
    fn from(k: LimitKindKey) -> Self {
        match k {
            LimitKindKey::Journal => Self::Journal,
            LimitKindKey::Expense => Self::Expense,
        }
    }
}

impl From<bos_core::limits::LimitKind> for LimitKindKey {
    fn from(k: bos_core::limits::LimitKind) -> Self {
        match k {
            bos_core::limits::LimitKind::Journal => Self::Journal,
            bos_core::limits::LimitKind::Expense => Self::Expense,
        }
    }
}

/// One role's approval limit at a company. No `limit_cents` means no limit.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ApprovalLimitView {
    pub kind: LimitKindKey,
    pub role: RoleKey,
    pub limit_cents: Option<u64>,
    /// True while it is still the suggested default.
    pub is_default: bool,
}

impl From<bos_core::limits::Limit> for ApprovalLimitView {
    fn from(l: bos_core::limits::Limit) -> Self {
        Self {
            kind: l.kind.into(),
            role: l.role.into(),
            limit_cents: l.limit_cents.map(|c| c as u64),
            is_default: l.is_default,
        }
    }
}

/// A change to one role's approval limit at a company.
#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct SetApprovalLimit {
    pub legal_entity_id: u64,
    pub kind: LimitKindKey,
    pub role: RoleKey,
    /// None for no limit.
    pub limit_cents: Option<u64>,
}

/// A guided setup step (design doc "Guided setup").
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStepKey {
    Entities,
    Locations,
    Banks,
    OpeningBalances,
    Team,
    Limits,
    PointOfSale,
    Dashboard,
}

impl From<SetupStepKey> for bos_core::setup::Step {
    fn from(k: SetupStepKey) -> Self {
        use bos_core::setup::Step as S;
        match k {
            SetupStepKey::Entities => S::Entities,
            SetupStepKey::Locations => S::Locations,
            SetupStepKey::Banks => S::Banks,
            SetupStepKey::OpeningBalances => S::OpeningBalances,
            SetupStepKey::Team => S::Team,
            SetupStepKey::Limits => S::Limits,
            SetupStepKey::PointOfSale => S::PointOfSale,
            SetupStepKey::Dashboard => S::Dashboard,
        }
    }
}

impl From<bos_core::setup::Step> for SetupStepKey {
    fn from(k: bos_core::setup::Step) -> Self {
        use bos_core::setup::Step as S;
        match k {
            S::Entities => Self::Entities,
            S::Locations => Self::Locations,
            S::Banks => Self::Banks,
            S::OpeningBalances => Self::OpeningBalances,
            S::Team => Self::Team,
            S::Limits => Self::Limits,
            S::PointOfSale => Self::PointOfSale,
            S::Dashboard => Self::Dashboard,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupStatus {
    NotStarted,
    Done,
    Skipped,
}

/// One step of the guided setup checklist.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SetupStepView {
    pub step: SetupStepKey,
    pub status: SetupStatus,
    /// False while the step's feature hasn't shipped; it can only be skipped.
    pub available: bool,
    pub skippable: bool,
    /// True when the owner finishes it by hand (accepting suggested limits).
    pub manual_done: bool,
}

impl From<bos_core::setup::StepState> for SetupStepView {
    fn from(s: bos_core::setup::StepState) -> Self {
        use bos_core::setup::StepStatus as T;
        Self {
            step: s.step.into(),
            status: match s.status {
                T::NotStarted => SetupStatus::NotStarted,
                T::Done => SetupStatus::Done,
                T::Skipped => SetupStatus::Skipped,
            },
            available: s.available,
            skippable: s.skippable,
            manual_done: s.manual_done,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupChange {
    Skip,
    MarkDone,
    Reopen,
}

impl From<SetupChange> for bos_core::setup::StepChange {
    fn from(c: SetupChange) -> Self {
        match c {
            SetupChange::Skip => Self::Skip,
            SetupChange::MarkDone => Self::MarkDone,
            SetupChange::Reopen => Self::Reopen,
        }
    }
}

/// A one-time owner invite: put `code` in the welcome link. Works once, until
/// `expires_at_ns`.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnerInvite {
    pub code: String,
    pub expires_at_ns: u64,
}

impl From<bos_core::invite::NewInvite> for OwnerInvite {
    fn from(i: bos_core::invite::NewInvite) -> Self {
        Self {
            code: i.code,
            expires_at_ns: i.expires_at_ns,
        }
    }
}

/// What the owner enters on the welcome screen.
#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct RedeemInvite {
    pub code: String,
    pub organization_name: String,
    pub time_zone: String,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKindKey {
    Organization,
    LegalEntity,
    HoldingOffice,
    HeadOffice,
    Location,
    Region,
    District,
}

impl From<NodeKind> for NodeKindKey {
    fn from(k: NodeKind) -> Self {
        match k {
            NodeKind::Organization => NodeKindKey::Organization,
            NodeKind::LegalEntity => NodeKindKey::LegalEntity,
            NodeKind::HoldingOffice => NodeKindKey::HoldingOffice,
            NodeKind::HeadOffice => NodeKindKey::HeadOffice,
            NodeKind::Location => NodeKindKey::Location,
            NodeKind::Region => NodeKindKey::Region,
            NodeKind::District => NodeKindKey::District,
        }
    }
}

impl From<NodeKindKey> for NodeKind {
    fn from(k: NodeKindKey) -> Self {
        match k {
            NodeKindKey::Organization => NodeKind::Organization,
            NodeKindKey::LegalEntity => NodeKind::LegalEntity,
            NodeKindKey::HoldingOffice => NodeKind::HoldingOffice,
            NodeKindKey::HeadOffice => NodeKind::HeadOffice,
            NodeKindKey::Location => NodeKind::Location,
            NodeKindKey::Region => NodeKind::Region,
            NodeKindKey::District => NodeKind::District,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityTypeKey {
    Company,
    Holding,
}

impl From<EntityTypeKey> for EntityType {
    fn from(k: EntityTypeKey) -> Self {
        match k {
            EntityTypeKey::Company => EntityType::Company,
            EntityTypeKey::Holding => EntityType::Holding,
        }
    }
}

impl From<EntityType> for EntityTypeKey {
    fn from(k: EntityType) -> Self {
        match k {
            EntityType::Company => EntityTypeKey::Company,
            EntityType::Holding => EntityTypeKey::Holding,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasisKey {
    Accrual,
    Cash,
}

impl From<BasisKey> for Basis {
    fn from(k: BasisKey) -> Self {
        match k {
            BasisKey::Accrual => Basis::Accrual,
            BasisKey::Cash => Basis::Cash,
        }
    }
}

impl From<Basis> for BasisKey {
    fn from(k: Basis) -> Self {
        match k {
            Basis::Accrual => BasisKey::Accrual,
            Basis::Cash => BasisKey::Cash,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EntityView {
    pub entity_type: EntityTypeKey,
    /// Empty unless you may see tax ids.
    pub tax_id: Option<String>,
    pub currency: String,
    pub fiscal_year_start_month: u8,
    pub basis: BasisKey,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NodeView {
    pub id: u64,
    pub parent_id: Option<u64>,
    pub kind: NodeKindKey,
    pub name: String,
    pub legal_entity_id: Option<u64>,
    pub time_zone: String,
    pub archived: bool,
    pub entity: Option<EntityView>,
    /// Street address of an office or location.
    pub address: Option<String>,
}

impl From<Node> for NodeView {
    fn from(n: Node) -> Self {
        NodeView {
            id: n.id as u64,
            parent_id: n.parent_id.map(|p| p as u64),
            kind: n.kind.into(),
            name: n.name,
            legal_entity_id: n.legal_entity_id.map(|p| p as u64),
            time_zone: n.time_zone,
            archived: n.archived,
            entity: n.entity.map(|e| EntityView {
                entity_type: e.entity_type.into(),
                tax_id: e.tax_id,
                currency: e.currency,
                fiscal_year_start_month: e.fiscal_year_start_month,
                basis: e.basis.into(),
            }),
            address: n.address,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct NewLegalEntity {
    pub name: String,
    pub entity_type: EntityTypeKey,
    pub tax_id: Option<String>,
    pub fiscal_year_start_month: u8,
    pub basis: BasisKey,
    pub time_zone: String,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct NewUnit {
    pub legal_entity_id: u64,
    pub kind: NodeKindKey,
    pub name: String,
    pub time_zone: String,
    /// Street address, typed by hand.
    pub address: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Debug, Default)]
pub struct NodeChanges {
    pub name: Option<String>,
    pub time_zone: Option<String>,
    pub tax_id: Option<String>,
    pub fiscal_year_start_month: Option<u8>,
    pub basis: Option<BasisKey>,
    /// An empty text clears the address.
    pub address: Option<String>,
}

/// Converts a Candid id to a database id, rejecting values SQLite can't hold.
pub fn id(v: u64) -> Result<i64, ApiError> {
    i64::try_from(v).map_err(|_| ApiError::NotFound(format!("id {v}")))
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountTypeKey {
    Asset,
    Liability,
    Equity,
    Revenue,
    Expense,
}

impl From<AccountTypeKey> for bos_core::ledger::AccountType {
    fn from(k: AccountTypeKey) -> Self {
        use bos_core::ledger::AccountType as T;
        match k {
            AccountTypeKey::Asset => T::Asset,
            AccountTypeKey::Liability => T::Liability,
            AccountTypeKey::Equity => T::Equity,
            AccountTypeKey::Revenue => T::Revenue,
            AccountTypeKey::Expense => T::Expense,
        }
    }
}

impl From<bos_core::ledger::AccountType> for AccountTypeKey {
    fn from(k: bos_core::ledger::AccountType) -> Self {
        use bos_core::ledger::AccountType as T;
        match k {
            T::Asset => AccountTypeKey::Asset,
            T::Liability => AccountTypeKey::Liability,
            T::Equity => AccountTypeKey::Equity,
            T::Revenue => AccountTypeKey::Revenue,
            T::Expense => AccountTypeKey::Expense,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AccountView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub code: String,
    pub name: String,
    pub account_type: AccountTypeKey,
    pub archived: bool,
    /// A bank or card account: the only kind a bank account maps to (#211).
    pub bank: bool,
}

impl From<bos_core::ledger::Account> for AccountView {
    fn from(a: bos_core::ledger::Account) -> Self {
        AccountView {
            id: a.id as u64,
            legal_entity_id: a.legal_entity_id as u64,
            code: a.code,
            name: a.name,
            account_type: a.account_type.into(),
            archived: a.archived,
            bank: a.bank,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct NewAccount {
    pub legal_entity_id: u64,
    pub code: String,
    pub name: String,
    pub account_type: AccountTypeKey,
    /// A bank or card account (#211). Missing means no.
    pub bank: Option<bool>,
}

/// One journal line. Amounts are whole cents; a line has a debit or a credit.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JournalLine {
    pub account_id: u64,
    /// The location or office the line belongs to.
    pub unit_id: u64,
    pub debit_cents: u64,
    pub credit_cents: u64,
    pub memo: String,
    pub business_line_id: Option<u64>,
    pub program_id: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewJournal {
    pub legal_entity_id: u64,
    /// YYYY-MM-DD.
    pub entry_date: String,
    pub memo: String,
    pub lines: Vec<JournalLine>,
    /// Submit for approval now; otherwise it stays a draft.
    pub submit: bool,
}

/// One company's half of an intercompany entry (#297).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IntercompanyHalf {
    pub legal_entity_id: u64,
    pub lines: Vec<JournalLine>,
}

/// An entry between two of your companies: one journal in each, approved,
/// sent back and reversed together. What one company is owed (1400 Due from
/// related companies) must equal what the other owes (2450 Due to).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewIntercompany {
    /// YYYY-MM-DD.
    pub entry_date: String,
    pub memo: String,
    pub a: IntercompanyHalf,
    pub b: IntercompanyHalf,
}

/// The two journals an intercompany entry created.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntercompanyIds {
    pub a: u64,
    pub b: u64,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum JournalStatus {
    Draft,
    Submitted,
    /// Over the last approver's limit; waits for a higher level.
    Escalated,
    Posted,
    /// Sent back with a note.
    Rejected,
}

impl From<bos_core::ledger::Status> for JournalStatus {
    fn from(s: bos_core::ledger::Status) -> Self {
        use bos_core::ledger::Status as S;
        match s {
            S::Draft => JournalStatus::Draft,
            S::Submitted => JournalStatus::Submitted,
            S::Escalated => JournalStatus::Escalated,
            S::Posted => JournalStatus::Posted,
            S::Rejected => JournalStatus::Rejected,
        }
    }
}

impl From<JournalStatus> for bos_core::ledger::Status {
    fn from(s: JournalStatus) -> Self {
        use bos_core::ledger::Status as S;
        match s {
            JournalStatus::Draft => S::Draft,
            JournalStatus::Submitted => S::Submitted,
            JournalStatus::Escalated => S::Escalated,
            JournalStatus::Posted => S::Posted,
            JournalStatus::Rejected => S::Rejected,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JournalView {
    pub id: u64,
    pub legal_entity_id: u64,
    pub entry_date: String,
    pub period: u32,
    pub memo: String,
    pub status: JournalStatus,
    pub total_cents: u64,
    pub created_by: Principal,
    pub reverses_journal_id: Option<u64>,
    pub reversed_by_journal_id: Option<u64>,
    /// The other company's half of an intercompany entry (#297).
    pub partner_journal_id: Option<u64>,
    pub lines: Vec<JournalLine>,
    /// Approvals, escalations and send-backs with their notes, oldest first.
    pub reviews: Vec<JournalReview>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewDecision {
    Approved,
    Escalated,
    /// Sent back to the maker; the note says why.
    Rejected,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JournalReview {
    pub reviewer: Principal,
    pub decision: ReviewDecision,
    pub note: String,
    pub at_ns: u64,
}

impl From<bos_core::ledger::Journal> for JournalView {
    fn from(j: bos_core::ledger::Journal) -> Self {
        JournalView {
            id: j.id as u64,
            legal_entity_id: j.legal_entity_id as u64,
            entry_date: j.entry_date,
            period: j.period,
            memo: j.memo,
            status: j.status.into(),
            total_cents: j.total_cents as u64,
            created_by: Principal::from_text(&j.created_by).unwrap_or(Principal::anonymous()),
            reverses_journal_id: j.reverses_journal_id.map(|v| v as u64),
            reversed_by_journal_id: j.reversed_by_journal_id.map(|v| v as u64),
            partner_journal_id: j.partner_journal_id.map(|v| v as u64),
            reviews: j
                .reviews
                .into_iter()
                .map(|r| JournalReview {
                    reviewer: Principal::from_text(&r.reviewer).unwrap_or(Principal::anonymous()),
                    decision: match r.decision.as_str() {
                        "approved" => ReviewDecision::Approved,
                        "escalated" => ReviewDecision::Escalated,
                        _ => ReviewDecision::Rejected,
                    },
                    note: r.note,
                    at_ns: r.at_ns,
                })
                .collect(),
            lines: j
                .lines
                .into_iter()
                .map(|l| JournalLine {
                    account_id: l.account_id as u64,
                    unit_id: l.unit_id as u64,
                    debit_cents: l.debit_cents as u64,
                    credit_cents: l.credit_cents as u64,
                    memo: l.memo,
                    business_line_id: l.business_line_id.map(|v| v as u64),
                    program_id: l.program_id.map(|v| v as u64),
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    /// Within your limit: posted.
    Posted,
    /// Over your limit: sent to the next level.
    Escalated,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrialBalanceRow {
    pub account_id: u64,
    pub debit_cents: u64,
    pub credit_cents: u64,
}

/// Converts a line from Candid, rejecting amounts SQLite can't hold.
pub fn line_in(l: JournalLine) -> Result<bos_core::ledger::LineInput, ApiError> {
    let cents = |v: u64| i64::try_from(v).map_err(|_| ApiError::Invalid("amount too large".into()));
    Ok(bos_core::ledger::LineInput {
        account_id: id(l.account_id)?,
        unit_id: id(l.unit_id)?,
        debit_cents: cents(l.debit_cents)?,
        credit_cents: cents(l.credit_cents)?,
        memo: l.memo,
        business_line_id: l.business_line_id.map(id).transpose()?,
        program_id: l.program_id.map(id).transpose()?,
    })
}

/// What you paste into an Integrations card. The key is stored and never shown again.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConnectIntegration {
    /// Service key, for example "resend".
    pub service: String,
    pub key: String,
    /// Email services: the sender, for example "Business OS <hello@yourdomain.com>".
    pub sender: Option<String>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntegrationStatus {
    /// Saved, not tested yet.
    Untested,
    Ok,
    /// The last test or send failed; `status_detail` says why.
    Error,
}

/// One Integrations card. Never contains the key, only its last four characters.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IntegrationCard {
    pub service: String,
    pub name: String,
    pub needs_sender: bool,
    pub connected: bool,
    pub key_last4: Option<String>,
    pub sender: Option<String>,
    pub status: Option<IntegrationStatus>,
    pub status_detail: Option<String>,
    pub last_test_ns: Option<u64>,
    /// A bank or payroll connection waiting its 24 hours starts at this time.
    pub starts_at_ns: Option<u64>,
}

impl From<bos_core::integrations::Card> for IntegrationCard {
    fn from(c: bos_core::integrations::Card) -> Self {
        use bos_core::integrations::Status;
        Self {
            service: c.service.into(),
            name: c.name.into(),
            needs_sender: c.needs_sender,
            connected: c.connected,
            key_last4: c.key_last4,
            sender: c.sender,
            status: c.status.map(|s| match s {
                Status::Untested => IntegrationStatus::Untested,
                Status::Ok => IntegrationStatus::Ok,
                Status::Error => IntegrationStatus::Error,
            }),
            status_detail: c.status_detail,
            last_test_ns: c.last_test_ns,
            starts_at_ns: c.starts_at_ns,
        }
    }
}

/// The Integrations page: a card per service, plus email delivery facts.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IntegrationsView {
    pub cards: Vec<IntegrationCard>,
    /// Where owner alerts go (set by the owner).
    pub owner_alert_address: Option<String>,
    pub emails_queued: u64,
    /// Emails given up after retries.
    pub emails_failed: u64,
}

/// An invitation: the grant it becomes, and how it reaches the person.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewInvite {
    /// Email the link here; leave empty to show a QR code only.
    pub email: Option<String>,
    pub role: RoleKey,
    pub node_id: u64,
    pub mode: AccessMode,
    /// End of the access (required for the CPA role).
    pub grant_valid_to_ns: Option<u64>,
    /// Wait for someone else with the right to grant this to approve it first.
    pub needs_approval: bool,
    /// The app's address for the link, for example https://<frontend>.icp0.io.
    pub app_origin: String,
    /// The invitation email's language (#274); English when left out.
    pub language: Option<crate::people_api::LanguageKey>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteStatus {
    AwaitingApproval,
    Open,
    Redeemed,
    Revoked,
    Expired,
}

impl From<bos_core::invitations::Status> for InviteStatus {
    fn from(s: bos_core::invitations::Status) -> Self {
        use bos_core::invitations::Status::*;
        match s {
            AwaitingApproval => InviteStatus::AwaitingApproval,
            Open => InviteStatus::Open,
            Redeemed => InviteStatus::Redeemed,
            Revoked => InviteStatus::Revoked,
            Expired => InviteStatus::Expired,
        }
    }
}

/// A new or approved invite. The code and link are shown this once (for the QR
/// code); only a hash is kept.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InviteIssued {
    pub id: u64,
    pub status: InviteStatus,
    pub code: Option<String>,
    pub link: Option<String>,
    pub expires_at_ns: u64,
    /// The link was queued to the invitee's email.
    pub emailed: bool,
}

impl From<bos_core::invitations::Issued> for InviteIssued {
    fn from(i: bos_core::invitations::Issued) -> Self {
        Self {
            id: i.id as u64,
            status: i.status.into(),
            code: i.code,
            link: i.link,
            expires_at_ns: i.expires_at_ns,
            emailed: i.emailed,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteEmail {
    Queued,
    Sent,
    /// Could not be delivered (for example the address bounced).
    Failed,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InviteView {
    pub id: u64,
    pub email: Option<String>,
    pub role: RoleKey,
    pub node_id: u64,
    pub mode: AccessMode,
    pub grant_valid_to_ns: Option<u64>,
    pub status: InviteStatus,
    pub expires_at_ns: u64,
    pub created_by: Principal,
    pub created_at_ns: u64,
    pub approved_by: Option<Principal>,
    pub redeemed_by: Option<Principal>,
    pub redeemed_at_ns: Option<u64>,
    pub email_state: Option<InviteEmail>,
    /// Opened a link with no email and waits to be let in (#394).
    pub joined_by: Option<Principal>,
    pub joined_at_ns: Option<u64>,
    /// "google", "apple" or "microsoft": how the person who used it signed in.
    pub joined_with: Option<String>,
}

fn principal(text: &str) -> Principal {
    Principal::from_text(text).unwrap_or(Principal::anonymous())
}

impl From<bos_core::invitations::Invite> for InviteView {
    fn from(i: bos_core::invitations::Invite) -> Self {
        use bos_core::invitations::EmailState;
        Self {
            id: i.id as u64,
            email: i.email,
            role: i.role.into(),
            node_id: i.node_id as u64,
            mode: i.mode.into(),
            grant_valid_to_ns: i.grant_valid_to_ns,
            status: i.status.into(),
            expires_at_ns: i.expires_at_ns,
            created_by: principal(&i.created_by),
            created_at_ns: i.created_at_ns,
            approved_by: i.approved_by.as_deref().map(principal),
            redeemed_by: i.redeemed_by.as_deref().map(principal),
            redeemed_at_ns: i.redeemed_at_ns,
            joined_by: i.joined_by.as_deref().map(principal),
            joined_at_ns: i.joined_at_ns,
            joined_with: i.joined_with.map(|p| p.key().to_string()),
            email_state: i.email_state.map(|e| match e {
                EmailState::Queued => InviteEmail::Queued,
                EmailState::Sent => InviteEmail::Sent,
                EmailState::Failed => InviteEmail::Failed,
            }),
        }
    }
}

/// What the person who accepted an invite now has.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JoinedTeam {
    pub role: RoleKey,
    pub node_id: u64,
    pub place: String,
    pub organization: String,
    /// Admin access starts 24 hours after it is given.
    pub starts_at_ns: u64,
    /// True for a link with no email: a manager lets the person in first (#394).
    pub waiting: Option<bool>,
}

/// What a verified provider sign-in recorded (#394): the provider and its
/// verified email, kept beside the sign-in and never used to sign in.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IdentityLinkView {
    /// "google", "apple" or "microsoft".
    pub provider: String,
    pub email: String,
    pub verified_at_ns: u64,
    /// Earlier provider and email pairs, newest first.
    pub history: Vec<PastIdentityLink>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PastIdentityLink {
    pub provider: String,
    pub email: String,
    pub from_ns: u64,
    pub until_ns: u64,
}

impl From<bos_core::identity_link::LinkView> for IdentityLinkView {
    fn from(v: bos_core::identity_link::LinkView) -> Self {
        Self {
            provider: v.current.provider.key().into(),
            email: v.current.email,
            verified_at_ns: v.current.verified_at_ns,
            history: v
                .history
                .into_iter()
                .map(|p| PastIdentityLink {
                    provider: p.provider.key().into(),
                    email: p.email,
                    from_ns: p.from_ns,
                    until_ns: p.until_ns,
                })
                .collect(),
        }
    }
}

impl From<bos_core::invitations::Joined> for JoinedTeam {
    fn from(j: bos_core::invitations::Joined) -> Self {
        Self {
            role: j.role.into(),
            node_id: j.node_id as u64,
            place: j.place,
            organization: j.organization,
            starts_at_ns: j.starts_at_ns,
            waiting: Some(j.waiting),
        }
    }
}

// ---- Business setup catalogs (#74) ----

use bos_core::catalogs as cat;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayTypeKey {
    Hourly,
    Salary,
}

/// A job title: what someone is called and paid. Money in cents (pay per hour
/// for hourly titles, per year for salaried ones). No `id` adds a new one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobTitleView {
    pub id: Option<u64>,
    pub name: String,
    pub pay_type: PayTypeKey,
    pub pay_min_cents: Option<u64>,
    pub pay_max_cents: Option<u64>,
    pub billable: bool,
    pub bill_rate_cents: Option<u64>,
    pub cost_rate_cents: Option<u64>,
    /// The app role suggested when inviting someone with this title.
    pub default_role: RoleKey,
    pub archived: bool,
}

/// A business line. Percentages in basis points (1% = 100); planning settings
/// left empty come from the last 12 months of actuals. No `id` adds a new one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BusinessLineView {
    pub id: Option<u64>,
    pub name: String,
    /// YYYY-MM-DD; for a planned line, the planned start.
    pub started_on: Option<String>,
    pub manager: Option<String>,
    pub planned: bool,
    pub target_margin_bp: Option<i32>,
    pub growth_bp: Option<i32>,
    pub plan_margin_bp: Option<i32>,
    pub archived: bool,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramKindKey {
    Promotion,
    Campaign,
    Launch,
    NewLocation,
    HiringPush,
    Loyalty,
    Membership,
}

/// A program: promotion, campaign, launch, loyalty reward... No `ends_on` means
/// open-ended or ongoing. No `id` adds a new one.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProgramView {
    pub id: Option<u64>,
    pub name: String,
    pub kind: ProgramKindKey,
    pub starts_on: Option<String>,
    pub ends_on: Option<String>,
    pub budget_cents: Option<u64>,
    pub applies_to: String,
    pub owner_name: Option<String>,
    pub archived: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CatalogsView {
    pub job_titles: Vec<JobTitleView>,
    pub business_lines: Vec<BusinessLineView>,
    pub programs: Vec<ProgramView>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogKey {
    JobTitle,
    BusinessLine,
    Program,
}

impl From<CatalogKey> for cat::Catalog {
    fn from(k: CatalogKey) -> Self {
        match k {
            CatalogKey::JobTitle => Self::JobTitle,
            CatalogKey::BusinessLine => Self::BusinessLine,
            CatalogKey::Program => Self::Program,
        }
    }
}

fn to_u(v: Option<i64>) -> Option<u64> {
    v.map(|c| c as u64)
}

/// Candid amounts to database cents; anything over i64 is rejected by the core's range check.
fn to_i(v: Option<u64>) -> Option<i64> {
    v.map(|c| i64::try_from(c).unwrap_or(i64::MAX))
}

fn to_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

impl From<cat::JobTitle> for JobTitleView {
    fn from(t: cat::JobTitle) -> Self {
        Self {
            id: to_u(t.id),
            name: t.name,
            pay_type: match t.pay_type {
                cat::PayType::Hourly => PayTypeKey::Hourly,
                cat::PayType::Salary => PayTypeKey::Salary,
            },
            pay_min_cents: to_u(t.pay_min_cents),
            pay_max_cents: to_u(t.pay_max_cents),
            billable: t.billable,
            bill_rate_cents: to_u(t.bill_rate_cents),
            cost_rate_cents: to_u(t.cost_rate_cents),
            default_role: t.default_role.into(),
            archived: t.archived,
        }
    }
}

impl JobTitleView {
    pub fn to_core(&self) -> Result<cat::JobTitle, ApiError> {
        Ok(cat::JobTitle {
            id: to_id(self.id)?,
            name: self.name.clone(),
            pay_type: match self.pay_type {
                PayTypeKey::Hourly => cat::PayType::Hourly,
                PayTypeKey::Salary => cat::PayType::Salary,
            },
            pay_min_cents: to_i(self.pay_min_cents),
            pay_max_cents: to_i(self.pay_max_cents),
            billable: self.billable,
            bill_rate_cents: to_i(self.bill_rate_cents),
            cost_rate_cents: to_i(self.cost_rate_cents),
            default_role: self.default_role.into(),
            archived: false,
        })
    }
}

impl From<cat::BusinessLine> for BusinessLineView {
    fn from(l: cat::BusinessLine) -> Self {
        Self {
            id: to_u(l.id),
            name: l.name,
            started_on: l.started_on,
            manager: l.manager,
            planned: l.planned,
            target_margin_bp: l.target_margin_bp,
            growth_bp: l.growth_bp,
            plan_margin_bp: l.plan_margin_bp,
            archived: l.archived,
        }
    }
}

impl BusinessLineView {
    pub fn to_core(&self) -> Result<cat::BusinessLine, ApiError> {
        Ok(cat::BusinessLine {
            id: to_id(self.id)?,
            name: self.name.clone(),
            started_on: self.started_on.clone(),
            manager: self.manager.clone(),
            planned: self.planned,
            target_margin_bp: self.target_margin_bp,
            growth_bp: self.growth_bp,
            plan_margin_bp: self.plan_margin_bp,
            archived: false,
        })
    }
}

fn kind_to_key(k: cat::ProgramKind) -> ProgramKindKey {
    use cat::ProgramKind as P;
    match k {
        P::Promotion => ProgramKindKey::Promotion,
        P::Campaign => ProgramKindKey::Campaign,
        P::Launch => ProgramKindKey::Launch,
        P::NewLocation => ProgramKindKey::NewLocation,
        P::HiringPush => ProgramKindKey::HiringPush,
        P::Loyalty => ProgramKindKey::Loyalty,
        P::Membership => ProgramKindKey::Membership,
    }
}

impl From<cat::Program> for ProgramView {
    fn from(p: cat::Program) -> Self {
        Self {
            id: to_u(p.id),
            name: p.name,
            kind: kind_to_key(p.kind),
            starts_on: p.starts_on,
            ends_on: p.ends_on,
            budget_cents: to_u(p.budget_cents),
            applies_to: p.applies_to,
            owner_name: p.owner_name,
            archived: p.archived,
        }
    }
}

impl ProgramView {
    pub fn to_core(&self) -> Result<cat::Program, ApiError> {
        use cat::ProgramKind as P;
        Ok(cat::Program {
            id: to_id(self.id)?,
            name: self.name.clone(),
            kind: match self.kind {
                ProgramKindKey::Promotion => P::Promotion,
                ProgramKindKey::Campaign => P::Campaign,
                ProgramKindKey::Launch => P::Launch,
                ProgramKindKey::NewLocation => P::NewLocation,
                ProgramKindKey::HiringPush => P::HiringPush,
                ProgramKindKey::Loyalty => P::Loyalty,
                ProgramKindKey::Membership => P::Membership,
            },
            starts_on: self.starts_on.clone(),
            ends_on: self.ends_on.clone(),
            budget_cents: to_i(self.budget_cents),
            applies_to: self.applies_to.clone(),
            owner_name: self.owner_name.clone(),
            archived: false,
        })
    }
}

impl From<cat::Catalogs> for CatalogsView {
    fn from(c: cat::Catalogs) -> Self {
        Self {
            job_titles: c.job_titles.into_iter().map(Into::into).collect(),
            business_lines: c.business_lines.into_iter().map(Into::into).collect(),
            programs: c.programs.into_iter().map(Into::into).collect(),
        }
    }
}

// ---- Loans and past years (#74 part 3, owner only) ----

/// Rate and payment from a date on. No `payment_cents` means interest only.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LoanTermsView {
    pub effective_on: String,
    /// Yearly rate in basis points (7.5% = 750).
    pub rate_bp: u32,
    pub payment_cents: Option<u64>,
}

/// A loan. No `id` adds a new one, which needs its first terms in `terms`;
/// changing an existing loan's terms goes through `set_loan_terms`.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LoanView {
    pub id: Option<u64>,
    pub name: String,
    pub lender: String,
    pub balance_cents: u64,
    pub credit_limit_cents: Option<u64>,
    pub variable_rate: bool,
    pub ends_on: Option<String>,
    pub pays_for: String,
    pub archived: bool,
    /// Oldest first.
    pub terms: Vec<LoanTermsView>,
}

impl From<bos_core::loans::Terms> for LoanTermsView {
    fn from(t: bos_core::loans::Terms) -> Self {
        Self {
            effective_on: t.effective_on,
            rate_bp: t.rate_bp.max(0) as u32,
            payment_cents: to_u(t.payment_cents),
        }
    }
}

impl LoanTermsView {
    pub fn to_core(&self) -> bos_core::loans::Terms {
        bos_core::loans::Terms {
            effective_on: self.effective_on.clone(),
            rate_bp: i32::try_from(self.rate_bp).unwrap_or(i32::MAX),
            payment_cents: to_i(self.payment_cents),
        }
    }
}

impl From<bos_core::loans::Loan> for LoanView {
    fn from(l: bos_core::loans::Loan) -> Self {
        Self {
            id: to_u(l.id),
            name: l.name,
            lender: l.lender,
            balance_cents: l.balance_cents.max(0) as u64,
            credit_limit_cents: to_u(l.credit_limit_cents),
            variable_rate: l.variable_rate,
            ends_on: l.ends_on,
            pays_for: l.pays_for,
            archived: l.archived,
            terms: l.terms.into_iter().map(Into::into).collect(),
        }
    }
}

impl LoanView {
    pub fn to_core(&self) -> Result<bos_core::loans::Loan, ApiError> {
        Ok(bos_core::loans::Loan {
            id: to_id(self.id)?,
            name: self.name.clone(),
            lender: self.lender.clone(),
            balance_cents: i64::try_from(self.balance_cents).unwrap_or(i64::MAX),
            credit_limit_cents: to_i(self.credit_limit_cents),
            variable_rate: self.variable_rate,
            ends_on: self.ends_on.clone(),
            pays_for: self.pays_for.clone(),
            archived: false,
            terms: self.terms.iter().map(LoanTermsView::to_core).collect(),
        })
    }
}

/// One month at one location from before go-live. Costs are positive amounts.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PastMonthRow {
    /// YYYYMM.
    pub period: u32,
    pub node_id: u64,
    pub revenue_cents: u64,
    pub labor_cents: u64,
    pub rent_cents: u64,
    pub other_costs_cents: u64,
    pub customers: Option<u64>,
    pub staff: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PastYearTotals {
    pub year: u32,
    pub months: u32,
    pub revenue_cents: i64,
    pub labor_cents: i64,
    pub rent_cents: i64,
    pub other_costs_cents: i64,
    pub profit_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PastYearsSummary {
    pub months: u32,
    pub first: Option<u32>,
    pub last: Option<u32>,
    pub years: Vec<PastYearTotals>,
}

impl From<bos_core::past_years::Summary> for PastYearsSummary {
    fn from(s: bos_core::past_years::Summary) -> Self {
        Self {
            months: s.months,
            first: s.first,
            last: s.last,
            years: s
                .years
                .into_iter()
                .map(|y| PastYearTotals {
                    year: y.year,
                    months: y.months,
                    revenue_cents: y.revenue_cents,
                    labor_cents: y.labor_cents,
                    rent_cents: y.rent_cents,
                    other_costs_cents: y.other_costs_cents,
                    profit_cents: y.profit_cents(),
                })
                .collect(),
        }
    }
}

impl PastMonthRow {
    pub fn to_core(&self) -> Result<bos_core::past_years::MonthRow, ApiError> {
        let i = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        Ok(bos_core::past_years::MonthRow {
            period: self.period,
            node_id: id(self.node_id)?,
            revenue_cents: i(self.revenue_cents),
            labor_cents: i(self.labor_cents),
            rent_cents: i(self.rent_cents),
            other_costs_cents: i(self.other_costs_cents),
            customers: self.customers.map(i),
            staff: self.staff.map(i),
        })
    }
}
