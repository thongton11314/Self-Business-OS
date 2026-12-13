//! Reads Square sales by timer and posts closed days (#90; decision 0014).
//!
//! Every [`INTERVAL`] a run takes the Square feed's lease, makes one replicated
//! Orders search for every connected Square location (up to 10), stores the page
//! and moves the cursor all or nothing (`bos_core::sync`), and repeats while
//! Square has more pages, up to [`MAX_PAGES`]. It then posts every location day
//! that has closed (`bos_core::sales::post_closed_days`). Nothing is called while
//! Square isn't connected or no location reads from it, so an install that doesn't
//! use Square spends no cycles here.
//!
//! The search is a POST but only reads; it is replicated so every node sees the
//! same orders before they become ledger entries. If an order changes between two
//! nodes' requests the subnet can't agree and the run fails; the next run reads
//! it again from the same cursor.

use crate::outcall::{self, Mode, Request};
use crate::{db, now_ns};
use bos_core::{customers, integrations, sales, square, sync, Ctx};

/// How often Square is read.
pub const INTERVAL: std::time::Duration = std::time::Duration::from_secs(15 * 60);
/// Most pages one run reads (each up to 25 orders); the rest wait for the next run.
pub const MAX_PAGES: usize = 8;

#[cfg(target_arch = "wasm32")]
thread_local! {
    static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Starts the 15-minute timer (on install and upgrade).
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(INTERVAL, || async { run().await });
}

/// Runs soon, outside the interval: after Square or a location is connected.
pub fn kick() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer(std::time::Duration::ZERO, async { run().await });
}

#[cfg(target_arch = "wasm32")]
async fn run() {
    if RUNNING.get() || crate::frozen() {
        return;
    }
    RUNNING.set(true);
    let _ = read_square().await;
    let _ = link_customers().await;
    // Each day posts in its own transaction (see `post_closed_days`).
    let _ = db::with_conn(|c| sales::post_closed_days(c, &Ctx::system(now_ns())));
    RUNNING.set(false);
}

/// The Orders search request.
pub fn search_request(token: &str, sandbox: bool, body: Vec<u8>) -> Request {
    Request {
        url: format!("{}/v2/orders/search", square::base_url(sandbox)),
        post_body: Some(body),
        headers: square::headers(token),
        mode: Mode::Replicated,
        max_response_bytes: outcall::MAX_RESPONSE_BYTES,
        expected_ms: 10_000,
    }
}

/// The List locations request, for the connection picker and the connection
/// test. One node is enough: the answer only fills a picker.
pub fn locations_request(token: &str, sandbox: bool) -> Request {
    Request {
        url: format!("{}/v2/locations", square::base_url(sandbox)),
        post_body: None,
        headers: square::headers(token),
        mode: Mode::NonReplicated,
        max_response_bytes: 64 * 1024,
        expected_ms: 10_000,
    }
}

/// Lists the Square locations the token sees.
pub async fn locations(token: &str, sandbox: bool) -> Result<Vec<square::Location>, String> {
    let (resp, _) = outcall::send(&locations_request(token, sandbox)).await?;
    square::parse_locations(resp.status, &resp.body)
}

fn service_key(sandbox: bool) -> &'static str {
    if sandbox {
        integrations::SQUARE_SANDBOX.key
    } else {
        integrations::SQUARE.key
    }
}

/// Shows a failed or recovered read on the Square card.
fn record_card(sandbox: bool, ok: bool, detail: &str) {
    let key = service_key(sandbox);
    let _ = db::with_conn(|c| {
        bos_core::with_tx(c, |tx| {
            let now_ok = integrations::status_of(tx, key)? == Some(integrations::Status::Ok);
            if ok != now_ok {
                integrations::record_status(tx, &Ctx::system(now_ns()), key, ok, detail)?;
            }
            Ok(())
        })
    });
}

