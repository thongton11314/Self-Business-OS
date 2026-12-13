//! Reads SimpleFIN bank feeds by timer (#88; decision 0020 #2); the same timer
//! reads Plaid banks (`crate::plaid_sync`).
//!
//! The owner pastes SimpleFIN's one-time setup token on the Integrations page.
//! [`claim`] trades it at once for the access address (one node, so it is claimed
//! exactly once) and the card keeps only that. The connection then waits its 24
//! hours (0003 #9) before any read.
//!
//! Every [`INTERVAL`] a run makes one replicated `GET /accounts` for every linked
//! account over the window `bos_core::feeds` keeps, and stores new lines in the
//! bank inbox in one transaction. Bridge asks for 24 requests a day or fewer and a
//! replicated read is one request per node, so reads are 8 hours apart. Nothing
//! is called while no bank account is linked.

use crate::outcall::{self, Mode, Request};
use crate::{db, now_ns};
use bos_core::feeds::{self, Provider};
use bos_core::{integrations, simplefin, Ctx};

/// How often linked accounts are read.
pub const INTERVAL: std::time::Duration =
    std::time::Duration::from_secs(24 * 3600 / simplefin::READS_PER_DAY as u64);

#[cfg(target_arch = "wasm32")]
thread_local! {
    static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts the timer (on install and upgrade), 17 minutes off the hour as Bridge asks.
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer(std::time::Duration::from_secs(17 * 60), async {
        ic_cdk_timers::set_timer_interval(INTERVAL, || async { run().await });
        run().await;
    });
}

/// Runs soon after an account is linked (skipped if the last read was under an
/// hour ago).
pub fn kick() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer(std::time::Duration::ZERO, async { run().await });
}

/// The claim request: a POST that works once, so one node makes it.
pub fn claim_request(claim_url: String) -> Request {
    Request {
        url: claim_url,
        post_body: Some(Vec::new()),
        headers: Vec::new(),
        mode: Mode::NonReplicated,
        max_response_bytes: 4 * 1024,
        expected_ms: 10_000,
    }
}

/// The transactions read: replicated, because the lines become books entries.
pub fn accounts_request(base: &str, auth: &str, window: (i64, i64)) -> Request {
    Request {
        url: simplefin::accounts_url(base, window.0, window.1),
        post_body: None,
        headers: vec![("authorization".into(), auth.to_string())],
        mode: Mode::Replicated,
        max_response_bytes: outcall::MAX_RESPONSE_BYTES,
        expected_ms: 20_000,
    }
}

/// The balances-only read for the account picker. One node is enough: the
/// answer only fills a picker.
pub fn balances_request(base: &str, auth: &str) -> Request {
    Request {
        url: simplefin::balances_url(base),
        post_body: None,
        headers: vec![("authorization".into(), auth.to_string())],
        mode: Mode::NonReplicated,
        max_response_bytes: 64 * 1024,
        expected_ms: 20_000,
    }
}

fn record_card(ok: bool, detail: &str) {
    let key = integrations::SIMPLEFIN.key;
    let _ = db::with_conn(|c| {
        bos_core::with_tx(c, |tx| {
            let now_ok = integrations::status_of(tx, key)? == Some(integrations::Status::Ok);
            if ok != now_ok || !ok {
                integrations::record_status(tx, &Ctx::system(now_ns()), key, ok, detail)?;
            }
            Ok(())
        })
    });
}

/// Counts SimpleFIN requests against today's budget before a call (#195): Bridge
/// asks for 24 a day or fewer. Refused calls wait for tomorrow.
fn spend(requests: i64) -> Result<(), String> {
    db::with_conn(|c| {
        bos_core::with_tx(c, |tx| {
            bos_core::feed_accounts::spend_simplefin(tx, now_ns(), requests)
        })
    })
    .map_err(|e| e.to_string())
}

/// Trades a just-pasted setup token for the access address. Does nothing when
/// the stored key is already an access address. A key pasted again while the
/// claim was out is kept (#195).
pub async fn claim() -> Result<(), String> {
    let key = db::with_conn(|c| {
        integrations::waiting_secret(c, &Ctx::system(now_ns()), integrations::SIMPLEFIN.key)
    })
    .map_err(|e| e.to_string())?;
    let Some(token) = key else {
        return Ok(());
    };
    if token.starts_with("https://") {
        return Ok(());
    }
    let result = match simplefin::claim_url(&token).and_then(|u| spend(1).map(|_| u)) {
        Ok(url) => match outcall::send(&claim_request(url)).await {
            Ok((resp, _)) => simplefin::parse_claim(resp.status, &resp.body),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    };
    match result {
        Ok(access) => db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                integrations::exchange_secret(
                    tx,
                    &Ctx::system(now_ns()),
                    integrations::SIMPLEFIN.key,
                    &token,
                    &access,
                )
                .map(|_| ())
            })
        })
        .map_err(|e| e.to_string()),
        Err(msg) => {
            record_card(false, &msg);
            Err(msg)
        }
    }
}

/// The access address once the 24-hour wait is over.
fn access(now: u64) -> Result<Option<(String, String)>, String> {
    let key = db::with_conn(|c| integrations::secret_for(c, now, integrations::SIMPLEFIN.key))
        .map_err(|e| e.to_string())?;
    match key {
        Some((url, _)) if url.starts_with("https://") => simplefin::access_parts(&url).map(Some),
        Some(_) => {
            Err("SimpleFIN's setup token wasn't claimed. Disconnect and paste a new one.".into())
        }
        None => Ok(None),
    }
}

