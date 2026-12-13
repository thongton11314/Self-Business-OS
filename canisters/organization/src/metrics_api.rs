//! Candid types for the health numbers and post-deploy invariants (#42).

use bos_core::metrics as m;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TableRowsView {
    pub table: String,
    pub rows: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct UnbalancedView {
    pub legal_entity_id: u64,
    /// Debits less credits over every posted line.
    pub difference_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InvariantsView {
    /// True when every company's posted journals balance.
    pub books_balance: bool,
    pub unbalanced: Vec<UnbalancedView>,
    pub tables: Vec<TableRowsView>,
    pub schema: u32,
}

impl From<m::Invariants> for InvariantsView {
    fn from(i: m::Invariants) -> Self {
        Self {
            books_balance: i.books_balance,
            unbalanced: i
                .unbalanced
                .into_iter()
                .map(|u| UnbalancedView {
                    legal_entity_id: u.legal_entity_id as u64,
                    difference_cents: u.difference_cents,
                })
                .collect(),
            tables: i
                .tables
                .into_iter()
                .map(|t| TableRowsView {
                    table: t.table,
                    rows: t.rows,
                })
                .collect(),
            schema: i.schema,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MethodStatView {
    pub method: String,
    pub calls: u64,
    pub errors: u64,
    pub instructions_total: u64,
    pub instructions_max: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FeedStatusView {
    pub feed: String,
    pub last_run_ns: Option<u64>,
    pub has_error: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EmailStatusView {
    pub queued: u64,
    pub sent: u64,
    pub failed: u64,
    pub oldest_queued_ns: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MetricsView {
    pub cycles: candid::Nat,
    pub heap_bytes: u64,
    pub stable_bytes: u64,
    pub database_bytes: u64,
    /// Update calls since the last upgrade, most instructions first.
    pub methods: Vec<MethodStatView>,
    pub started_at_ns: u64,
    pub invariants: InvariantsView,
    pub feeds: Vec<FeedStatusView>,
    pub email: EmailStatusView,
    pub denied_last_day: u64,
    pub audit_events: u64,
}

impl From<m::Metrics> for MetricsView {
    fn from(x: m::Metrics) -> Self {
        Self {
            cycles: candid::Nat::from(x.runtime.cycles),
            heap_bytes: x.runtime.heap_bytes,
            stable_bytes: x.runtime.stable_bytes,
            database_bytes: x.runtime.database_bytes,
            methods: x
                .runtime
                .methods
                .into_iter()
                .map(|s| MethodStatView {
                    method: s.method,
                    calls: s.calls,
                    errors: s.errors,
                    instructions_total: s.instructions_total,
                    instructions_max: s.instructions_max,
                })
                .collect(),
            started_at_ns: x.runtime.started_at_ns,
            invariants: x.invariants.into(),
            feeds: x
                .feeds
                .into_iter()
                .map(|f| FeedStatusView {
                    feed: f.feed,
                    last_run_ns: f.last_run_ns,
                    has_error: f.has_error,
                })
                .collect(),
            email: EmailStatusView {
                queued: x.email.queued,
                sent: x.email.sent,
                failed: x.email.failed,
                oldest_queued_ns: x.email.oldest_queued_ns,
            },
            denied_last_day: x.denied_last_day,
            audit_events: x.audit_events,
        }
    }
}

/// What the canister measures about itself, for [`bos_core::metrics::metrics`].
pub fn runtime(conn: &bos_core::rusqlite::Connection) -> m::Runtime {
    let measured = crate::ops_api::measure(conn);
    m::Runtime {
        cycles: measured.cycles,
        heap_bytes: measured.heap_bytes,
        stable_bytes: measured.stable_bytes,
        database_bytes: measured.database_bytes,
        methods: crate::stats::methods(),
        started_at_ns: crate::stats::started_at(),
    }
}
