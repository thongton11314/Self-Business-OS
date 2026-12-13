//! HTTPS outcalls to outside services (#41; numbers in docs/design/outcalls-spike.md).
//!
//! Two modes, chosen per integration:
//! - **Non-replicated**: one node makes the request. For POSTs (an email must be sent
//!   once, so Resend gets an idempotency key too) and for Anthropic, whose answers
//!   differ on every call. Only one node's usage is charged, but the base and
//!   delivery fees still scale with the subnet. One node could see or change the
//!   response, so these answers are not trusted for money.
//! - **Replicated**: every node makes the request and the subnet agrees on one
//!   answer. For bank and Square reads, which become ledger entries. Each node's
//!   response passes through [`outcall_transform`], which drops the headers (dates
//!   and request ids differ per node) and keeps the status and body.
//!
//! Every call is priced with pricing version 2 (pay for what the call uses; the
//! unused part of the reservation is refunded) and caps the response size.

use candid::Principal;
use ic_cdk_management_canister::{
    HttpHeader, HttpMethod, HttpRequest, HttpRequestResult, TransformArgs, TransformContext,
    TransformFunc,
};

/// Largest response any integration accepts. Pages are asked for in sizes well
/// under this; a bigger answer is refused by the system before it costs more.
pub const MAX_RESPONSE_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Replicated,
    /// Replicated, and the JSON body also loses the fields that differ per node
    /// (Plaid's request id and live balances, see `bos_core::plaid::normalize`).
    ReplicatedJson,
    NonReplicated,
}

#[derive(Clone, Debug)]
pub struct Request {
    pub url: String,
    pub post_body: Option<Vec<u8>>,
    pub headers: Vec<(String, String)>,
    pub mode: Mode,
    pub max_response_bytes: u64,
    /// Round trip the reservation is sized for; the call may take longer (the
    /// reservation then runs out and the call fails), so set it generously.
    pub expected_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// What a call cost, measured around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measured {
    /// Cycles attached (the reservation).
    pub attached: u128,
    /// Cycles the balance went down by: the charge after the refund. Other charges
    /// during the call (storage, other messages) add a little noise.
    pub charged: u128,
    /// Time from sending to the reply, in milliseconds (block time, so in steps of
    /// about one round).
    pub ms: u64,
}

impl Request {
    /// The request for the system; `me` is this canister (the transform's home).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fn builder(&self, me: Principal) -> HttpRequest {
        let mut b = HttpRequest::new(self.url.clone())
            .with_max_response_bytes(self.max_response_bytes.min(MAX_RESPONSE_BYTES))
            .with_expected_roundtrip_time_ms(self.expected_ms)
            .with_headers(
                self.headers
                    .iter()
                    .map(|(name, value)| HttpHeader {
                        name: name.clone(),
                        value: value.clone(),
                    })
                    .collect(),
            );
        if let Some(body) = &self.post_body {
            b = b.with_method(HttpMethod::POST).with_body(body.clone());
        }
        match self.mode {
            Mode::NonReplicated => b.non_replicated(),
            Mode::Replicated | Mode::ReplicatedJson => b
                .with_transform(TransformContext {
                    function: TransformFunc(candid::Func {
                        principal: me,
                        method: "outcall_transform".to_string(),
                    }),
                    context: if self.mode == Mode::ReplicatedJson {
                        JSON_CONTEXT.to_vec()
                    } else {
                        vec![]
                    },
                })
                // The transform copies the status and body; the JSON cleanup parses
                // and writes the body once (a 256 KB page is well under this).
                .with_expected_transform_instructions(if self.mode == Mode::ReplicatedJson {
                    100_000_000
                } else {
                    5_000_000
                }),
        }
    }

    /// Cycles this call would attach.
    #[cfg(target_arch = "wasm32")]
    pub fn cost(&self) -> u128 {
        self.builder(ic_cdk::api::canister_self()).get_cost()
    }
}

