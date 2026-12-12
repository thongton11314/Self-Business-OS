//! Cursor-based, timer-driven, idempotent sync from outside services (#41).
//!
//! Bank feeds and Square are read page by page. On ICP an outcall is an `await`,
//! so one page takes two messages: [`begin`] takes the feed's lease and returns
//! the saved cursor, the canister fetches the page, and [`apply`] stores the page
//! and moves the cursor in one transaction. Anything that goes wrong between the
//! two (an outcall error, a trap, an upgrade) leaves the cursor where it was, so
//! the next timer fetches the same page again. Items are recorded in `sync_seen`
//! by the provider's own id, so a replayed page stores nothing twice; an item whose
//! content changed is passed on as a change.
//!
//! The lease stops two timer runs from working on one feed at the same time. A run
//! that dies without calling [`fail`] holds the lease until it expires.

use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// How long a run may hold a feed before another run may take it over. Longer
/// than the slowest outcall (60 seconds) plus the messages around it.
pub const LEASE_NS: u64 = 10 * 60 * 1_000_000_000;

/// Longest error text kept for the feed's status card.
const MAX_ERROR_CHARS: usize = 200;

/// A run's hold on a feed, from [`begin`]. Pass it back to [`apply`] or [`fail`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    pub feed: String,
    /// The cursor to fetch from (`None`: from the start).
    pub cursor: Option<String>,
    lease_until_ns: u64,
}

/// One outside item: the provider's id and its content in a canonical form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub external_id: String,
    pub content: Vec<u8>,
}

/// One fetched page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<Item>,
    /// Where the next page starts; `None` when the provider has nothing newer.
    pub next_cursor: Option<String>,
}

/// Whether an item is new or an edit of one already stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    New,
    Changed,
}

/// What [`apply`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    pub new: u32,
    pub changed: u32,
    pub unchanged: u32,
    pub caught_up: bool,
}

/// A feed's state, for status cards and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedStatus {
    pub feed: String,
    pub cursor: Option<String>,
    pub caught_up: bool,
    pub running: bool,
    pub last_run_ns: Option<u64>,
    pub last_error: Option<String>,
    pub pages: u64,
    pub items: u64,
}

