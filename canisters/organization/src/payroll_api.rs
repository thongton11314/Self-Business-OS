//! Candid types for pay periods and the payroll dashboard (#259, decision 0031).

use bos_core::payroll as p;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayScheduleKind {
    Weekly,
    Biweekly,
    Semimonthly,
    Monthly,
}

impl From<PayScheduleKind> for p::ScheduleKind {
    fn from(k: PayScheduleKind) -> Self {
        match k {
            PayScheduleKind::Weekly => p::ScheduleKind::Weekly,
            PayScheduleKind::Biweekly => p::ScheduleKind::Biweekly,
            PayScheduleKind::Semimonthly => p::ScheduleKind::Semimonthly,
            PayScheduleKind::Monthly => p::ScheduleKind::Monthly,
        }
    }
}

impl From<p::ScheduleKind> for PayScheduleKind {
    fn from(k: p::ScheduleKind) -> Self {
        match k {
            p::ScheduleKind::Weekly => PayScheduleKind::Weekly,
            p::ScheduleKind::Biweekly => PayScheduleKind::Biweekly,
            p::ScheduleKind::Semimonthly => PayScheduleKind::Semimonthly,
            p::ScheduleKind::Monthly => PayScheduleKind::Monthly,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PaySchedule {
    pub kind: PayScheduleKind,
    /// The first day of any one period (YYYY-MM-DD); weekly and every two weeks.
    pub anchor_date: Option<String>,
}

impl From<p::Schedule> for PaySchedule {
    fn from(s: p::Schedule) -> Self {
        PaySchedule {
            kind: s.kind.into(),
            anchor_date: s.anchor_date,
        }
    }
}

impl From<PaySchedule> for p::Schedule {
    fn from(s: PaySchedule) -> Self {
        p::Schedule {
            kind: s.kind.into(),
            anchor_date: s.anchor_date,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SetPayScheduleRequest {
    pub company_id: u64,
    pub schedule: PaySchedule,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayPeriodStatus {
    Approved,
    Exported,
}

impl From<p::PeriodStatus> for PayPeriodStatus {
    fn from(s: p::PeriodStatus) -> Self {
        match s {
            p::PeriodStatus::Approved => PayPeriodStatus::Approved,
            p::PeriodStatus::Exported => PayPeriodStatus::Exported,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayLineView {
    pub person_id: u64,
    pub person_name: String,
    pub place_id: u64,
    pub place_name: String,
    /// First day of the period the time was worked in.
    pub worked_in: String,
    /// Negative on a carried-forward correction.
    pub regular_minutes: i64,
    pub overtime_minutes: i64,
    pub tips_cents: i64,
}

impl From<p::Line> for PayLineView {
    fn from(l: p::Line) -> Self {
        PayLineView {
            person_id: l.person_id as u64,
            person_name: l.person_name,
            place_id: l.place_id as u64,
            place_name: l.place_name,
            worked_in: l.worked_in,
            regular_minutes: l.regular_minutes,
            overtime_minutes: l.overtime_minutes,
            tips_cents: l.tips_cents,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayWaitReason {
    NotSubmitted,
    Submitted,
    SentBack,
    ClockedIn,
}

impl From<p::WaitReason> for PayWaitReason {
    fn from(r: p::WaitReason) -> Self {
        match r {
            p::WaitReason::NotSubmitted => PayWaitReason::NotSubmitted,
            p::WaitReason::Submitted => PayWaitReason::Submitted,
            p::WaitReason::SentBack => PayWaitReason::SentBack,
            p::WaitReason::ClockedIn => PayWaitReason::ClockedIn,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayWaitingView {
    pub person_id: u64,
    pub person_name: String,
    pub place_id: u64,
    pub place_name: String,
    pub week_start: String,
    pub reason: PayWaitReason,
}

impl From<p::Waiting> for PayWaitingView {
    fn from(w: p::Waiting) -> Self {
        PayWaitingView {
            person_id: w.person_id as u64,
            person_name: w.person_name,
            place_id: w.place_id as u64,
            place_name: w.place_name,
            week_start: w.week_start,
            reason: w.reason.into(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollDashboardView {
    pub company_id: u64,
    pub start: String,
    pub end: String,
    /// None while the period is open.
    pub status: Option<PayPeriodStatus>,
    pub approved_by: Option<String>,
    pub approved_at_ns: Option<u64>,
    pub lines: Vec<PayLineView>,
    pub carried: Vec<PayLineView>,
    pub waiting: Vec<PayWaitingView>,
    pub ended: bool,
}

impl From<p::Dashboard> for PayrollDashboardView {
    fn from(d: p::Dashboard) -> Self {
        PayrollDashboardView {
            company_id: d.company_id as u64,
            start: d.start,
            end: d.end,
            status: d.status.map(Into::into),
            approved_by: d.approved_by,
            approved_at_ns: d.approved_at_ns,
            lines: d.lines.into_iter().map(Into::into).collect(),
            carried: d.carried.into_iter().map(Into::into).collect(),
            waiting: d.waiting.into_iter().map(Into::into).collect(),
            ended: d.ended,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayPeriodSummaryView {
    pub id: u64,
    pub start: String,
    pub end: String,
    pub status: PayPeriodStatus,
    pub approved_by: String,
    pub approved_at_ns: u64,
    pub people: u64,
    pub regular_minutes: i64,
    pub overtime_minutes: i64,
    pub tips_cents: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollOverviewView {
    pub schedule: Option<PaySchedule>,
    pub next_start: Option<String>,
    pub periods: Vec<PayPeriodSummaryView>,
}

impl From<p::Overview> for PayrollOverviewView {
    fn from(o: p::Overview) -> Self {
        PayrollOverviewView {
            schedule: o.schedule.map(Into::into),
            next_start: o.next_start,
            periods: o
                .periods
                .into_iter()
                .map(|s| PayPeriodSummaryView {
                    id: s.id as u64,
                    start: s.start,
                    end: s.end,
                    status: s.status.into(),
                    approved_by: s.approved_by,
                    approved_at_ns: s.approved_at_ns,
                    people: s.people.max(0) as u64,
                    regular_minutes: s.regular_minutes,
                    overtime_minutes: s.overtime_minutes,
                    tips_cents: s.tips_cents,
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ApprovePayPeriodRequest {
    pub company_id: u64,
    pub start: String,
    /// People whose time waits for a later period.
    pub leave_out: Vec<u64>,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayrollLayout {
    /// Gusto's payroll CSV upload: one row per person.
    Gusto,
    /// Any provider: one row per person, place and pay type.
    Neutral,
}

impl From<PayrollLayout> for p::Layout {
    fn from(l: PayrollLayout) -> Self {
        match l {
            PayrollLayout::Gusto => p::Layout::Gusto,
            PayrollLayout::Neutral => p::Layout::Neutral,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollExportPersonView {
    pub person_id: u64,
    pub person_name: String,
    pub provider_id: Option<String>,
}

impl From<p::ExportPerson> for PayrollExportPersonView {
    fn from(x: p::ExportPerson) -> Self {
        PayrollExportPersonView {
            person_id: x.person_id as u64,
            person_name: x.person_name,
            provider_id: x.provider_id,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollExportRequest {
    pub company_id: u64,
    pub start: String,
    pub layout: PayrollLayout,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollFileView {
    pub file_name: String,
    /// CSV text.
    pub content: String,
    pub rows: u64,
}

impl From<p::ExportFile> for PayrollFileView {
    fn from(f: p::ExportFile) -> Self {
        PayrollFileView {
            file_name: f.file_name,
            content: f.content,
            rows: f.rows.max(0) as u64,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SetPayrollProviderIdRequest {
    pub company_id: u64,
    pub person_id: u64,
    /// None or empty clears it.
    pub provider_id: Option<String>,
}
