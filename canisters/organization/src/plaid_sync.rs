//! Plaid calls (#88; decision 0020 #2): Plaid Link's token and exchange, removal,
//! and the timer's `/transactions/sync` reads. The rules live in `bos_core::plaid`.
//!
//! The link token, the exchange, the account list and the removal are made by one
//! node: they are POSTs whose answers fill a picker or a stored token, not books
//! entries. The transaction reads are replicated, and every node's reply loses the
//! request id and live balances before the subnet compares them, so the lines that
//! become bank inbox entries are agreed by the subnet.

use crate::outcall::{self, Mode, Request};
use crate::{db, now_ns, ApiError, ApiResult};
use bos_core::plaid::{self, Keys, Page};
use bos_core::Ctx;

/// Opaque user id for Plaid Link: one organization per canister, so no person's
/// data goes to Plaid.
const USER_REF: &str = "business-os-organization";

fn post(host: &str, path: &str, body: Vec<u8>, mode: Mode, max: u64) -> Request {
    Request {
        url: format!("{host}{path}"),
        post_body: Some(body),
        headers: vec![("content-type".into(), "application/json".into())],
        mode,
        max_response_bytes: max,
        expected_ms: 20_000,
    }
}

pub fn link_token_request(service: &str, keys: &Keys) -> Request {
    post(
        plaid::host(service),
        "/link/token/create",
        plaid::link_token_body(keys, USER_REF),
        Mode::NonReplicated,
        8 * 1024,
    )
}

pub fn exchange_request(service: &str, keys: &Keys, public_token: &str) -> Request {
    post(
        plaid::host(service),
        "/item/public_token/exchange",
        plaid::exchange_body(keys, public_token),
        Mode::NonReplicated,
        8 * 1024,
    )
}

pub fn accounts_request(service: &str, keys: &Keys, access_token: &str) -> Request {
    post(
        plaid::host(service),
        "/accounts/get",
        plaid::token_body(keys, access_token),
        Mode::NonReplicated,
        64 * 1024,
    )
}

pub fn remove_request(service: &str, keys: &Keys, access_token: &str) -> Request {
    post(
        plaid::host(service),
        "/item/remove",
        plaid::token_body(keys, access_token),
        Mode::NonReplicated,
        8 * 1024,
    )
}

/// A transactions page: replicated, because the lines become books entries.
pub fn sync_request(
    service: &str,
    keys: &Keys,
    access_token: &str,
    cursor: Option<&str>,
) -> Request {
    post(
        plaid::host(service),
        "/transactions/sync",
        plaid::sync_body(keys, access_token, cursor),
        Mode::ReplicatedJson,
        outcall::MAX_RESPONSE_BYTES,
    )
}

fn keys_for(service: &str, now: u64) -> Result<Keys, String> {
    let live = db::with_conn(|c| bos_core::plaid::keys(c, now)).map_err(|e| e.to_string())?;
    match live {
        Some((s, k)) if s == service => Ok(k),
        _ => Err("this bank's Plaid key isn't connected now".into()),
    }
}

/// A link token for Plaid Link, with the key the caller was checked for.
pub async fn link_token(service: &str, keys: &Keys) -> ApiResult<String> {
    let (resp, _) = outcall::send(&link_token_request(service, keys))
        .await
        .map_err(ApiError::Invalid)?;
    plaid::parse_link_token(resp.status, &resp.body).map_err(ApiError::Invalid)
}

/// A bank just signed in through Plaid Link: its item id, access token and accounts.
pub struct Exchanged {
    pub item_id: String,
    pub access_token: String,
    pub accounts: Vec<plaid::Account>,
}

/// Checks Plaid Link's public token before any call.
pub fn check_public_token(public_token: &str) -> ApiResult<String> {
    let t = public_token.trim();
    if t.is_empty() || t.len() > 200 || t.chars().any(char::is_control) {
        return Err(ApiError::Invalid(
            "Plaid Link didn't finish; try again".into(),
        ));
    }
    Ok(t.to_string())
}

