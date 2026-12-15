//! Benchmark methods, built only with the `bench` feature (CI's Benchmarks job).
//! Never part of a release or staging build: `scripts/build-organization.sh`
//! builds without it, and the Candid file doesn't list these methods.
//!
//! Controllers seed the year-three dataset step by step, then measure each
//! scenario with the instruction counter (issue #38, review P7).

use crate::api::ApiResult;
use crate::guard;
use bos_core::bench::{self, Plan};

/// Fixed seed: the same dataset, and the same counts, on every run.
pub const PLAN: Plan = Plan::year_three(20_261_212);

fn instructions() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        ic_cdk::api::performance_counter(1)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

/// How many seeding steps the dataset takes.
#[ic_cdk::query]
fn bench_seed_steps() -> u32 {
    bench::steps(&PLAN).len() as u32
}

/// Runs seeding step `step`; returns the instructions it used.
#[ic_cdk::update]
fn bench_seed(step: u32) -> ApiResult<u64> {
    let start = instructions();
    let s = *bench::steps(&PLAN)
        .get(step as usize)
        .ok_or_else(|| crate::api::ApiError::Invalid("no such step".into()))?;
    guard::controller("bench_seed", |c, _| bench::seed(c, &PLAN, s))?;
    Ok(instructions() - start)
}

/// Runs one scenario and returns the instructions it used, including the
/// call's guard and the transaction it runs in, but not the dataset lookups the
/// benchmark itself needs (`bench::prepare`).
#[ic_cdk::update]
fn bench_run(name: String) -> ApiResult<u64> {
    let start = instructions();
    let mut harness = 0;
    guard::controller("bench_run", |c, _| {
        let t = instructions();
        let prepared = bench::prepare(c)?;
        harness = instructions() - t;
        bench::run(c, &PLAN, &prepared, &name)
    })?;
    let total = instructions() - start - harness;
    #[cfg(target_arch = "wasm32")]
    ic_cdk::println!("bench {name}: {total}");
    Ok(total)
}
