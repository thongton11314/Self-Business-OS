//! SimpleFIN Bridge, read-only (#88; decision 0020 #2; protocol at
//! simplefin.org/protocol.html): the setup token, the access URL and the
//! `GET /accounts` reply. No ICP code; the canister makes the calls.
//!
//! A setup token is a base64 claim URL that works once. The canister claims it
//! with one POST (one node, so it is claimed exactly once) and keeps only the
//! access URL it gets back, which carries Basic credentials.

use serde::Deserialize;

/// Bridge asks apps to make 24 requests a day or fewer and disables tokens that go
/// well past it. A replicated read is one request from every node (7 on our
/// subnet), so Business OS reads 3 times a day: 21 requests.
pub const READS_PER_DAY: u32 = 3;
/// Least time between two reads, also when a newly linked account asks for one.
pub const MIN_GAP_SECS: u64 = 60 * 60;
/// Bridge accepts at most 90 days per request.
pub const MAX_WINDOW_DAYS: i64 = 90;
/// Days read on each run (shrinks if a reply is too large for one call).
pub const DEFAULT_WINDOW_DAYS: i64 = 14;
/// Days of overlap with the previous read, so late-posting lines aren't missed.
pub const OVERLAP_DAYS: i64 = 5;
/// How far back the first read goes.
pub const FIRST_READ_DAYS: i64 = 30;

/// Standard or URL-safe base64, padding optional.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits = 0;
    for c in text.trim().trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                s.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// SimpleFIN Bridge's hosts: the claim and access addresses must be on one of
/// these, so a crafted token can't send the stored credentials elsewhere (#195).
/// The beta host serves the public demo token staging uses.
pub const BRIDGE_HOSTS: [&str; 2] = ["bridge.simplefin.org", "beta-bridge.simplefin.org"];

/// True when `host_path` (what follows `https://` and any credentials) starts
/// with a Bridge host and then a path.
fn on_bridge(host_path: &str) -> bool {
    let host = host_path.split('/').next().unwrap_or("");
    BRIDGE_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

/// The claim URL inside a setup token: https only, on a Bridge host.
pub fn claim_url(setup_token: &str) -> Result<String, String> {
    let url = base64_decode(setup_token)
        .and_then(|b| String::from_utf8(b).ok())
        .ok_or_else(|| {
            "that isn't a SimpleFIN setup token: copy it again from SimpleFIN Bridge".to_string()
        })?;
    if !url.starts_with("https://")
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
        || url.len() > 400
        || url.contains('@')
        || !on_bridge(&url["https://".len()..])
    {
        return Err(
            "that isn't a SimpleFIN setup token: copy it again from SimpleFIN Bridge".into(),
        );
    }
    Ok(url)
}

/// The reply to the claim: the access URL, or a plain error.
pub fn parse_claim(status: u16, body: &[u8]) -> Result<String, String> {
    match status {
        200 => {
            let url = String::from_utf8(body.to_vec()).unwrap_or_default().trim().to_string();
            access_parts(&url).map(|_| url)
        }
        403 => Err("SimpleFIN says this setup token was already used or doesn't exist. Make a new one in SimpleFIN Bridge; if you didn't use it, tell SimpleFIN.".into()),
        s => Err(format!("SimpleFIN answered {s} to the setup token; try again later")),
    }
}

/// Splits an access URL (on a Bridge host) into the base URL (no credentials) and the
/// Authorization header value. Never log either.
pub fn access_parts(access_url: &str) -> Result<(String, String), String> {
    let bad = || "SimpleFIN sent an access address Business OS can't use".to_string();
    let rest = access_url.strip_prefix("https://").ok_or_else(bad)?;
    let (userinfo, host_path) = rest.split_once('@').ok_or_else(bad)?;
    if userinfo.is_empty()
        || host_path.is_empty()
        || host_path.contains('@')
        || !on_bridge(host_path)
        || host_path
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(bad());
    }
    Ok((
        format!("https://{}", host_path.trim_end_matches('/')),
        format!("Basic {}", base64_encode(userinfo.as_bytes())),
    ))
}

/// `GET /accounts` for a window, posted lines only.
pub fn accounts_url(base: &str, start_secs: i64, end_secs: i64) -> String {
    format!("{base}/accounts?start-date={start_secs}&end-date={end_secs}&version=2")
}

