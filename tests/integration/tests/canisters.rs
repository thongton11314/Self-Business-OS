//! Install, upgrade and Candid compatibility tests for every backend canister.
#![cfg(not(target_arch = "wasm32"))]

use std::path::PathBuf;

use candid_parser::utils::{service_compatibility_report, CandidSource};
use integration_tests::*;

#[test]
fn every_canister_installs_and_answers_health() {
    let pic = new_pic();
    let controller = test_controller();
    for name in BACKEND_CANISTERS {
        let id = install(&pic, controller, built_wasm(name));
        let h = health(&pic, id);
        assert_eq!(h.canister, name);
        assert_eq!(h.version, env!("CARGO_PKG_VERSION"));
        // The cycles monitor reads the heap anonymously (#40).
        let heap = h.heap_bytes.expect("health reports the heap");
        assert!(heap > 0 && heap.is_multiple_of(65_536), "{name}: {heap}");
    }
}

/// Reinstalling the same code as an upgrade must keep the canister working.
/// Feature PRs extend this with seeded data and checks that it survives,
/// and that timers are re-armed in `post_upgrade`.
#[test]
fn every_canister_upgrades_to_itself() {
    let pic = new_pic();
    let controller = test_controller();
    for name in BACKEND_CANISTERS {
        let id = install(&pic, controller, built_wasm(name));
        upgrade(&pic, controller, id, built_wasm(name));
        assert_eq!(health(&pic, id).canister, name);
    }
}

#[derive(candid::CandidType, serde::Deserialize, Debug)]
struct Storage {
    sqlite: String,
    upgrades: u64,
    schema: u32,
    audit_events: u64,
}

#[derive(candid::CandidType, serde::Deserialize, Debug)]
struct OrganizationHealth {
    storage: Option<Storage>,
}

fn organization_storage(pic: &pocket_ic::PocketIc, id: candid::Principal) -> Storage {
    let h: OrganizationHealth = candid::decode_one(&health_raw(pic, id)).expect("decode health");
    h.storage.expect("organization reports its SQLite storage")
}

/// The organization canister keeps its SQLite database in stable memory, so the
/// database (here, its upgrade counter) must survive every upgrade.
#[test]
fn organization_database_survives_upgrades() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, built_wasm("organization"));
    let before = organization_storage(&pic, id);
    assert!(
        before.sqlite.starts_with('3'),
        "SQLite linked: {}",
        before.sqlite
    );
    assert_eq!(before.upgrades, 0);
    assert!(before.schema >= 1, "migrations ran at install");
    // Seeded data: the audit events written by the install migrations.
    assert_eq!(before.audit_events, before.schema as u64);
    upgrade(&pic, controller, id, built_wasm("organization"));
    upgrade(&pic, controller, id, built_wasm("organization"));
    let after = organization_storage(&pic, id);
    assert_eq!(after.upgrades, 2);
    assert_eq!(after.schema, before.schema, "no migration ran twice");
    assert_eq!(
        after.audit_events, before.audit_events,
        "audit trail survived"
    );
}

/// Installs the Wasm from the last GitHub release, then upgrades to this build.
#[test]
fn every_canister_upgrades_from_the_last_release() {
    let Some(dir) = std::env::var_os("PREVIOUS_RELEASE_WASM_DIR").map(PathBuf::from) else {
        println!("::notice::No previous release Wasm given; upgrade-from-release test skipped.");
        return;
    };
    let pic = new_pic();
    let controller = test_controller();
    // A canister counts as new only if the release tag had no .did for it.
    let release_dids = std::env::var_os("PREVIOUS_RELEASE_CANDID_DIR").map(PathBuf::from);
    for name in BACKEND_CANISTERS {
        let old = dir.join(format!("{name}.wasm"));
        let old_wasm = match std::fs::read(&old) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let existed = release_dids
                    .as_ref()
                    .is_none_or(|d| d.join(format!("{name}.did")).exists());
                assert!(
                    !existed,
                    "{name} existed in the last release but its Wasm is missing from the release assets"
                );
                println!(
                    "::notice::{name} is new since the last release; nothing to upgrade from."
                );
                continue;
            }
            Err(e) => panic!("cannot read {}: {e}", old.display()),
        };
        let id = install(&pic, controller, old_wasm);
        upgrade(&pic, controller, id, built_wasm(name));
        assert_eq!(health(&pic, id).canister, name);
    }
}

/// Each committed `.did` must stay backward compatible with every baseline
/// (for example `main` and the last release), so existing clients keep working.
#[test]
fn candid_interfaces_stay_backward_compatible() {
    let Some(root) = std::env::var_os("CANDID_BASELINE_DIR").map(PathBuf::from) else {
        println!("::notice::No Candid baseline given; compatibility check skipped.");
        return;
    };
    let mut baselines: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("read {}: {e}", root.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    baselines.sort();
    let mut failures = Vec::new();
    for base in &baselines {
        let label = base.file_name().unwrap().to_string_lossy().into_owned();
        for name in BACKEND_CANISTERS {
            let old = base.join(format!("{name}.did"));
            if !old.exists() {
                continue;
            }
            let new = committed_did(name);
            let report =
                service_compatibility_report(CandidSource::File(&new), CandidSource::File(&old))
                    .unwrap_or_else(|e| panic!("cannot compare {name}.did with {label}: {e}"));
            for problem in report {
                failures.push(format!(
                    "{name}.did is not compatible with {label}: {problem}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "Breaking Candid changes (existing clients would fail):\n{}",
        failures.join("\n")
    );
}
