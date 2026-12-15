//! Internet Identity attribute bundles (#394; decision 0046 Q2): the verified
//! email of the Google, Apple or Microsoft account a person signed in with.
//!
//! Adapted from DFINITY's `identity-attributes` library (Copyright 2026 DFINITY
//! Stiftung, Apache License 2.0, http://www.apache.org/licenses/LICENSE-2.0;
//! https://github.com/dfinity/identity-attributes, rust/src at commit 24da86e),
//! changed by this project. It is not on crates.io: the same checks, kept to what this app
//! needs, and returning which provider the email came from, which the library
//! drops. The bundle arrives as the call's `sender_info`, which the IC only
//! delivers with a valid signature from the signer it names; we accept only
//! Internet Identity as that signer. Then, in order: the bundle decodes to a
//! map, `implicit:origin` is one of this install's app addresses,
//! `implicit:issued_at_timestamp_ns` is under five minutes old, and
//! `implicit:nonce` is one this canister issued and hasn't seen back yet.

use bos_core::identity_link::Provider;
use candid::{CandidType, Deserialize, Int, Nat};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::BTreeMap;

/// Internet Identity's backend canister, the only signer we trust.
pub const INTERNET_IDENTITY: &str = "rdmx6-jaaaa-aaaaa-aaadq-cai";

/// How old a bundle may be.
pub const MAX_AGE_NS: u64 = 5 * 60 * 1_000_000_000;
/// Most used nonces remembered at once; past it, finishing a sign-in waits.
pub const MAX_NONCES: usize = 4096;

/// The ICRC-3 `Value` tree Internet Identity signs bundles as.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Nat(Nat),
    Int(Int),
    Blob(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    Map(Vec<(String, Value)>),
}

/// The scoped key for each provider's verified email. `{tid}` is a literal
/// part of Microsoft's key, not a placeholder.
const VERIFIED_EMAIL: [(Provider, &str); 3] = [
    (
        Provider::Google,
        "openid:https://accounts.google.com:verified_email",
    ),
    (
        Provider::Apple,
        "openid:https://appleid.apple.com:verified_email",
    ),
    (
        Provider::Microsoft,
        "openid:https://login.microsoftonline.com/{tid}/v2.0:verified_email",
    ),
];

/// Nonces this canister issued, checked without keeping a list of them (#454):
/// each one is its issue time, a counter and a tag (HMAC-SHA256 under a key
/// made once from the management canister's randomness). A flood of sign-in
/// starts costs no randomness call and can't push a real sign-in out of a
/// list. Used nonces are remembered until they expire, so each works once.
/// The key and the used list live on the heap: an upgrade clears them and a
/// sign-in in flight starts again.
#[derive(Default)]
pub struct Nonces {
    key: Option<[u8; 32]>,
    counter: u64,
    used: BTreeMap<Vec<u8>, u64>,
}

/// Bytes in a nonce: issue time, counter, tag.
pub const NONCE_LEN: usize = 32;
const TAG_LEN: usize = 16;

type HmacSha256 = Hmac<Sha256>;

impl Nonces {
    /// Whether the key has been made (once per upgrade).
    pub fn has_key(&self) -> bool {
        self.key.is_some()
    }

    /// Sets the key once; later calls keep the first.
    pub fn set_key(&mut self, key: [u8; 32]) {
        self.key.get_or_insert(key);
    }

    fn mac(key: &[u8; 32], body: &[u8]) -> HmacSha256 {
        let mut m = HmacSha256::new_from_slice(key).expect("any key length");
        m.update(body);
        m
    }

    /// A new nonce, or none before the key is made.
    pub fn issue(&mut self, now: u64) -> Option<Vec<u8>> {
        let key = self.key?;
        self.counter = self.counter.wrapping_add(1);
        let mut nonce = Vec::with_capacity(NONCE_LEN);
        nonce.extend_from_slice(&now.to_be_bytes());
        nonce.extend_from_slice(&self.counter.to_be_bytes());
        let tag = Self::mac(&key, &nonce).finalize().into_bytes();
        nonce.extend_from_slice(&tag[..TAG_LEN]);
        Some(nonce)
    }

    /// Uses up `nonce`; false when this canister didn't issue it, it is over
    /// five minutes old, or it was used already.
    pub fn consume(&mut self, nonce: &[u8], now: u64) -> bool {
        let Some(key) = self.key else {
            return false;
        };
        if nonce.len() != NONCE_LEN {
            return false;
        }
        let (body, tag) = nonce.split_at(NONCE_LEN - TAG_LEN);
        if Self::mac(&key, body).verify_truncated_left(tag).is_err() {
            return false;
        }
        let issued = u64::from_be_bytes(body[..8].try_into().expect("8 bytes"));
        if issued > now || now - issued > MAX_AGE_NS {
            return false;
        }
        self.used
            .retain(|_, at| now.saturating_sub(*at) <= MAX_AGE_NS);
        // Only real sign-ins get this far; past the cap, refuse rather than
        // forget a used nonce.
        if self.used.contains_key(nonce) || self.used.len() >= MAX_NONCES {
            return false;
        }
        self.used.insert(nonce.to_vec(), issued);
        true
    }

