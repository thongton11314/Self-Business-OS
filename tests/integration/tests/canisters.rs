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

/// Installs the Wasm from the last GitHub release, then upgrades to this build.
#[test]
fn every_canister_upgrades_from_the_last_release() {
    let Some(dir) = std::env::var_os("PREVIOUS_RELEASE_WASM_DIR").map(PathBuf::from) else {
        println!("::notice::No previous release Wasm given; upgrade-from-release test skipped.");
        return;
    };
    let pic = new_pic();
    let controller = test_controller();
    for name in BACKEND_CANISTERS {
        let old = dir.join(format!("{name}.wasm"));
        let Ok(old_wasm) = std::fs::read(&old) else {
            println!(
                "::notice::{} is not in the last release; it is new, so there is nothing to upgrade from.",
                name
            );
            continue;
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
