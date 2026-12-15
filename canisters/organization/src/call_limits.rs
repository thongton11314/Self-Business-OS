//! How often one person can act (#453, decision 0003 #18, decision 0056).
//!
//! Every update a person makes is counted here, per minute and per day (UTC).
//! Past the limit the call is refused inside the canister with a clear
//! message. `inspect_message` reads the same counts and drops a caller's
//! calls for free once they are well past the limit (twice the minute limit or
//! the day limit), so a script on a stolen session stops costing cycles while a
//! person who taps fast still gets a readable message.
//!
//! The counts live on the heap: an upgrade clears them, which is harmless.
//! Controllers, the files canister and timers are never counted. An async
//! method that goes through two wrappers counts twice; the limits leave room.

use crate::api::{ApiError, ApiResult};
use candid::{CandidType, Deserialize};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// Updates one person may make in a minute.
pub const PER_MINUTE: u32 = 60;
/// Updates one person may make in a UTC day.
pub const PER_DAY: u32 = 3_000;
/// People tracked at once before old entries are dropped (only people with
/// access get this far, so this is far above any real team).
pub const MAX_TRACKED: usize = 10_000;

const MINUTE_NS: u64 = 60 * 1_000_000_000;
const DAY_NS: u64 = 24 * 60 * MINUTE_NS;

/// The message a person sees past the minute limit.
pub const TOO_FAST: &str = "you're doing that too fast; wait a minute and try again";
/// The message a person sees past the day limit.
pub const TOO_MANY_TODAY: &str = "you've reached today's limit of actions; try again tomorrow";

/// The limits in force. Controllers can change them (tests and the scenario
/// runner raise them); an upgrade puts back the defaults.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallLimits {
    pub per_minute: u32,
    pub per_day: u32,
}

