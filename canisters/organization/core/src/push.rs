//! Phone notifications by web push (#487, decision 0064).
//!
//! A person turns notifications on per phone (Me, Reminders). The browser gives a
//! subscription: an address at its push service (Google, Mozilla, Apple or
//! Microsoft) and two keys. Shift reminders and the "Still working?" nudge then
//! queue one notification per phone in [`notify`]; the canister's timer takes the
//! due ones ([`due`]), builds each request ([`prepare`]) and sends it with an
//! HTTPS outcall, then records the answer ([`record`]).
//!
//! - Content is encrypted to the phone (RFC 8291, `aes128gcm`): the push service
//!   can't read it.
//! - Each request is signed with the app's VAPID key (RFC 8292, ES256). The key is
//!   made in the canister from `raw_rand` on first use ([`ensure_key`]); its
//!   private half is never returned.
//! - Tasks and email keep going as before: a push is an extra nudge, never the
//!   only one.

use crate::{access, audit, people, CoreError, CoreResult, Ctx};
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use hkdf::Hkdf;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

/// Phones per person; saving a sixth drops the oldest.
pub const MAX_DEVICES: usize = 5;
/// Tries per notification (the first send and up to three retries).
pub const MAX_ATTEMPTS: i64 = 4;
/// How long the push service keeps a notification for a phone that is off, and
/// how long one waits here: a reminder an hour late is no use.
pub const TTL_SECS: u64 = 60 * 60;
/// Notifications waiting per person; more are dropped (a stuck phone can't pile up).
pub const MAX_WAITING: i64 = 20;
/// Record size in the `aes128gcm` header. One record holds the whole payload.
const RECORD_SIZE: u32 = 4096;
const MAX_TITLE: usize = 120;
const MAX_BODY: usize = 300;
const MAX_LABEL: usize = 60;
const MAX_ENDPOINT: usize = 1_000;
const NS_PER_SEC: u64 = 1_000_000_000;
/// Wait before each retry, by the tries so far.
const RETRY_SECS: [u64; 3] = [60, 5 * 60, 15 * 60];

/// The push services the app sends to. Anything else is refused, so a saved
/// "subscription" can't make the canister call an address of someone's choosing.
const HOSTS: &[&str] = &[
    "fcm.googleapis.com",
    "updates.push.services.mozilla.com",
    "web.push.apple.com",
];
const HOST_SUFFIXES: &[&str] = &[".push.apple.com", ".notify.windows.com"];

/// A phone the person turned notifications on for, as the browser gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscribe {
    pub endpoint: String,
    /// The phone's P-256 key, base64url (65 bytes uncompressed).
    pub p256dh: String,
    /// The phone's auth secret, base64url (16 bytes).
    pub auth: String,
    /// What the person calls it, such as "iPhone"; shown on Me.
    pub label: String,
}

/// A phone as the person sees it on Me.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: i64,
    pub label: String,
    /// The push service's host, such as `web.push.apple.com`.
    pub service: String,
    pub created_ns: u64,
    pub last_ok_ns: Option<u64>,
}

/// A notification due to be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub id: i64,
    pub endpoint: String,
    pub p256dh: Vec<u8>,
    pub auth: Vec<u8>,
    pub payload: String,
    pub attempts: i64,
}

