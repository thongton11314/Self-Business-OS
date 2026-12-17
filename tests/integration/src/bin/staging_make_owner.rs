//! Calls the staging-only `staging_make_owner` method (decision 0087) as the
//! staging controller, through icp-cli. Used only by
//! `scripts/staging-make-owner.sh`, while staging runs the `staging-tools`
//! build; the method doesn't exist in any other build.
//!
//! Usage: staging_make_owner <from> <to|handover> <owner|admin>
//! (`handover`: the person named by `from`'s one open ownership handover)
//! Environment: `ICP_BIN` (default `icp`), `ICP_IDENTITY` (default `ci-deployer`).
#![cfg(not(target_arch = "wasm32"))]

use std::process::Command;

use candid::{CandidType, Decode, Deserialize, Encode, Principal};

/// The organization canister's `ApiError`, mirrored here: Candid decodes by
/// shape, and a release build that compiles the organization crate twice
/// (the Benchmarks job) can't match its type to this binary's.
#[derive(CandidType, Deserialize, Debug)]
#[allow(dead_code)] // the fields are read only through Debug
enum ApiError {
    Denied(String),
    NotFound(String),
    Invalid(String),
    Internal,
}
type ApiResult<T> = Result<T, ApiError>;

/// A sign-in ID as pasted: whitespace dropped, anonymous refused.
fn principal(raw: &str) -> Result<Principal, String> {
    let text: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    match Principal::from_text(&text) {
        Ok(p) if p != Principal::anonymous() && p != Principal::management_canister() => Ok(p),
        _ => Err(format!("`{text}` isn't a valid sign-in ID")),
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim().trim_start_matches("0x");
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd hex reply: {s}"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

fn run(args: &[String]) -> Result<(), String> {
    let [from, to, then] = args else {
        return Err("usage: staging_make_owner <from> <to|handover> <owner|admin>".into());
    };
    if then != "owner" && then != "admin" {
        return Err("the last argument is owner or admin".into());
    }
    let from = principal(from)?;
    let to = if to.trim() == "handover" {
        None
    } else {
        Some(principal(to)?)
    };
    let arg = Encode!(&from, &to, then).map_err(|e| e.to_string())?;
    let icp = std::env::var("ICP_BIN").unwrap_or_else(|_| "icp".into());
    let id = std::env::var("ICP_IDENTITY").unwrap_or_else(|_| "ci-deployer".into());
    let out = Command::new(icp)
        .args([
            "canister",
            "call",
            "organization",
            "staging_make_owner",
            &hex(&arg),
        ])
        .args([
            "--args-format",
            "hex",
            "-o",
            "hex",
            "-e",
            "staging",
            "--identity",
            &id,
        ])
        .output()
        .map_err(|e| format!("icp-cli: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "the call failed: {}{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        ));
    }
    let reply = unhex(&String::from_utf8_lossy(&out.stdout))?;
    let r = Decode!(&reply, ApiResult<()>).map_err(|e| e.to_string())?;
    r.map_err(|e| format!("the app refused: {e:?}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => println!("Done: the new owner is in."),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pasted_ids_and_refuses_bad_ones() {
        let id = "rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-sdbxx-iqe";
        let pasted = " rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-s\ndbxx-iqe ";
        assert_eq!(principal(pasted).unwrap().to_text(), id);
        assert!(principal("").is_err());
        assert!(principal("2vxsx-fae").is_err());
        assert!(principal("aaaaa-aa").is_err());
        assert!(principal("not-an-id").is_err());
    }

    #[test]
    fn refuses_bad_arguments_before_any_call() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(run(&s(&["a", "b"])).is_err());
        let id = "rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-sdbxx-iqe";
        assert!(run(&s(&[id, id, "leave"])).is_err());
        assert!(run(&s(&[id, "2vxsx-fae", "admin"])).is_err());
    }
}
