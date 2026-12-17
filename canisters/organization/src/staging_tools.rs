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
