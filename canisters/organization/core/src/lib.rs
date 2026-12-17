//! Business OS domain core: the organization canister's rules, in plain Rust.
//!
//! Nothing here calls the ICP system API, so every rule is unit-tested on a laptop
//! in milliseconds (design doc "Modules"). The canister passes in the caller and the
//! time, and runs each call inside one SQLite transaction so a change and its audit
//! event are stored together or not at all.
//!
//! Each module owns its own tables and exposes a small Rust interface; no module
//! writes another module's tables.

pub mod access;
pub mod access_review;
pub mod age;
pub mod announcements;
pub mod assistant;
pub mod audit;
pub mod availability;
pub mod backup;
pub mod bank;
#[cfg(any(test, feature = "bench"))]
pub mod bench;
pub mod bill_repeats;
pub mod bills;
pub mod budget_actual;
pub mod budgets;
pub mod bulk_invites;
pub mod cash;
pub mod cash_forecast;
pub mod catalogs;
pub mod chart;
pub mod checks;
pub mod claims;
pub mod client_sites;
pub mod clock_check;
pub mod comments;
pub mod customers;
pub mod cycle_topup;
pub mod dashboards;
pub mod digest;
pub mod directives;
pub mod email;
pub mod email_confirm;
pub mod error;
pub mod feed_accounts;
pub mod feeds;
pub mod files;
pub mod groups;
pub mod handover;
pub mod hiring;
pub mod holdings;
pub mod home;
pub mod hr_checklist;
pub mod hr_docs;
pub mod identity_link;
pub mod inbox;
pub mod insights;
pub mod integrations;
pub mod intercompany;
pub mod invitations;
pub mod invite;
pub mod invoices;
pub mod job_changes;
pub mod joining;
pub mod ledger;
pub mod licenses;
pub mod limits;
pub mod loans;
pub mod localtime;
pub mod locations_map;
pub mod loyalty;
pub mod mail_text;
pub mod matching;
pub mod metrics;
pub mod mfa;
pub mod migrate;
pub mod month_review;
pub mod moves;
pub mod ops;
pub mod org;
pub mod outside_assistant;
pub mod owners;
pub mod package;
pub mod past_years;
pub mod pay_method;
pub mod payroll;
pub mod payroll_register;
pub mod people;
pub mod perf_reviews;
pub mod period;
pub mod petty_cash;
pub mod pins;
pub mod place_today;
pub mod plaid;
pub mod privacy;
pub mod push;
pub mod reconcile;
pub mod record_money;
pub mod report_versions;
pub mod reports;
pub mod request_keys;
pub mod retainers;
pub mod reviews;
pub mod roles;
pub mod rule_suggestions;
pub mod sales;
pub mod saved_views;
pub mod scenarios;
pub mod schedule;
pub mod schedule_plan;
pub mod search;
pub mod self_approval;
pub mod sensitive;
pub mod setup;
pub mod shares;
pub mod shift_requests;
pub mod shift_swaps;
pub mod signin_move;
pub mod simplefin;
pub mod square;
pub mod sync;
pub mod tasks;
pub mod team_hours;
pub mod time;
pub mod time_fix;
pub mod time_off;
pub mod timeline;
pub mod timesheet;
pub mod training;
pub mod work_style;

#[cfg(any(test, feature = "test-util"))]
pub mod fixture;
#[cfg(test)]
mod hostile;
#[cfg(test)]
mod matrix;
#[cfg(any(test, feature = "staging-tools"))]
pub mod staging_tools;

pub use error::{CoreError, CoreResult};
pub use rusqlite;

/// Who is calling and when. Built by the canister from `msg_caller` and `time`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ctx {
    /// Caller principal as text, or `system` for init, upgrades and timers.
    pub actor: String,
    /// Time in nanoseconds since the Unix epoch.
    pub now_ns: u64,
}

impl Ctx {
    pub fn system(now_ns: u64) -> Self {
        Self {
            actor: audit::SYSTEM_ACTOR.to_string(),
            now_ns,
        }
    }
}

/// Runs `f` in a transaction: committed if it returns `Ok`, rolled back if it
/// returns `Err`. On ICP a trap also rolls back the whole message.
pub fn with_tx<R>(
    conn: &mut rusqlite::Connection,
    f: impl FnOnce(&rusqlite::Transaction<'_>) -> CoreResult<R>,
) -> CoreResult<R> {
    let tx = conn.transaction()?;
    let out = f(&tx)?;
    tx.commit()?;
    Ok(out)
}

/// Opens a database for tests with every migration applied.
#[cfg(any(test, feature = "test-util"))]
pub fn test_db() -> rusqlite::Connection {
    let mut c = rusqlite::Connection::open_in_memory().expect("open in-memory database");
    c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    migrate::run(&mut c, &Ctx::system(0)).expect("migrate");
    c
}
