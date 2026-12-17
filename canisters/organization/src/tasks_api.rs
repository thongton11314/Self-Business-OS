//! Candid types for the tasks inbox (#104) and the hourly approval reminders.

use crate::api::{id, ApiError};
use bos_core::tasks as t;
use candid::CandidType;
use serde::Deserialize;

/// How often late approvals are checked for reminder emails.
pub const NUDGE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Starts the hourly reminder timer (on install and upgrade).
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(NUDGE_INTERVAL, || async {
        if crate::frozen() {
            return;
        }
        // Late onboarding and offboarding items reach their owners' Tasks
        // first, so the nudge below can email them (#591).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                bos_core::hr_checklist::raise_late(tx, crate::now_ns())
            })
        });
        // Refresher training due in 60, 30 or 7 days, or lapsing today (#627).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                bos_core::training::progress::remind_due(tx, crate::now_ns())
            })
        });
        // Licenses reaching 60, 30 or 7 days before expiry (#587).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::licenses::remind(tx, crate::now_ns()))
        });
        // Approved pay and job changes whose date has come (#589).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                bos_core::job_changes::apply_due(tx, crate::now_ns())
            })
        });
        let sent =
            crate::db::with_conn(|c| bos_core::with_tx(c, |tx| t::nudge(tx, crate::now_ns())));
        // Bank accounts' books account changes whose 24 hours passed (#211).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| {
                bos_core::bank::apply_due_ledger_changes(tx, crate::now_ns())
            })
        });
        // Repeating bills due today (#299).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::bill_repeats::run_due(tx, crate::now_ns()))
        });
        // Retainer invoices due today (#301).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::retainers::run_due(tx, crate::now_ns()))
        });
        // Request keys over a day old (#456).
        let _ = crate::db::with_conn(|c| bos_core::request_keys::sweep(c, crate::now_ns()));
        // Clock-in photos older than 30 days (#444).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::clock_check::sweep(tx, crate::now_ns()))
        });
        // "Still working?" and the automatic clock-out (#460).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::time_fix::auto_close(tx, crate::now_ns()))
        });
        // Shift requests: expire, remind the approvers, tell the owner (#595).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::shift_requests::tick(tx, crate::now_ns()))
        });
        // Shift swaps: expire, remind the approvers, tell the owner (#596).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::shift_swaps::tick(tx, crate::now_ns()))
        });
        // Weekly "publish next week" reminder per place (#598).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::schedule_plan::tick(tx, crate::now_ns()))
        });
        // Availability changes: remind the approvers, tell the owner (#597).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::availability::tick(tx, crate::now_ns()))
        });
        crate::push_api::kick();
        // Deposit bags not in the bank 2 days after close (#92).
        let _ = crate::db::with_conn(|c| {
            bos_core::with_tx(c, |tx| bos_core::cash::remind_bags(tx, crate::now_ns()))
        });
        if matches!(sent, Ok(n) if n > 0) {
            crate::mailer::kick();
        }
    });
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKindKey {
    Claim,
    Timesheet,
    Bill,
    InvoiceCredit,
    Budget,
    Reminder,
    Mention,
}

impl From<t::Kind> for TaskKindKey {
    fn from(v: t::Kind) -> Self {
        match v {
            t::Kind::Claim => TaskKindKey::Claim,
            t::Kind::Timesheet => TaskKindKey::Timesheet,
            t::Kind::Bill => TaskKindKey::Bill,
            t::Kind::InvoiceCredit => TaskKindKey::InvoiceCredit,
            t::Kind::Budget => TaskKindKey::Budget,
            t::Kind::Reminder => TaskKindKey::Reminder,
            t::Kind::Mention => TaskKindKey::Mention,
        }
    }
}

/// One line in the inbox.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TaskView {
    pub key: String,
    pub kind: TaskKindKey,
    pub id: u64,
    pub title: String,
    pub node_id: Option<u64>,
    pub record: Option<String>,
    pub since_ns: u64,
    pub due_date: Option<String>,
    pub late: bool,
    /// Where it is acted on: an app path with the tab, such as `/bills?tab=bills&bill=4`.
    pub path: Option<String>,
    /// The receipt or bill file to show on the card (#387); claims and bills only.
    pub file_id: Option<u64>,
    /// Timesheets only: hours against the published schedule (#617).
    pub sheet: Option<SheetCheckView>,
}

/// A timesheet's hours against the schedule; `matches` is what bulk approve
/// requires (#617, board 104).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SheetCheckView {
    pub worked_min: u32,
    pub scheduled_min: u32,
    pub overtime_min: u32,
    pub matches: bool,
}

impl From<t::Task> for TaskView {
    fn from(v: t::Task) -> Self {
        let path = v.path();
        Self {
            key: v.key,
            kind: v.kind.into(),
            id: v.id as u64,
            title: v.title,
            node_id: v.node_id.map(|n| n as u64),
            record: v.record,
            since_ns: v.since_ns,
            due_date: v.due_date,
            late: v.late,
            path,
            file_id: v.file_id.map(|f| f as u64),
            sheet: v.sheet.map(|c| SheetCheckView {
                worked_min: c.worked_min.clamp(0, i64::from(u32::MAX)) as u32,
                scheduled_min: c.scheduled_min.clamp(0, i64::from(u32::MAX)) as u32,
                overtime_min: c.overtime_min.clamp(0, i64::from(u32::MAX)) as u32,
                matches: c.matches(),
            }),
        }
    }
}

/// A reminder to set for yourself.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReminderView {
    pub title: String,
    pub due_date: Option<String>,
    pub record: Option<String>,
}

impl ReminderView {
    pub fn to_core(&self) -> t::ReminderInput {
        t::ReminderInput {
            title: self.title.clone(),
            due_date: self.due_date.clone(),
            record: self.record.clone(),
        }
    }
}

pub fn task_id(v: u64) -> Result<i64, ApiError> {
    id(v)
}
