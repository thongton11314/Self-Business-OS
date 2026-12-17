//! Staging-only methods, built only with the `staging-tools` feature (decision
//! 0087). Never part of a release or a normal staging deploy: only the manual
//! "Staging: make owner now" workflow builds this variant, calls it, and puts
//! back the module staging ran before. The Candid file doesn't list these.

use crate::api::{ApiError, ApiResult};
use crate::guard;
use bos_core::staging_tools::{make_owner_now, open_handover_target, Then};
use candid::Principal;

/// Makes `to`, who already holds access, an owner at once; `then` is "owner"
/// (`from` stays an owner too) or "admin" (`from` becomes a Global Admin).
/// Without `to`, the person named by `from`'s one open handover. Controllers only.
#[ic_cdk::update]
fn staging_make_owner(from: Principal, to: Option<Principal>, then: String) -> ApiResult<()> {
    let then = Then::from_key(&then)
        .ok_or_else(|| ApiError::Invalid("then is \"owner\" or \"admin\"".into()))?;
    guard::controller("staging_make_owner", |c, ctx| {
        let from = from.to_text();
        let to = match to {
            Some(p) => p.to_text(),
            None => open_handover_target(c, &from)?,
        };
        make_owner_now(c, ctx, &from, &to, then)
    })
}

thread_local! {
    /// A creation is waiting on the management canister: refuse a second one.
    static CREATING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Creates the assistant gateway (#522, #677) on this canister's subnet, with
/// `controllers` and `cycles` (at most 1T) loaded from this canister's balance
/// (decision 0093). Refuses once staging has a gateway. Controllers only.
#[ic_cdk::update]
async fn staging_create_assistant(
    controllers: Vec<Principal>,
    cycles: u128,
) -> ApiResult<Principal> {
    use bos_core::staging_tools::assistant::{check, record, Ask};
    use ic_cdk_management_canister::{
        create_canister_with_extra_cycles, CanisterSettings, CreateCanisterArgs,
    };
    const METHOD: &str = "staging_create_assistant";
    if CREATING.with(|b| b.replace(true)) {
        return Err(ApiError::Invalid("a creation is already running".into()));
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            CREATING.with(|b| b.set(false));
        }
    }
    let _done = Done;

    let ctx = guard::ctx();
    let caller = ic_cdk::api::msg_caller().to_text();
    let list: Vec<String> = controllers.iter().map(Principal::to_text).collect();
    let wired = guard::assistant_gateway();
    let ask = Ask {
        caller: &caller,
        controllers: &list,
        cycles,
        fee: ic_cdk::api::cost_create_canister(),
        balance: ic_cdk::api::canister_cycle_balance(),
        wired: wired.as_deref(),
    };
    guard::controller(METHOD, |c, _| check(c, &ask))?;

    let arg = CreateCanisterArgs {
        settings: Some(CanisterSettings {
            controllers: Some(controllers),
            ..Default::default()
        }),
    };
    let id = create_canister_with_extra_cycles(&arg, cycles)
        .await
        .map_err(|e| ApiError::Invalid(format!("the network refused the creation: {e}")))?
        .canister_id;
    if let Err(e) =
        crate::db::with_conn(|c| bos_core::with_tx(c, |tx| record(tx, &ctx, &id.to_text(), &ask)))
    {
        // The canister exists either way; say so in the log and still return it.
        ic_cdk::println!("{METHOD}: created {id} but the audit write failed: {e:?}");
    }
    Ok(id)
}
