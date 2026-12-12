//! Candid types for month-end: periods, the close checklist, reopen requests and
//! opening balances (#95). Kept apart from `api.rs` so the month-end screens can
//! grow without touching the shared types.

use crate::api::{id, line_in, ApiError, JournalLine};
use bos_core::period as p;
use candid::{CandidType, Principal};
use serde::Deserialize;

fn principal(text: &str) -> Principal {
    Principal::from_text(text).unwrap_or(Principal::anonymous())
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodStatus {
    Open,
    /// Only the accountant's manual entries go in.
    SoftClosed,
    /// Nothing posts; the owner can reopen it (24-hour wait).
    HardClosed,
}

impl From<p::Status> for PeriodStatus {
    fn from(s: p::Status) -> Self {
        match s {
            p::Status::Open => PeriodStatus::Open,
            p::Status::SoftClosed => PeriodStatus::SoftClosed,
            p::Status::HardClosed => PeriodStatus::HardClosed,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseItem {
    DrawersClosed,
    BankReconciled,
    DocumentsApproved,
}

impl From<CloseItem> for p::CheckItem {
    fn from(i: CloseItem) -> Self {
        match i {
            CloseItem::DrawersClosed => p::CheckItem::DrawersClosed,
            CloseItem::BankReconciled => p::CheckItem::BankReconciled,
            CloseItem::DocumentsApproved => p::CheckItem::DocumentsApproved,
        }
    }
}

impl From<p::CheckItem> for CloseItem {
    fn from(i: p::CheckItem) -> Self {
        match i {
            p::CheckItem::DrawersClosed => CloseItem::DrawersClosed,
            p::CheckItem::BankReconciled => CloseItem::BankReconciled,
            p::CheckItem::DocumentsApproved => CloseItem::DocumentsApproved,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseCheckState {
    Done,
    /// Doesn't apply this month; the note says why.
    NotNeeded,
}

impl From<CloseCheckState> for p::CheckState {
    fn from(s: CloseCheckState) -> Self {
        match s {
            CloseCheckState::Done => p::CheckState::Done,
            CloseCheckState::NotNeeded => p::CheckState::NotNeeded,
        }
    }
}

impl From<p::CheckState> for CloseCheckState {
    fn from(s: p::CheckState) -> Self {
        match s {
            p::CheckState::Done => CloseCheckState::Done,
            p::CheckState::NotNeeded => CloseCheckState::NotNeeded,
        }
    }
}

/// One line of a month's close checklist: an office or location and an item.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CloseCheckView {
    pub unit_id: u64,
    pub unit_name: String,
    pub item: CloseItem,
    /// Absent until someone ticks it.
    pub state: Option<CloseCheckState>,
    pub note: String,
    pub by: Option<Principal>,
    pub at_ns: Option<u64>,
}

impl From<p::Check> for CloseCheckView {
    fn from(c: p::Check) -> Self {
        CloseCheckView {
            unit_id: c.unit_id as u64,
            unit_name: c.unit_name,
            item: c.item.into(),
            state: c.state.map(Into::into),
            note: c.note,
            by: c.by.as_deref().map(principal),
            at_ns: c.at_ns,
        }
    }
}

/// Ticks or clears one checklist item.
#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct SetCloseCheck {
    pub legal_entity_id: u64,
    /// YYYYMM.
    pub period: u32,
    pub unit_id: u64,
    pub item: CloseItem,
    /// Absent clears the tick.
    pub state: Option<CloseCheckState>,
    pub note: String,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReopenStatus {
    /// Waiting for the owner.
    Requested,
    /// Takes effect at `effective_at_ns`, 24 hours after approval.
    Approved,
    Declined,
    Cancelled,
}

impl From<p::ReopenStatus> for ReopenStatus {
    fn from(s: p::ReopenStatus) -> Self {
        match s {
            p::ReopenStatus::Requested => ReopenStatus::Requested,
            p::ReopenStatus::Approved => ReopenStatus::Approved,
            p::ReopenStatus::Declined => ReopenStatus::Declined,
            p::ReopenStatus::Cancelled => ReopenStatus::Cancelled,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReopenView {
    pub id: u64,
    pub period: u32,
    pub reason: String,
    pub requested_by: Principal,
    pub requested_at_ns: u64,
    pub status: ReopenStatus,
    pub decided_by: Option<Principal>,
    pub effective_at_ns: Option<u64>,
}

impl From<p::Reopen> for ReopenView {
    fn from(r: p::Reopen) -> Self {
        ReopenView {
            id: r.id as u64,
            period: r.period,
            reason: r.reason,
            requested_by: principal(&r.requested_by),
            requested_at_ns: r.requested_at_ns,
            status: r.status.into(),
            decided_by: r.decided_by.as_deref().map(principal),
            effective_at_ns: r.effective_at_ns,
        }
    }
}

/// One month on the Periods screen.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PeriodView {
    /// YYYYMM.
    pub period: u32,
    pub status: PeriodStatus,
    pub soft_closed_by: Option<Principal>,
    pub hard_closed_by: Option<Principal>,
    pub hard_closed_at_ns: Option<u64>,
    pub checks_done: u32,
    pub checks_total: u32,
    /// Journals in this month waiting for approval (they block the soft close).
    pub waiting_journals: u32,
    /// The latest reopen requests, newest first.
    pub reopens: Vec<ReopenView>,
}

impl From<p::PeriodSummary> for PeriodView {
    fn from(s: p::PeriodSummary) -> Self {
        PeriodView {
            period: s.period,
            status: s.status.into(),
            soft_closed_by: s.soft_closed_by.as_deref().map(principal),
            hard_closed_by: s.hard_closed_by.as_deref().map(principal),
            hard_closed_at_ns: s.hard_closed_at_ns,
            checks_done: s.checks_done,
            checks_total: s.checks_total,
            waiting_journals: s.waiting_journals,
            reopens: s.reopens.into_iter().map(Into::into).collect(),
        }
    }
}

/// A company's opening balances: one balanced journal, dated the day before the
/// books start.
#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct NewOpeningBalances {
    pub legal_entity_id: u64,
    /// YYYY-MM-DD.
    pub as_of_date: String,
    pub lines: Vec<JournalLine>,
}

impl NewOpeningBalances {
    pub fn lines(self) -> Result<Vec<bos_core::ledger::LineInput>, ApiError> {
        self.lines.into_iter().map(line_in).collect()
    }
}

/// Which posted lines to show in the general ledger.
#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct LedgerQueryView {
    pub legal_entity_id: u64,
    pub account_id: Option<u64>,
    pub unit_id: Option<u64>,
    /// YYYYMM.
    pub from_period: u32,
    pub to_period: u32,
    /// The last line id you saw, for the next page.
    pub before_line_id: Option<u64>,
    pub limit: u32,
}

impl LedgerQueryView {
    pub fn to_core(&self) -> Result<bos_core::ledger::LedgerQuery, ApiError> {
        Ok(bos_core::ledger::LedgerQuery {
            legal_entity_id: id(self.legal_entity_id)?,
            account_id: self.account_id.map(id).transpose()?,
            unit_id: self.unit_id.map(id).transpose()?,
            from_period: self.from_period,
            to_period: self.to_period,
            before_line_id: self.before_line_id.map(id).transpose()?,
            limit: self.limit,
        })
    }
}

/// One posted line in the general ledger.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LedgerLineView {
    pub line_id: u64,
    pub journal_id: u64,
    pub entry_date: String,
    pub period: u32,
    /// Where it came from: manual, opening, bank_import, ...
    pub source: String,
    pub journal_memo: String,
    pub line_memo: String,
    pub account_id: u64,
    pub unit_id: u64,
    pub debit_cents: u64,
    pub credit_cents: u64,
}

impl From<bos_core::ledger::LedgerLine> for LedgerLineView {
    fn from(l: bos_core::ledger::LedgerLine) -> Self {
        LedgerLineView {
            line_id: l.line_id as u64,
            journal_id: l.journal_id as u64,
            entry_date: l.entry_date,
            period: l.period,
            source: l.source,
            journal_memo: l.journal_memo,
            line_memo: l.line_memo,
            account_id: l.account_id as u64,
            unit_id: l.unit_id as u64,
            debit_cents: l.debit_cents as u64,
            credit_cents: l.credit_cents as u64,
        }
    }
}
