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
        }
    }
}

/// The caller and their grants in force.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Me {
    pub principal: Principal,
    pub grants: Vec<GrantView>,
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
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct BootstrapRequest {
    pub owner: Principal,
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
}

impl From<NodeKind> for NodeKindKey {
    fn from(k: NodeKind) -> Self {
        match k {
            NodeKind::Organization => NodeKindKey::Organization,
            NodeKind::LegalEntity => NodeKindKey::LegalEntity,
            NodeKind::HoldingOffice => NodeKindKey::HoldingOffice,
            NodeKind::HeadOffice => NodeKindKey::HeadOffice,
            NodeKind::Location => NodeKindKey::Location,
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
}

#[derive(CandidType, Deserialize, Clone, Debug, Default)]
pub struct NodeChanges {
    pub name: Option<String>,
    pub time_zone: Option<String>,
    pub tax_id: Option<String>,
    pub fiscal_year_start_month: Option<u8>,
    pub basis: Option<BasisKey>,
}

/// Converts a Candid id to a database id, rejecting values SQLite can't hold.
pub fn id(v: u64) -> Result<i64, ApiError> {
    i64::try_from(v).map_err(|_| ApiError::NotFound(format!("id {v}")))
}