/// Makes the call. Errors are plain text for status cards; they never contain the
/// request headers (which may hold a key).
#[cfg(target_arch = "wasm32")]
pub async fn send(req: &Request) -> Result<(Response, Measured), String> {
    let builder = req.builder(ic_cdk::api::canister_self());
    let attached = builder.get_cost();
    let before = ic_cdk::api::canister_cycle_balance();
    let started = ic_cdk::api::time();
    let result = builder.send().await;
    let ms = (ic_cdk::api::time().saturating_sub(started)) / 1_000_000;
    let charged = before.saturating_sub(ic_cdk::api::canister_cycle_balance());
    let measured = Measured {
        attached,
        charged,
        ms,
    };
    let reply = result.map_err(|e| format!("the outside service could not be reached ({e})"))?;
    Ok((to_response(reply, req.max_response_bytes)?, measured))
}

/// Not available off-chain: native tests exercise the parts around the call.
#[cfg(not(target_arch = "wasm32"))]
pub async fn send(_req: &Request) -> Result<(Response, Measured), String> {
    Err("outcalls only run on ICP".into())
}

/// Checks a reply: a status that fits in u16 and a body within the cap.
pub fn to_response(reply: HttpRequestResult, cap: u64) -> Result<Response, String> {
    let status: u16 = u16::try_from(&reply.status.0)
        .map_err(|_| "the outside service sent an invalid status".to_string())?;
    if reply.body.len() as u64 > cap.min(MAX_RESPONSE_BYTES) {
        return Err("the outside service sent a reply larger than allowed".into());
    }
    Ok(Response {
        status,
        body: reply.body,
    })
}

/// Makes every node's response identical for consensus: keeps the status and
/// body, drops the headers. Called by the system, not part of the Candid API.
#[ic_cdk::query(hidden = true)]
fn outcall_transform(args: TransformArgs) -> HttpRequestResult {
    let mut out = transform(args.response);
    if args.context == JSON_CONTEXT {
        out.body = bos_core::plaid::normalize(&out.body);
    }
    out
}

/// The transform context that asks for [`Mode::ReplicatedJson`]'s cleanup.
const JSON_CONTEXT: &[u8] = b"json";

pub fn transform(response: HttpRequestResult) -> HttpRequestResult {
    HttpRequestResult {
        status: response.status,
        headers: vec![],
        body: response.body,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(status: u64, body: &[u8]) -> HttpRequestResult {
        HttpRequestResult {
            status: status.into(),
            headers: vec![HttpHeader {
                name: "date".into(),
                value: "differs per node".into(),
            }],
            body: body.to_vec(),
        }
    }

    #[test]
    fn transform_drops_headers_and_keeps_status_and_body() {
        let a = transform(reply(401, b"{}"));
        let mut other = reply(401, b"{}");
        other.headers[0].value = "another node's date".into();
        assert_eq!(a, transform(other), "every node agrees");
        assert!(a.headers.is_empty());
        assert_eq!(a.body, b"{}");
    }

    #[test]
    fn replies_over_the_cap_or_with_odd_status_are_refused() {
        assert_eq!(
            to_response(reply(200, b"ok"), 10).unwrap(),
            Response {
                status: 200,
                body: b"ok".to_vec()
            }
        );
        assert!(to_response(reply(200, b"too long"), 4).is_err());
        assert!(to_response(reply(70_000, b""), 10).is_err());
        let huge = vec![0u8; MAX_RESPONSE_BYTES as usize + 1];
        assert!(to_response(reply(200, &huge), u64::MAX).is_err());
    }

    #[test]
    fn modes_build_the_right_request() {
        let req = Request {
            url: "https://example.com/v1".into(),
            post_body: Some(b"{}".to_vec()),
            headers: vec![("content-type".into(), "application/json".into())],
            mode: Mode::NonReplicated,
            max_response_bytes: 1_000_000,
            expected_ms: 2_000,
        };
        let args = req.builder(Principal::anonymous()).args().clone();
        assert_eq!(args.is_replicated, Some(false));
        assert_eq!(args.method, HttpMethod::POST);
        assert_eq!(args.max_response_bytes, Some(MAX_RESPONSE_BYTES), "capped");
        assert!(args.transform.is_none());
        assert_eq!(args.pricing_version, Some(2));
        let get = Request {
            post_body: None,
            mode: Mode::Replicated,
            ..req
        };
        let args = get.builder(Principal::anonymous()).args().clone();
        assert_eq!(args.is_replicated, None, "replicated is the default");
        assert_eq!(args.method, HttpMethod::GET);
        assert_eq!(
            args.transform.unwrap().function.0.method,
            "outcall_transform"
        );
    }
}
