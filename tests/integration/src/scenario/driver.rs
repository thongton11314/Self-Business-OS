//! How the scenario reaches a canister: a local replica (PocketIC) today, the
//! real network later (#431). The scenario only ever calls public methods as
//! the person who would make the call, so both drivers exercise the same
//! access checks the app's screens do.

use std::cell::RefCell;
use std::collections::BTreeMap;

use candid::{decode_one, encode_args, CandidType, Principal};
use pocket_ic::PocketIc;

/// Who makes a call: the owner (bootstrap identity) or a scenario person by slug.
pub trait Driver {
    /// The principal the scenario person `slug` signs with.
    fn principal(&self, slug: &str) -> Principal;
    /// An update call as `slug`; `Err` is a reject (not an `ApiError`).
    fn update_raw(&self, slug: &str, method: &str, arg: Vec<u8>) -> Result<Vec<u8>, String>;
    /// A query call as `slug`.
    fn query_raw(&self, slug: &str, method: &str, arg: Vec<u8>) -> Result<Vec<u8>, String>;
    /// The canister's clock now (ns since the epoch).
    fn now_ns(&self) -> u64;
    /// Moves the clock forward to `ns`. A local replica jumps; the network can't,
    /// so its driver refuses a time in the future (dated steps carry their dates).
    fn clock_to(&self, ns: u64);
    /// Lets the canister's timers run (posting closed sales days and so on).
    fn settle(&self);
    /// The app address links (invites, invoices) must start with.
    fn app_origin(&self) -> String;
    /// Whether [`Driver::clock_to`] can move the clock. The real network can't
    /// (#431): dated records keep their dates, approvals carry the day they
    /// happen, and steps that only work in real time (clock-ins, timesheets)
    /// happen once, on the day of the run.
    fn moves_clock(&self) -> bool {
        true
    }
}

/// Calls `method` as `slug` and decodes its single reply; panics on a reject or
/// a decode error, naming the step.
pub fn call<R: serde::de::DeserializeOwned + CandidType>(
    d: &dyn Driver,
    slug: &str,
    method: &str,
    args: impl candid::utils::ArgumentEncoder,
) -> R {
    let bytes = d
        .update_raw(slug, method, encode_args(args).expect("encode"))
        .unwrap_or_else(|e| panic!("{slug}: {method} rejected: {e}"));
    decode_one(&bytes).unwrap_or_else(|e| panic!("{slug}: decode {method}: {e}"))
}

/// Same as [`call`] for a query.
pub fn read<R: serde::de::DeserializeOwned + CandidType>(
    d: &dyn Driver,
    slug: &str,
    method: &str,
    args: impl candid::utils::ArgumentEncoder,
) -> R {
    let bytes = d
        .query_raw(slug, method, encode_args(args).expect("encode"))
        .unwrap_or_else(|e| panic!("{slug}: {method} rejected: {e}"));
    decode_one(&bytes).unwrap_or_else(|e| panic!("{slug}: decode {method}: {e}"))
}

/// The scenario in a local replica.
pub struct PicDriver<'a> {
    pub pic: &'a PocketIc,
    pub canister: Principal,
    pub owner: Principal,
    pub origin: String,
    /// Counts update calls by method, for the run report.
    pub calls: RefCell<BTreeMap<String, u32>>,
    /// Behave like the network: the clock never jumps, and each call takes a
    /// couple of seconds, so timers run as they would on staging.
    pub fixed_clock: bool,
}

impl<'a> PicDriver<'a> {
    pub fn new(pic: &'a PocketIc, canister: Principal, owner: Principal, origin: &str) -> Self {
        Self {
            pic,
            canister,
            owner,
            origin: origin.into(),
            calls: RefCell::new(BTreeMap::new()),
            fixed_clock: false,
        }
    }

    /// The same replica, run the way the network runs (see `fixed_clock`).
    pub fn like_the_network(mut self) -> Self {
        self.fixed_clock = true;
        self
    }
}

/// What one call takes on the network, about.
const NETWORK_CALL: std::time::Duration = std::time::Duration::from_secs(2);

/// A stable principal per scenario person in the local replica. The network
/// driver derives a signing key per person from a secret seed instead.
pub fn local_principal(slug: &str) -> Principal {
    Principal::self_authenticating(format!("business-os-scenario-{slug}").as_bytes())
}

impl Driver for PicDriver<'_> {
    fn principal(&self, slug: &str) -> Principal {
        if slug == super::OWNER {
            self.owner
        } else {
            local_principal(slug)
        }
    }

    fn update_raw(&self, slug: &str, method: &str, arg: Vec<u8>) -> Result<Vec<u8>, String> {
        *self.calls.borrow_mut().entry(method.into()).or_default() += 1;
        if self.fixed_clock {
            self.pic.advance_time(NETWORK_CALL);
        }
        self.pic
            .update_call(self.canister, self.principal(slug), method, arg)
            .map_err(|e| format!("{e:?}"))
    }

    fn query_raw(&self, slug: &str, method: &str, arg: Vec<u8>) -> Result<Vec<u8>, String> {
        self.pic
            .query_call(self.canister, self.principal(slug), method, arg)
            .map_err(|e| format!("{e:?}"))
    }

    fn now_ns(&self) -> u64 {
        self.pic.get_time().as_nanos_since_unix_epoch()
    }

    fn clock_to(&self, ns: u64) {
        if self.fixed_clock {
            self.pic.tick();
            return;
        }
        let now = self.now_ns();
        // Each round moves the replica's clock a little, so a step at the
        // same minute as the last one may find the clock just past it.
        assert!(
            ns + 60_000_000_000 >= now,
            "the scenario's clock only moves forward: asked {} but it is {}",
            fmt_ns(ns),
            fmt_ns(now)
        );
        if ns > now {
            self.pic
                .set_time(pocket_ic::Time::from_nanos_since_unix_epoch(ns));
        }
        // One round so timers due by now run before the next call.
        self.pic.tick();
    }

    fn settle(&self) {
        if self.fixed_clock {
            // On the network this waits out one 15-minute timer period, in
            // which a long timer run (posting many sales days) spans many rounds.
            self.pic
                .advance_time(std::time::Duration::from_secs(16 * 60));
            for _ in 0..200 {
                self.pic.tick();
            }
        }
        for _ in 0..5 {
            self.pic.tick();
        }
    }

    fn app_origin(&self) -> String {
        self.origin.clone()
    }

    fn moves_clock(&self) -> bool {
        !self.fixed_clock
    }
}

/// A UTC time for messages.
pub fn fmt_ns(ns: u64) -> String {
    let secs = (ns / 1_000_000_000) as i64;
    let (y, m, d) = bos_core::localtime::civil_from_days(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        t / 3600,
        t % 3600 / 60
    )
}
