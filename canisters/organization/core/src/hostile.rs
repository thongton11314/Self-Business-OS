//! Property and fuzz tests with hostile input (#48): outside services' replies,
//! text the app parses, and journals built to break the books. A small
//! seeded generator keeps every run the same, so a failure reproduces.

use crate::fixture::*;
use crate::ledger::{self, JournalInput, LineInput};
use crate::{plaid, simplefin, square, CoreError};

/// SplitMix64: deterministic, no dependency.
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
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
    fn bytes(&mut self, max: usize) -> Vec<u8> {
        let n = self.below(max as u64 + 1) as usize;
        (0..n).map(|_| self.next() as u8).collect()
    }
}

/// JSON-looking text: real keys and shapes from the services, nested and cut
/// short at random, with odd numbers and strings.
fn jsonish(r: &mut Rng, depth: u32) -> String {
    const KEYS: &[&str] = &[
        "accounts",
        "transactions",
        "added",
        "modified",
        "removed",
        "next_cursor",
        "has_more",
        "orders",
        "cursor",
        "locations",
        "customers",
        "errors",
        "content",
        "usage",
        "id",
        "name",
        "amount",
        "balance",
        "posted",
        "transacted_at",
        "description",
        "date",
        "account_id",
        "transaction_id",
        "total_money",
        "created_at",
        "state",
        "type",
        "text",
        "stop_reason",
        "input_tokens",
        "output_tokens",
        "access_token",
        "link_token",
        "item_id",
        "org",
    ];
    const ATOMS: &[&str] = &[
        "null",
        "true",
        "false",
        "0",
        "-1",
        "1e308",
        "-9223372036854775809",
        "18446744073709551616",
        "\"\"",
        "\"x\"",
        "\"2026-02-30\"",
        "\"\\u0000\"",
        "\"\\ud800\"",
        "1.5",
        "\"-0.00\"",
        "\"9999999999999999999.99\"",
        "[]",
        "{}",
    ];
    if depth == 0 || r.below(3) == 0 {
        return r.pick(ATOMS).to_string();
    }
    if r.below(2) == 0 {
        let n = r.below(4);
        let items: Vec<String> = (0..n).map(|_| jsonish(r, depth - 1)).collect();
        format!("[{}]", items.join(","))
    } else {
        let n = r.below(5);
        let items: Vec<String> = (0..n)
            .map(|_| format!("\"{}\":{}", r.pick(KEYS), jsonish(r, depth - 1)))
            .collect();
        format!("{{{}}}", items.join(","))
    }
}

fn hostile_bodies(r: &mut Rng) -> Vec<Vec<u8>> {
    let mut out = vec![r.bytes(300), jsonish(r, 5).into_bytes()];
    let mut cut = jsonish(r, 6).into_bytes();
    let keep = r.below(cut.len() as u64 + 1) as usize;
    cut.truncate(keep);
    out.push(cut);
    let mut flipped = jsonish(r, 6).into_bytes();
    if !flipped.is_empty() {
        let i = r.below(flipped.len() as u64) as usize;
        flipped[i] = r.next() as u8;
    }
    out.push(flipped);
    out
}

#[test]
fn outside_replies_never_panic_the_parsers() {
    let mut r = Rng(48);
    for _ in 0..2_000 {
        let status = *r.pick(&[200u16, 201, 400, 401, 429, 500, 0, 999]);
        for body in hostile_bodies(&mut r) {
            let _ = plaid::parse_link_token(status, &body);
            let _ = plaid::parse_exchange(status, &body);
            let _ = plaid::parse_accounts(status, &body);
            let _ = plaid::parse_sync(status, &body);
            let _ = simplefin::parse_claim(status, &body);
            let _ = simplefin::parse_accounts(status, &body);
            let _ = square::parse_search(status, &body);
            let _ = square::parse_locations(status, &body);
            let _ = square::parse_customers(status, &body);
            let _ = crate::assistant::parse_reply(status, &body);
        }
    }
}

#[test]
fn text_the_app_parses_never_panics() {
    let mut r = Rng(4848);
    const PIECES: &[&str] = &[
        "age1",
        "2026-",
        "12-",
        "31",
        "T",
        "23:59:60",
        "Z",
        "+14:00",
        "-",
        ":",
        ".",
        "999999999",
        "é",
        "\u{0}",
        " ",
        "1",
        "0",
        "+",
        "92233720368547758",
        "07",
        "abcdefghij",
        "qpzry9x8gf2tvdw0s3jn54khce6mua7l",
    ];
    for _ in 0..20_000 {
        let n = r.below(12);
        let s: String = if r.below(4) == 0 {
            String::from_utf8_lossy(&r.bytes(80)).into_owned()
        } else {
            (0..n).map(|_| *r.pick(PIECES)).collect()
        };
        let _ = crate::age::parse_recipient(&s);
        let _ = crate::localtime::parse_rfc3339(&s);
        let _ = plaid::Keys::parse(&s);
        let _ = ledger::period_of(&s);
        let _ = simplefin::cents(&s);
    }
}

