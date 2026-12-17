//! Assistant gateway (#522, decision 0085): the one canister this install lists
//! in `/.well-known/ic-architecture`, so DFINITY's ICP connector lets the
//! owner's own Claude or ChatGPT reach Business OS here and nowhere else.
//!
//! It keeps no copy of the app and stores nothing. `call_tool` forwards a tool
//! name and its JSON input to the organization canister's `gateway_call` with
//! the caller's principal, and the organization canister runs the same tool Ask
//! uses with that person's access (it accepts `gateway_call` only from this
//! canister). `get_api_doc` returns the guide the organization canister builds
//! from Ask's tool definitions, so new Ask tools reach assistants on the next
//! deploy with nothing to copy here.
//!
//! Staying in step with the organization canister:
//! - `org_side.did` is what this gateway calls; a test fails when
//!   `organization.did` no longer offers it.
//! - [`INTERFACE_VERSION`] travels with every call; the organization canister
//!   refuses another version with a plain message.
//! - Both are in the same deploy, and a PocketIC test calls one through the other.

use candid::{CandidType, Principal};
use serde::Deserialize;

/// Name reported by `health`, used by smoke tests after each deploy.
pub const CANISTER_NAME: &str = "assistant";

/// Must equal `bos_core::outside_assistant::INTERFACE_VERSION` (an integration
/// test checks). Raise both when `gateway_call` changes.
pub const INTERFACE_VERSION: u32 = 1;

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

/// Wasm heap in use, in bytes (#40). None outside a canister.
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

// ------------------------------------------------ the assistant's interface

