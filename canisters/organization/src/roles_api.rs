//! Candid types for adjustable roles (#242, decision 0030).

use crate::api::{id, ApiError, RoleKey};
use bos_core::roles as r;
use candid::CandidType;
use serde::Deserialize;

/// A built-in role, or a custom role by id.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoleRefArg {
    BuiltIn(RoleKey),
    Custom(u64),
}

impl TryFrom<RoleRefArg> for r::RoleRef {
    type Error = ApiError;
    fn try_from(a: RoleRefArg) -> Result<Self, ApiError> {
        Ok(match a {
            RoleRefArg::BuiltIn(k) => r::RoleRef::BuiltIn(k.into()),
            RoleRefArg::Custom(c) => r::RoleRef::Custom(id(c)?),
        })
    }
}

impl From<r::RoleRef> for RoleRefArg {
    fn from(x: r::RoleRef) -> Self {
        match x {
            r::RoleRef::BuiltIn(k) => RoleRefArg::BuiltIn(k.into()),
            r::RoleRef::Custom(c) => RoleRefArg::Custom(c as u64),
        }
    }
}

/// Who may change a permission.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionGroup {
    /// Admins and the owner; applies at once.
    Everyday,
    /// The owner only; giving one waits 24 hours.
    OwnerOnly,
    /// Nobody.
    Locked,
}

impl From<r::Group> for PermissionGroup {
    fn from(g: r::Group) -> Self {
        match g {
            r::Group::Everyday => PermissionGroup::Everyday,
            r::Group::OwnerOnly => PermissionGroup::OwnerOnly,
            r::Group::Locked => PermissionGroup::Locked,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PermissionInfoView {
    pub key: String,
    pub group: PermissionGroup,
    /// Approving or signing off: never for Staff or roles copied from Staff.
    pub approval: bool,
}

/// A change waiting its 24 hours.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PendingRoleChangeView {
    pub id: u64,
    pub permission: String,
    pub allowed: bool,
    pub effective_from_ns: u64,
    pub created_by: String,
}

impl From<r::Pending> for PendingRoleChangeView {
    fn from(p: r::Pending) -> Self {
        Self {
            id: p.id as u64,
            permission: p.cap_key,
            allowed: p.allowed,
            effective_from_ns: p.effective_from_ns,
            created_by: p.created_by,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoleView {
    pub role: RoleRefArg,
    /// The built-in role it is (or was copied from).
    pub base: RoleKey,
    pub name: String,
    /// Owner and Admin: nothing can be changed.
    pub fixed: bool,
    /// Permission keys in force now.
    pub permissions: Vec<String>,
    /// Permission keys it has by default.
    pub defaults: Vec<String>,
    pub pending: Vec<PendingRoleChangeView>,
    /// People who hold it now or will.
    pub people: u32,
}

impl From<r::RoleView> for RoleView {
    fn from(v: r::RoleView) -> Self {
        Self {
            role: v.role.into(),
            base: v.base.into(),
            name: v.name,
            fixed: v.fixed,
            permissions: v.permissions.into_iter().map(str::to_string).collect(),
            defaults: v.defaults.into_iter().map(str::to_string).collect(),
            pending: v.pending.into_iter().map(Into::into).collect(),
            people: v.people,
        }
    }
}

/// The Roles screen: every role, and how each permission can be changed.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RolesPage {
    pub roles: Vec<RoleView>,
    pub permissions: Vec<PermissionInfoView>,
}

pub fn roles_page(roles: Vec<r::RoleView>) -> RolesPage {
    RolesPage {
        roles: roles.into_iter().map(Into::into).collect(),
        permissions: r::permissions()
            .into_iter()
            .map(|p| PermissionInfoView {
                key: p.key.to_string(),
                group: p.group.into(),
                approval: p.approval,
            })
            .collect(),
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SetRolePermissionRequest {
    pub role: RoleRefArg,
    pub permission: String,
    pub allowed: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RoleChangeView {
    pub id: u64,
    /// Now, or 24 hours from now when the owner gives an owner-only permission.
    pub effective_from_ns: u64,
}

impl From<r::Change> for RoleChangeView {
    fn from(c: r::Change) -> Self {
        Self {
            id: c.id as u64,
            effective_from_ns: c.effective_from_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CreateCustomRoleRequest {
    pub name: String,
    pub base: RoleKey,
}
