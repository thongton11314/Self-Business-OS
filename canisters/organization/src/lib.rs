//! Organization canister: one per organization, holding its books in SQLite on stable memory.
//!
//! Product features are added in later pull requests (see docs/release-1-plan.md).

use candid::{CandidType, Principal};
use serde::Deserialize;

pub mod api;
pub mod db;
pub mod guard;

use api::*;
use bos_core::access::{self, GrantInput};
use bos_core::org::{self, EntityInput, NodeUpdate, UnitInput};

/// Name reported by `health`, used by smoke tests after each deploy.
pub const CANISTER_NAME: &str = "organization";

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Storage {
    /// SQLite library version, proving the database engine is linked in.
    pub sqlite: String,
    /// Upgrades this database has survived.
    pub upgrades: u64,
    /// Schema version (number of migrations applied).
    pub schema: u32,
    /// Audit events stored.
    pub audit_events: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub canister: String,
    pub version: String,
    pub storage: Option<Storage>,
}

/// Builds the health report without touching the IC system API, so it can be unit tested.
pub fn health_report() -> Health {
    let storage = db::with_conn(|c| {
        let (sqlite, upgrades) = db::storage_info(c).ok()?;
        Some(Storage {
            sqlite,
            upgrades,
            schema: bos_core::migrate::current(c).ok()?,
            audit_events: bos_core::audit::count(c).ok()?,
        })
    });
    Health {
        canister: CANISTER_NAME.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        storage,
    }
}

/// Current time in nanoseconds (0 in native unit tests).
fn now_ns() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        ic_cdk::api::time()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

#[ic_cdk::init]
fn init() {
    db::configure();
    db::with_conn(|c| db::ensure_meta(c)).expect("create storage tables");
    db::migrate(now_ns());
}

#[ic_cdk::post_upgrade]
fn post_upgrade() {
    db::configure();
    db::with_conn(|c| db::record_upgrade(c)).expect("record upgrade");
    db::migrate(now_ns());
}

/// Liveness check used by the deploy pipeline's smoke test.
#[ic_cdk::query]
fn health() -> Health {
    health_report()
}

/// Cost filter for update calls; see `guard::accept_message`. Not a security check.
#[ic_cdk::inspect_message]
fn inspect_message() {
    let method = ic_cdk::api::msg_method_name();
    let caller = ic_cdk::api::msg_caller();
    if guard::accept_message(
        &method,
        &caller.to_text(),
        ic_cdk::api::is_controller(&caller),
        now_ns(),
    ) {
        ic_cdk::api::accept_message();
    }
}

/// Makes `owner` the owner of this organization and creates it. Controllers only,
/// and only while the organization has no owner (first-time setup).
#[ic_cdk::update]
fn bootstrap_owner(req: BootstrapRequest) -> ApiResult<u64> {
    guard::controller("bootstrap_owner", |c, ctx| {
        access::bootstrap_owner(
            c,
            ctx,
            &req.owner.to_text(),
            &req.organization_name,
            &req.time_zone,
        )
        .map(|id| id as u64)
    })
}

/// Who you are and the access you have now.
#[ic_cdk::query]
fn whoami() -> ApiResult<Me> {
    guard::signed_in("whoami", |c, ctx| {
        Ok(Me {
            principal: Principal::from_text(&ctx.actor).unwrap_or(Principal::anonymous()),
            grants: access::active_grants(c, &ctx.actor, ctx.now_ns)?
                .into_iter()
                .map(Into::into)
                .collect(),
        })
    })
}

