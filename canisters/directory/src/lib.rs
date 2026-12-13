//! Directory canister: maps users and organizations to their Organization canisters.
//!
//! Scaffold only: product features are added in later pull requests.

use candid::CandidType;
use serde::Deserialize;

/// Name reported by `health`, used by smoke tests after each deploy.
pub const CANISTER_NAME: &str = "directory";

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub canister: String,
    pub version: String,
    /// Wasm heap in use, in bytes (#40); absent outside a canister.
    pub heap_bytes: Option<u64>,
}

/// Builds the health report without touching the IC system API, so it can be unit tested.
pub fn health_report() -> Health {
    Health {
        canister: CANISTER_NAME.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        heap_bytes: heap_bytes(),
    }
}

/// Wasm heap in use, in bytes (#40): the cycles monitor compares it with the
/// canister's Wasm memory limit. None outside a canister.
pub fn heap_bytes() -> Option<u64> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(core::arch::wasm32::memory_size(0) as u64 * 65_536)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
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
        assert_eq!(h.canister, "directory");
        assert_eq!(h.version, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn candid_interface_matches_committed_file() {
        let committed = include_str!("../directory.did");
        let generated = __export_service();
        if std::env::var_os("UPDATE_CANDID").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/directory.did");
            std::fs::write(path, format!("{}\n", generated.trim())).expect("write .did");
            return;
        }
        assert_eq!(
            committed.trim(),
            generated.trim(),
            "directory.did is out of date: run scripts/update-candid.sh"
        );
    }
}
