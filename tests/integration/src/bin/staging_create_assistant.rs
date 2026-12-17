//! Calls the staging-only `staging_create_assistant` method (decision 0093) as
//! the staging controller, through icp-cli. Used only by
//! `scripts/staging-create-assistant.sh`, while staging runs the
//! `staging-tools` build; the method doesn't exist in any other build.
//!
//! Usage: staging_create_assistant <cycles> <controller>...
//! Prints the new canister's id on success.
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

/// The most the owner approved loading (decision 0093); the canister checks too.
const MAX_CYCLES: u128 = 1_000_000_000_000;

fn principal(raw: &str) -> Result<Principal, String> {
    let text: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    match Principal::from_text(&text) {
        Ok(p) if p != Principal::anonymous() && p != Principal::management_canister() => Ok(p),
        _ => Err(format!("`{text}` isn't a valid principal")),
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

/// The checked arguments: cycles and controllers.
fn parse(args: &[String]) -> Result<(u128, Vec<Principal>), String> {
    let [cycles, controllers @ ..] = args else {
        return Err("usage: staging_create_assistant <cycles> <controller>...".into());
    };
    let cycles: u128 = cycles
        .replace('_', "")
        .parse()
        .map_err(|_| format!("`{cycles}` isn't a number of cycles"))?;
    if cycles == 0 || cycles > MAX_CYCLES {
        return Err("load between 1 cycle and 1T cycles".into());
    }
    if controllers.is_empty() || controllers.len() > 10 {
        return Err("give between 1 and 10 controllers".into());
    }
    let list = controllers
        .iter()
        .map(|c| principal(c))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((cycles, list))
}

fn run(args: &[String]) -> Result<Principal, String> {
    let (cycles, controllers) = parse(args)?;
    let arg = Encode!(&controllers, &cycles).map_err(|e| e.to_string())?;
    let icp = std::env::var("ICP_BIN").unwrap_or_else(|_| "icp".into());
    let id = std::env::var("ICP_IDENTITY").unwrap_or_else(|_| "ci-deployer".into());
    let out = Command::new(icp)
        .args([
            "canister",
            "call",
            "organization",
            "staging_create_assistant",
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
    let r = Decode!(&reply, ApiResult<Principal>).map_err(|e| e.to_string())?;
    r.map_err(|e| format!("the app refused: {e:?}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(id) => println!("{id}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-sdbxx-iqe";
    const NNS: &str = "lxm4i-4t3s4-ni2pq-i2rha-p656u-6duve-ucci2-ze56i-m4vgt-utdrz-vae";

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn the_error_mirror_decodes_the_canisters_error() {
        let real: organization::api::ApiResult<Principal> =
            Err(organization::api::ApiError::Invalid("no".into()));
        let bytes = Encode!(&real).unwrap();
        let mine = Decode!(&bytes, ApiResult<Principal>).unwrap();
        assert!(matches!(mine, Err(ApiError::Invalid(m)) if m == "no"));
        let ok: organization::api::ApiResult<Principal> = Ok(Principal::anonymous());
        let mine = Decode!(&Encode!(&ok).unwrap(), ApiResult<Principal>).unwrap();
        assert_eq!(mine.unwrap(), Principal::anonymous());
    }

    #[test]
    fn parses_cycles_and_controllers() {
        let (c, list) = parse(&s(&["1_000_000_000_000", ME, NNS])).unwrap();
        assert_eq!(c, MAX_CYCLES);
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].to_text(), NNS);
    }

    #[test]
    fn refuses_bad_arguments_before_any_call() {
        assert!(run(&s(&[])).is_err());
        assert!(run(&s(&["1000"])).is_err(), "no controllers");
        assert!(run(&s(&["0", ME])).is_err());
        assert!(run(&s(&["1000000000001", ME])).is_err(), "over 1T");
        assert!(run(&s(&["lots", ME])).is_err());
        assert!(run(&s(&["1000", "2vxsx-fae"])).is_err());
        assert!(run(&s(&["1000", "not-an-id"])).is_err());
        let eleven: Vec<&str> = std::iter::repeat_n(ME, 11).collect();
        let mut a = vec!["1000"];
        a.extend(eleven);
        assert!(run(&s(&a)).is_err());
    }
}