/// The organization, companies and locations you can see.
#[ic_cdk::query]
fn list_nodes() -> ApiResult<Vec<NodeView>> {
    guard::query("list_nodes", |c, ctx| {
        Ok(org::list_nodes(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a company or holding company.
#[ic_cdk::update]
fn create_legal_entity(input: NewLegalEntity) -> ApiResult<u64> {
    guard::update("create_legal_entity", None, |c, ctx| {
        org::create_legal_entity(
            c,
            ctx,
            &EntityInput {
                name: input.name,
                entity_type: input.entity_type.into(),
                tax_id: input.tax_id,
                fiscal_year_start_month: input.fiscal_year_start_month,
                basis: input.basis.into(),
                time_zone: input.time_zone,
            },
        )
        .map(|id| id as u64)
    })
}

/// Adds a location, head office or holding office to a company.
#[ic_cdk::update]
fn create_unit(input: NewUnit) -> ApiResult<u64> {
    let entity = id(input.legal_entity_id)?;
    guard::update("create_unit", Some(entity), |c, ctx| {
        org::create_unit(
            c,
            ctx,
            &UnitInput {
                legal_entity_id: entity,
                kind: input.kind.into(),
                name: input.name,
                time_zone: input.time_zone,
            },
        )
        .map(|id| id as u64)
    })
}

/// Changes a company's or location's name, time zone, tax id, fiscal year or basis.
#[ic_cdk::update]
fn update_node(node_id: u64, changes: NodeChanges) -> ApiResult<()> {
    let node = id(node_id)?;
    guard::update("update_node", Some(node), |c, ctx| {
        org::update_node(
            c,
            ctx,
            node,
            &NodeUpdate {
                name: changes.name,
                time_zone: changes.time_zone,
                tax_id: changes.tax_id,
                fiscal_year_start_month: changes.fiscal_year_start_month,
                basis: changes.basis.map(Into::into),
            },
        )
    })
}

/// Archives a company or location; everything is kept and can be restored.
#[ic_cdk::update]
fn archive_node(node_id: u64) -> ApiResult<()> {
    let node = id(node_id)?;
    guard::update("archive_node", Some(node), |c, ctx| {
        org::set_archived(c, ctx, node, true)
    })
}

/// Restores an archived company or location.
#[ic_cdk::update]
fn restore_node(node_id: u64) -> ApiResult<()> {
    let node = id(node_id)?;
    guard::update("restore_node", Some(node), |c, ctx| {
        org::set_archived(c, ctx, node, false)
    })
}

/// Gives a person a role at a place, operate or oversee, with optional dates.
#[ic_cdk::update]
fn grant_access(req: GrantRequest) -> ApiResult<u64> {
    let node = id(req.node_id)?;
    guard::update("grant_access", Some(node), |c, ctx| {
        access::grant(
            c,
            ctx,
            &GrantInput {
                principal: req.principal.to_text(),
                role: req.role.into(),
                node_id: node,
                mode: req.mode.into(),
                valid_from_ns: req.valid_from_ns,
                valid_to_ns: req.valid_to_ns,
            },
        )
        .map(|id| id as u64)
    })
}

/// Ends a grant now; the person's next call is denied.
#[ic_cdk::update]
fn revoke_access(grant_id: u64) -> ApiResult<()> {
    let grant = id(grant_id)?;
    guard::update("revoke_access", None, |c, ctx| {
        access::revoke(c, ctx, grant)
    })
}

/// Grants in force at a place and everything under it.
#[ic_cdk::query]
fn list_grants(node_id: u64) -> ApiResult<Vec<GrantView>> {
    let node = id(node_id)?;
    guard::query("list_grants", |c, ctx| {
        Ok(access::list_grants(c, ctx, node)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

ic_cdk::export_candid!();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_reports_name_version_and_storage() {
        init();
        let h = health_report();
        assert_eq!(h.canister, "organization");
        assert_eq!(h.version, env!("CARGO_PKG_VERSION"));
        let s = h.storage.expect("storage");
        assert_eq!(s.upgrades, 0);
        assert_eq!(s.schema, bos_core::migrate::latest());
        assert_eq!(s.audit_events, s.schema as u64);
    }

    /// Every method in the Candid file is listed in `guard::METHODS`, and every
    /// listed method exists: a new method can't ship without a declared guard.
    #[test]
    fn every_candid_method_has_a_declared_guard() {
        let did = include_str!("../organization.did");
        let service = &did[did.find("service :").expect("service")..];
        let methods: Vec<&str> = service
            .lines()
            .filter_map(|l| l.trim().split_once(" : ").map(|(n, _)| n.trim()))
            .filter(|n| !n.starts_with("//") && !n.is_empty() && *n != "service")
            .collect();
        assert!(!methods.is_empty());
        for m in &methods {
            assert!(
                guard::access_of(m).is_some(),
                "{m} has no entry in guard::METHODS"
            );
        }
        for (m, _) in guard::METHODS {
            assert!(
                methods.contains(m),
                "{m} is listed in guard::METHODS but not exported"
            );
        }
    }

    /// Every exported function body goes through the guard wrapper for its own
    /// name (a lint that lists unguarded methods, issue #39).
    #[test]
    fn every_method_uses_its_guard_wrapper() {
        let src = include_str!("lib.rs");
        let mut found = 0;
        let mut rest = src;
        while let Some(i) = rest.find("#[ic_cdk::") {
            rest = &rest[i..];
            let attr_end = rest.find(']').unwrap();
            let attr = &rest[..attr_end];
            let is_endpoint = attr.contains("::query") || attr.contains("::update");
            let fn_at = rest.find("\nfn ").map(|p| p + 1).unwrap_or(rest.len());
            rest = &rest[fn_at.min(rest.len())..];
            if !is_endpoint || rest.is_empty() {
                continue;
            }
            let name = rest[3..].split('(').next().unwrap().trim();
            let body_end = rest.find("\n}\n").unwrap_or(rest.len());
            let body = &rest[..body_end];
            found += 1;
            let wrapped = match guard::access_of(name) {
                Some(guard::Access::Public) => body.contains("health_report()"),
                Some(guard::Access::Controller) => {
                    body.contains(&format!("guard::controller(\"{name}\""))
                }
                Some(guard::Access::SignedIn) => {
                    body.contains(&format!("guard::signed_in(\"{name}\""))
                }
                Some(guard::Access::Guarded) => {
                    body.contains(&format!("guard::update(\"{name}\""))
                        || body.contains(&format!("guard::query(\"{name}\""))
                }
                None => false,
            };
            assert!(wrapped, "{name} does not go through its guard wrapper");
        }
        assert_eq!(
            found,
            guard::METHODS.len(),
            "every listed method was checked"
        );
    }

    #[test]
    fn candid_interface_matches_committed_file() {
        let committed = include_str!("../organization.did");
        let generated = __export_service();
        if std::env::var_os("UPDATE_CANDID").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/organization.did");
            std::fs::write(path, format!("{}\n", generated.trim())).expect("write .did");
            return;
        }
        assert_eq!(
            committed.trim(),
            generated.trim(),
            "organization.did is out of date: run scripts/update-candid.sh"
        );
    }
}