impl Default for CallLimits {
    fn default() -> Self {
        CallLimits {
            per_minute: PER_MINUTE,
            per_day: PER_DAY,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Count {
    minute: u64,
    in_minute: u32,
    day: u64,
    in_day: u32,
}

impl Count {
    /// The counts as they stand at `now` (a new minute or day starts at zero).
    fn at(self, now: u64) -> Count {
        let (minute, day) = (now / MINUTE_NS, now / DAY_NS);
        Count {
            minute,
            in_minute: if self.minute == minute {
                self.in_minute
            } else {
                0
            },
            day,
            in_day: if self.day == day { self.in_day } else { 0 },
        }
    }
}

/// Counts per caller.
#[derive(Default)]
pub struct Counter {
    limits: CallLimits,
    counts: BTreeMap<String, Count>,
}

impl Counter {
    pub fn limits(&self) -> CallLimits {
        self.limits
    }

    pub fn set_limits(&mut self, limits: CallLimits) {
        self.limits = limits;
    }

    fn current(&self, who: &str, now: u64) -> Count {
        self.counts.get(who).copied().unwrap_or_default().at(now)
    }

    /// Whether the free ingress filter should still let `who` through: true
    /// until they are well past a limit.
    pub fn admits(&self, who: &str, now: u64) -> bool {
        let c = self.current(who, now);
        c.in_minute < self.limits.per_minute.saturating_mul(2) && c.in_day < self.limits.per_day
    }

    /// Counts one call by `who`; refuses it past a limit. A refused call still
    /// counts, so a script that keeps going is soon dropped for free.
    pub fn count(&mut self, who: &str, now: u64) -> Result<(), &'static str> {
        let mut c = self.current(who, now);
        let refused = if c.in_day >= self.limits.per_day {
            Some(TOO_MANY_TODAY)
        } else if c.in_minute >= self.limits.per_minute {
            Some(TOO_FAST)
        } else {
            None
        };
        c.in_minute = c.in_minute.saturating_add(1);
        c.in_day = c.in_day.saturating_add(1);
        if !self.counts.contains_key(who) && self.counts.len() >= MAX_TRACKED {
            self.prune(now);
        }
        self.counts.insert(who.to_string(), c);
        refused.map_or(Ok(()), Err)
    }

    /// Drops callers with nothing counted today; if that isn't enough, the
    /// ones least active today.
    fn prune(&mut self, now: u64) {
        let today = now / DAY_NS;
        self.counts.retain(|_, c| c.day == today);
        while self.counts.len() >= MAX_TRACKED {
            let Some(least) = self
                .counts
                .iter()
                .min_by_key(|(_, c)| c.in_day)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.counts.remove(&least);
        }
    }

    #[cfg(test)]
    fn tracked(&self) -> usize {
        self.counts.len()
    }
}

thread_local! {
    static COUNTER: RefCell<Counter> = RefCell::default();
}

/// See [`Counter::admits`].
pub fn admits(who: &str, now: u64) -> bool {
    COUNTER.with_borrow(|c| c.admits(who, now))
}

/// Counts an update by `who`; refuses it with a readable message past a limit.
pub fn count(who: &str, now: u64) -> ApiResult<()> {
    COUNTER
        .with_borrow_mut(|c| c.count(who, now))
        .map_err(|m| ApiError::Invalid(m.into()))
}

pub fn limits() -> CallLimits {
    COUNTER.with_borrow(|c| c.limits())
}

pub fn set_limits(limits: CallLimits) -> ApiResult<CallLimits> {
    if limits.per_minute == 0 || limits.per_day == 0 {
        return Err(ApiError::Invalid("limits are at least 1".into()));
    }
    COUNTER.with_borrow_mut(|c| c.set_limits(limits));
    Ok(limits)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_800_000_000 * 1_000_000_000;

    #[test]
    fn the_minute_limit_refuses_then_lets_go_after_a_minute() {
        let mut c = Counter::default();
        for _ in 0..PER_MINUTE {
            assert!(c.count("a", T0).is_ok());
        }
        assert_eq!(c.count("a", T0), Err(TOO_FAST));
        // Someone else isn't affected.
        assert!(c.count("b", T0).is_ok());
        // The ingress filter still lets them through (they get the message)...
        assert!(c.admits("a", T0));
        // ...until they are twice over.
        for _ in 0..PER_MINUTE {
            let _ = c.count("a", T0);
        }
        assert!(!c.admits("a", T0));
        // A new minute starts again.
        assert!(c.admits("a", T0 + MINUTE_NS));
        assert!(c.count("a", T0 + MINUTE_NS).is_ok());
    }

    #[test]
    fn the_day_limit_holds_until_the_next_day() {
        let mut c = Counter::default();
        c.set_limits(CallLimits {
            per_minute: 1_000,
            per_day: 5,
        });
        let day_start = (T0 / DAY_NS) * DAY_NS;
        for i in 0..5 {
            assert!(c.count("a", day_start + i * MINUTE_NS).is_ok());
        }
        let later = day_start + 10 * MINUTE_NS;
        assert_eq!(c.count("a", later), Err(TOO_MANY_TODAY));
        assert!(!c.admits("a", later));
        assert!(c.count("a", day_start + DAY_NS).is_ok());
    }

    #[test]
    fn tracking_stays_bounded() {
        let mut c = Counter::default();
        for i in 0..(MAX_TRACKED + 50) {
            let _ = c.count(&format!("p{i}"), T0);
        }
        assert!(c.tracked() <= MAX_TRACKED);
        // Yesterday's callers go first.
        let mut c = Counter::default();
        for i in 0..MAX_TRACKED {
            let _ = c.count(&format!("old{i}"), T0);
        }
        let _ = c.count("new", T0 + DAY_NS);
        assert_eq!(c.tracked(), 1);
    }

    #[test]
    fn limits_must_be_positive() {
        assert!(set_limits(CallLimits {
            per_minute: 0,
            per_day: 1
        })
        .is_err());
        let l = CallLimits {
            per_minute: 5,
            per_day: 10,
        };
        assert_eq!(set_limits(l), Ok(l));
        assert_eq!(limits(), l);
        set_limits(CallLimits::default()).unwrap();
    }
}