/// Asks SimpleFIN for its accounts (balances, no lines) and keeps the list for
/// the picker. One request from today's budget.
pub async fn refresh_accounts() -> Result<Vec<simplefin::Account>, String> {
    let Some((base, auth)) = access(now_ns())? else {
        return Err("Connect SimpleFIN on the Integrations page first; a new connection reads after its 24-hour wait.".into());
    };
    spend(1)?;
    let (resp, _) = outcall::send(&balances_request(&base, &auth)).await?;
    let accounts = simplefin::parse_accounts(resp.status, &resp.body).map(|(a, _)| a)?;
    db::with_conn(|c| {
        bos_core::with_tx(c, |tx| {
            bos_core::feed_accounts::remember_simplefin(tx, now_ns(), &accounts)
        })
    })
    .map_err(|e| e.to_string())?;
    Ok(accounts)
}

/// Refreshes the picker's cached list when it's missing or old and today's
/// budget allows. A cached list stays usable when the refresh can't run.
pub async fn refresh_if_stale() -> Result<(), String> {
    let stale = db::with_conn(|c| bos_core::feed_accounts::simplefin_cache_stale(c, now_ns()))
        .map_err(|e| e.to_string())?;
    if !stale {
        return Ok(());
    }
    let had_list =
        !db::with_conn(|c| bos_core::feed_accounts::simplefin_cache_stale(c, 0)).unwrap_or(true);
    match refresh_accounts().await {
        Ok(_) => Ok(()),
        Err(_) if had_list => Ok(()),
        Err(m) => Err(m),
    }
}

#[allow(dead_code)]
async fn run() {
    // The read-only freeze pauses bank feeds too: no outcall with the stored
    // keys and nothing written (#196).
    if crate::frozen() {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        if RUNNING.get() {
            return;
        }
        RUNNING.set(true);
    }
    let _ = read().await;
    let more = crate::plaid_sync::read().await;
    #[cfg(target_arch = "wasm32")]
    {
        RUNNING.set(false);
        // A Plaid bank with pages waiting reads on in a few minutes (Plaid's
        // per-bank rate limit); the next pages pick up from its cursor.
        if more {
            ic_cdk_timers::set_timer(std::time::Duration::from_secs(3 * 60), async {
                run().await
            });
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = more;
}

async fn read() -> Result<(), ()> {
    let now = now_ns();
    let (linked, state) = db::with_conn(|c| {
        Ok::<_, bos_core::CoreError>((
            feeds::any_linked(c, Provider::SimpleFin)?,
            feeds::state(c, Provider::SimpleFin)?,
        ))
    })
    .map_err(|_| ())?;
    if !linked {
        return Ok(());
    }
    if state
        .last_run_ns
        .is_some_and(|t| now.saturating_sub(t) < simplefin::MIN_GAP_SECS * 1_000_000_000)
    {
        return Ok(());
    }
    let Some((base, auth)) = access(now).map_err(|m| record_card(false, &m))? else {
        return Ok(());
    };
    let window =
        db::with_conn(|c| feeds::next_window(c, Provider::SimpleFin, now)).map_err(|_| ())?;
    if let Err(msg) = spend(bos_core::feed_accounts::REPLICATED_REQUESTS) {
        // Today's requests are used up: the same window is read tomorrow.
        let _ =
            db::with_conn(|c| feeds::fail(c, &Ctx::system(now), Provider::SimpleFin, &msg, false));
        return Err(());
    }
    let reply = outcall::send(&accounts_request(&base, &auth, window)).await;
    if crate::frozen() {
        // Frozen while the read was out: keep nothing (#196).
        return Ok(());
    }
    let ctx = Ctx::system(now_ns());
    let parsed = match reply {
        Ok((resp, _)) => simplefin::parse_accounts(resp.status, &resp.body),
        Err(e) => Err(e),
    };
    let (accounts, notes) = match parsed {
        Ok(p) => p,
        Err(msg) => {
            let too_large = msg.contains("size") || msg.contains("large");
            let _ = db::with_conn(|c| feeds::fail(c, &ctx, Provider::SimpleFin, &msg, too_large));
            record_card(false, &msg);
            return Err(());
        }
    };
    let stored = db::with_conn(|c| {
        bos_core::with_tx(c, |tx| {
            bos_core::feed_accounts::remember_simplefin(tx, ctx.now_ns, &accounts)?;
            feeds::apply(tx, &ctx, Provider::SimpleFin, window, &accounts, &notes)
        })
    });
    match stored {
        Ok(_) => {
            record_card(true, "");
            Ok(())
        }
        Err(e) => {
            let msg = format!("bank lines could not be stored: {e}");
            let _ = db::with_conn(|c| feeds::fail(c, &ctx, Provider::SimpleFin, &msg, false));
            record_card(false, &msg);
            Err(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_are_replicated_and_the_claim_is_one_post() {
        let (base, auth) =
            simplefin::access_parts("https://u:p@bridge.simplefin.org/simplefin").unwrap();
        let r = accounts_request(&base, &auth, (100, 200));
        assert_eq!(r.mode, Mode::Replicated);
        assert!(r
            .url
            .starts_with("https://bridge.simplefin.org/simplefin/accounts?"));
        assert!(!r.url.contains("u:p"));
        assert!(r.headers.contains(&("authorization".into(), auth.clone())));
        assert_eq!(balances_request(&base, &auth).mode, Mode::NonReplicated);
        let c = claim_request("https://bridge.simplefin.org/claim/X".into());
        assert_eq!(c.mode, Mode::NonReplicated);
        assert!(c.post_body.is_some());
        // 3 replicated reads on a 7-node subnet stay under Bridge's 24 a day.
        assert_eq!(INTERVAL.as_secs(), 8 * 3600);
        const { assert!(simplefin::READS_PER_DAY * 7 <= 24) };
    }
}
