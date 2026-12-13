//! Encryption to the owner's public key in the age format (age-encryption.org/v1),
//! for the database export (#73; decision 0017 #3: "encrypted to the owner's
//! public key"). The owner decrypts with the standard `age` tool and their own
//! private key, which never comes near the app.
//!
//! Only the X25519 recipient type is written. The payload uses age's STREAM
//! construction: 64 KiB pieces, each sealed with ChaCha20-Poly1305 under a
//! counter nonce, so the canister can encrypt any piece on its own and a
//! download can resume at any chunk. Randomness (the file key, the ephemeral
//! key and the payload nonce) comes from the caller: on ICP that is `raw_rand`.

use crate::{CoreError, CoreResult};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

/// Plaintext bytes per STREAM piece.
pub const PIECE: usize = 64 * 1024;
/// Bytes a sealed piece adds (the Poly1305 tag).
pub const TAG: usize = 16;
const X25519_INFO: &[u8] = b"age-encryption.org/v1/X25519";

/// Reads an `age1...` recipient (bech32, 32-byte X25519 public key).
pub fn parse_recipient(s: &str) -> CoreResult<[u8; 32]> {
    let bad = || CoreError::Invalid("that isn't an age public key (it starts with age1)".into());
    let s = s.trim();
    if !s.starts_with("age1") {
        return Err(bad());
    }
    let (hrp, data) = bech32::decode(s).map_err(|_| bad())?;
    if hrp.as_str() != "age" {
        return Err(bad());
    }
    data.try_into().map_err(|_| bad())
}

/// Standard base64 without padding, as age writes it.
pub fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        let chars = c.len() + 1;
        for i in 0..chars {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn hkdf(ikm: &[u8], salt: &[u8], info: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(Some(salt), ikm)
        .expand(info, &mut out)
        .expect("32 bytes is a valid HKDF length");
    out
}

/// Randomness for one file.
pub struct Seeds {
    pub file_key: [u8; 16],
    pub ephemeral: [u8; 32],
    pub nonce: [u8; 16],
}

/// The file's header and the payload nonce (written before the first piece),
/// and the key that seals the pieces.
pub fn header(recipient: &[u8; 32], seeds: &Seeds) -> (Vec<u8>, [u8; 32]) {
    let eph = StaticSecret::from(seeds.ephemeral);
    let share = PublicKey::from(&eph);
    let shared = eph.diffie_hellman(&PublicKey::from(*recipient));
    let mut salt = Vec::with_capacity(64);
    salt.extend_from_slice(share.as_bytes());
    salt.extend_from_slice(recipient);
    let wrap_key = hkdf(shared.as_bytes(), &salt, X25519_INFO);
    let body = ChaCha20Poly1305::new(Key::from_slice(&wrap_key))
        .encrypt(Nonce::from_slice(&[0u8; 12]), seeds.file_key.as_slice())
        .expect("sealing 16 bytes can't fail");
    // A 32-byte body is 43 base64 characters: one line, shorter than 64.
    let mut h = format!(
        "age-encryption.org/v1\n-> X25519 {}\n{}\n---",
        b64(share.as_bytes()),
        b64(&body)
    )
    .into_bytes();
    let mac_key = hkdf(&seeds.file_key, b"", b"header");
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&mac_key).expect("any key length");
    mac.update(&h);
    let tag = mac.finalize().into_bytes();
    h.extend_from_slice(format!(" {}\n", b64(&tag)).as_bytes());
    h.extend_from_slice(&seeds.nonce);
    let payload_key = hkdf(&seeds.file_key, &seeds.nonce, b"payload");
    (h, payload_key)
}

/// Seals piece number `counter` (64 KiB of plaintext, or less for the last).
pub fn seal_piece(payload_key: &[u8; 32], counter: u64, last: bool, plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; 12];
    nonce[3..11].copy_from_slice(&counter.to_be_bytes());
    nonce[11] = last as u8;
    ChaCha20Poly1305::new(Key::from_slice(payload_key))
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: b"",
            },
        )
        .expect("sealing a piece can't fail")
}

/// Encrypted size of `n` plaintext bytes (pieces only, no header).
pub fn sealed_len(n: u64) -> u64 {
    let pieces = n.div_ceil(PIECE as u64).max(1);
    n + pieces * TAG as u64
}

