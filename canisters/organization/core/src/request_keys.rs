//! Safe retries for money saves (#456, decision 0057).
//!
//! The browser makes a random key for each save and sends it again if it has
//! to retry (a dropped connection, a second tap after an error). When the same
//! person sends the same method with the same request and key within 24 hours,
//! the first reply comes back and nothing is saved twice. A different request
//! under the same key is a new save (it replaces the remembered one), so a key
//! can never return a reply for something the person didn't ask for.
//!
//! Keys are per person: one person's key never matches another's. The reply is
//! stored as the bytes the canister returned (Candid) and kept 24 hours; the
//! hourly timer deletes older ones.

use crate::{CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// How long a key is remembered.
pub const KEEP_NS: u64 = 24 * 60 * 60 * 1_000_000_000;
/// Shortest and longest key accepted (the browser sends a UUID).
pub const MIN_LEN: usize = 16;
pub const MAX_LEN: usize = 64;

/// Checks a key's shape: 16 to 64 letters, digits, `-` or `_`.
pub fn check(key: &str) -> CoreResult<()> {
    let ok = (MIN_LEN..=MAX_LEN).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(CoreError::Invalid(
            "the request key is 16 to 64 letters, digits, - or _".into(),
        ))
    }
}

/// The reply remembered for this person's `key`, if it was for the same
/// method and request and is under 24 hours old.
pub fn replay(
    conn: &Connection,
    ctx: &Ctx,
    key: &str,
    method: &str,
    digest: &[u8],
) -> CoreResult<Option<Vec<u8>>> {
    check(key)?;
    let since = ctx.now_ns.saturating_sub(KEEP_NS) as i64;
    Ok(conn
        .query_row(
            "SELECT reply FROM request_key
              WHERE actor = ?1 AND request_key = ?2 AND method = ?3 AND digest = ?4
                AND at_ns > ?5",
            (&ctx.actor, key, method, digest, since),
            |r| r.get(0),
        )
        .optional()?)
}

/// Remembers the reply to this person's `key`.
pub fn remember(
    conn: &Connection,
    ctx: &Ctx,
    key: &str,
    method: &str,
    digest: &[u8],
    reply: &[u8],
) -> CoreResult<()> {
    check(key)?;
    conn.execute(
        "INSERT OR REPLACE INTO request_key (actor, request_key, method, digest, reply, at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        (&ctx.actor, key, method, digest, reply, ctx.now_ns as i64),
    )?;
    Ok(())
}

/// Forgets keys over 24 hours old (hourly timer). Returns how many went.
pub fn sweep(conn: &Connection, now_ns: u64) -> CoreResult<usize> {
    Ok(conn.execute(
        "DELETE FROM request_key WHERE at_ns <= ?1",
        (now_ns.saturating_sub(KEEP_NS) as i64,),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    const KEY: &str = "0b6f2c1e-8a4d-4f7b-9c3e-1d2a5b6c7d8e";

    #[test]
    fn the_same_request_and_key_replays_and_anything_else_is_new() {
        let s = sample();
        let me = ctx(OWNER);
        assert_eq!(replay(&s.conn, &me, KEY, "pay", b"d1").unwrap(), None);
        remember(&s.conn, &me, KEY, "pay", b"d1", b"reply-1").unwrap();
        assert_eq!(
            replay(&s.conn, &me, KEY, "pay", b"d1").unwrap(),
            Some(b"reply-1".to_vec())
        );
        // Another request, method or person under the same key: not a replay.
        assert_eq!(replay(&s.conn, &me, KEY, "pay", b"d2").unwrap(), None);
        assert_eq!(replay(&s.conn, &me, KEY, "bill", b"d1").unwrap(), None);
        assert_eq!(
            replay(&s.conn, &ctx(ACCOUNTANT), KEY, "pay", b"d1").unwrap(),
            None
        );
        // After 24 hours it is forgotten, and the sweep deletes it.
        let later = Ctx {
            actor: me.actor.clone(),
            now_ns: me.now_ns + KEEP_NS,
        };
        assert_eq!(replay(&s.conn, &later, KEY, "pay", b"d1").unwrap(), None);
        assert_eq!(sweep(&s.conn, me.now_ns + KEEP_NS).unwrap(), 1);
    }

    #[test]
    fn keys_must_look_like_keys() {
        assert!(check(KEY).is_ok());
        assert!(check("short").is_err());
        assert!(check(&"a".repeat(65)).is_err());
        assert!(check("has spaces in it, quite long").is_err());
    }
}
