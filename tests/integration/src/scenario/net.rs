//! The scenario on a real install (#431): each person signs their own calls
//! through icp-cli, the same tool the deploy scripts use, so this adds no
//! signing code of its own.
//!
//! Each person's key is derived from a secret the workflow passes in
//! (`SCENARIO_SECRET`), so the same people come back on every run and nothing
//! has to be stored between the stages. The keys are imported into a
//! throwaway icp-cli home that is deleted with the driver.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use candid::Principal;
use sha2::{Digest, Sha256};

use super::driver::Driver;

/// PKCS#8 header of an Ed25519 private key, before its 32-byte seed.
const ED25519_PKCS8_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// Where and how the calls go.
pub struct NetConfig {
    /// The icp-cli binary.
    pub icp: PathBuf,
    /// The organization canister.
    pub canister: Principal,
    /// `-n ic`, or `-n <url> -k fetch` for a local replica.
    pub network: Vec<String>,
    /// The app address invite links start with.
    pub origin: String,
    /// The secret every person's key is derived from.
    pub secret: String,
    /// How long [`Driver::settle`] waits: one sales timer period on the network.
    pub settle: Duration,
}

/// The scenario on the network, through icp-cli.
pub struct NetDriver {
    cfg: NetConfig,
    home: PathBuf,
    principals: RefCell<BTreeMap<String, Principal>>,
    /// Update calls by method, for the run report.
    pub calls: RefCell<BTreeMap<String, u32>>,
}

/// The 32-byte Ed25519 seed of `slug`'s key.
pub fn seed(secret: &str, slug: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"business-os-scenario/v1/");
    h.update(secret.as_bytes());
    h.update(b"/");
    h.update(slug.as_bytes());
    h.finalize().into()
}

/// `slug`'s key as a PEM file icp-cli can import.
pub fn pem(secret: &str, slug: &str) -> String {
    let mut der = ED25519_PKCS8_PREFIX.to_vec();
    der.extend_from_slice(&seed(secret, slug));
    let b64 = base64(&der);
    format!("-----BEGIN PRIVATE KEY-----\n{b64}\n-----END PRIVATE KEY-----\n")
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim().trim_start_matches("0x");
    if !s.len().is_multiple_of(2) {
        return Err(format!("odd hex reply: {s}"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

/// Hides 64-character hex strings (invite codes) in error text.
fn redact(s: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    for ch in s.chars() {
        if ch.is_ascii_hexdigit() {
            run.push(ch);
            continue;
        }
        out.push_str(if run.len() >= 64 { "<hidden>" } else { &run });
        run.clear();
        out.push(ch);
    }
    out.push_str(if run.len() >= 64 { "<hidden>" } else { &run });
    out
}

impl NetDriver {
    pub fn new(cfg: NetConfig) -> Self {
        let home = std::env::temp_dir().join(format!(
            "bos-scenario-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&home).expect("icp home");
        Self {
            cfg,
            home,
            principals: RefCell::new(BTreeMap::new()),
            calls: RefCell::new(BTreeMap::new()),
        }
    }

    fn icp(&self) -> Command {
        let mut c = Command::new(&self.cfg.icp);
        c.env("ICP_HOME", &self.home);
        c
    }

    fn identity(slug: &str) -> String {
        format!("scenario-{slug}")
    }

    /// Imports `slug`'s key on first use and returns its principal.
    fn ensure(&self, slug: &str) -> Principal {
        if let Some(p) = self.principals.borrow().get(slug) {
            return *p;
        }
        let file = self.home.join(format!("{slug}.pem"));
        {
            use std::io::Write;
            #[cfg(unix)]
            use std::os::unix::fs::OpenOptionsExt;
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create(true).truncate(true);
            #[cfg(unix)]
            o.mode(0o600);
            let mut f = o.open(&file).expect("key file");
            f.write_all(pem(&self.cfg.secret, slug).as_bytes())
                .expect("key file");
        }
        let out = self
            .icp()
            .args(["identity", "import", &Self::identity(slug), "--from-pem"])
            .arg(&file)
            .args(["--storage", "plaintext"])
            .output()
            .expect("icp identity import");
        let _ = std::fs::remove_file(&file);
        assert!(
            out.status.success(),
            "importing {slug}'s key failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let out = self
            .icp()
            .args(["identity", "principal", "--identity", &Self::identity(slug)])
            .output()
            .expect("icp identity principal");
        assert!(out.status.success(), "principal of {slug}");
        let p =
            Principal::from_text(String::from_utf8_lossy(&out.stdout).trim()).expect("principal");
        self.principals.borrow_mut().insert(slug.into(), p);
        p
    }

    fn call(&self, slug: &str, method: &str, arg: Vec<u8>, query: bool) -> Result<Vec<u8>, String> {
        self.ensure(slug);
        let mut c = self.icp();
        c.args([
            "canister",
            "call",
            &self.cfg.canister.to_text(),
            method,
            &hex(&arg),
        ])
        .args([
            "--args-format",
            "hex",
            "-o",
            "hex",
            "--identity",
            &Self::identity(slug),
        ])
        .args(&self.cfg.network);
        if query {
            c.arg("--query");
        }
        let out = c.output().map_err(|e| format!("icp-cli: {e}"))?;
        if !out.status.success() {
            return Err(redact(&format!(
                "{}{}",
                String::from_utf8_lossy(&out.stderr),
                String::from_utf8_lossy(&out.stdout)
            )));
        }
        unhex(&String::from_utf8_lossy(&out.stdout))
    }
}

impl Drop for NetDriver {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Driver for NetDriver {
    fn principal(&self, slug: &str) -> Principal {
        self.ensure(slug)
    }

    fn update_raw(&self, slug: &str, method: &str, arg: Vec<u8>) -> Result<Vec<u8>, String> {
        *self.calls.borrow_mut().entry(method.into()).or_default() += 1;
        self.call(slug, method, arg, false)
    }

    fn query_raw(&self, slug: &str, method: &str, arg: Vec<u8>) -> Result<Vec<u8>, String> {
        self.call(slug, method, arg, true)
    }

    fn now_ns(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64
    }

    fn clock_to(&self, _ns: u64) {}

    fn settle(&self) {
        std::thread::sleep(self.cfg.settle);
    }

    fn app_origin(&self) -> String {
        self.cfg.origin.clone()
    }

    fn moves_clock(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_stable_and_per_person() {
        assert_eq!(seed("s", "a"), seed("s", "a"));
        assert_ne!(seed("s", "a"), seed("s", "b"));
        assert_ne!(seed("s", "a"), seed("t", "a"));
        let p = pem("s", "a");
        assert!(p.starts_with("-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEI"));
    }

    #[test]
    fn invite_codes_are_hidden_in_errors() {
        let code = "ab".repeat(32);
        assert_eq!(redact(&format!("bad {code}.")), "bad <hidden>.");
        assert_eq!(redact("id 42 ok"), "id 42 ok");
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }
}
