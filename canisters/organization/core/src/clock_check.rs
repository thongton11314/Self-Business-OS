//! Clock-in check (#444, decision 0055): stops people clocking in for each other.
//!
//! A place may ask each clock-in to be confirmed in one of two ways:
//!
//! - **Passkey**: the person's own phone signs a one-time challenge after Face ID
//!   or a fingerprint (WebAuthn, ES256 with user verification). Only the public
//!   key is kept here; nothing about the face or finger leaves the phone.
//! - **Photo**: a small front-camera photo, kept 30 days for the managers of the
//!   place, HR, the owner and the person, then deleted. No face matching.
//!
//! A missed or failed check never blocks the clock-in (nobody loses pay because a
//! phone misbehaves): the entry is marked "not checked" with the reason, for the
//! manager to look at.

use crate::access::{self, cap};
use crate::{audit, CoreError, CoreResult, Ctx};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};

pub const CHALLENGE_BYTES: usize = 32;
/// A challenge is good for five minutes, once.
pub const CHALLENGE_TTL_NS: u64 = 5 * 60 * 1_000_000_000;
/// Open challenges one person may hold (stops a script filling the table).
pub const MAX_OPEN_CHALLENGES: i64 = 10;
/// Passkeys one person may have (phones they've used).
pub const MAX_PASSKEYS: i64 = 10;
pub const MAX_CREDENTIAL_ID: usize = 1023;
pub const MAX_CLIENT_DATA: usize = 2048;
pub const MAX_AUTH_DATA: usize = 1024;
/// The browser shrinks the photo to about 30 KB; this leaves room.
pub const MAX_PHOTO_BYTES: usize = 60 * 1024;
/// Photos are deleted this long after they were taken.
pub const PHOTO_KEEP_NS: u64 = 30 * 24 * 3_600 * 1_000_000_000;
pub const MAX_REASON_LEN: usize = 120;

/// What a place asks for at clock-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Passkey,
    Photo,
}

impl Mode {
    fn key(self) -> Option<&'static str> {
        match self {
            Mode::Off => None,
            Mode::Passkey => Some("passkey"),
            Mode::Photo => Some("photo"),
        }
    }
    fn from_key(k: &str) -> Mode {
        match k {
            "passkey" => Mode::Passkey,
            "photo" => Mode::Photo,
            _ => Mode::Off,
        }
    }
}

/// How a clock-in was checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The place doesn't check.
    None,
    Passkey,
    Photo,
    Unchecked,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::None => "none",
            Kind::Passkey => "passkey",
            Kind::Photo => "photo",
            Kind::Unchecked => "unchecked",
        }
    }
    pub fn from_key(k: &str) -> Kind {
        match k {
            "passkey" => Kind::Passkey,
            "photo" => Kind::Photo,
            "unchecked" => Kind::Unchecked,
            _ => Kind::None,
        }
    }
}

/// The phone's answer to a passkey request (WebAuthn assertion).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assertion {
    pub credential_id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub client_data_json: Vec<u8>,
    /// DER-encoded ECDSA signature.
    pub signature: Vec<u8>,
}

/// What the phone sends with a clock-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    Passkey(Assertion),
    Photo(Vec<u8>),
    /// The person skipped the check, with the phone's reason ("no screen lock").
    Skipped(String),
}

/// A new passkey (WebAuthn registration). The public key is the browser's
/// `getPublicKey()`: SubjectPublicKeyInfo DER for a P-256 key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewPasskey {
    pub credential_id: Vec<u8>,
    pub public_key_spki: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub client_data_json: Vec<u8>,
}

/// The check result recorded with a clock-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub kind: Kind,
    pub new_device: bool,
    pub reason: Option<String>,
    pub photo: Option<Vec<u8>>,
}

impl Outcome {
    fn none() -> Self {
        Outcome {
            kind: Kind::None,
            new_device: false,
            reason: None,
            photo: None,
        }
    }
    fn unchecked(reason: &str) -> Self {
        Outcome {
            kind: Kind::Unchecked,
            new_device: false,
            reason: Some(reason.chars().take(MAX_REASON_LEN).collect()),
            photo: None,
        }
    }
}

// ---------------------------------------------------------------- settings