/// Journals built to break the books: negative, two-sided and zero lines, huge
/// amounts, another company's accounts, unknown ids and places, odd dates. Each
/// is refused or posts balanced; the books stay balanced, and reversing every
/// posted journal brings every account back to zero.
#[test]
fn hostile_journals_never_unbalance_the_books() {
    let s = sample();
    let mine: Vec<i64> = ledger::list_accounts(&s.conn, &ctx(ACCOUNTANT), s.company_a)
        .unwrap()
        .into_iter()
        .map(|a| a.id)
        .collect();
    let theirs: Vec<i64> = ledger::list_accounts(&s.conn, &ctx(OWNER), s.company_b)
        .unwrap()
        .into_iter()
        .map(|a| a.id)
        .collect();
    let units = [
        s.head_office_a,
        s.location_1,
        s.location_2,
        s.location_3,
        s.root,
        999_999,
    ];
    let amounts = [
        0,
        1,
        -1,
        50,
        1_000_000_000_000,
        i64::MAX,
        i64::MIN,
        i64::MAX / 2,
    ];
    let dates = [
        "2026-03-15",
        "2026-02-30",
        "2026-13-01",
        "",
        "2026-3-5",
        "1900-01-01",
    ];
    let mut r = Rng(0xB05);
    let mut posted = Vec::new();
    for _ in 0..400 {
        // Most journals are hostile in one way at most, so some get through.
        let wild = r.below(3) == 0;
        let n = 1 + r.below(6) as usize;
        let mut lines: Vec<LineInput> = (0..n)
            .map(|_| {
                let account = match r.below(if wild { 10 } else { 1_000 }) {
                    0 => *r.pick(&theirs),
                    1 => -5,
                    _ => *r.pick(&mine),
                };
                let amount = if wild && r.below(3) == 0 {
                    *r.pick(&amounts)
                } else {
                    1 + r.below(500_000) as i64
                };
                let (debit, credit) = match r.below(8) {
                    0 if wild => (amount, amount),
                    1 if wild => (0, 0),
                    2..=4 => (amount, 0),
                    _ => (0, amount),
                };
                LineInput {
                    account_id: account,
                    unit_id: if wild { *r.pick(&units) } else { s.location_1 },
                    debit_cents: debit,
                    credit_cents: credit,
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                }
            })
            .collect();
        // Half the time, balance it so some get through.
        if !wild || r.below(2) == 0 {
            let net: i128 = lines
                .iter()
                .map(|l| l.debit_cents as i128 - l.credit_cents as i128)
                .sum();
            if net != 0 && net.abs() < i64::MAX as i128 {
                let net = net as i64;
                lines.push(LineInput {
                    account_id: *r.pick(&mine),
                    unit_id: s.location_1,
                    debit_cents: if net < 0 { -net } else { 0 },
                    credit_cents: if net > 0 { net } else { 0 },
                    memo: String::new(),
                    business_line_id: None,
                    program_id: None,
                });
            }
        }
        let j = JournalInput {
            legal_entity_id: s.company_a,
            entry_date: if wild {
                r.pick(&dates).to_string()
            } else {
                "2026-03-15".into()
            },
            memo: String::new(),
            lines,
            submit: true,
        };
        let Ok(id) = ledger::create_journal(&s.conn, &ctx(ACCOUNTANT), &j) else {
            continue;
        };
        match ledger::approve_journal(&s.conn, &ctx(OWNER), id, "") {
            Ok(_) => posted.push(id),
            Err(CoreError::Invalid(_) | CoreError::Denied(_)) => {}
            Err(e) => panic!("approving {id}: {e:?}"),
        }
        assert_eq!(ledger::imbalance_cents(&s.conn).unwrap(), 0);
    }
    assert!(
        posted.len() > 20,
        "enough journals got through: {}",
        posted.len()
    );
    for id in posted {
        let rev =
            ledger::reverse_journal(&s.conn, &ctx(ACCOUNTANT), id, "2026-03-20", "undo").unwrap();
        ledger::approve_journal(&s.conn, &ctx(OWNER), rev, "").unwrap();
    }
    assert_eq!(ledger::imbalance_cents(&s.conn).unwrap(), 0);
    let left: i64 = s
        .conn
        .query_row(
            "SELECT count(*) FROM (SELECT account_id FROM balance GROUP BY account_id
                 HAVING SUM(debit_cents) != SUM(credit_cents))",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(left, 0, "every account is back to zero");
}
