//! Organization canister: one per organization, holding its books in SQLite on stable memory.
//!
//! Product features are added in later pull requests (see docs/release-1-plan.md).

use candid::CandidType;
use serde::Deserialize;

pub mod db;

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