/// The check a place asks for: its own setting or the nearest ancestor's.
pub fn mode_at(conn: &Connection, place: i64) -> CoreResult<Mode> {
    for node in access::ancestors(conn, place)? {
        let m: Option<String> = conn
            .query_row(
                "SELECT mode FROM clock_check_place WHERE place_id = ?1",
                [node],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(m) = m {
            return Ok(Mode::from_key(&m));
        }
    }
    Ok(Mode::Off)
}

/// Every place with its own setting.
pub fn settings(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<(i64, Mode)>> {
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied("needs a role in this business".into()));
    }
    let mut stmt =
        conn.prepare_cached("SELECT place_id, mode FROM clock_check_place ORDER BY place_id")?;
    let rows = stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, Mode::from_key(&r.get::<_, String>(1)?)))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Turns the check on or off at a place (owner or admin: `org.manage`). A place
/// below a checked one follows it unless it has its own setting.
pub fn set_mode(conn: &Connection, ctx: &Ctx, place: i64, mode: Mode) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, place)?;
    let before: Option<String> = conn
        .query_row(
            "SELECT mode FROM clock_check_place WHERE place_id = ?1",
            [place],
            |r| r.get(0),
        )
        .optional()?;
    match mode.key() {
        None => {
            conn.execute("DELETE FROM clock_check_place WHERE place_id = ?1", [place])?;
        }
        Some(k) => {
            conn.execute(
                "INSERT INTO clock_check_place (place_id, mode, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (place_id) DO UPDATE SET mode = ?2, updated_by = ?3, updated_at_ns = ?4",
                rusqlite::params![place, k, &ctx.actor, ctx.now_ns as i64],
            )?;
        }
    }
    let mut e = audit::Event::ok("time.clock_check")
        .node(place)
        .record(&format!("node:{place}"))
        .after(mode.key().unwrap_or("off").as_bytes());
    if let Some(b) = before {
        e = e.before(b.as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

// ---------------------------------------------------------------- challenges

/// Keeps a new one-time challenge for the person. `random` comes from the
/// management canister; the phone gets it back as the WebAuthn challenge.
pub fn new_challenge(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    register: bool,
    random: [u8; CHALLENGE_BYTES],
) -> CoreResult<Vec<u8>> {
    conn.execute(
        "DELETE FROM clock_challenge WHERE expires_at_ns <= ?1",
        [ctx.now_ns as i64],
    )?;
    let open: i64 = conn.query_row(
        "SELECT count(*) FROM clock_challenge WHERE person_id = ?1",
        [person],
        |r| r.get(0),
    )?;
    if open >= MAX_OPEN_CHALLENGES {
        return Err(CoreError::Invalid(
            "too many check requests; wait a few minutes and try again".into(),
        ));
    }
    conn.execute(
        "INSERT INTO clock_challenge (digest, person_id, purpose, expires_at_ns)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![
            Sha256::digest(random).to_vec(),
            person,
            if register { "register" } else { "clock_in" },
            (ctx.now_ns + CHALLENGE_TTL_NS) as i64
        ],
    )?;
    Ok(random.to_vec())
}

/// A challenge for the caller: to set up a passkey (`register`) or to clock in.
pub fn challenge(
    conn: &Connection,
    ctx: &Ctx,
    register: bool,
    random: [u8; CHALLENGE_BYTES],
) -> CoreResult<Vec<u8>> {
    let person = crate::time::caller_person(conn, ctx)?;
    new_challenge(conn, ctx, person, register, random)
}

/// Keeps a passkey the caller just set up on their phone.
pub fn register_mine(
    conn: &Connection,
    ctx: &Ctx,
    k: &NewPasskey,
    origins: &[String],
) -> CoreResult<()> {
    let person = crate::time::caller_person(conn, ctx)?;
    register(conn, ctx, person, k, origins)
}

/// Takes the challenge the phone signed, once. Errors say what was wrong.
fn take_challenge(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    register: bool,
    challenge: &[u8],
) -> Result<(), &'static str> {
    let digest = Sha256::digest(challenge).to_vec();
    let found: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT person_id, purpose, expires_at_ns FROM clock_challenge WHERE digest = ?1",
            [&digest],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|_| "the check couldn't be read")?;
    let Some((who, purpose, expires)) = found else {
        return Err("the check was already used or never asked for");
    };
    let _ = conn.execute("DELETE FROM clock_challenge WHERE digest = ?1", [&digest]);
    if who != person || purpose != if register { "register" } else { "clock_in" } {
        return Err("the check was for something else");
    }
    if (expires as u64) <= ctx.now_ns {
        return Err("the check took more than 5 minutes");
    }
    Ok(())
}

