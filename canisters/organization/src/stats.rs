//! Per-method counters for update calls since the last install or upgrade (#42).
//! Kept in memory: they reset on upgrade, and queries can't change state, so
//! only update calls (and timer work run through them) are counted.

use bos_core::metrics::MethodStat;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

thread_local! {
    static METHODS: RefCell<BTreeMap<String, MethodStat>> = const { RefCell::new(BTreeMap::new()) };
    static STARTED_AT: Cell<u64> = const { Cell::new(0) };
}

/// Instructions used so far in this call (0 in native tests).
pub fn instructions() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        ic_cdk::api::performance_counter(0)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

/// Counts one finished update call.
pub fn record(method: &str, ok: bool, instructions: u64) {
    METHODS.with(|m| {
        let mut m = m.borrow_mut();
        let s = m.entry(method.to_string()).or_insert_with(|| MethodStat {
            method: method.to_string(),
            ..MethodStat::default()
        });
        s.calls += 1;
        if !ok {
            s.errors += 1;
        }
        s.instructions_total = s.instructions_total.saturating_add(instructions);
        s.instructions_max = s.instructions_max.max(instructions);
    });
}

/// Every counted method, most instructions first.
pub fn methods() -> Vec<MethodStat> {
    let mut v: Vec<MethodStat> = METHODS.with(|m| m.borrow().values().cloned().collect());
    v.sort_by(|a, b| {
        b.instructions_total
            .cmp(&a.instructions_total)
            .then(a.method.cmp(&b.method))
    });
    v
}

pub fn mark_started(now_ns: u64) {
    STARTED_AT.with(|s| s.set(now_ns));
}

pub fn started_at() -> u64 {
    STARTED_AT.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_calls_errors_and_instructions() {
        record("a", true, 10);
        record("a", false, 30);
        record("b", true, 5);
        let m = methods();
        let a = m.iter().find(|s| s.method == "a").unwrap();
        assert_eq!(
            (a.calls, a.errors, a.instructions_total, a.instructions_max),
            (2, 1, 40, 30)
        );
        assert_eq!(m[0].method, "a");
    }
}