/// Seals plaintext bytes `[start, start + plain.len())` of a file of `total`
/// bytes; `start` must be on a piece boundary.
pub fn seal_range(payload_key: &[u8; 32], start: u64, total: u64, plain: &[u8]) -> Vec<u8> {
    debug_assert_eq!(start % PIECE as u64, 0);
    let mut out = Vec::with_capacity(plain.len() + plain.len().div_ceil(PIECE) * TAG);
    let first = start / PIECE as u64;
    for (i, piece) in plain.chunks(PIECE).enumerate() {
        let end = start + (i * PIECE + piece.len()) as u64;
        out.extend(seal_piece(
            payload_key,
            first + i as u64,
            end == total,
            piece,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// age's own X25519 unwrap and STREAM open, for the round trip.
    fn decrypt(secret: [u8; 32], file: &[u8]) -> Vec<u8> {
        let text_end = file.windows(4).position(|w| w == b"\n---").unwrap();
        let line_end = text_end
            + 1
            + file[text_end + 1..]
                .iter()
                .position(|b| *b == b'\n')
                .unwrap();
        let head = std::str::from_utf8(&file[..line_end]).unwrap();
        let mut lines = head.lines();
        assert_eq!(lines.next(), Some("age-encryption.org/v1"));
        let stanza = lines.next().unwrap();
        let share = unb64(stanza.strip_prefix("-> X25519 ").unwrap());
        let body = unb64(lines.next().unwrap());
        let sk = StaticSecret::from(secret);
        let pk = PublicKey::from(&sk);
        let shared = sk.diffie_hellman(&PublicKey::from(
            <[u8; 32]>::try_from(share.as_slice()).unwrap(),
        ));
        let salt = [share.as_slice(), pk.as_bytes()].concat();
        let wrap = hkdf(shared.as_bytes(), &salt, X25519_INFO);
        let file_key = ChaCha20Poly1305::new(Key::from_slice(&wrap))
            .decrypt(Nonce::from_slice(&[0; 12]), body.as_slice())
            .unwrap();
        // Header MAC.
        let mac_key = hkdf(&file_key, b"", b"header");
        let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&mac_key).unwrap();
        mac.update(&file[..text_end + 4]);
        let want = unb64(head.lines().last().unwrap().strip_prefix("--- ").unwrap());
        mac.verify_slice(&want).unwrap();
        let nonce = &file[line_end + 1..line_end + 17];
        let key = hkdf(&file_key, nonce, b"payload");
        let body = &file[line_end + 17..];
        let mut out = Vec::new();
        let pieces: Vec<_> = body.chunks(PIECE + TAG).collect();
        for (i, p) in pieces.iter().enumerate() {
            let mut n = [0u8; 12];
            n[3..11].copy_from_slice(&(i as u64).to_be_bytes());
            n[11] = (i + 1 == pieces.len()) as u8;
            out.extend(
                ChaCha20Poly1305::new(Key::from_slice(&key))
                    .decrypt(Nonce::from_slice(&n), *p)
                    .unwrap(),
            );
        }
        out
    }

    fn unb64(s: &str) -> Vec<u8> {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut bits = 0u32;
        let mut n = 0;
        let mut out = Vec::new();
        for c in s.bytes() {
            bits = bits << 6 | A.iter().position(|a| *a == c).unwrap() as u32;
            n += 6;
            if n >= 8 {
                n -= 8;
                out.push((bits >> n) as u8);
            }
        }
        out
    }

    fn recipient_of(secret: [u8; 32]) -> String {
        let pk = PublicKey::from(&StaticSecret::from(secret));
        bech32::encode::<bech32::Bech32>(bech32::Hrp::parse("age").unwrap(), pk.as_bytes()).unwrap()
    }

    #[test]
    fn base64_matches_the_standard_alphabet_without_padding() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg");
        assert_eq!(b64(b"fo"), "Zm8");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(&[0xfb, 0xff]), "+/8");
    }

    #[test]
    fn recipients_are_checked() {
        let r = recipient_of([7; 32]);
        assert_eq!(
            parse_recipient(&r).unwrap(),
            *PublicKey::from(&StaticSecret::from([7u8; 32])).as_bytes()
        );
        assert!(parse_recipient("age1qqqq").is_err());
        assert!(parse_recipient("ssh-ed25519 AAAA").is_err());
        assert!(parse_recipient(&r.replace("age1", "agf1")).is_err());
    }

    #[test]
    fn a_file_sealed_in_ranges_opens_with_the_private_key() {
        let secret = [9u8; 32];
        let to = parse_recipient(&recipient_of(secret)).unwrap();
        let seeds = Seeds {
            file_key: [1; 16],
            ephemeral: [2; 32],
            nonce: [3; 16],
        };
        for total in [
            1usize,
            PIECE,
            PIECE + 1,
            3 * PIECE + 17,
            2 * 1024 * 1024 + 5,
        ] {
            let plain: Vec<u8> = (0..total).map(|i| (i * 31 % 251) as u8).collect();
            let (mut file, key) = header(&to, &seeds);
            // Download chunks of 2 pieces, as the browser would (in 1 MiB on ICP).
            let step = 2 * PIECE;
            let mut sealed = 0;
            for start in (0..total).step_by(step) {
                let part = seal_range(
                    &key,
                    start as u64,
                    total as u64,
                    &plain[start..(start + step).min(total)],
                );
                sealed += part.len();
                file.extend(part);
            }
            assert_eq!(sealed as u64, sealed_len(total as u64));
            assert_eq!(decrypt(secret, &file), plain, "{total} bytes");
        }
    }
}
