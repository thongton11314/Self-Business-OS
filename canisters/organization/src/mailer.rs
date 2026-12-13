//! Sends queued email through Resend, by timer (#70).
//!
//! [`kick`] arms a one-shot timer for the next due email; there is no idle
//! polling. A run sends up to [`BATCH`] due emails, one non-replicated outcall
//! each, with an idempotency key so a retry never sends twice, then records the
//! outcome in the outbox (`bos_core::email`) and arms the next run. Nothing is sent
//! while email isn't connected; connecting kicks the queue.

use crate::outcall::{self, Mode, Request};
use crate::{db, now_ns};
use bos_core::email::{self, resend, OutboxEmail};
use bos_core::{integrations, Ctx};

/// Emails per timer run (Resend allows a few requests a second).
const BATCH: u32 = 10;

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The armed timer's due time, and whether a run is sending now.
    static ARMED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static SENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Arms the timer for the next due email, unless one is armed as early or a run
/// is sending (it arms the next one when it ends).
pub fn kick() {
    #[cfg(target_arch = "wasm32")]
    {
        // Paused while frozen; lifting the freeze kicks the queue again.
        if SENDING.get() || crate::frozen() {
            return;
        }
        let Ok(Some(due)) = db::with_conn(|c| email::next_due_ns(c)) else {
            return;
        };
        if ARMED.get().is_some_and(|t| t <= due) {
            return;
        }
        ARMED.set(Some(due));
        let delay = std::time::Duration::from_nanos(due.saturating_sub(now_ns()));
        ic_cdk_timers::set_timer(delay, run());
    }
}

#[cfg(target_arch = "wasm32")]
async fn run() {
    ARMED.set(None);
    if crate::frozen() {
        return;
    }
    SENDING.set(true);
    let tried = send_due().await;
    SENDING.set(false);
    if should_rearm(tried) {
        kick();
    }
}

/// Whether a run arms the next one. Only after it tried to send: if email isn't
/// connected (or the queue couldn't be read) nothing changed, the same email is
/// still due, and re-arming would run again every round, burning cycles for
/// nothing (#151). Connecting email, or queueing a new one, kicks the queue.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn should_rearm(tried: Result<bool, ()>) -> bool {
    matches!(tried, Ok(true))
}

/// The request for one email.
pub fn request(key: &str, from: &str, idempotency_key: &str, e: &OutboxEmail) -> Request {
    Request {
        url: resend::URL.into(),
        post_body: Some(resend::body(
            from,
            &e.to,
            &e.subject,
            &e.text,
            e.html.as_deref(),
        )),
        headers: resend::headers(key, idempotency_key),
        mode: Mode::NonReplicated,
        max_response_bytes: 2_048,
        expected_ms: 10_000,
    }
}

/// Idempotency key for an outbox email: unique per organization canister.
pub fn idempotency_key(id: i64) -> String {
    #[cfg(target_arch = "wasm32")]
    let me = ic_cdk::api::canister_self().to_text();
    #[cfg(not(target_arch = "wasm32"))]
    let me = "native".to_string();
    format!("{me}-email-{id}")
}

/// Sends one email and returns Resend's verdict (network errors count as retry).
pub async fn deliver(
    key: &str,
    from: &str,
    idempotency_key: &str,
    e: &OutboxEmail,
) -> resend::Outcome {
    match outcall::send(&request(key, from, idempotency_key, e)).await {
        Ok((resp, _)) => resend::classify(resp.status, &resp.body),
        Err(err) => resend::Outcome::Retry(err),
    }
}

/// Records Resend's verdict on one email, and on the connection when it says
/// something about it (key refused, domain not verified, working again).
pub fn record(ctx: &Ctx, id: i64, outcome: &resend::Outcome) {
    use resend::Outcome::*;
    let _ = db::with_conn(|c| {
        bos_core::with_tx(c, |tx| {
            match outcome {
                Sent(provider_id) => {
                    email::mark_sent(tx, ctx, id, provider_id)?;
                    if integrations::status_of(tx, integrations::RESEND.key)?
                        != Some(integrations::Status::Ok)
                    {
                        integrations::record_status(tx, ctx, integrations::RESEND.key, true, "")?;
                    }
                }
                KeyRejected(m) | DomainNotVerified(m) => {
                    email::mark_attempt_failed(tx, ctx, id, m, false)?;
                    integrations::record_status(tx, ctx, integrations::RESEND.key, false, m)?;
                }
                Permanent(m) => email::mark_attempt_failed(tx, ctx, id, m, true)?,
                Retry(m) => email::mark_attempt_failed(tx, ctx, id, m, false)?,
            }
            Ok(())
        })
    });
}

/// Sends the due emails. `Ok(true)` when it tried at least one, `Ok(false)` when
/// email isn't connected or nothing was due.
#[allow(dead_code)]
async fn send_due() -> Result<bool, ()> {
    let now = now_ns();
    let (conn_info, due) = db::with_conn(|c| {
        Ok::<_, bos_core::CoreError>((
            integrations::secret_for(c, now, integrations::RESEND.key)?,
            email::due(c, now, BATCH)?,
        ))
    })
    .map_err(|_| ())?;
    // Not connected (or no sender): leave the queue; connecting kicks it.
    let Some((key, Some(from))) = conn_info else {
        return Ok(false);
    };
    let tried = !due.is_empty();
    for e in due {
        let outcome = deliver(&key, &from, &idempotency_key(e.id), &e).await;
        record(&Ctx::system(now_ns()), e.id, &outcome);
        if matches!(
            outcome,
            resend::Outcome::KeyRejected(_) | resend::Outcome::DomainNotVerified(_)
        ) {
            // Every other email would fail the same way; they wait for a fix.
            break;
        }
    }
    Ok(tried)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_that_could_not_send_does_not_rearm_itself() {
        assert!(should_rearm(Ok(true)));
        assert!(!should_rearm(Ok(false)), "not connected: wait for connect");
        assert!(!should_rearm(Err(())), "queue unreadable: don't spin");
    }

    #[test]
    fn requests_are_non_replicated_posts_with_an_idempotency_key() {
        let e = OutboxEmail {
            id: 7,
            to: "x@example.com".into(),
            subject: "Hi".into(),
            text: "Body".into(),
            html: None,
            attempts: 0,
        };
        let r = request("re_key", "a@example.com", &idempotency_key(7), &e);
        assert_eq!(r.mode, Mode::NonReplicated);
        assert!(r.post_body.is_some());
        assert!(r
            .headers
            .contains(&("idempotency-key".into(), "native-email-7".into())));
        assert_eq!(r.url, "https://api.resend.com/emails");
    }
}
