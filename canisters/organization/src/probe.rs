//! Outcall measurement for the #41 spike, staging only.
//!
//! A few seconds after each install or upgrade of the **staging** organization
//! canister, this makes three rounds of two keyless test calls that are refused
//! with 401 (no data, no keys): a replicated GET to Square's sandbox and a
//! non-replicated POST to Resend. The cost and round trip of each are kept in
//! memory and shown in `health` until the next upgrade. On any other canister
//! (production, PocketIC) nothing runs. Cost per deploy: about 0.1B cycles
//! (well under a cent). To be removed once the integrations report their own
//! numbers (#70).

use crate::outcall::{self, Mode, Request};
use candid::{CandidType, Deserialize};
use std::cell::RefCell;

/// The staging organization canister (docs/hosting-runbook.md).
pub const STAGING_ORGANIZATION: &str = "7kv52-7iaaa-aaaay-aafqq-cai";

const ROUNDS: usize = 3;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OutcallSample {
    pub target: String,
    pub replicated: bool,
    /// HTTP status, or 0 when the call failed (see `error`).
    pub status: u16,
    pub cycles_attached: u128,
    pub cycles_charged: u128,
    pub round_trip_ms: u64,
    pub response_bytes: u64,
    pub error: Option<String>,
}

thread_local! {
    static SAMPLES: RefCell<Vec<OutcallSample>> = const { RefCell::new(Vec::new()) };
}

/// Samples so far (empty off staging).
pub fn samples() -> Vec<OutcallSample> {
    SAMPLES.with_borrow(|s| s.clone())
}

fn targets() -> [(&'static str, Request); 2] {
    [
        (
            "square-sandbox GET /v2/locations",
            Request {
                url: "https://connect.squareupsandbox.com/v2/locations".into(),
                post_body: None,
                headers: vec![("accept".into(), "application/json".into())],
                mode: Mode::Replicated,
                max_response_bytes: 4_096,
                expected_ms: 5_000,
            },
        ),
        (
            "resend POST /emails",
            Request {
                url: "https://api.resend.com/emails".into(),
                post_body: Some(b"{}".to_vec()),
                headers: vec![("content-type".into(), "application/json".into())],
                mode: Mode::NonReplicated,
                max_response_bytes: 4_096,
                expected_ms: 5_000,
            },
        ),
    ]
}

/// Starts the measurement if this is the staging canister.
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    if ic_cdk::api::canister_self().to_text() == STAGING_ORGANIZATION {
        ic_cdk_timers::set_timer(std::time::Duration::from_secs(5), run());
    }
}

#[allow(dead_code)]
async fn run() {
    if crate::frozen() {
        return;
    }
    for _ in 0..ROUNDS {
        for (target, req) in targets() {
            let sample = match outcall::send(&req).await {
                Ok((resp, m)) => OutcallSample {
                    target: target.into(),
                    replicated: req.mode == Mode::Replicated,
                    status: resp.status,
                    cycles_attached: m.attached,
                    cycles_charged: m.charged,
                    round_trip_ms: m.ms,
                    response_bytes: resp.body.len() as u64,
                    error: None,
                },
                Err(e) => OutcallSample {
                    target: target.into(),
                    replicated: req.mode == Mode::Replicated,
                    status: 0,
                    cycles_attached: 0,
                    cycles_charged: 0,
                    round_trip_ms: 0,
                    response_bytes: 0,
                    error: Some(e),
                },
            };
            SAMPLES.with_borrow_mut(|s| s.push(sample));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_calls_carry_no_keys_and_use_both_modes() {
        let t = targets();
        assert_eq!(t[0].1.mode, Mode::Replicated);
        assert!(t[0].1.post_body.is_none());
        assert_eq!(t[1].1.mode, Mode::NonReplicated);
        for (_, req) in &t {
            assert!(req.url.starts_with("https://"));
            assert!(req
                .headers
                .iter()
                .all(|(n, _)| !n.eq_ignore_ascii_case("authorization")));
        }
        assert!(samples().is_empty(), "nothing runs off staging");
    }
}