/// Takes the feed's lease and returns where to fetch from, or `None` while
/// another run holds it. Creates the feed on first use.
pub fn begin(conn: &Connection, ctx: &Ctx, feed: &str) -> CoreResult<Option<Lease>> {
    if feed.is_empty() || feed.len() > 100 {
        return Err(CoreError::Invalid(
            "feed name must be 1 to 100 characters".into(),
        ));
    }
    conn.execute("INSERT OR IGNORE INTO sync_feed (feed) VALUES (?1)", [feed])?;
    let (cursor, lease): (Option<String>, Option<i64>) = conn.query_row(
        "SELECT cursor, lease_until_ns FROM sync_feed WHERE feed = ?1",
        [feed],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if lease.is_some_and(|until| until as u64 > ctx.now_ns) {
        return Ok(None);
    }
    let lease_until_ns = ctx
        .now_ns
        .checked_add(LEASE_NS)
        .filter(|t| *t <= i64::MAX as u64)
        .ok_or_else(|| CoreError::Invalid("time is out of range".into()))?;
    conn.execute(
        "UPDATE sync_feed SET lease_until_ns = ?1 WHERE feed = ?2",
        (lease_until_ns as i64, feed),
    )?;
    Ok(Some(Lease {
        feed: feed.to_string(),
        cursor,
        lease_until_ns,
    }))
}

/// Checks that `lease` still holds the feed and the cursor hasn't moved.
fn check_lease(conn: &Connection, lease: &Lease) -> CoreResult<()> {
    let row: Option<(Option<String>, Option<i64>)> = conn
        .query_row(
            "SELECT cursor, lease_until_ns FROM sync_feed WHERE feed = ?1",
            [&lease.feed],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    match row {
        Some((cursor, Some(until)))
            if cursor == lease.cursor && until as u64 == lease.lease_until_ns =>
        {
            Ok(())
        }
        _ => Err(CoreError::Invalid(
            "this sync run lost its lease; the next run picks up from the saved cursor".into(),
        )),
    }
}

/// Stores a fetched page and moves the cursor, all or nothing. `store` writes one
/// new or changed item into the module's own tables; an error from it rolls the
/// whole page back. Run inside a transaction (the canister's guard does).
pub fn apply(
    conn: &Connection,
    ctx: &Ctx,
    lease: &Lease,
    page: &Page,
    mut store: impl FnMut(&Connection, &Item, Change) -> CoreResult<()>,
) -> CoreResult<Applied> {
    check_lease(conn, lease)?;
    let mut out = Applied::default();
    for item in &page.items {
        if item.external_id.is_empty() || item.external_id.len() > 200 {
            return Err(CoreError::Invalid(
                "outside item id must be 1 to 200 characters".into(),
            ));
        }
        let digest = audit::digest(&item.content);
        let stored: Option<Vec<u8>> = conn
            .query_row(
                "SELECT digest FROM sync_seen WHERE feed = ?1 AND external_id = ?2",
                (&lease.feed, &item.external_id),
                |r| r.get(0),
            )
            .optional()?;
        match stored {
            None => {
                conn.execute(
                    "INSERT INTO sync_seen (feed, external_id, digest, first_seen_ns)
                     VALUES (?1, ?2, ?3, ?4)",
                    (
                        &lease.feed,
                        &item.external_id,
                        digest.as_slice(),
                        ctx.now_ns as i64,
                    ),
                )?;
                store(conn, item, Change::New)?;
                out.new += 1;
            }
            Some(d) if d.as_slice() != digest.as_slice() => {
                conn.execute(
                    "UPDATE sync_seen SET digest = ?3 WHERE feed = ?1 AND external_id = ?2",
                    (&lease.feed, &item.external_id, digest.as_slice()),
                )?;
                store(conn, item, Change::Changed)?;
                out.changed += 1;
            }
            Some(_) => out.unchanged += 1,
        }
    }
    out.caught_up = page.next_cursor.is_none();
    let cursor = page.next_cursor.as_ref().or(lease.cursor.as_ref());
    conn.execute(
        "UPDATE sync_feed SET cursor = ?2, caught_up = ?3, lease_until_ns = NULL,
             last_run_ns = ?4, last_error = NULL, pages = pages + 1, items = items + ?5
         WHERE feed = ?1",
        (
            &lease.feed,
            cursor,
            out.caught_up as i64,
            ctx.now_ns as i64,
            out.new as i64,
        ),
    )?;
    if out.new + out.changed > 0 {
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("sync.page")
                .record(&format!("sync_feed:{}", lease.feed))
                .after(format!("new:{};changed:{}", out.new, out.changed).as_bytes()),
        )?;
    }
    Ok(out)
}

/// Ends a run that couldn't fetch or store its page: the lease is released, the
/// cursor stays, and the error is kept for the status card.
pub fn fail(conn: &Connection, ctx: &Ctx, lease: &Lease, error: &str) -> CoreResult<()> {
    let error: String = error.chars().take(MAX_ERROR_CHARS).collect();
    conn.execute(
        "UPDATE sync_feed SET lease_until_ns = NULL, last_run_ns = ?3, last_error = ?4
         WHERE feed = ?1 AND lease_until_ns = ?2",
        (
            &lease.feed,
            lease.lease_until_ns as i64,
            ctx.now_ns as i64,
            error,
        ),
    )?;
    Ok(())
}

/// A feed's state, if it exists.
pub fn status(conn: &Connection, now_ns: u64, feed: &str) -> CoreResult<Option<FeedStatus>> {
    Ok(conn
        .query_row(
            "SELECT feed, cursor, caught_up, lease_until_ns, last_run_ns, last_error, pages, items
             FROM sync_feed WHERE feed = ?1",
            [feed],
            |r| {
                Ok(FeedStatus {
                    feed: r.get(0)?,
                    cursor: r.get(1)?,
                    caught_up: r.get::<_, i64>(2)? == 1,
                    running: r
                        .get::<_, Option<i64>>(3)?
                        .is_some_and(|t| t as u64 > now_ns),
                    last_run_ns: r.get::<_, Option<i64>>(4)?.map(|t| t as u64),
                    last_error: r.get(5)?,
                    pages: r.get::<_, i64>(6)? as u64,
                    items: r.get::<_, i64>(7)? as u64,
                })
            },
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::with_tx;

    const FEED: &str = "test:bank-account-1";

    fn ctx(now_ns: u64) -> Ctx {
        Ctx::system(now_ns)
    }

    /// A pretend provider: 7 transactions, 3 per page, cursor = index of the next one.
    fn provider(cursor: Option<&str>) -> Page {
        let all: Vec<Item> = (0..7)
            .map(|i| Item {
                external_id: format!("txn-{i}"),
                content: format!("amount:{}", 100 + i).into_bytes(),
            })
            .collect();
        let start: usize = cursor.map(|c| c.parse().unwrap()).unwrap_or(0);
        let end = (start + 3).min(all.len());
        Page {
            items: all[start..end].to_vec(),
            next_cursor: (end < all.len()).then(|| end.to_string()),
        }
    }

    /// The module's own table, standing in for bank transactions.
    fn stored(conn: &Connection) -> Vec<String> {
        let mut s = conn
            .prepare("SELECT external_id FROM test_txn ORDER BY external_id")
            .unwrap();
        s.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn db() -> Connection {
        let c = crate::test_db();
        c.execute_batch(
            "CREATE TABLE test_txn (external_id TEXT PRIMARY KEY, content BLOB) STRICT;",
        )
        .unwrap();
        c
    }

    fn insert(conn: &Connection, item: &Item, change: Change) -> CoreResult<()> {
        match change {
            Change::New => conn.execute(
                "INSERT INTO test_txn (external_id, content) VALUES (?1, ?2)",
                (&item.external_id, &item.content),
            )?,
            Change::Changed => conn.execute(
                "UPDATE test_txn SET content = ?2 WHERE external_id = ?1",
                (&item.external_id, &item.content),
            )?,
        };
        Ok(())
    }

    /// One timer run: begin, fetch, apply in a transaction (or fail).
    fn run(
        conn: &mut Connection,
        now: u64,
        break_after: Option<usize>,
    ) -> CoreResult<Option<Applied>> {
        let Some(lease) = begin(conn, &ctx(now), FEED)? else {
            return Ok(None);
        };
        let page = provider(lease.cursor.as_deref());
        let result = with_tx(conn, |tx| {
            let mut n = 0;
            apply(tx, &ctx(now), &lease, &page, |c, item, change| {
                if break_after == Some(n) {
                    return Err(CoreError::Invalid("interrupted".into()));
                }
                n += 1;
                insert(c, item, change)
            })
        });
        match result {
            Ok(a) => Ok(Some(a)),
            Err(e) => {
                fail(conn, &ctx(now), &lease, &e.to_string())?;
                Err(e)
            }
        }
    }

    #[test]
    fn pages_through_to_the_end_and_records_progress() {
        let mut c = db();
        let mut now = 1_000;
        let mut runs = 0;
        loop {
            let a = run(&mut c, now, None).unwrap().unwrap();
            runs += 1;
            now += 1_000;
            if a.caught_up {
                break;
            }
        }
        assert_eq!(runs, 3);
        assert_eq!(stored(&c).len(), 7);
        let s = status(&c, now, FEED).unwrap().unwrap();
        assert_eq!(
            (s.pages, s.items, s.caught_up, s.running),
            (3, 7, true, false)
        );
        assert_eq!(s.cursor.as_deref(), Some("6"), "keeps the last cursor");
    }

    /// Acceptance criterion: a sync interrupted mid-page resumes from the saved
    /// cursor on the next timer, without duplicates.
    #[test]
    fn an_interrupted_page_resumes_from_the_saved_cursor_without_duplicates() {
        let mut c = db();
        run(&mut c, 1_000, None).unwrap(); // page 1: txn-0..2
                                           // Page 2 breaks after storing one item: the whole page rolls back.
        assert!(run(&mut c, 2_000, Some(1)).is_err());
        assert_eq!(stored(&c).len(), 3, "nothing from the broken page was kept");
        let s = status(&c, 2_000, FEED).unwrap().unwrap();
        assert_eq!(s.cursor.as_deref(), Some("3"), "cursor did not move");
        assert_eq!(s.last_error.as_deref(), Some("invalid: interrupted"));
        assert!(!s.running);
        // The next timer fetches page 2 again and finishes.
        let a = run(&mut c, 3_000, None).unwrap().unwrap();
        assert_eq!((a.new, a.unchanged), (3, 0));
        run(&mut c, 4_000, None).unwrap();
        let ids = stored(&c);
        assert_eq!(ids.len(), 7);
        let mut unique = ids.clone();
        unique.dedup();
        assert_eq!(unique, ids, "no duplicates");
        assert_eq!(status(&c, 4_000, FEED).unwrap().unwrap().last_error, None);
    }

    /// A run that dies without reporting (a trap or an upgrade during the outcall)
    /// keeps the lease until it expires; then the next run starts from the cursor.
    #[test]
    fn a_dead_run_blocks_until_its_lease_expires() {
        let mut c = db();
        run(&mut c, 1_000, None).unwrap();
        let dead = begin(&c, &ctx(2_000), FEED).unwrap().unwrap();
        assert_eq!(dead.cursor.as_deref(), Some("3"));
        assert_eq!(run(&mut c, 3_000, None).unwrap(), None, "lease still held");
        let later = 2_000 + LEASE_NS;
        let a = run(&mut c, later, None).unwrap().unwrap();
        assert_eq!(a.new, 3);
        // The dead run can't apply its page afterwards.
        let page = provider(dead.cursor.as_deref());
        let late = with_tx(&mut c, |tx| {
            apply(tx, &ctx(later + 1), &dead, &page, insert)
        });
        assert!(matches!(late, Err(CoreError::Invalid(_))));
        assert_eq!(stored(&c).len(), 6);
    }

    #[test]
    fn replays_are_skipped_and_edits_are_passed_on() {
        let mut c = db();
        let lease = begin(&c, &ctx(1), FEED).unwrap().unwrap();
        let page = provider(None);
        with_tx(&mut c, |tx| apply(tx, &ctx(1), &lease, &page, insert)).unwrap();
        // The provider sends page 1 again with one edited item and no next page.
        let lease = begin(&c, &ctx(2), FEED).unwrap().unwrap();
        let mut again = provider(None);
        again.items[1].content = b"amount:999".to_vec();
        again.next_cursor = None;
        let a = with_tx(&mut c, |tx| apply(tx, &ctx(2), &lease, &again, insert)).unwrap();
        assert_eq!(
            (a.new, a.changed, a.unchanged, a.caught_up),
            (0, 1, 2, true)
        );
        let content: Vec<u8> = c
            .query_row(
                "SELECT content FROM test_txn WHERE external_id = 'txn-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(content, b"amount:999");
        assert_eq!(
            status(&c, 3, FEED).unwrap().unwrap().cursor.as_deref(),
            Some("3"),
            "no next cursor keeps the saved one"
        );
    }

    #[test]
    fn bad_names_and_ids_are_refused() {
        let mut c = db();
        assert!(begin(&c, &ctx(1), "").is_err());
        let lease = begin(&c, &ctx(1), FEED).unwrap().unwrap();
        let page = Page {
            items: vec![Item {
                external_id: String::new(),
                content: vec![],
            }],
            next_cursor: None,
        };
        assert!(with_tx(&mut c, |tx| apply(tx, &ctx(1), &lease, &page, insert)).is_err());
    }
}
