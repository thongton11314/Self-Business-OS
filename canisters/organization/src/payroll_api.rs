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
    /// Paid time off entered for the period (#275).
    pub time_off: Vec<TimeOffView>,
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
            time_off: d.time_off.into_iter().map(Into::into).collect(),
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
    /// The two-letter state in the file's `work_state` column; none means blank.
    pub work_state: Option<String>,
}

impl From<p::ExportPerson> for PayrollExportPersonView {
    fn from(x: p::ExportPerson) -> Self {
        PayrollExportPersonView {
            person_id: x.person_id as u64,
            person_name: x.person_name,
            provider_id: x.provider_id,
            work_state: x.work_state,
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

// --- Time off (#275) -------------------------------------------------------

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeOffKind {
    Vacation,
    Sick,
    Holiday,
}

impl From<TimeOffKind> for p::TimeOffKind {
    fn from(k: TimeOffKind) -> Self {
        match k {
            TimeOffKind::Vacation => p::TimeOffKind::Vacation,
            TimeOffKind::Sick => p::TimeOffKind::Sick,
            TimeOffKind::Holiday => p::TimeOffKind::Holiday,
        }
    }
}

impl From<p::TimeOffKind> for TimeOffKind {
    fn from(k: p::TimeOffKind) -> Self {
        match k {
            p::TimeOffKind::Vacation => TimeOffKind::Vacation,
            p::TimeOffKind::Sick => TimeOffKind::Sick,
            p::TimeOffKind::Holiday => TimeOffKind::Holiday,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeOffView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub kind: TimeOffKind,
    pub minutes: u32,
    pub note: String,
    pub created_by: String,
    pub created_at_ns: u64,
}

impl From<p::TimeOff> for TimeOffView {
    fn from(t: p::TimeOff) -> Self {
        TimeOffView {
            id: t.id as u64,
            person_id: t.person_id as u64,
            person_name: t.person_name,
            kind: t.kind.into(),
            minutes: t.minutes as u32,
            note: t.note,
            created_by: t.created_by,
            created_at_ns: t.created_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AddTimeOffRequest {
    pub company_id: u64,
    /// The first day of the pay period.
    pub start: String,
    pub person_id: u64,
    pub kind: TimeOffKind,
    pub minutes: u32,
    pub note: String,
}

// --- Pay details (#276, #277) ----------------------------------------------

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SealedCopyView {
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    pub saved_at_ns: u64,
    pub saved_on: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PersonPayDetailsView {
    pub person_id: u64,
    pub person_name: String,
    pub pay_type: String,
    pub copies: Vec<SealedCopyView>,
    pub changed_in_period: bool,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobChangeKind {
    Started,
    Ended,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobChangeView {
    pub person_id: u64,
    pub person_name: String,
    pub kind: JobChangeKind,
    pub date: String,
    pub place_name: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayDetailsView {
    pub can_open: bool,
    pub people: Vec<PersonPayDetailsView>,
    pub job_changes: Vec<JobChangeView>,
    /// Pay changes dated inside the period, with hours before and from the
    /// date (#589).
    pub rate_splits: Vec<crate::job_changes_api::RateSplitView>,
}

impl From<p::PayDetails> for PayDetailsView {
    fn from(d: p::PayDetails) -> Self {
        PayDetailsView {
            can_open: d.can_open,
            people: d
                .people
                .into_iter()
                .map(|x| PersonPayDetailsView {
                    person_id: x.person_id as u64,
                    person_name: x.person_name,
                    pay_type: x.pay_type,
                    copies: x
                        .copies
                        .into_iter()
                        .map(|c| SealedCopyView {
                            hr_version: c.hr_version,
                            hr_ciphertext: c.hr_ciphertext,
                            saved_at_ns: c.saved_at_ns,
                            saved_on: c.saved_on,
                        })
                        .collect(),
                    changed_in_period: x.changed_in_period,
                })
                .collect(),
            job_changes: d
                .job_changes
                .into_iter()
                .map(|j| JobChangeView {
                    person_id: j.person_id as u64,
                    person_name: j.person_name,
                    kind: match j.kind {
                        p::JobChangeKind::Started => JobChangeKind::Started,
                        p::JobChangeKind::Ended => JobChangeKind::Ended,
                    },
                    date: j.date,
                    place_name: j.place_name,
                })
                .collect(),
            rate_splits: d.rate_splits.into_iter().map(Into::into).collect(),
        }
    }
}

// --- Cash or split pay (#278) -----------------------------------------------

use bos_core::pay_method as pm;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayMethod {
    Deposit,
    Cash,
    Split,
}

impl From<PayMethod> for pm::Method {
    fn from(m: PayMethod) -> Self {
        match m {
            PayMethod::Deposit => pm::Method::Deposit,
            PayMethod::Cash => pm::Method::Cash,
            PayMethod::Split => pm::Method::Split,
        }
    }
}

impl From<pm::Method> for PayMethod {
    fn from(m: pm::Method) -> Self {
        match m {
            pm::Method::Deposit => PayMethod::Deposit,
            pm::Method::Cash => PayMethod::Cash,
            pm::Method::Split => PayMethod::Split,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PendingPayMethodView {
    pub method: PayMethod,
    pub cash_cents: u64,
    pub effective_ns: u64,
    pub by: String,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PersonPayMethodView {
    pub person_id: u64,
    pub person_name: String,
    pub method: PayMethod,
    pub cash_cents: u64,
    pub pending: Option<PendingPayMethodView>,
}

impl From<pm::PersonMethod> for PersonPayMethodView {
    fn from(m: pm::PersonMethod) -> Self {
        PersonPayMethodView {
            person_id: m.person_id as u64,
            person_name: m.person_name,
            method: m.method.into(),
            cash_cents: m.cash_cents as u64,
            pending: m.pending.map(|p| PendingPayMethodView {
                method: p.method.into(),
                cash_cents: p.cash_cents as u64,
                effective_ns: p.effective_ns,
                by: p.by,
            }),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SetPayMethodRequest {
    pub company_id: u64,
    pub person_id: u64,
    pub method: PayMethod,
    /// For a split: the cash part each payroll, in cents.
    pub cash_cents: u64,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CashReceiptStatus {
    Pending,
    Signed,
    Void,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CashReceiptView {
    pub id: u64,
    pub import_id: u64,
    pub company_id: u64,
    pub company_name: String,
    pub person_id: u64,
    pub person_name: String,
    pub location_name: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub amount_cents: u64,
    pub status: CashReceiptStatus,
    pub signed_at_ns: Option<u64>,
    pub on_paper: bool,
    pub void_reason: Option<String>,
}

impl From<pm::Receipt> for CashReceiptView {
    fn from(r: pm::Receipt) -> Self {
        CashReceiptView {
            id: r.id as u64,
            import_id: r.import_id as u64,
            company_id: r.company_id as u64,
            company_name: r.company_name,
            person_id: r.person_id as u64,
            person_name: r.person_name,
            location_name: r.location_name,
            period_start: r.period_start,
            period_end: r.period_end,
            pay_date: r.pay_date,
            amount_cents: r.amount_cents as u64,
            status: match r.status {
                pm::ReceiptStatus::Pending => CashReceiptStatus::Pending,
                pm::ReceiptStatus::Signed => CashReceiptStatus::Signed,
                pm::ReceiptStatus::Void => CashReceiptStatus::Void,
            },
            signed_at_ns: r.signed_at_ns,
            on_paper: r.on_paper,
            void_reason: r.void_reason,
        }
    }
}

// --- Register import (#261) -------------------------------------------------

use bos_core::payroll_register as reg;

/// One register row as the browser mapped it. Amounts are cents.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollRegisterRow {
    pub provider_id: String,
    pub gross_cents: u64,
    pub cash_tips_cents: u64,
    pub paycheck_tips_cents: u64,
    pub reimbursement_cents: u64,
    pub employee_taxes_cents: u64,
    pub deductions_cents: u64,
    pub employer_taxes_cents: u64,
    /// Everything paid to the person: deposit and cash.
    pub net_cents: u64,
    /// The part of net pay paid in cash.
    pub cash_pay_cents: u64,
    pub minutes: Option<u64>,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
}

fn cents(v: u64) -> i64 {
    // Out of range values become -1, which the core refuses with the row.
    i64::try_from(v).unwrap_or(-1)
}

impl From<PayrollRegisterRow> for reg::RegisterRow {
    fn from(r: PayrollRegisterRow) -> Self {
        reg::RegisterRow {
            provider_id: r.provider_id,
            gross_cents: cents(r.gross_cents),
            cash_tips_cents: cents(r.cash_tips_cents),
            paycheck_tips_cents: cents(r.paycheck_tips_cents),
            reimbursement_cents: cents(r.reimbursement_cents),
            employee_taxes_cents: cents(r.employee_taxes_cents),
            deductions_cents: cents(r.deductions_cents),
            employer_taxes_cents: cents(r.employer_taxes_cents),
            net_cents: cents(r.net_cents),
            cash_pay_cents: cents(r.cash_pay_cents),
            minutes: r.minutes.map(cents),
            period_start: r.period_start,
            period_end: r.period_end,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ImportPayrollRegisterRequest {
    pub company_id: u64,
    pub start: String,
    pub file_name: String,
    /// SHA-256 of the file, hex, for the audit trail.
    pub file_sha256: String,
    pub rows: Vec<PayrollRegisterRow>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PostPayrollRegisterRequest {
    pub company_id: u64,
    pub start: String,
    /// YYYY-MM-DD: the journal's date.
    pub pay_date: String,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayrollImportStatus {
    Draft,
    Posted,
    Replaced,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollPersonPayView {
    pub person_id: u64,
    pub person_name: String,
    pub provider_id: String,
    pub gross_cents: u64,
    pub cash_tips_cents: u64,
    pub paycheck_tips_cents: u64,
    pub reimbursement_cents: u64,
    pub employee_taxes_cents: u64,
    pub deductions_cents: u64,
    pub employer_taxes_cents: u64,
    pub net_cents: u64,
    pub cash_pay_cents: u64,
    pub minutes: Option<u64>,
    pub approved_minutes: i64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum PayrollDifference {
    NotInRegister {
        person_id: u64,
        person_name: String,
    },
    NoApprovedTime {
        person_id: u64,
        person_name: String,
    },
    Hours {
        person_id: u64,
        person_name: String,
        register_minutes: i64,
        approved_minutes: i64,
    },
    CashTips {
        person_id: u64,
        person_name: String,
        register_cents: i64,
        approved_cents: i64,
    },
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollRegisterTotals {
    pub gross_cents: u64,
    pub employee_taxes_cents: u64,
    pub deductions_cents: u64,
    pub employer_taxes_cents: u64,
    pub net_cents: u64,
    pub cash_pay_cents: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayrollImportView {
    pub id: u64,
    pub period_start: String,
    pub period_end: String,
    pub status: PayrollImportStatus,
    pub file_name: String,
    pub imported_by: String,
    pub imported_at_ns: u64,
    pub replaces_posted_import_id: Option<u64>,
    pub corrects_import_id: Option<u64>,
    pub pay_date: Option<String>,
    pub journal_id: Option<u64>,
    pub people: Vec<PayrollPersonPayView>,
    pub differences: Vec<PayrollDifference>,
    pub totals: PayrollRegisterTotals,
}

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

impl From<reg::ImportView> for PayrollImportView {
    fn from(v: reg::ImportView) -> Self {
        PayrollImportView {
            id: u(v.id),
            period_start: v.period_start,
            period_end: v.period_end,
            status: match v.status {
                reg::ImportStatus::Draft => PayrollImportStatus::Draft,
                reg::ImportStatus::Posted => PayrollImportStatus::Posted,
                reg::ImportStatus::Replaced => PayrollImportStatus::Replaced,
            },
            file_name: v.file_name,
            imported_by: v.imported_by,
            imported_at_ns: v.imported_at_ns,
            replaces_posted_import_id: v.replaces_posted_import_id.map(u),
            corrects_import_id: v.corrects_import_id.map(u),
            pay_date: v.pay_date,
            journal_id: v.journal_id.map(u),
            people: v
                .people
                .into_iter()
                .map(|p| PayrollPersonPayView {
                    person_id: u(p.person_id),
                    person_name: p.person_name,
                    provider_id: p.provider_id,
                    gross_cents: u(p.gross_cents),
                    cash_tips_cents: u(p.cash_tips_cents),
                    paycheck_tips_cents: u(p.paycheck_tips_cents),
                    reimbursement_cents: u(p.reimbursement_cents),
                    employee_taxes_cents: u(p.employee_taxes_cents),
                    deductions_cents: u(p.deductions_cents),
                    employer_taxes_cents: u(p.employer_taxes_cents),
                    net_cents: u(p.net_cents),
                    cash_pay_cents: u(p.cash_pay_cents),
                    minutes: p.minutes.map(u),
                    approved_minutes: p.approved_minutes,
                })
                .collect(),
            differences: v
                .differences
                .into_iter()
                .map(|d| match d {
                    reg::Difference::NotInRegister {
                        person_id,
                        person_name,
                    } => PayrollDifference::NotInRegister {
                        person_id: u(person_id),
                        person_name,
                    },
                    reg::Difference::NoApprovedTime {
                        person_id,
                        person_name,
                    } => PayrollDifference::NoApprovedTime {
                        person_id: u(person_id),
                        person_name,
                    },
                    reg::Difference::Hours {
                        person_id,
                        person_name,
                        register_minutes,
                        approved_minutes,
                    } => PayrollDifference::Hours {
                        person_id: u(person_id),
                        person_name,
                        register_minutes,
                        approved_minutes,
                    },
                    reg::Difference::CashTips {
                        person_id,
                        person_name,
                        register_cents,
                        approved_cents,
                    } => PayrollDifference::CashTips {
                        person_id: u(person_id),
                        person_name,
                        register_cents,
                        approved_cents,
                    },
                })
                .collect(),
            totals: PayrollRegisterTotals {
                gross_cents: u(v.totals.gross_cents),
                employee_taxes_cents: u(v.totals.employee_taxes_cents),
                deductions_cents: u(v.totals.deductions_cents),
                employer_taxes_cents: u(v.totals.employer_taxes_cents),
                net_cents: u(v.totals.net_cents),
                cash_pay_cents: u(v.totals.cash_pay_cents),
            },
        }
    }
}

// --- Pay stubs (#262) -------------------------------------------------------

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PayStubView {
    pub import_id: u64,
    pub company_id: u64,
    pub company_name: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub gross_cents: u64,
    pub cash_tips_cents: u64,
    pub paycheck_tips_cents: u64,
    pub reimbursement_cents: u64,
    pub employee_taxes_cents: u64,
    pub deductions_cents: u64,
    pub net_cents: u64,
    /// Net pay by direct deposit.
    pub deposit_cents: u64,
    /// Net pay in cash.
    pub cash_pay_cents: u64,
    /// From a corrected register.
    pub corrected: bool,
}

impl From<reg::PayStub> for PayStubView {
    fn from(s: reg::PayStub) -> Self {
        PayStubView {
            import_id: u(s.import_id),
            company_id: u(s.company_id),
            company_name: s.company_name,
            period_start: s.period_start,
            period_end: s.period_end,
            pay_date: s.pay_date,
            gross_cents: u(s.gross_cents),
            cash_tips_cents: u(s.cash_tips_cents),
            paycheck_tips_cents: u(s.paycheck_tips_cents),
            reimbursement_cents: u(s.reimbursement_cents),
            employee_taxes_cents: u(s.employee_taxes_cents),
            deductions_cents: u(s.deductions_cents),
            net_cents: u(s.net_cents),
            deposit_cents: u(s.deposit_cents),
            cash_pay_cents: u(s.cash_pay_cents),
            corrected: s.corrected,
        }
    }
}