/// One tool call: a tool from `get_api_doc` and its input, a JSON object as text.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CallTool {
    pub tool: String,
    pub input: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ToolLink {
    pub label: String,
    /// A path in the app; prefix the app's address.
    pub path: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ToolReply {
    /// JSON as text, with personal details replaced by placeholders.
    pub content: String,
    pub is_error: bool,
    /// The screen that shows the same numbers.
    pub link: Option<ToolLink>,
}

// ------------------------------------- types shared with the organization canister

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum OrgError {
    Internal,
    Invalid(String),
    NotFound(String),
    Denied(String),
}

impl OrgError {
    /// A plain sentence for the assistant.
    pub fn message(self) -> String {
        match self {
            OrgError::Internal => "something went wrong inside Business OS; try again".into(),
            OrgError::Invalid(m) | OrgError::NotFound(m) | OrgError::Denied(m) => m,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AskLink {
    pub label: String,
    pub path: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GatewayCall {
    pub person: Principal,
    pub version: u32,
    pub tool: String,
    pub input: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GatewayReply {
    pub content: String,
    pub is_error: bool,
    pub link: Option<AskLink>,
}

impl From<GatewayReply> for ToolReply {
    fn from(r: GatewayReply) -> Self {
        ToolReply {
            content: r.content,
            is_error: r.is_error,
            link: r.link.map(|l| ToolLink {
                label: l.label,
                path: l.path,
            }),
        }
    }
}

/// Checks a call before it is forwarded: a signed-in person, a tool name and
/// input of sensible size. The organization canister checks everything else.
pub fn check(caller: Principal, call: &CallTool) -> Result<(), String> {
    if caller == Principal::anonymous() {
        return Err("sign in with Internet Identity first".into());
    }
    let name_ok = !call.tool.is_empty()
        && call.tool.len() <= 64
        && call
            .tool
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !name_ok {
        return Err("tool must be a tool name from get_api_doc".into());
    }
    if call.input.len() > 10_000 {
        return Err("input must be at most 10,000 bytes".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- endpoints

/// Liveness check used by the deploy pipeline's smoke test.
#[ic_cdk::query]
fn health() -> Health {
    health_report()
}

#[cfg(target_arch = "wasm32")]
fn organization() -> Result<Principal, String> {
    let name = "PUBLIC_CANISTER_ID:organization";
    if !ic_cdk::api::env_var_name_exists(name) {
        return Err("this gateway isn't linked to Business OS yet".into());
    }
    Principal::from_text(ic_cdk::api::env_var_value(name))
        .map_err(|_| "this gateway isn't linked to Business OS yet".to_string())
}

/// How to use this canister: the calling conventions and every tool with its
/// input schema, in markdown. Read it first.
#[ic_cdk::query(composite = true)]
async fn get_api_doc() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let org = match organization() {
            Ok(o) => o,
            Err(m) => return m,
        };
        match ic_cdk::call::Call::bounded_wait(org, "gateway_doc").await {
            Ok(reply) => reply.candid::<String>().unwrap_or_else(|_| {
                "Business OS sent a guide this gateway can't read; the next deploy updates both"
                    .into()
            }),
            Err(_) => "Business OS couldn't be reached; try again in a minute".into(),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        String::new()
    }
}

/// Runs one read tool as you, with your access in Business OS. Nothing it does
/// approves, pays, posts, saves or changes access.
#[ic_cdk::update]
async fn call_tool(call: CallTool) -> Result<ToolReply, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let caller = ic_cdk::api::msg_caller();
        check(caller, &call)?;
        let forward = GatewayCall {
            person: caller,
            version: INTERFACE_VERSION,
            tool: call.tool,
            input: call.input,
        };
        let reply = ic_cdk::call::Call::bounded_wait(organization()?, "gateway_call")
            .with_arg(&forward)
            .await
            .map_err(|_| "Business OS couldn't be reached; try again in a minute".to_string())?;
        let r: Result<GatewayReply, OrgError> = reply.candid().map_err(|_| {
            "Business OS sent a reply this gateway can't read; the next deploy updates both"
                .to_string()
        })?;
        r.map(Into::into).map_err(OrgError::message)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        check(Principal::anonymous(), &call)?;
        Err("not in a canister".into())
    }
}

/// Drops ingress calls from anonymous callers before they cost anything. A cost
/// filter only: `call_tool` checks again.
#[ic_cdk::inspect_message]
fn inspect_message() {
    #[cfg(target_arch = "wasm32")]
    if ic_cdk::api::msg_caller() != Principal::anonymous() {
        ic_cdk::api::accept_message();
    }
}

ic_cdk::export_candid!();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_names_this_canister() {
        assert_eq!(health_report().canister, "assistant");
    }

    #[test]
    fn calls_are_checked_before_forwarding() {
        let me = Principal::from_slice(&[7; 29]);
        let ok = CallTool {
            tool: "list_places".into(),
            input: "{}".into(),
        };
        assert!(check(me, &ok).is_ok());
        assert!(check(Principal::anonymous(), &ok).is_err());
        for bad in ["", "Approve", "a b", "x;y", &"a".repeat(65)] {
            let c = CallTool {
                tool: bad.into(),
                input: "{}".into(),
            };
            assert!(check(me, &c).is_err(), "{bad}");
        }
        let big = CallTool {
            tool: "list_places".into(),
            input: "x".repeat(10_001),
        };
        assert!(check(me, &big).is_err());
    }

    #[test]
    fn org_errors_become_plain_sentences() {
        assert_eq!(OrgError::Denied("no".into()).message(), "no");
        assert!(OrgError::Internal.message().contains("try again"));
    }

    /// The only methods an assistant can reach. A new one here is a change to
    /// what outside assistants can do and needs the owner's decision (0085).
    #[test]
    fn only_reads_are_offered() {
        let did = include_str!("../assistant.did");
        let service = did.split("service : {").nth(1).expect("service");
        let mut methods: Vec<&str> = service
            .lines()
            .filter_map(|l| l.trim().split_once(" : ").map(|(n, _)| n))
            .collect();
        methods.sort();
        assert_eq!(methods, ["call_tool", "get_api_doc", "health"]);
    }

    /// The organization canister still offers `gateway_call` and `gateway_doc`
    /// with the types in `org_side.did`. Fails when either side drifts.
    #[test]
    fn organization_still_offers_what_the_gateway_calls() {
        use candid_parser::utils::{service_compatible, CandidSource};
        let org = include_str!("../../organization/organization.did");
        let expected = include_str!("../org_side.did");
        service_compatible(CandidSource::Text(org), CandidSource::Text(expected)).unwrap_or_else(
            |e| {
                panic!(
                    "organization.did no longer offers what the gateway calls (org_side.did): {e}"
                )
            },
        );
    }

    #[test]
    fn candid_interface_matches_committed_file() {
        let committed = include_str!("../assistant.did");
        let generated = __export_service();
        if std::env::var_os("UPDATE_CANDID").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assistant.did");
            std::fs::write(path, format!("{}\n", generated.trim())).expect("write .did");
            return;
        }
        assert_eq!(
            committed.trim(),
            generated.trim(),
            "assistant.did is out of date: run scripts/update-candid.sh"
        );
    }
}
