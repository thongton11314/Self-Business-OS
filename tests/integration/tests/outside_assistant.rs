//! Outside assistants through the assistant gateway (#522, decision 0085): the
//! gateway and the organization canister, each told the other's id the way
//! icp-cli does it, called one through the other. This is the test that fails
//! when the two drift apart.
#![cfg(not(target_arch = "wasm32"))]

use candid::{encode_args, encode_one, CandidType, Principal};
use integration_tests::*;
use integration_tests::{call_query as query, call_update as update};
use organization::api::*;
use organization::assistant_api::{GatewayCall, GatewayReply, OutsideAssistantStatus};
use pocket_ic::{CanisterSettings, EnvironmentVariable, PocketIc};
use serde::Deserialize;

// The gateway's own types, copied: linking its crate here would clash with the
// organization canister's exported symbols. `assistant.did` is the source.
#[derive(CandidType, Deserialize, Clone, Debug)]
struct CallTool {
    tool: String,
    input: String,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
struct ToolLink {
    label: String,
    path: String,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
struct ToolReply {
    content: String,
    is_error: bool,
    link: Option<ToolLink>,
}

/// The gateway's `INTERFACE_VERSION`, read from its source.
fn gateway_version() -> u32 {
    let src = include_str!("../../../canisters/assistant/src/lib.rs");
    src.lines()
        .find_map(|l| l.strip_prefix("pub const INTERFACE_VERSION: u32 = "))
        .and_then(|v| v.trim_end_matches(';').parse().ok())
        .expect("INTERFACE_VERSION in canisters/assistant/src/lib.rs")
}

struct Setup {
    pic: PocketIc,
    org: Principal,
    gateway: Principal,
    owner: Principal,
}

fn setup() -> Setup {
    let pic = new_pic();
    let controller = test_controller();
    let org = pic.create_canister_with_settings(Some(controller), None);
    let gateway = pic.create_canister_with_settings(Some(controller), None);
    let env = vec![
        frontend_env(),
        EnvironmentVariable {
            name: "PUBLIC_CANISTER_ID:organization".into(),
            value: org.to_text(),
        },
        EnvironmentVariable {
            name: "PUBLIC_CANISTER_ID:assistant".into(),
            value: gateway.to_text(),
        },
    ];
    for (id, name) in [(org, "organization"), (gateway, "assistant")] {
        pic.update_canister_settings(
            id,
            Some(controller),
            CanisterSettings {
                environment_variables: Some(env.clone()),
                ..CanisterSettings::default()
            },
        )
        .unwrap();
        pic.add_cycles(id, 100_000_000_000_000);
        pic.install_canister(
            id,
            built_wasm(name),
            encode_args(()).unwrap(),
            Some(controller),
        );
        relax_call_limits(&pic, controller, id);
    }
    let owner = user("owner");
    update::<ApiResult<u64>>(
        &pic,
        org,
        controller,
        "bootstrap_owner",
        (BootstrapRequest {
            owner,
            organization_name: "Sample Org".into(),
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    update::<ApiResult<u64>>(
        &pic,
        org,
        owner,
        "create_legal_entity",
        (NewLegalEntity {
            name: "Lotus Petal LLC".into(),
            entity_type: EntityTypeKey::Company,
            tax_id: None,
            fiscal_year_start_month: 1,
            basis: BasisKey::Accrual,
            time_zone: "America/Chicago".into(),
        },),
    )
    .unwrap();
    Setup {
        pic,
        org,
        gateway,
        owner,
    }
}

fn call_tool(s: &Setup, who: Principal, tool: &str, input: &str) -> Result<ToolReply, String> {
    update(
        &s.pic,
        s.gateway,
        who,
        "call_tool",
        (CallTool {
            tool: tool.into(),
            input: input.into(),
        },),
    )
}

#[test]
fn both_sides_carry_the_same_interface_version() {
    assert_eq!(
        gateway_version(),
        bos_core::outside_assistant::INTERFACE_VERSION
    );
}

#[test]
fn the_owner_reads_through_the_gateway_once_turned_on() {
    let s = setup();
    let doc: String = query(&s.pic, s.gateway, s.owner, "get_api_doc", ());
    assert!(doc.contains("### list_places"), "{doc}");
    assert!(!doc.contains("### draft_journal"));

    let off = call_tool(&s, s.owner, "list_places", "{}").unwrap_err();
    assert!(off.contains("turned off"), "{off}");

    let st: ApiResult<OutsideAssistantStatus> =
        query(&s.pic, s.org, s.owner, "outside_assistant", ());
    let st = st.unwrap();
    assert!(!st.enabled && st.can_change);
    assert_eq!(st.gateway, Some(s.gateway));

    update::<ApiResult<()>>(&s.pic, s.org, s.owner, "set_outside_assistant", (true,)).unwrap();
    let r = call_tool(&s, s.owner, "list_places", "{}").unwrap();
    assert!(!r.is_error, "{}", r.content);
    assert!(r.content.contains("Lotus Petal LLC"), "{}", r.content);

    let r = call_tool(&s, s.owner, "home_summary", "{}").unwrap();
    assert!(!r.is_error, "{}", r.content);
}

#[test]
fn strangers_anonymous_callers_and_changes_are_refused() {
    let s = setup();
    update::<ApiResult<()>>(&s.pic, s.org, s.owner, "set_outside_assistant", (true,)).unwrap();

    let m = call_tool(&s, user("stranger"), "list_places", "{}").unwrap_err();
    assert!(m.contains("access"), "{m}");

    // Dropped by the gateway's cost filter, and refused inside if it got through.
    let anon = s.pic.update_call(
        s.gateway,
        Principal::anonymous(),
        "call_tool",
        encode_one(CallTool {
            tool: "list_places".into(),
            input: "{}".into(),
        })
        .unwrap(),
    );
    assert!(anon.is_err());

    // Nothing that changes the books is a tool.
    for tool in [
        "approve_journal",
        "grant_access",
        "draft_journal",
        "set_outside_assistant",
    ] {
        let m = call_tool(&s, s.owner, tool, "{}").unwrap_err();
        assert!(m.contains("no tool"), "{tool}: {m}");
    }

    // Only the gateway may forward a person; the owner can't call it directly
    // to act as someone else.
    // (The cost filter drops it before it runs; refused inside if it got through.)
    let direct = s.pic.update_call(
        s.org,
        s.owner,
        "gateway_call",
        encode_one(GatewayCall {
            person: user("stranger"),
            version: gateway_version(),
            tool: "list_places".into(),
            input: "{}".into(),
        })
        .unwrap(),
    );
    let refused = match &direct {
        Err(_) => true,
        Ok(bytes) => matches!(
            candid::decode_one::<ApiResult<GatewayReply>>(bytes),
            Ok(Err(ApiError::Denied(_)))
        ),
    };
    assert!(refused, "{direct:?}");
}

#[test]
fn only_the_owner_turns_it_on() {
    let s = setup();
    // A stranger is dropped by the cost filter; refused inside if it got through.
    let r = s.pic.update_call(
        s.org,
        user("stranger"),
        "set_outside_assistant",
        encode_one(true).unwrap(),
    );
    let refused = match &r {
        Err(_) => true,
        Ok(bytes) => matches!(
            candid::decode_one::<ApiResult<()>>(bytes),
            Ok(Err(ApiError::Denied(_)))
        ),
    };
    assert!(refused, "{r:?}");
    let st: ApiResult<OutsideAssistantStatus> =
        query(&s.pic, s.org, s.owner, "outside_assistant", ());
    assert!(!st.unwrap().enabled);
}
