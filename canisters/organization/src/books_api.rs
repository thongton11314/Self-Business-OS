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

use bos_core::reports as rp;

/// What a report covers.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportScopeKey {
    /// Every company added together.
    Organization,
    Company(u64),
    /// An office or location.
    Unit(u64),
}

impl ReportScopeKey {
    pub fn to_core(self) -> Result<rp::Scope, ApiError> {
        Ok(match self {
            ReportScopeKey::Organization => rp::Scope::Organization,
            ReportScopeKey::Company(c) => rp::Scope::Company(id(c)?),
            ReportScopeKey::Unit(u) => rp::Scope::Unit(id(u)?),
        })
    }
}

impl From<rp::Scope> for ReportScopeKey {
    fn from(s: rp::Scope) -> Self {
        match s {
            rp::Scope::Organization => ReportScopeKey::Organization,
            rp::Scope::Company(c) => ReportScopeKey::Company(c as u64),
            rp::Scope::Unit(u) => ReportScopeKey::Unit(u as u64),
        }
    }
}

/// A place you can report on.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReportScopeView {
    pub scope: ReportScopeKey,
    pub name: String,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementKind {
    ProfitAndLoss,
    /// As of the end of `to_period`.
    BalanceSheet,
    CashFlow,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportBasis {
    Accrual,
    /// P&L adjusted for receivables, payables, prepaids and deposits.
    Cash,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatementSection {
    Revenue,
    Expense,
    CashAdjustment,
    Asset,
    Liability,
    Equity,
    Operating,
    Investing,
    Financing,
}

#[derive(CandidType, Deserialize, Clone, Debug)]
pub struct StatementRequest {
    pub scope: ReportScopeKey,
    pub kind: StatementKind,
    pub basis: ReportBasis,
    /// YYYYMM; ignored for the balance sheet.
    pub from_period: u32,
    pub to_period: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StatementLineView {
    pub section: StatementSection,
    /// Account code, empty for computed lines.
    pub code: String,
    pub name: String,
    /// Accounts behind the number, to drill down into the general ledger.
    pub drill: Vec<DrillRef>,
    pub amount_cents: i64,
    /// Each company's part when several are combined (#298); empty otherwise.
    pub by_company: Vec<CompanyAmount>,
}

/// One company's part of a combined statement line.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompanyAmount {
    pub legal_entity_id: u64,
    pub amount_cents: i64,
}

/// A company's account behind a statement number.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrillRef {
    pub legal_entity_id: u64,
    pub account_id: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StatementTotal {
    pub name: String,
    pub amount_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StatementView {
    pub kind: StatementKind,
    pub basis: ReportBasis,
    pub from_period: u32,
    pub to_period: u32,
    pub lines: Vec<StatementLineView>,
    /// Combined statements: what is taken out per line, matched to `lines` by
    /// section and code (#298). Totals are after these.
    pub eliminations: Vec<StatementLineView>,
    /// Combined balance sheet: Due from minus Due to related companies. Not
    /// zero means the companies' books disagree.
    pub intercompany_mismatch_cents: i64,
    pub totals: Vec<StatementTotal>,
}

impl From<rp::Statement> for StatementView {
    fn from(s: rp::Statement) -> Self {
        StatementView {
            kind: match s.kind {
                rp::Kind::ProfitAndLoss => StatementKind::ProfitAndLoss,
                rp::Kind::BalanceSheet => StatementKind::BalanceSheet,
                rp::Kind::CashFlow => StatementKind::CashFlow,
            },
            basis: match s.basis {
                rp::Basis::Accrual => ReportBasis::Accrual,
                rp::Basis::Cash => ReportBasis::Cash,
            },
            from_period: s.from_period,
            to_period: s.to_period,
            lines: s.lines.into_iter().map(line_view).collect(),
            eliminations: s.eliminations.into_iter().map(line_view).collect(),
            intercompany_mismatch_cents: s.intercompany_mismatch_cents,
            totals: s
                .totals
                .into_iter()
                .map(|(name, amount_cents)| StatementTotal { name, amount_cents })
                .collect(),
        }
    }
}

fn line_view(l: rp::Line) -> StatementLineView {
    StatementLineView {
        section: match l.section {
            rp::Section::Revenue => StatementSection::Revenue,
            rp::Section::Expense => StatementSection::Expense,
            rp::Section::CashAdjustment => StatementSection::CashAdjustment,
            rp::Section::Asset => StatementSection::Asset,
            rp::Section::Liability => StatementSection::Liability,
            rp::Section::Equity => StatementSection::Equity,
            rp::Section::Operating => StatementSection::Operating,
            rp::Section::Investing => StatementSection::Investing,
            rp::Section::Financing => StatementSection::Financing,
        },
        code: l.code,
        name: l.name,
        drill: l
            .accounts
            .into_iter()
            .map(|(e, a)| DrillRef {
                legal_entity_id: e as u64,
                account_id: a as u64,
            })
            .collect(),
        amount_cents: l.amount_cents,
        by_company: l
            .by_entity
            .into_iter()
            .map(|(e, a)| CompanyAmount {
                legal_entity_id: e as u64,
                amount_cents: a,
            })
            .collect(),
    }
}

impl StatementRequest {
    pub fn kind(&self) -> rp::Kind {
        match self.kind {
            StatementKind::ProfitAndLoss => rp::Kind::ProfitAndLoss,
            StatementKind::BalanceSheet => rp::Kind::BalanceSheet,
            StatementKind::CashFlow => rp::Kind::CashFlow,
        }
    }
    pub fn basis(&self) -> rp::Basis {
        match self.basis {
            ReportBasis::Accrual => rp::Basis::Accrual,
            ReportBasis::Cash => rp::Basis::Cash,
        }
    }
}

/// One person who can work a company's books (decision 0083).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BookkeeperView {
    pub principal: Principal,
    pub name: String,
}

/// Who checks a company's bookkeeping entries (Settings › Approvals, board 127).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BookkeepingChecksView {
    pub legal_entity_id: u64,
    pub name: String,
    pub bookkeepers: Vec<BookkeeperView>,
    /// Two or more people: a second person checks. One: they approve their own.
    pub second_person: bool,
    /// Self-approvals in the last 30 days.
    pub self_approved_recently: u32,
    /// When checks last turned on or off, if the hourly check has seen a switch.
    pub switched_at_ns: Option<u64>,
}

impl From<bos_core::self_approval::CompanyChecks> for BookkeepingChecksView {
    fn from(c: bos_core::self_approval::CompanyChecks) -> Self {
        Self {
            legal_entity_id: c.legal_entity_id as u64,
            name: c.name,
            bookkeepers: c
                .bookkeepers
                .into_iter()
                .map(|b| BookkeeperView {
                    principal: principal(&b.principal),
                    name: b.name,
                })
                .collect(),
            second_person: c.second_person,
            self_approved_recently: c.self_approved_recently,
            switched_at_ns: c.switched_at_ns,
        }
    }
}
