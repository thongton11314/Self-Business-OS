//! Phone notifications by web push (#487, decision 0064): Candid types and the
//! sender.
//!
//! Like the mailer, [`kick`] arms a one-shot timer for the next due notification;
//! there is no idle polling. A run takes up to [`BATCH`] due ones, gets one
//! `raw_rand` for them all (each message's one-time key and salt are derived from
//! it with its id), sends each with a non-replicated outcall and records the push
//! service's answer. A notification that fails is retried a few times, then
//! dropped (`bos_core::push::record`), so the queue always empties.

use crate::outcall::{self, Mode, Request};
use crate::{db, now_ns};
use bos_core::push as p;
use candid::CandidType;
use serde::Deserialize;

/// Notifications per run.
const BATCH: u32 = 20;

#[cfg(target_arch = "wasm32")]
thread_local! {
    static ARMED: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    static SENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Arms the timer for the next due notification, unless one is armed as early or
/// a run is sending (it arms the next one when it ends).
pub fn kick() {
    #[cfg(target_arch = "wasm32")]
    {
        if SENDING.get() || crate::frozen() {
            return;
        }
        let Ok(Some(due)) = db::with_conn(|c| p::next_due_ns(c)) else {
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
    send_due().await;
    SENDING.set(false);
    // Every notification it took was sent, rescheduled or dropped, so this arms
    // only for retries and new ones: never the same one again at once.
    kick();
}

/// The contact the push services may use for this app: its own address.
fn subject() -> String {
    crate::guard::app_origins()
        .into_iter()
        .next()
        .unwrap_or_else(|| "mailto:notifications@business-os.invalid".into())
}

/// The request for one prepared notification.
pub fn request(prep: p::Prepared) -> Request {
    Request {
        url: prep.url,
        post_body: Some(prep.body),
        headers: prep.headers,
        mode: Mode::NonReplicated,
        // Push services answer with an empty body or a short error.
        max_response_bytes: 2_048,
        expected_ms: 10_000,
    }
}

/// Per-message randomness from the run's seed.
pub fn message_seed(seed: &[u8; 32], id: i64) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(seed);
    h.update(id.to_be_bytes());
    h.finalize().into()
}

#[allow(dead_code)]
async fn send_due() {
    let now = now_ns();
    let Ok(due) = db::with_conn(|c| bos_core::with_tx(c, |tx| p::due(tx, now, BATCH))) else {
        return;
    };
    if due.is_empty() {
        return;
    }
    // No randomness: try again a minute later rather than send a weak message.
    let Ok(seed) = crate::random_bytes().await else {
        for d in &due {
            let _ = db::with_conn(|c| bos_core::with_tx(c, |tx| p::record(tx, d.id, None, now)));
        }
        return;
    };
    let subject = subject();
    for d in due {
        let prepared =
            db::with_conn(|c| p::prepare(c, &d, now_ns(), &message_seed(&seed, d.id), &subject));
        let Ok(prep) = prepared else {
            let _ = db::with_conn(|c| p::drop_due(c, d.id));
            continue;
        };
        let status = match outcall::send(&request(prep)).await {
            Ok((resp, _)) => Some(resp.status),
            Err(_) => None,
        };
        let _ = db::with_conn(|c| bos_core::with_tx(c, |tx| p::record(tx, d.id, status, now_ns())));
    }
}

/// A phone's subscription, as the browser's `PushSubscription.toJSON()` gives it.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PushSubscribeInput {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub label: String,
}

impl From<PushSubscribeInput> for p::Subscribe {
    fn from(v: PushSubscribeInput) -> Self {
        Self {
            endpoint: v.endpoint,
            p256dh: v.p256dh,
            auth: v.auth,
            label: v.label,
        }
    }
}

/// One of the caller's phones with notifications on.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PushDeviceView {
    pub id: u64,
    pub label: String,
    pub service: String,
    pub created_ns: u64,
    pub last_ok_ns: Option<u64>,
}

impl From<p::Device> for PushDeviceView {
    fn from(v: p::Device) -> Self {
        Self {
            id: v.id as u64,
            label: v.label,
            service: v.service,
            created_ns: v.created_ns,
            last_ok_ns: v.last_ok_ns,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_non_replicated_posts() {
        let r = request(p::Prepared {
            url: "https://fcm.googleapis.com/fcm/send/x".into(),
            headers: vec![("ttl".into(), "3600".into())],
            body: vec![1, 2, 3],
        });
        assert_eq!(r.mode, Mode::NonReplicated);
        assert_eq!(r.post_body, Some(vec![1, 2, 3]));
    }

    #[test]
    fn each_message_gets_its_own_randomness() {
        let s = [5; 32];
        assert_ne!(message_seed(&s, 1), message_seed(&s, 2));
        assert_eq!(message_seed(&s, 1), message_seed(&s, 1));
    }
}
