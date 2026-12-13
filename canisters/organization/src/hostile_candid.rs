//! Hostile Candid input (#48): mutated and random argument bytes decode to an
//! error or a value the API's own checks refuse, never a panic or a runaway
//! decode. Uses the same skipping quota the `#[update]` macro sets.

use crate::api::*;
use crate::files_api::{FileKind, FileUploadRequest};
use candid::utils::ArgumentDecoder;
use candid::{encode_args, DecoderConfig, Principal};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

fn config() -> DecoderConfig {
    let mut c = DecoderConfig::new();
    c.set_skipping_quota(10_000);
    c
}

/// Byte-level mutations of a valid encoding: flips, cuts, inserted bytes,
/// and huge LEB128 lengths.
fn mutate(r: &mut Rng, good: &[u8]) -> Vec<u8> {
    let mut b = good.to_vec();
    for _ in 0..1 + r.below(4) {
        if b.is_empty() {
            break;
        }
        let i = r.below(b.len() as u64) as usize;
        match r.below(5) {
            0 => b[i] = r.next() as u8,
            1 => b.truncate(i),
            2 => b.insert(i, r.next() as u8),
            3 => {
                // A length that claims gigabytes.
                for (k, v) in [0xff, 0xff, 0xff, 0xff, 0x0f].iter().enumerate() {
                    b.insert(i + k, *v);
                }
            }
            _ => {
                b.remove(i);
            }
        }
    }
    b
}

fn hammer<T: for<'a> ArgumentDecoder<'a>>(r: &mut Rng, good: &[u8], rounds: usize) {
    for _ in 0..rounds {
        let bytes = if r.below(5) == 0 {
            (0..r.below(200)).map(|_| r.next() as u8).collect()
        } else {
            mutate(r, good)
        };
        let _ = candid::decode_args_with_config::<T>(&bytes, &config());
    }
}

#[test]
fn hostile_candid_arguments_never_panic() {
    let mut r = Rng(0x48);
    let journal = NewJournal {
        legal_entity_id: 2,
        entry_date: "2026-03-15".into(),
        memo: "Supplies".into(),
        lines: vec![
            JournalLine {
                account_id: 10,
                unit_id: 4,
                debit_cents: 5_000,
                credit_cents: 0,
                memo: String::new(),
                business_line_id: Some(1),
                program_id: None,
            };
            3
        ],
        submit: true,
    };
    let good = encode_args((journal,)).unwrap();
    hammer::<(NewJournal,)>(&mut r, &good, 5_000);

    let grant = GrantRequest {
        custom_role_id: None,
        principal: Principal::self_authenticating(b"someone"),
        role: RoleKey::Staff,
        node_id: 3,
        mode: AccessMode::Operate,
        valid_from_ns: None,
        valid_to_ns: Some(1),
    };
    let good = encode_args((grant,)).unwrap();
    hammer::<(GrantRequest,)>(&mut r, &good, 5_000);

    let upload = FileUploadRequest {
        node_id: 3,
        kind: FileKind::Receipt,
        name: "receipt.jpg".into(),
        mime: "image/jpeg".into(),
        size: 200_000,
        sha256: vec![7; 32],
    };
    let good = encode_args((upload,)).unwrap();
    hammer::<(FileUploadRequest,)>(&mut r, &good, 5_000);

    let comment = encode_args(("bill:7".to_string(), "hi".to_string(), vec![1u64, 2, 3])).unwrap();
    hammer::<(String, String, Vec<u64>)>(&mut r, &comment, 5_000);
}

/// Values that decode fine but carry numbers past what the books hold are
/// refused before any work.
#[test]
fn out_of_range_numbers_are_refused_at_the_edge() {
    let line = JournalLine {
        account_id: u64::MAX,
        unit_id: 1,
        debit_cents: 1,
        credit_cents: 0,
        memo: String::new(),
        business_line_id: None,
        program_id: None,
    };
    assert!(line_in(line.clone()).is_err());
    assert!(line_in(JournalLine {
        account_id: 1,
        debit_cents: u64::MAX,
        ..line.clone()
    })
    .is_err());
    assert!(line_in(JournalLine {
        account_id: 1,
        program_id: Some(i64::MAX as u64 + 1),
        ..line
    })
    .is_err());
    assert!(id(u64::MAX).is_err());
}