    #[cfg(test)]
    fn used(&self) -> usize {
        self.used.len()
    }
}

/// Why a bundle was refused (plain words; shown to the person as a retry hint).
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    NoBundle,
    Malformed,
    Missing(&'static str),
    WrongOrigin(String),
    Stale,
    UnknownNonce,
    NoVerifiedEmail,
    TwoProviders,
}

impl Refused {
    pub fn message(&self) -> String {
        match self {
            Refused::NoBundle => {
                "sign in with Google, Apple or Microsoft to share your verified email".into()
            }
            Refused::Malformed => "the sign-in details couldn't be read; try again".into(),
            Refused::Missing(f) => format!("the sign-in details are missing {f}; try again"),
            Refused::WrongOrigin(o) => format!("the sign-in was made for another site ({o})"),
            Refused::Stale => "the sign-in took too long; try again".into(),
            Refused::UnknownNonce => {
                "that sign-in was already used or has expired; try again".into()
            }
            Refused::NoVerifiedEmail => {
                "the provider didn't share a verified email; try another way".into()
            }
            Refused::TwoProviders => "the sign-in named more than one provider; try again".into(),
        }
    }
}

fn entry<'a>(map: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    map.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Checks a bundle Internet Identity signed (the caller checks the signer) and
/// returns the provider and its verified email. Uses up the nonce only when
/// everything before it passed.
pub fn verify(
    bundle: Option<&[u8]>,
    origins: &[String],
    now: u64,
    nonces: &mut Nonces,
) -> Result<(Provider, String), Refused> {
    let bytes = bundle.ok_or(Refused::NoBundle)?;
    let Ok(Value::Map(map)) = candid::decode_one::<Value>(bytes) else {
        return Err(Refused::Malformed);
    };
    let origin = match entry(&map, "implicit:origin") {
        Some(Value::Text(o)) => o,
        _ => return Err(Refused::Missing("implicit:origin")),
    };
    if !origins.iter().any(|o| o == origin) {
        return Err(Refused::WrongOrigin(origin.clone()));
    }
    let issued = match entry(&map, "implicit:issued_at_timestamp_ns") {
        Some(Value::Nat(n)) => u64::try_from(n.0.clone()).unwrap_or(u64::MAX),
        _ => return Err(Refused::Missing("implicit:issued_at_timestamp_ns")),
    };
    if now.saturating_sub(issued) > MAX_AGE_NS {
        return Err(Refused::Stale);
    }
    let nonce = match entry(&map, "implicit:nonce") {
        Some(Value::Blob(b)) => b,
        _ => return Err(Refused::Missing("implicit:nonce")),
    };
    if !nonces.consume(nonce, now) {
        return Err(Refused::UnknownNonce);
    }
    let found: Vec<(Provider, &String)> = VERIFIED_EMAIL
        .iter()
        .filter_map(|(p, key)| match entry(&map, key) {
            Some(Value::Text(email)) => Some((*p, email)),
            _ => None,
        })
        .collect();
    match found.as_slice() {
        [] => Err(Refused::NoVerifiedEmail),
        [(p, email)] => Ok((*p, (*email).clone())),
        _ => Err(Refused::TwoProviders),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://app.example.icp0.io";
    const NOW: u64 = 1_800_000_000_000_000_000;

    fn bundle(entries: Vec<(&str, Value)>) -> Vec<u8> {
        candid::encode_one(Value::Map(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        ))
        .unwrap()
    }

    fn good(nonce: &[u8], extra: Vec<(&str, Value)>) -> Vec<u8> {
        let mut e = vec![
            ("implicit:origin", Value::Text(ORIGIN.into())),
            (
                "implicit:issued_at_timestamp_ns",
                Value::Nat(Nat::from(NOW - 1_000)),
            ),
            ("implicit:nonce", Value::Blob(nonce.to_vec())),
        ];
        e.extend(extra);
        bundle(e)
    }

    fn origins() -> Vec<String> {
        vec![ORIGIN.to_string()]
    }

    #[test]
    fn a_fresh_bundle_gives_the_provider_and_its_verified_email_once() {
        let mut n = keyed();
        let n1 = n.issue(NOW - 2_000).unwrap();
        let b = good(
            &n1,
            vec![(
                "openid:https://login.microsoftonline.com/{tid}/v2.0:verified_email",
                Value::Text("alex@outlook.com".into()),
            )],
        );
        assert_eq!(
            verify(Some(&b), &origins(), NOW, &mut n),
            Ok((Provider::Microsoft, "alex@outlook.com".into()))
        );
        // Replayed: the nonce is gone.
        assert_eq!(
            verify(Some(&b), &origins(), NOW, &mut n),
            Err(Refused::UnknownNonce)
        );
    }

    #[test]
    fn wrong_origin_old_bundles_and_unknown_nonces_are_refused() {
        let mut n = keyed();
        let n1 = n.issue(NOW).unwrap();
        let email = (
            "openid:https://accounts.google.com:verified_email",
            Value::Text("alex@gmail.com".into()),
        );
        let other = bundle(vec![
            (
                "implicit:origin",
                Value::Text("https://evil.example".into()),
            ),
            (
                "implicit:issued_at_timestamp_ns",
                Value::Nat(Nat::from(NOW)),
            ),
            ("implicit:nonce", Value::Blob(n1.clone())),
            email.clone(),
        ]);
        assert_eq!(
            verify(Some(&other), &origins(), NOW, &mut n),
            Err(Refused::WrongOrigin("https://evil.example".into()))
        );
        let old = bundle(vec![
            ("implicit:origin", Value::Text(ORIGIN.into())),
            (
                "implicit:issued_at_timestamp_ns",
                Value::Nat(Nat::from(NOW - MAX_AGE_NS - 1)),
            ),
            ("implicit:nonce", Value::Blob(n1.clone())),
            email.clone(),
        ]);
        assert_eq!(
            verify(Some(&old), &origins(), NOW, &mut n),
            Err(Refused::Stale)
        );
        // Refusals before the nonce check leave it usable.
        assert_eq!(
            verify(
                Some(&good(&n1, vec![email.clone()])),
                &origins(),
                NOW,
                &mut n
            )
            .map(|r| r.0),
            Ok(Provider::Google)
        );
        assert_eq!(
            verify(
                Some(&good(b"made-up", vec![email])),
                &origins(),
                NOW,
                &mut n
            ),
            Err(Refused::UnknownNonce)
        );
    }

    #[test]
    fn unverified_unscoped_or_doubled_emails_are_refused() {
        let mut n = keyed();
        let (a, b) = (n.issue(NOW).unwrap(), n.issue(NOW).unwrap());
        // The plain `email` key is whatever the person typed: never used.
        let typed = good(
            &a,
            vec![
                (
                    "openid:https://accounts.google.com:email",
                    Value::Text("alex@gmail.com".into()),
                ),
                ("verified_email", Value::Text("alex@gmail.com".into())),
            ],
        );
        assert_eq!(
            verify(Some(&typed), &origins(), NOW, &mut n),
            Err(Refused::NoVerifiedEmail)
        );
        let two = good(
            &b,
            vec![
                (
                    "openid:https://accounts.google.com:verified_email",
                    Value::Text("a@gmail.com".into()),
                ),
                (
                    "openid:https://appleid.apple.com:verified_email",
                    Value::Text("b@icloud.com".into()),
                ),
            ],
        );
        assert_eq!(
            verify(Some(&two), &origins(), NOW, &mut n),
            Err(Refused::TwoProviders)
        );
        assert_eq!(
            verify(Some(b"junk"), &origins(), NOW, &mut n),
            Err(Refused::Malformed)
        );
        assert_eq!(
            verify(None, &origins(), NOW, &mut n),
            Err(Refused::NoBundle)
        );
    }

    fn keyed() -> Nonces {
        let mut n = Nonces::default();
        n.set_key([7; 32]);
        n
    }

    #[test]
    fn nonces_are_signed_single_use_and_expire_without_a_list() {
        let mut n = Nonces::default();
        // No key yet: nothing is issued or accepted.
        assert_eq!(n.issue(NOW), None);
        n.set_key([7; 32]);
        n.set_key([9; 32]); // the first key stays
                            // A flood of starts keeps nothing.
        let first = n.issue(NOW).unwrap();
        for i in 0..10_000 {
            assert!(n.issue(NOW + i).is_some());
        }
        assert_eq!(n.used(), 0);
        assert_eq!(first.len(), NONCE_LEN);
        // The first one still works after the flood, once.
        assert!(n.consume(&first, NOW + 1_000));
        assert!(!n.consume(&first, NOW + 1_000));
        // Too old, from the future, forged or cut short: refused.
        let old = n.issue(NOW).unwrap();
        assert!(!n.consume(&old, NOW + MAX_AGE_NS + 1));
        let later = n.issue(NOW + 5_000).unwrap();
        assert!(!n.consume(&later, NOW));
        let mut forged = n.issue(NOW).unwrap();
        forged[3] ^= 1;
        assert!(!n.consume(&forged, NOW));
        assert!(!n.consume(&first[..20], NOW));
        // Another canister's key doesn't fit.
        let mut other = Nonces::default();
        other.set_key([8; 32]);
        assert!(!n.consume(&other.issue(NOW).unwrap(), NOW));
        // Used ones are forgotten once they would have expired anyway.
        let next = n.issue(NOW + MAX_AGE_NS + 10).unwrap();
        assert!(n.consume(&next, NOW + MAX_AGE_NS + 10));
        assert_eq!(n.used(), 1);
    }
}
