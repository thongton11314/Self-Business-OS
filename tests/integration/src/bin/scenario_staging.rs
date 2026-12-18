//! Runs the real-world scenario on a real install (#431, `docs/scenario.md`).
//!
//! Usage: scenario_staging <principal|setup|quarter>
//!
//! - `principal` prints the runner's sign-in ID, for the owner to grant Admin.
//! - `setup` (once the grant is active): companies, places, titles, invites.
//!   Safe to run again after a stop: what is already there is reused.
//! - `quarter` (a day after setup): records, money, the quarter, today's
//!   clock-ins, then the checks. Exits non-zero if any check fails.
//!
//! Environment:
//! - `SCENARIO_SECRET` (required): every person's key is derived from it.
//! - `ICP_BIN`: icp-cli (default `icp`).
//! - `SCENARIO_NETWORK`: `ic` (default) or a local replica's URL.
//! - `SCENARIO_CANISTER`, `SCENARIO_ORIGIN`: default to staging's, from
//!   `.icp/data/mappings/staging.ids.json`.
//! - `SCENARIO_SETTLE_SECS`: wait for the sales timer (default 960).
//! - `GITHUB_STEP_SUMMARY`: where the report goes as Markdown, if set.
#![cfg(not(target_arch = "wasm32"))]

use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

use candid::Principal;
use integration_tests::scenario::check::{check, Check};
use integration_tests::scenario::data::RUNNER;
use integration_tests::scenario::driver::{read, Driver};
use integration_tests::scenario::net::{NetConfig, NetDriver};
use integration_tests::scenario::{
    find_places, history_live, history_live_until, live_people, load_live, Outcome, Stage, LAST_DAY,
};
use organization::api::{ApiError, ApiResult, NodeView};

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// A canister id from staging's id file (a flat JSON object of strings).
fn staging_id(name: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let text = std::fs::read_to_string(root.join(".icp/data/mappings/staging.ids.json"))
        .expect("staging canister ids");
    let key = format!("\"{name}\"");
    let rest = &text[text.find(&key).expect("canister in ids file") + key.len()..];
    let start = rest.find('"').expect("id") + 1;
    let end = start + rest[start..].find('"').expect("id");
    rest[start..end].to_string()
}

fn config() -> NetConfig {
    let secret = env("SCENARIO_SECRET").expect("SCENARIO_SECRET is not set");
    let canister = env("SCENARIO_CANISTER").unwrap_or_else(|| staging_id("organization"));
    let origin = env("SCENARIO_ORIGIN")
        .unwrap_or_else(|| format!("https://{}.icp0.io", staging_id("frontend")));
    let network = match env("SCENARIO_NETWORK").as_deref() {
        None | Some("ic") => vec!["-n".into(), "ic".into()],
        Some(url) => vec!["-n".into(), url.into(), "-k".into(), "fetch".into()],
    };
    NetConfig {
        icp: env("ICP_BIN").unwrap_or_else(|| "icp".into()).into(),
        canister: Principal::from_text(canister).expect("canister id"),
        network,
        origin,
        secret,
        settle: Duration::from_secs(
            env("SCENARIO_SETTLE_SECS").map_or(960, |s| s.parse().expect("seconds")),
        ),
    }
}

fn summary(text: &str) {
    println!("{text}");
    if let Some(path) = env("GITHUB_STEP_SUMMARY") {
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(path) {
            let _ = writeln!(f, "{text}");
        }
    }
}

/// The runner must be an Admin already (the owner's grant starts a day later).
fn runner_ready(d: &NetDriver) -> Result<(), String> {
    let nodes: ApiResult<Vec<NodeView>> = read(d, RUNNER, "list_nodes", ());
    match nodes {
        Ok(_) => Ok(()),
        Err(ApiError::Denied(_)) => Err(format!(
            "The runner isn't an Admin yet. In the app, give {} the Admin role at the \
             organization, then run this again 24 hours later.",
            d.principal(RUNNER)
        )),
        Err(e) => Err(format!("{e:?}")),
    }
}

fn report(o: &Outcome, checks: &[Check], calls: u32) {
    let mut t = String::from("### Scenario on staging\n\n| What | Count |\n|---|---|\n");
    for (k, v) in &o.counts {
        t.push_str(&format!("| {k} | {v} |\n"));
    }
    t.push_str(&format!("| update calls | {calls} |\n"));
    if !checks.is_empty() {
        t.push_str("\n| Check | Result | Detail |\n|---|---|---|\n");
        for c in checks {
            t.push_str(&format!(
                "| {} | {} | {} |\n",
                c.name,
                if c.passed { "passed" } else { "**failed**" },
                c.detail.replace('|', "/")
            ));
        }
    }
    summary(&t);
}

/// The first day of history on staging: the owner approved 2026 only (#676).
/// The first day of the August to November gap fill (#676).
const GAPS_FROM: &str = "2026-08-01";
const HISTORY_FROM: &str = "2026-01-01";

fn main() {
    let stage = std::env::args().nth(1).unwrap_or_default();
    let d = NetDriver::new(config());
    match stage.as_str() {
        "principal" => {
            summary(&format!(
                "### Scenario runner\n\nIn the app, give `{}` the Admin role at the \
                 organization. It starts 24 hours later; then run the setup stage.",
                d.principal(RUNNER)
            ));
            return;
        }
        "setup" | "quarter" | "history" => {}
        _ => {
            eprintln!("usage: scenario_staging <principal|setup|quarter|history>");
            std::process::exit(2);
        }
    }
    if let Err(e) = runner_ready(&d) {
        summary(&format!("### Scenario on staging\n\n{e}"));
        std::process::exit(1);
    }
    let already = catch_unwind(AssertUnwindSafe(|| {
        let mut o = Outcome::default();
        find_places(&d, &mut o);
    }))
    .is_ok();
    let run = catch_unwind(AssertUnwindSafe(|| match stage.as_str() {
        // Setup picks up where a stopped run left off: what is already there
        // by name is reused, and people who already have access are skipped.
        "setup" => (load_live(&d, Stage::Setup), Vec::new()),
        // 2026's sales files and regulars before the quarter (#676), for the
        // shop companies already in; days with sales are skipped.
        "history" => {
            assert!(already, "run the setup and quarter stages first");
            let mut o = history_live(&d, HISTORY_FROM);
            // August, and any day September to November without sales (the
            // bar company's October and November), #676.
            let gaps = history_live_until(&d, GAPS_FROM, LAST_DAY);
            for (k, v) in gaps.counts {
                let k = match k {
                    "history sales" => "gap sales (August to November)",
                    "history customer visits" => "gap customer visits (August to November)",
                    other => other,
                };
                *o.counts.entry(k).or_default() += v;
            }
            (o, Vec::new())
        }
        _ => {
            assert!(already, "run the setup stage first, and wait 24 hours");
            let o = load_live(&d, Stage::Quarter);
            let checks = check(&d, &o, None, &live_people());
            (o, checks)
        }
    }));
    let calls: u32 = d.calls.borrow().values().sum();
    match run {
        Ok((o, checks)) => {
            report(&o, &checks, calls);
            if checks.iter().any(|c| !c.passed) {
                std::process::exit(1);
            }
        }
        Err(e) => {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            summary(&format!(
                "### Scenario on staging: the {stage} stage stopped\n\nAfter {calls} update calls: {msg}"
            ));
            std::process::exit(1);
        }
    }
}