/// One HTTPS request for the push service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Only people of this organization: anyone with access or a job here.
fn member(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty()
        && people::current_jobs_of(conn, &ctx.actor, ctx.now_ns)?.is_none()
    {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    Ok(())
}

/// The app's public key (base64url), for the browser's subscribe call, if made.
pub fn public_key(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<String>> {
    member(conn, ctx)?;
    Ok(stored_public(conn)?.map(|k| b64url(&k)))
}

fn stored_public(conn: &Connection) -> CoreResult<Option<Vec<u8>>> {
    Ok(conn
        .query_row("SELECT public FROM push_key WHERE id = 1", [], |r| r.get(0))
        .optional()?)
}

/// Makes the app's key from `seed` (32 random bytes) if there is none, and
/// returns the public half. A second call keeps the first key.
pub fn ensure_key(conn: &Connection, ctx: &Ctx, seed: &[u8; 32]) -> CoreResult<String> {
    member(conn, ctx)?;
    if let Some(k) = stored_public(conn)? {
        return Ok(b64url(&k));
    }
    let secret = secret_from(b"vapid", seed);
    let public = uncompressed(&secret);
    conn.execute(
        "INSERT INTO push_key (id, secret, public, created_ns) VALUES (1, ?1, ?2, ?3)",
        rusqlite::params![secret.to_bytes().as_slice(), &public, ctx.now_ns as i64],
    )?;
    Ok(b64url(&public))
}

/// The 65-byte uncompressed public point of `k`.
fn uncompressed(k: &SecretKey) -> Vec<u8> {
    k.public_key().to_sec1_point(false).as_bytes().to_vec()
}

/// A P-256 key from random bytes: hashed with a counter until it is a valid
/// scalar (all but a 2^-32 chance on the first try).
fn secret_from(purpose: &[u8], seed: &[u8; 32]) -> SecretKey {
    for i in 0u32.. {
        let mut h = Sha256::new();
        h.update(purpose);
        h.update(seed);
        h.update(i.to_be_bytes());
        if let Ok(k) = SecretKey::from_slice(&h.finalize()) {
            return k;
        }
    }
    unreachable!("a valid key turns up within a few tries")
}

/// The host of an allowed push-service address, or why it is refused.
fn service_host(endpoint: &str) -> CoreResult<&str> {
    let bad = || CoreError::Invalid("that isn't a phone notification address".into());
    if endpoint.len() > MAX_ENDPOINT
        || endpoint
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(bad());
    }
    let rest = endpoint.strip_prefix("https://").ok_or_else(bad)?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.contains(['@', ':', '?', '#']) || rest.len() == host.len() {
        return Err(bad());
    }
    let ok = HOSTS.contains(&host)
        || HOST_SUFFIXES
            .iter()
            .any(|s| host.len() > s.len() && host.ends_with(s));
    if ok {
        Ok(host)
    } else {
        Err(bad())
    }
}

/// Saves (or refreshes) the caller's phone. The same address saved again, even by
/// someone else signing in on that phone, now belongs to the caller.
pub fn subscribe(conn: &Connection, ctx: &Ctx, s: &Subscribe) -> CoreResult<i64> {
    member(conn, ctx)?;
    service_host(&s.endpoint)?;
    let key = b64url_decode(&s.p256dh)
        .filter(|k| k.len() == 65 && PublicKey::from_sec1_bytes(k).is_ok())
        .ok_or_else(|| CoreError::Invalid("the phone's key isn't valid".into()))?;
    let auth = b64url_decode(&s.auth)
        .filter(|a| a.len() == 16)
        .ok_or_else(|| CoreError::Invalid("the phone's secret isn't valid".into()))?;
    let label = s.label.trim();
    if label.chars().count() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "name the phone in {MAX_LABEL} characters or fewer"
        )));
    }
    let label = if label.is_empty() { "Phone" } else { label };
    let id: i64 = conn.query_row(
        "INSERT INTO push_subscription (principal, endpoint, p256dh, auth, label, created_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (endpoint) DO UPDATE SET principal = excluded.principal,
             p256dh = excluded.p256dh, auth = excluded.auth, label = excluded.label,
             created_ns = excluded.created_ns
         RETURNING id",
        rusqlite::params![&ctx.actor, &s.endpoint, key, auth, label, ctx.now_ns as i64],
        |r| r.get(0),
    )?;
    // Keep the newest few.
    let old: Vec<i64> = {
        let mut stmt = conn.prepare_cached(
            "SELECT id FROM push_subscription WHERE principal = ?1
             ORDER BY created_ns DESC, id DESC LIMIT -1 OFFSET ?2",
        )?;
        let rows = stmt
            .query_map(rusqlite::params![&ctx.actor, MAX_DEVICES as i64], |r| {
                r.get(0)
            })?
            .collect::<Result<_, _>>()?;
        rows
    };
    for o in old {
        drop_subscription(conn, o)?;
    }
    Ok(id)
}

