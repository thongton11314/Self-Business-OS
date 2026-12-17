//! Runs the real-world scenario on a real install (#431, `docs/scenario.md`).
//!
//! Usage: scenario_staging <principal|setup|quarter|grant-admin>
//!
//! - `principal` prints the runner's sign-in ID, for the owner to grant Admin.
//! - `grant-admin` (#658): the runner, as a Global Admin, gives Global Admin to
//!   the sign-in ID in `GRANT_PRINCIPAL` through the normal `grant_access`. The
//!   app's rules apply: it starts 24 hours later and the owner is emailed.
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
use integration_tests::scenario::driver::{call, read, Driver};
use integration_tests::scenario::net::{NetConfig, NetDriver};
use integration_tests::scenario::{find_places, live_people, load_live, Outcome, Stage};
use organization::api::{AccessMode, ApiError, ApiResult, GrantRequest, NodeView, RoleKey};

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

/// A sign-in ID as pasted: spaces and line breaks around or inside it dropped.
fn parse_principal(raw: &str) -> Result<Principal, String> {
    let text: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if text.is_empty() {
        return Err("Give the sign-in ID to make a Global Admin.".into());
    }
    match Principal::from_text(&text) {
        Ok(p) if p != Principal::anonymous() && p != Principal::management_canister() => Ok(p),
        _ => Err(format!("`{text}` isn't a valid sign-in ID.")),
    }
}

/// The runner gives Global Admin at the organization to `who` (#658).
fn grant_admin(d: &NetDriver, who: Principal) -> Result<u64, String> {
    let nodes: ApiResult<Vec<NodeView>> = read(d, RUNNER, "list_nodes", ());
    let nodes = nodes.map_err(|e| format!("{e:?}"))?;
    let root = nodes
        .iter()
        .find(|n| n.parent_id.is_none())
        .ok_or("no organization root")?
        .id;
    let r: ApiResult<u64> = call(
        d,
        RUNNER,
        "grant_access",
        (GrantRequest {
            custom_role_id: None,
            principal: who,
            role: RoleKey::Admin,
            node_id: root,
            mode: AccessMode::Operate,
            valid_from_ns: None,
            valid_to_ns: None,
        },),
    );
    r.map_err(|e| format!("The app refused: {e:?}"))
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
        "grant-admin" => {
            let result = parse_principal(&env("GRANT_PRINCIPAL").unwrap_or_default())
                .and_then(|who| {
                    runner_ready(&d)?;
                    grant_admin(&d, who).map(|id| (who, id))
                });
            match result {
                Ok((who, id)) => summary(&format!(
                    "### Global Admin given\n\nGrant {id}: `{who}` is a Global Admin at the \
                     organization from 24 hours from now. The owner is emailed; cancel it \
                     in Settings, Access before then if it wasn't wanted."
                )),
                Err(e) => {
                    summary(&format!("### Global Admin not given\n\n{e}"));
                    std::process::exit(1);
                }
            }
            return;
        }
        "setup" | "quarter" => {}
        _ => {
            eprintln!("usage: scenario_staging <principal|setup|quarter|grant-admin>");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_pasted_sign_in_id() {
        let id = "rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-sdbxx-iqe";
        let pasted = "  rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-s\ndbxx-iqe ";
        assert_eq!(parse_principal(pasted).unwrap().to_text(), id);
    }

    #[test]
    fn refuses_empty_bad_and_anonymous_ids() {
        assert!(parse_principal("").is_err());
        assert!(parse_principal("   ").is_err());
        assert!(parse_principal("not-an-id").is_err());
        assert!(parse_principal("2vxsx-fae").is_err());
        assert!(parse_principal("aaaaa-aa").is_err());
    }
}