#[allow(dead_code)]
async fn read_square() -> Result<(), ()> {
    let now = now_ns();
    let (token, locations) = db::with_conn(|c| {
        Ok::<_, bos_core::CoreError>((sales::square_token(c, now)?, sales::square_location_ids(c)?))
    })
    .map_err(|_| ())?;
    let Some((token, sandbox)) = token else {
        return Ok(());
    };
    if locations.is_empty() {
        return Ok(());
    }
    for _ in 0..MAX_PAGES {
        let ctx = Ctx::system(now_ns());
        let lease = db::with_conn(|c| sync::begin(c, &ctx, sales::SQUARE_FEED)).map_err(|_| ())?;
        let Some(lease) = lease else {
            return Ok(()); // another run holds the feed
        };
        let cursor = square::Cursor::decode(lease.cursor.as_deref(), ctx.now_ns);
        let req = search_request(&token, sandbox, square::search_body(&locations, &cursor));
        let parsed = match outcall::send(&req).await {
            Ok((resp, _)) => square::parse_search(resp.status, &resp.body),
            Err(e) => Err(e),
        };
        let ctx = Ctx::system(now_ns());
        let (orders, square_cursor) = match parsed {
            Ok(page) => page,
            Err(msg) => {
                let _ = db::with_conn(|c| sync::fail(c, &ctx, &lease, &msg));
                record_card(sandbox, false, &msg);
                return Err(());
            }
        };
        let more = square_cursor.is_some();
        let next = cursor.next(&orders, square_cursor);
        let applied = db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                sales::apply_square_page(tx, &ctx, &lease, &orders, next)
            })
        });
        if let Err(e) = applied {
            let msg = format!("Square orders could not be stored: {e}");
            let _ = db::with_conn(|c| sync::fail(c, &ctx, &lease, &msg));
            record_card(sandbox, false, &msg);
            return Err(());
        }
        record_card(sandbox, true, "");
        if !more {
            break;
        }
    }
    Ok(())
}

/// The Bulk retrieve customers request. One node is enough: names and contact
/// details are not money, and the reply only fills customer records (#93).
pub fn customers_request(token: &str, sandbox: bool, ids: &[String]) -> Request {
    Request {
        url: format!("{}/v2/customers/bulk-retrieve", square::base_url(sandbox)),
        post_body: Some(square::customers_body(ids)),
        headers: square::headers(token),
        mode: Mode::NonReplicated,
        max_response_bytes: outcall::MAX_RESPONSE_BYTES,
        expected_ms: 10_000,
    }
}

/// Matches the Square customers seen on new sales to customer records, up to
/// 100 a run (#93). Makes the blind index key first if there is none.
#[allow(dead_code)]
async fn link_customers() -> Result<(), ()> {
    let now = now_ns();
    let (token, refs, has_key) = db::with_conn(|c| {
        Ok::<_, bos_core::CoreError>((
            sales::square_token(c, now)?,
            customers::unlinked_refs(c, square::CUSTOMERS_PER_CALL as u32)?,
            customers::index_key(c)?.is_some(),
        ))
    })
    .map_err(|_| ())?;
    let Some((token, sandbox)) = token else {
        return Ok(());
    };
    if refs.is_empty() {
        return Ok(());
    }
    if !has_key {
        let key = crate::random_bytes().await.map_err(|_| ())?;
        db::with_conn(|c| customers::set_index_key(c, &key)).map_err(|_| ())?;
    }
    let found = match outcall::send(&customers_request(&token, sandbox, &refs)).await {
        Ok((resp, _)) => square::parse_customers(resp.status, &resp.body),
        Err(e) => Err(e),
    };
    match found {
        Ok(found) => {
            let _ = db::with_conn(|c| {
                bos_core::with_tx(c, |tx| {
                    let ctx = Ctx::system(now_ns());
                    customers::mark_missing(tx, &ctx, &refs, &found)?;
                    customers::link_pos_customers(tx, &ctx, &found)
                })
            });
            Ok(())
        }
        Err(msg) => {
            record_card(sandbox, false, &msg);
            Err(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_is_a_replicated_read_with_the_token_and_version() {
        let r = search_request("sq_tok", true, b"{}".to_vec());
        assert_eq!(r.mode, Mode::Replicated);
        assert_eq!(
            r.url,
            "https://connect.squareupsandbox.com/v2/orders/search"
        );
        assert!(r
            .headers
            .contains(&("authorization".into(), "Bearer sq_tok".into())));
        assert!(r
            .headers
            .contains(&("square-version".into(), square::VERSION.into())));
        let l = locations_request("sq_tok", false);
        assert_eq!(l.url, "https://connect.squareup.com/v2/locations");
        assert_eq!(l.mode, Mode::NonReplicated);
        assert!(l.post_body.is_none());
    }
}