fn drop_subscription(conn: &Connection, id: i64) -> CoreResult<()> {
    conn.execute("DELETE FROM push_outbox WHERE subscription_id = ?1", [id])?;
    conn.execute("DELETE FROM push_subscription WHERE id = ?1", [id])?;
    Ok(())
}

/// Turns notifications off for the caller's phone with this address. False if it
/// wasn't theirs or wasn't saved.
pub fn unsubscribe(conn: &Connection, ctx: &Ctx, endpoint: &str) -> CoreResult<bool> {
    member(conn, ctx)?;
    let id: Option<i64> = conn
        .query_row(
            "SELECT id FROM push_subscription WHERE endpoint = ?1 AND principal = ?2",
            rusqlite::params![endpoint, &ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    match id {
        Some(id) => drop_subscription(conn, id).map(|_| true),
        None => Ok(false),
    }
}

/// Removes one of the caller's phones by its id (from [`devices`]).
pub fn remove_device(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<bool> {
    member(conn, ctx)?;
    let mine: Option<i64> = conn
        .query_row(
            "SELECT id FROM push_subscription WHERE id = ?1 AND principal = ?2",
            rusqlite::params![id, &ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    match mine {
        Some(id) => drop_subscription(conn, id).map(|_| true),
        None => Ok(false),
    }
}

/// The caller's phones, newest first.
pub fn devices(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Device>> {
    member(conn, ctx)?;
    let mut stmt = conn.prepare_cached(
        "SELECT id, label, endpoint, created_ns, last_ok_ns FROM push_subscription
         WHERE principal = ?1 ORDER BY created_ns DESC, id DESC",
    )?;
    let rows = stmt
        .query_map([&ctx.actor], |r| {
            let endpoint: String = r.get(2)?;
            Ok(Device {
                id: r.get(0)?,
                label: r.get(1)?,
                service: service_host(&endpoint).unwrap_or_default().to_string(),
                created_ns: r.get::<_, i64>(3)? as u64,
                last_ok_ns: r.get::<_, Option<i64>>(4)?.map(|v| v as u64),
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max - 1).collect();
        out.push('…');
        out
    }
}

/// Queues a notification to every phone of `principal`. `url` is the app page a
/// tap opens. Returns how many were queued (0 for someone with no phones).
pub fn notify(
    conn: &Connection,
    now_ns: u64,
    principal: &str,
    title: &str,
    body: &str,
    url: &str,
) -> CoreResult<u32> {
    let waiting: i64 = conn.query_row(
        "SELECT count(*) FROM push_outbox o JOIN push_subscription s ON s.id = o.subscription_id
         WHERE s.principal = ?1",
        [principal],
        |r| r.get(0),
    )?;
    if waiting >= MAX_WAITING {
        return Ok(0);
    }
    let payload = serde_json::json!({
        "title": clip(title, MAX_TITLE),
        "body": clip(body, MAX_BODY),
        "url": if url.starts_with('/') && !url.starts_with("//") { url } else { "/" },
    })
    .to_string();
    let n = conn.execute(
        "INSERT INTO push_outbox (subscription_id, payload, created_ns, due_ns)
         SELECT id, ?2, ?3, ?3 FROM push_subscription WHERE principal = ?1",
        rusqlite::params![principal, payload, now_ns as i64],
    )?;
    Ok(n as u32)
}

/// A test notification to the caller's own phones ("Send a test" on Me). Returns
/// how many were queued.
pub fn test(conn: &Connection, ctx: &Ctx) -> CoreResult<u32> {
    member(conn, ctx)?;
    notify(
        conn,
        ctx.now_ns,
        &ctx.actor,
        "Business OS notifications are on",
        "Shift reminders will show up here.",
        "/today",
    )
}

/// When the next notification is due, if any.
pub fn next_due_ns(conn: &Connection) -> CoreResult<Option<u64>> {
    let v: Option<i64> = conn.query_row("SELECT min(due_ns) FROM push_outbox", [], |r| r.get(0))?;
    Ok(v.map(|v| v as u64))
}

/// Up to `limit` notifications due now. Ones older than [`TTL_SECS`] are dropped
/// instead: they would arrive too late to help.
pub fn due(conn: &Connection, now_ns: u64, limit: u32) -> CoreResult<Vec<Due>> {
    conn.execute(
        "DELETE FROM push_outbox WHERE created_ns < ?1",
        [now_ns.saturating_sub(TTL_SECS * NS_PER_SEC) as i64],
    )?;
    let mut stmt = conn.prepare_cached(
        "SELECT o.id, s.endpoint, s.p256dh, s.auth, o.payload, o.attempts
         FROM push_outbox o JOIN push_subscription s ON s.id = o.subscription_id
         WHERE o.due_ns <= ?1 ORDER BY o.due_ns, o.id LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(rusqlite::params![now_ns as i64, limit], |r| {
            Ok(Due {
                id: r.get(0)?,
                endpoint: r.get(1)?,
                p256dh: r.get(2)?,
                auth: r.get(3)?,
                payload: r.get(4)?,
                attempts: r.get(5)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

/// The request for one notification. `seed` is fresh randomness for this message
/// (the one-time key and salt); `subject` is the contact the push service may use
/// (`mailto:` or the app's `https://` address).
pub fn prepare(
    conn: &Connection,
    d: &Due,
    now_ns: u64,
    seed: &[u8; 32],
    subject: &str,
) -> CoreResult<Prepared> {
    let host = service_host(&d.endpoint)?;
    let secret: Vec<u8> = conn
        .query_row("SELECT secret FROM push_key WHERE id = 1", [], |r| r.get(0))
        .optional()?
        .ok_or_else(|| CoreError::Invalid("phone notifications aren't set up".into()))?;
    let vapid = SecretKey::from_slice(&secret)
        .map_err(|_| CoreError::Invalid("the notification key is damaged".into()))?;
    let ua: [u8; 65] = d
        .p256dh
        .as_slice()
        .try_into()
        .map_err(|_| CoreError::Invalid("the phone's key isn't valid".into()))?;
    let auth: [u8; 16] = d
        .auth
        .as_slice()
        .try_into()
        .map_err(|_| CoreError::Invalid("the phone's secret isn't valid".into()))?;
    let eph = secret_from(b"push-ephemeral", seed);
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&Sha256::digest([b"push-salt".as_slice(), seed].concat())[..16]);
    let body = encrypt(&ua, &auth, &eph, &salt, d.payload.as_bytes())?;
    let jwt = vapid_jwt(&vapid, &format!("https://{host}"), now_ns, subject);
    let k = b64url(&uncompressed(&vapid));
    Ok(Prepared {
        url: d.endpoint.clone(),
        headers: vec![
            ("content-encoding".into(), "aes128gcm".into()),
            ("content-type".into(), "application/octet-stream".into()),
            ("ttl".into(), TTL_SECS.to_string()),
            ("urgency".into(), "high".into()),
            ("authorization".into(), format!("vapid t={jwt}, k={k}")),
        ],
        body,
    })
}

/// RFC 8291 message encryption: the `aes128gcm` body (header and one record) for
/// the phone's key `ua` and secret `auth`, using the one-time key `eph` and `salt`.
pub fn encrypt(
    ua: &[u8; 65],
    auth: &[u8; 16],
    eph: &SecretKey,
    salt: &[u8; 16],
    plaintext: &[u8],
) -> CoreResult<Vec<u8>> {
    let bad = || CoreError::Invalid("the phone's key isn't valid".into());
    let ua_key = PublicKey::from_sec1_bytes(ua).map_err(|_| bad())?;
    let as_pub = uncompressed(eph);
    let shared = eph.diffie_hellman(&ua_key);
    // IKM = HKDF(auth, ecdh, "WebPush: info" 0x00 ua as, 32)
    let mut key_info = Vec::with_capacity(14 + 130);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(ua);
    key_info.extend_from_slice(&as_pub);
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(auth), shared.raw_secret_bytes().as_slice())
        .expand(&key_info, &mut ikm)
        .map_err(|_| bad())?;
    let prk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    let mut nonce = [0u8; 12];
    prk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| bad())?;
    prk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .map_err(|_| bad())?;
    // One record: the payload then the last-record delimiter.
    let mut padded = Vec::with_capacity(plaintext.len() + 1);
    padded.extend_from_slice(plaintext);
    padded.push(2);
    if padded.len() + 16 > RECORD_SIZE as usize {
        return Err(CoreError::Invalid("the notification is too long".into()));
    }
    let sealed = Aes128Gcm::new_from_slice(&cek)
        .map_err(|_| bad())?
        .encrypt(Nonce::from_slice(&nonce), padded.as_slice())
        .map_err(|_| bad())?;
    let mut out = Vec::with_capacity(86 + sealed.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    out.push(as_pub.len() as u8);
    out.extend_from_slice(&as_pub);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// RFC 8292 VAPID token: an ES256 JWT for the push service `aud`, good for 12
/// hours (the most services accept is 24).
pub fn vapid_jwt(key: &SecretKey, aud: &str, now_ns: u64, subject: &str) -> String {
    let header = b64url(br#"{"typ":"JWT","alg":"ES256"}"#);
    let claims = serde_json::json!({
        "aud": aud,
        "exp": now_ns / NS_PER_SEC + 12 * 60 * 60,
        "sub": subject,
    })
    .to_string();
    let signing_input = format!("{header}.{}", b64url(claims.as_bytes()));
    let sig: Signature = SigningKey::from(key).sign(signing_input.as_bytes());
    format!("{signing_input}.{}", b64url(&sig.to_bytes()))
}

/// What the push service answered, or `None` when the call itself failed.
/// Sent: done. Gone (404, 410): the phone turned notifications off or was reset,
/// so its subscription is removed. Busy (429, 5xx, no answer): tried again later,
/// up to [`MAX_ATTEMPTS`]. Anything else is a request the service won't take, so
/// it is dropped rather than retried.
pub fn record(conn: &Connection, id: i64, status: Option<u16>, now_ns: u64) -> CoreResult<()> {
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT subscription_id, attempts FROM push_outbox WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((sub, attempts)) = row else {
        return Ok(());
    };
    match status {
        Some(200..=299) => {
            conn.execute("DELETE FROM push_outbox WHERE id = ?1", [id])?;
            conn.execute(
                "UPDATE push_subscription SET last_ok_ns = ?1 WHERE id = ?2",
                rusqlite::params![now_ns as i64, sub],
            )?;
        }
        Some(404 | 410) => drop_subscription(conn, sub)?,
        None | Some(429 | 500..=599) if attempts + 1 < MAX_ATTEMPTS => {
            let wait = RETRY_SECS[(attempts as usize).min(RETRY_SECS.len() - 1)];
            conn.execute(
                "UPDATE push_outbox SET attempts = attempts + 1, due_ns = ?1 WHERE id = ?2",
                rusqlite::params![now_ns.saturating_add(wait * NS_PER_SEC) as i64, id],
            )?;
        }
        _ => {
            conn.execute("DELETE FROM push_outbox WHERE id = ?1", [id])?;
        }
    }
    Ok(())
}

/// Drops one notification that couldn't be built (the key is missing, say), so
/// it isn't picked up again.
pub fn drop_due(conn: &Connection, id: i64) -> CoreResult<()> {
    conn.execute("DELETE FROM push_outbox WHERE id = ?1", [id])?;
    Ok(())
}

/// Base64url without padding, as web push writes keys and tokens.
pub fn b64url(data: &[u8]) -> String {
    crate::age::b64(data).replace('+', "-").replace('/', "_")
}

/// Reads base64url (padding allowed), or `None` for anything else.
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    if s.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
