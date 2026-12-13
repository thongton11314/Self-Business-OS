//! Instruction benchmarks on the year-three dataset (issue #38, review P7).
//!
//! Ignored in the normal test run; CI's Benchmarks job runs it with the
//! `bench` build of the organization canister:
//!
//! ```sh
//! CARGO_TARGET_DIR=target/bench ORGANIZATION_FEATURES=bench scripts/build-organization.sh
//! cargo test -p integration-tests --test benchmarks --release -- --ignored --nocapture
//! ```
//!
//! Fails when a scenario goes over its budget, or when the canary (a report that
//! totals journal lines) stays under it, which would mean the dataset is too
//! small to catch slow reports. Results are compared with the committed
//! baseline in `benchmarks/organization.md`; `UPDATE_BENCHMARKS=1` rewrites it.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;
use std::time::Instant;

use bos_core::bench::{Budget, SCENARIOS};
use candid::{decode_one, encode_args, Principal};
use integration_tests::*;
use organization::api::ApiResult;
use pocket_ic::PocketIc;

fn bench_wasm() -> Vec<u8> {
    let path = std::env::var("ORGANIZATION_BENCH_WASM").map_or_else(
        |_| repo_root().join("target/bench/wasm32-wasip1/release/organization_ic.wasm"),
        Into::into,
    );
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "read {}: {e}. Build it with: CARGO_TARGET_DIR=target/bench \
             ORGANIZATION_FEATURES=bench scripts/build-organization.sh",
            path.display()
        )
    })
}

fn call(pic: &PocketIc, id: Principal, who: Principal, method: &str, arg: Vec<u8>) -> u64 {
    let bytes = pic
        .update_call(id, who, method, arg)
        .unwrap_or_else(|e| panic!("{method} rejected: {e:?}"));
    decode_one::<ApiResult<u64>>(&bytes)
        .unwrap()
        .unwrap_or_else(|e| panic!("{method}: {e:?}"))
}

fn baseline_path() -> std::path::PathBuf {
    repo_root().join("benchmarks/organization.md")
}

fn read_baseline() -> BTreeMap<String, u64> {
    let text = std::fs::read_to_string(baseline_path()).unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            let n = cells.get(2)?.replace(',', "").parse().ok()?;
            Some((cells.get(1)?.trim_matches('`').to_string(), n))
        })
        .collect()
}

fn with_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn budget_name(b: Budget) -> &'static str {
    match b {
        Budget::Query => "query, under 1B",
        Budget::Write => "write, under 4B",
        Budget::Timer => "timer step, under 20B",
        Budget::Canary => "canary, must exceed 1B",
    }
}

#[test]
#[ignore = "benchmarks: run by CI's Benchmarks job with the bench build"]
fn benchmarks_stay_within_budget() {
    let pic = new_pic();
    let controller = test_controller();
    let id = install(&pic, controller, bench_wasm());

    let started = Instant::now();
    let steps: u32 = decode_one(
        &pic.query_call(id, controller, "bench_seed_steps", encode_args(()).unwrap())
            .unwrap(),
    )
    .unwrap();
    let mut max_step = 0;
    for step in 0..steps {
        let used = call(
            &pic,
            id,
            controller,
            "bench_seed",
            encode_args((step,)).unwrap(),
        );
        max_step = max_step.max(used);
    }
    println!(
        "seeded {steps} steps in {:.0?}; largest step {} instructions",
        started.elapsed(),
        with_commas(max_step)
    );

    let baseline = read_baseline();
    let mut failures = Vec::new();
    let mut table = String::from(
        "| Scenario | Instructions | Budget | Baseline | Change |\n|---|---:|---|---:|---:|\n",
    );
    let mut results = Vec::new();
    for (name, budget) in SCENARIOS {
        let used = call(
            &pic,
            id,
            controller,
            "bench_run",
            encode_args((name.to_string(),)).unwrap(),
        );
        let limit = budget.instructions();
        match budget {
            Budget::Canary if used <= limit => failures.push(format!(
                "{name}: {used} is under {limit}; the dataset is too small to catch a report that scans journal lines"
            )),
            Budget::Query | Budget::Write | Budget::Timer if used > limit => {
                failures.push(format!("{name}: {used} is over its budget of {limit}"))
            }
            _ => {}
        }
        let (base, change) = match baseline.get(*name) {
            Some(&b) if b > 0 => (
                with_commas(b),
                format!("{:+.1}%", (used as f64 - b as f64) * 100.0 / b as f64),
            ),
            _ => ("new".into(), String::new()),
        };
        table.push_str(&format!(
            "| `{name}` | {} | {} | {base} | {change} |\n",
            with_commas(used),
            budget_name(*budget)
        ));
        results.push((name, used, *budget));
    }
    println!("{table}");
    if let Ok(summary) = std::env::var("GITHUB_STEP_SUMMARY") {
        let text = format!("## Organization canister benchmarks\n\n{table}\n");
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(summary)
            .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()));
    }
    if std::env::var("UPDATE_BENCHMARKS").is_ok_and(|v| v == "1") {
        let mut out = String::from(
            "# Organization canister benchmarks\n\n\
             Instructions per scenario on the year-three dataset (seed 20261212), from\n\
             `tests/integration/tests/benchmarks.rs`. CI compares each run with this file;\n\
             refresh it with `UPDATE_BENCHMARKS=1` when a change moves the numbers on purpose.\n\n\
             | Scenario | Instructions | Budget |\n|---|---:|---|\n",
        );
        for (name, used, budget) in &results {
            out.push_str(&format!(
                "| `{name}` | {} | {} |\n",
                with_commas(*used),
                budget_name(*budget)
            ));
        }
        std::fs::write(baseline_path(), out).unwrap();
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