/// `GET /accounts` with balances only, for the account picker.
pub fn balances_url(base: &str) -> String {
    format!("{base}/accounts?balances-only=1&version=2")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    pub id: String,
    pub posted_secs: i64,
    pub amount_cents: i64,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub institution: String,
    pub currency: String,
    pub balance_cents: Option<i64>,
    pub transactions: Vec<Transaction>,
}

#[derive(Deserialize)]
struct RawTxn {
    id: String,
    #[serde(default)]
    posted: i64,
    amount: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    pending: bool,
}

#[derive(Deserialize, Default)]
struct RawOrg {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct RawAccount {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    currency: String,
    #[serde(default)]
    balance: Option<String>,
    #[serde(default)]
    org: Option<RawOrg>,
    #[serde(default)]
    transactions: Vec<RawTxn>,
}

#[derive(Deserialize)]
struct RawError {
    #[serde(default)]
    msg: String,
}

#[derive(Deserialize)]
struct RawSet {
    #[serde(default)]
    errlist: Vec<RawError>,
    #[serde(default)]
    errors: Vec<String>,
    #[serde(default)]
    accounts: Vec<RawAccount>,
}

/// "-33.10" → -3310. Up to two decimals.
pub fn cents(text: &str) -> Option<i64> {
    let t = text.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let (whole, frac) = t.split_once('.').unwrap_or((t, ""));
    // Digits only first, so the slicing below never lands inside a character.
    if !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if whole.is_empty() && frac.is_empty() || frac.len() > 2 && frac[2..].bytes().any(|b| b != b'0')
    {
        return None;
    }
    let w: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let f: i64 = format!("{:0<2}", &frac[..frac.len().min(2)]).parse().ok()?;
    let v = w.checked_mul(100)?.checked_add(f)?;
    Some(if neg { -v } else { v })
}

/// Parses `GET /accounts`: the accounts, and SimpleFIN's messages for the user
/// (shown on the card, as Bridge asks). Pending lines are left out.
pub fn parse_accounts(status: u16, body: &[u8]) -> Result<(Vec<Account>, Vec<String>), String> {
    match status {
        200 => {}
        403 => return Err("SimpleFIN refused the connection: it may have been turned off. Connect it again with a new setup token.".into()),
        402 => return Err("SimpleFIN says the subscription needs payment.".into()),
        s => return Err(format!("SimpleFIN answered {s}; the next run tries again")),
    }
    let set: RawSet = serde_json::from_slice(body)
        .map_err(|_| "SimpleFIN sent a reply Business OS couldn't read".to_string())?;
    let mut notes: Vec<String> = set
        .errlist
        .into_iter()
        .map(|e| e.msg)
        .chain(set.errors)
        .collect();
    notes.retain(|n| !n.trim().is_empty());
    for n in &mut notes {
        *n = n.chars().take(200).collect();
    }
    let accounts = set
        .accounts
        .into_iter()
        .map(|a| Account {
            id: a.id,
            name: a.name.chars().take(120).collect(),
            institution: a
                .org
                .and_then(|o| o.name)
                .unwrap_or_default()
                .chars()
                .take(120)
                .collect(),
            currency: a.currency,
            balance_cents: a.balance.as_deref().and_then(cents),
            transactions: a
                .transactions
                .into_iter()
                .filter(|t| !t.pending && t.posted > 0)
                .filter_map(|t| {
                    Some(Transaction {
                        amount_cents: cents(&t.amount)?,
                        id: t.id,
                        posted_secs: t.posted,
                        description: t.description,
                    })
                })
                .collect(),
        })
        .collect();
    Ok((accounts, notes))
}

#[cfg(test)]
pub(crate) mod fixtures {
    pub const ACCOUNTS: &str = r#"{
      "errlist": [{"code": "con.auth", "msg": "Sample Bank needs you to sign in again", "conn_id": "C1"}],
      "accounts": [
        {"id": "ACT-1", "name": "Business checking", "conn_id": "C1", "currency": "USD",
         "balance": "1520.75", "balance-date": 1778400000, "org": {"name": "Sample Bank"},
         "transactions": [
           {"id": "TX-1", "posted": 1778227200, "amount": "-45.10", "description": "Supply store"},
           {"id": "TX-2", "posted": 1778313600, "amount": "1200.00", "description": "Square deposit"},
           {"id": "TX-3", "posted": 0, "amount": "-9.99", "description": "Pending coffee", "pending": true}
         ]},
        {"id": "ACT-2", "name": "Card", "conn_id": "C1", "currency": "USD", "balance": "-300.00",
         "balance-date": 1778400000, "transactions": []}
      ]
    }"#;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_token_claim_and_access_url() {
        let demo = "aHR0cHM6Ly9iZXRhLWJyaWRnZS5zaW1wbGVmaW4ub3JnL3NpbXBsZWZpbi9jbGFpbS9ERU1PLXYyLUUxMjU1RDdCRTk3OThDMzhGRTc0";
        assert_eq!(
            claim_url(demo).unwrap(),
            "https://beta-bridge.simplefin.org/simplefin/claim/DEMO-v2-E1255D7BE9798C38FE74"
        );
        assert!(claim_url("not base64!").is_err());
        assert!(claim_url(&base64_encode(b"http://example.com/claim")).is_err());
        let (base, auth) =
            access_parts("https://user:pa55@bridge.simplefin.org/simplefin").unwrap();
        assert_eq!(base, "https://bridge.simplefin.org/simplefin");
        assert_eq!(auth, format!("Basic {}", base64_encode(b"user:pa55")));
        assert_eq!(
            base64_decode(&base64_encode(b"user:pa55")).unwrap(),
            b"user:pa55"
        );
        assert!(parse_claim(403, b"").unwrap_err().contains("already used"));
        assert_eq!(
            parse_claim(200, b"https://u:p@bridge.simplefin.org/simplefin\n").unwrap(),
            "https://u:p@bridge.simplefin.org/simplefin"
        );
        assert!(parse_claim(200, b"nonsense").is_err());
    }

    #[test]
    fn only_bridge_hosts_are_called() {
        for bad in [
            "https://evil.example.com/simplefin/claim/X",
            "https://bridge.simplefin.org.evil.example/claim/X",
            "https://evil.example@bridge.simplefin.org/claim/X",
            "https://bridge.simplefin.org:8443/claim/X",
        ] {
            assert!(claim_url(&base64_encode(bad.as_bytes())).is_err(), "{bad}");
        }
        assert!(claim_url(&base64_encode(b"https://BRIDGE.simplefin.org/claim/X")).is_ok());
        for bad in [
            "https://u:p@evil.example.com/simplefin",
            "https://u:p@bridge.simplefin.org.evil.example/simplefin",
            "https://u:p@bridge.simplefin.org:444/simplefin",
        ] {
            assert!(access_parts(bad).is_err(), "{bad}");
            assert!(parse_claim(200, bad.as_bytes()).is_err(), "{bad}");
        }
        assert!(access_parts("https://u:p@beta-bridge.simplefin.org/simplefin").is_ok());
    }

    #[test]
    fn accounts_parse_without_pending_and_with_messages() {
        let (a, notes) = parse_accounts(200, fixtures::ACCOUNTS.as_bytes()).unwrap();
        assert_eq!(
            notes,
            vec!["Sample Bank needs you to sign in again".to_string()]
        );
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].institution, "Sample Bank");
        assert_eq!(a[0].balance_cents, Some(152_075));
        assert_eq!(a[0].transactions.len(), 2);
        assert_eq!(a[0].transactions[0].amount_cents, -4_510);
        assert_eq!(a[1].balance_cents, Some(-30_000));
        assert!(parse_accounts(403, b"").unwrap_err().contains("turned off"));
        assert_eq!(cents("12"), Some(1200));
        assert_eq!(cents("-0.5"), Some(-50));
        assert_eq!(cents("1.234"), None);
        assert_eq!(cents("1.230"), Some(123));
        assert_eq!(cents("abc"), None);
        assert_eq!(
            accounts_url("https://bridge.simplefin.org/simplefin", 10, 20),
            "https://bridge.simplefin.org/simplefin/accounts?start-date=10&end-date=20&version=2"
        );
    }
}
