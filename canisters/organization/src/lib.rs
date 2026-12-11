//! Organization canister: one per organization, holding its books in SQLite on stable memory.
//!
//! Scaffold only: product features are added in later pull requests.

use candid::CandidType;
use serde::Deserialize;

/// Name reported by `health`, used by smoke tests after each deploy.
pub const CANISTER_NAME: &str = "organization";

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub canister: String,
    pub version: String,
}

/// Builds the health report without touching the IC system API, so it can be unit tested.
pub fn health_report() -> Health {
    Health {
        canister: CANISTER_NAME.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
    }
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
    fn health_reports_name_and_version() {
        let h = health_report();
        assert_eq!(h.canister, "organization");
        assert_eq!(h.version, env!("CARGO_PKG_VERSION"));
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