/// Trades Plaid Link's public token for the bank's access token and reads its
/// accounts.
pub async fn exchange(service: &str, keys: &Keys, public_token: &str) -> ApiResult<Exchanged> {
    let (resp, _) = outcall::send(&exchange_request(service, keys, public_token))
        .await
        .map_err(ApiError::Invalid)?;
    let (access_token, item_id) =
        plaid::parse_exchange(resp.status, &resp.body).map_err(ApiError::Invalid)?;
    let accounts = match outcall::send(&accounts_request(service, keys, &access_token)).await {
        Ok((resp, _)) => plaid::parse_accounts(resp.status, &resp.body),
        Err(e) => Err(e),
    };
    match accounts {
        Ok(accounts) => Ok(Exchanged {
            item_id,
            access_token,
            accounts,
        }),
        Err(msg) => {
            // The bank isn't kept, so tell Plaid to drop it too (it bills per bank).
            let _ = outcall::send(&remove_request(service, keys, &access_token)).await;
            Err(ApiError::Invalid(msg))
        }
    }
}

/// Tells Plaid a bank is removed; true when Plaid confirmed it.
pub async fn tell_removed(service: &str, access_token: &str) -> bool {
    match keys_for(service, now_ns()) {
        Ok(keys) => match outcall::send(&remove_request(service, &keys, access_token)).await {
            Ok((resp, _)) => resp.status == 200,
            Err(_) => false,
        },
        Err(_) => false,
    }
}

/// Reads every due bank, a few pages each. True when a bank has more pages
/// waiting (the caller runs again shortly).
pub async fn read() -> bool {
    if crate::frozen() {
        return false;
    }
    let now = now_ns();
    let Ok(due) = db::with_conn(|c| plaid::due_items(c, &Ctx::system(now))) else {
        return false;
    };
    let mut more = false;
    for item in due {
        let keys = match keys_for(&item.service, now) {
            Ok(k) => k,
            Err(msg) => {
                let _ =
                    db::with_conn(|c| plaid::fail(c, &Ctx::system(now_ns()), &item.item_id, &msg));
                continue;
            }
        };
        let mut pages: Vec<Page> = Vec::new();
        let mut cursor = item.cursor.clone();
        let mut error = None;
        for _ in 0..plaid::PAGES_PER_RUN {
            let req = sync_request(&item.service, &keys, &item.access_token, cursor.as_deref());
            let page = match outcall::send(&req).await {
                Ok((resp, _)) => plaid::parse_sync(resp.status, &resp.body),
                Err(e) => Err(e),
            };
            match page {
                Ok(p) => {
                    let has_more = p.has_more;
                    cursor = Some(p.next_cursor.clone()).filter(|c| !c.is_empty());
                    pages.push(p);
                    if !has_more {
                        break;
                    }
                }
                Err(msg) => {
                    error = Some(msg);
                    break;
                }
            }
        }
        if crate::frozen() {
            // Frozen while the pages were out: keep nothing (#196).
            return false;
        }
        let ctx = Ctx::system(now_ns());
        let stored = match &error {
            // A failed page stores nothing of this run: the next run starts again
            // from the stored cursor, as Plaid asks after an error mid-update.
            Some(msg) => db::with_conn(|c| plaid::fail(c, &ctx, &item.item_id, msg)),
            None => db::with_conn(|c| {
                bos_core::with_tx(c, |tx| {
                    plaid::apply(tx, &ctx, &item.item_id, &pages).map(|_| ())
                })
            }),
        };
        if stored.is_err() {
            let _ = db::with_conn(|c| {
                plaid::fail(c, &ctx, &item.item_id, "bank lines could not be stored")
            });
        } else if error.is_none() && pages.last().is_some_and(|p| p.has_more) {
            more = true;
        }
    }
    more
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_are_replicated_and_the_rest_is_one_node() {
        let k = Keys::parse("0123456789abcdef01234567:abcdef0123456789abcdef0123456").unwrap();
        let r = sync_request("plaid-sandbox", &k, "access-1", Some("C"));
        assert_eq!(r.mode, Mode::ReplicatedJson);
        assert_eq!(r.url, "https://sandbox.plaid.com/transactions/sync");
        assert!(r.headers.iter().all(|(n, _)| n != "authorization"));
        let r = link_token_request("plaid", &k);
        assert_eq!(r.mode, Mode::NonReplicated);
        assert_eq!(r.url, "https://production.plaid.com/link/token/create");
        assert_eq!(exchange_request("plaid", &k, "p").mode, Mode::NonReplicated);
        assert_eq!(remove_request("plaid", &k, "a").mode, Mode::NonReplicated);
        // 3 replicated pages on a 13-node subnet stay under Plaid's 50 a minute.
        const { assert!(plaid::PAGES_PER_RUN * 13 <= 50) };
    }
}