// ---------------------------------------------------------------- WebAuthn

/// The parts of the browser's clientDataJSON we check.
struct ClientData {
    kind: String,
    challenge: Vec<u8>,
    origin: String,
}

fn client_data(json: &[u8]) -> Result<ClientData, &'static str> {
    if json.len() > MAX_CLIENT_DATA {
        return Err("the phone's answer is too long");
    }
    let v: serde_json::Value =
        serde_json::from_slice(json).map_err(|_| "the phone's answer isn't readable")?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    if v.get("crossOrigin").and_then(|x| x.as_bool()) == Some(true) {
        return Err("the check came from inside another site");
    }
    Ok(ClientData {
        kind: s("type").ok_or("the phone's answer has no type")?,
        challenge: base64url(&s("challenge").ok_or("the phone's answer has no challenge")?)
            .ok_or("the phone's answer has a bad challenge")?,
        origin: s("origin").ok_or("the phone's answer has no address")?,
    })
}

fn base64url(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.trim_end_matches('=').bytes() {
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

/// The app's host for a browser origin, if the origin is one of this install's
/// addresses. `origins` is empty on a local replica, which allows localhost.
fn rp_for(origin: &str, origins: &[String]) -> Option<String> {
    if origins.iter().any(|o| o == origin) {
        if let Some(host) = origin.strip_prefix("https://") {
            return Some(host.to_string());
        }
        // A local test address (`http://localhost:4173`): the browser's RP ID is
        // the host without the port.
        return origin
            .strip_prefix("http://localhost:")
            .map(|_| "localhost".to_string());
    }
    if origins.is_empty() {
        for local in ["http://localhost:", "https://localhost:"] {
            if origin.starts_with(local) {
                return Some("localhost".into());
            }
        }
        if let Some(h) = origin
            .strip_prefix("http://")
            .and_then(|h| h.split(':').next())
            .filter(|h| h.ends_with(".localhost"))
        {
            return Some(h.to_string());
        }
    }
    None
}

/// rpIdHash, flags and signature counter from authenticatorData.
fn auth_data(data: &[u8], rp_id: &str) -> Result<u32, &'static str> {
    if data.len() < 37 || data.len() > MAX_AUTH_DATA {
        return Err("the phone's answer is the wrong size");
    }
    if data[..32] != Sha256::digest(rp_id.as_bytes())[..] {
        return Err("the check was for another address");
    }
    let flags = data[32];
    if flags & 0x01 == 0 {
        return Err("the phone didn't confirm someone was there");
    }
    if flags & 0x04 == 0 {
        return Err("the phone didn't check a face, finger or screen lock");
    }
    Ok(u32::from_be_bytes([data[33], data[34], data[35], data[36]]))
}

/// A P-256 public key from SubjectPublicKeyInfo DER, as 65 uncompressed bytes.
fn p256_spki(spki: &[u8]) -> Result<Vec<u8>, &'static str> {
    // SEQUENCE { SEQUENCE { id-ecPublicKey, prime256v1 }, BIT STRING 04||X||Y }
    const PREFIX: [u8; 26] = [
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
        0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    if spki.len() != 91 || spki[..26] != PREFIX {
        return Err("this phone's key type isn't supported");
    }
    let point = spki[26..].to_vec();
    VerifyingKey::from_sec1_bytes(&point).map_err(|_| "this phone's key isn't valid")?;
    Ok(point)
}

fn verify_sig(public_key: &[u8], auth: &[u8], client_json: &[u8], der: &[u8]) -> bool {
    let Ok(key) = VerifyingKey::from_sec1_bytes(public_key) else {
        return false;
    };
    let Ok(sig) = Signature::from_der(der) else {
        return false;
    };
    let sig = sig.normalize_s().unwrap_or(sig);
    let mut msg = auth.to_vec();
    msg.extend_from_slice(&Sha256::digest(client_json));
    key.verify(&msg, &sig).is_ok()
}

// ---------------------------------------------------------------- passkeys

/// The credential ids of the person's passkeys, so the phone can ask for its own.
pub fn passkeys_of(conn: &Connection, person: i64) -> CoreResult<Vec<Vec<u8>>> {
    let mut stmt = conn.prepare_cached(
        "SELECT credential_id FROM clock_passkey WHERE person_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([person], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Keeps a passkey the person just set up on their phone. `origins` are this
/// install's app addresses.
pub fn register(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    k: &NewPasskey,
    origins: &[String],
) -> CoreResult<()> {
    let bad = |m: &str| CoreError::Invalid(m.into());
    if k.credential_id.is_empty() || k.credential_id.len() > MAX_CREDENTIAL_ID {
        return Err(bad("the phone's key id is the wrong size"));
    }
    let cd = client_data(&k.client_data_json).map_err(bad)?;
    if cd.kind != "webauthn.create" {
        return Err(bad("the phone's answer is for something else"));
    }
    take_challenge(conn, ctx, person, true, &cd.challenge).map_err(bad)?;
    let rp = rp_for(&cd.origin, origins).ok_or_else(|| bad("this address can't set up Face ID"))?;
    auth_data(&k.authenticator_data, &rp).map_err(bad)?;
    let point = p256_spki(&k.public_key_spki).map_err(bad)?;
    let have: i64 = conn.query_row(
        "SELECT count(*) FROM clock_passkey WHERE person_id = ?1",
        [person],
        |r| r.get(0),
    )?;
    if have >= MAX_PASSKEYS {
        return Err(bad(
            "you have set up Face ID on 10 phones already; ask your manager",
        ));
    }
    conn.execute(
        "INSERT INTO clock_passkey (person_id, credential_id, public_key, rp_id, extra, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (credential_id) DO NOTHING",
        rusqlite::params![
            person,
            &k.credential_id,
            &point,
            &rp,
            (have > 0) as i64,
            ctx.now_ns as i64
        ],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.passkey_register")
            .record(&format!("person:{person}"))
            .after(format!("{}|{}", have + 1, rp).as_bytes()),
    )
    .map(|_| ())
}

/// A stored passkey: id, person, public key, RP ID, extra phone, sign count, last used.
type StoredKey = (i64, i64, Vec<u8>, String, bool, i64, Option<i64>);

/// Checks a clock-in's passkey answer; an error says why it didn't pass.
fn check_assertion(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    a: &Assertion,
    origins: &[String],
) -> Result<bool, String> {
    let key: Option<StoredKey> = conn
        .query_row(
            "SELECT id, person_id, public_key, rp_id, extra, sign_count, last_used_ns
             FROM clock_passkey WHERE credential_id = ?1",
            [&a.credential_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get::<_, i64>(4)? != 0,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((key_id, owner, public_key, rp_id, extra, count, last_used)) = key else {
        return Err("this phone's Face ID isn't set up for you".into());
    };
    if owner != person {
        return Err("that Face ID belongs to someone else".into());
    }
    let cd = client_data(&a.client_data_json)?;
    if cd.kind != "webauthn.get" {
        return Err("the phone's answer is for something else".into());
    }
    take_challenge(conn, ctx, person, false, &cd.challenge)?;
    if rp_for(&cd.origin, origins).as_deref() != Some(rp_id.as_str()) {
        return Err("the check came from another address".into());
    }
    let new_count = auth_data(&a.authenticator_data, &rp_id)?;
    if !verify_sig(
        &public_key,
        &a.authenticator_data,
        &a.client_data_json,
        &a.signature,
    ) {
        return Err("the phone's signature didn't match".into());
    }
    // A counter that goes backwards means a copied key (phones that keep no
    // counter send 0 every time).
    if new_count != 0 && (new_count as i64) <= count {
        return Err("this phone's key may have been copied".into());
    }
    conn.execute(
        "UPDATE clock_passkey SET sign_count = ?1, last_used_ns = ?2 WHERE id = ?3",
        rusqlite::params![new_count as i64, ctx.now_ns as i64, key_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(extra && last_used.is_none())
}

/// The check result for a clock-in at `place`.
pub fn outcome(
    conn: &Connection,
    ctx: &Ctx,
    person: i64,
    place: i64,
    offline: bool,
    proof: Option<&Proof>,
    origins: &[String],
) -> CoreResult<Outcome> {
    let mode = mode_at(conn, place)?;
    if mode == Mode::Off {
        return Ok(Outcome::none());
    }
    if offline {
        return Ok(Outcome::unchecked("offline"));
    }
    Ok(match (mode, proof) {
        (_, None) => Outcome::unchecked("an older version of the app"),
        (_, Some(Proof::Skipped(why))) => {
            let why = why.trim();
            Outcome::unchecked(if why.is_empty() { "skipped" } else { why })
        }
        (Mode::Passkey, Some(Proof::Passkey(a))) => {
            match check_assertion(conn, ctx, person, a, origins) {
                Ok(new_device) => Outcome {
                    kind: Kind::Passkey,
                    new_device,
                    reason: None,
                    photo: None,
                },
                Err(why) => Outcome::unchecked(&why),
            }
        }
        (Mode::Photo, Some(Proof::Photo(bytes))) => match photo_ok(bytes) {
            Ok(()) => Outcome {
                kind: Kind::Photo,
                new_device: false,
                reason: None,
                photo: Some(bytes.clone()),
            },
            Err(why) => Outcome::unchecked(why),
        },
        (Mode::Passkey, Some(Proof::Photo(_))) => Outcome::unchecked("a photo instead of Face ID"),
        (Mode::Photo, Some(Proof::Passkey(_))) => Outcome::unchecked("Face ID instead of a photo"),
        (Mode::Off, _) => Outcome::none(),
    })
}

fn photo_ok(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_PHOTO_BYTES {
        return Err("the photo is the wrong size");
    }
    let jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let webp = bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    if !(jpeg || webp) {
        return Err("the photo isn't a picture");
    }
    Ok(())
}

/// Records a clock-in's check on its entry and keeps its photo.
pub fn record(conn: &Connection, ctx: &Ctx, entry: i64, o: &Outcome) -> CoreResult<()> {
    conn.execute(
        "UPDATE time_entry SET check_kind = ?1, check_new_device = ?2, check_reason = ?3
         WHERE id = ?4",
        rusqlite::params![o.kind.key(), o.new_device as i64, o.reason, entry],
    )?;
    if let Some(p) = &o.photo {
        conn.execute(
            "INSERT INTO clock_photo (entry_id, bytes, delete_at_ns) VALUES (?1, ?2, ?3)",
            rusqlite::params![entry, p, (ctx.now_ns + PHOTO_KEEP_NS) as i64],
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------- photos

/// A clock-in photo: for the person themselves, or someone with `time.read` at
/// its place (managers of the place, HR, the owner). Every view is audited.
pub fn photo(conn: &Connection, ctx: &Ctx, entry: i64) -> CoreResult<Vec<u8>> {
    let found: Option<(i64, Vec<u8>, i64)> = conn
        .query_row(
            "SELECT e.place_id, p.bytes, e.person_id FROM clock_photo p
             JOIN time_entry e ON e.id = p.entry_id WHERE p.entry_id = ?1 AND p.delete_at_ns > ?2",
            rusqlite::params![entry, ctx.now_ns as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((place, bytes, person)) = found else {
        return Err(CoreError::NotFound(format!("clock-in photo {entry}")));
    };
    let own: bool = conn
        .query_row(
            "SELECT 1 FROM person WHERE id = ?1 AND principal = ?2",
            rusqlite::params![person, &ctx.actor],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !own {
        access::authorize(conn, ctx, cap::TIME_READ, place)?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("time.photo_view")
            .node(place)
            .record(&format!("time_entry:{entry}")),
    )?;
    Ok(bytes)
}

/// Deletes photos older than 30 days, expired challenges and the Face ID keys
/// of people who have left (timer). Returns how many photos went.
pub fn sweep(conn: &Connection, now_ns: u64) -> CoreResult<usize> {
    let n = conn.execute(
        "DELETE FROM clock_photo WHERE delete_at_ns <= ?1",
        [now_ns as i64],
    )?;
    conn.execute(
        "DELETE FROM clock_challenge WHERE expires_at_ns <= ?1",
        [now_ns as i64],
    )?;
    // Someone whose last job has ended can't clock in any more: their Face ID
    // keys go (#444). People who never had a job keep theirs.
    let today = crate::people::date_at(now_ns);
    conn.execute(
        "DELETE FROM clock_passkey
         WHERE person_id IN (SELECT person_id FROM job)
           AND person_id NOT IN (
               SELECT person_id FROM job WHERE end_date IS NULL OR end_date >= ?1)",
        [&today],
    )?;
    Ok(n)
}

#[cfg(test)]
mod tests;
