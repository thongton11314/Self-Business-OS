//! Candid types for hiring, onboarding and offboarding (#77). The rules live in
//! `bos_core::hiring`.

use crate::api::{id, ApiError, InviteIssued, PayTypeKey, RoleKey};
use bos_core::catalogs::PayType;
use bos_core::hiring as h;
use candid::CandidType;
use serde::Deserialize;

fn u(v: i64) -> u64 {
    v.max(0) as u64
}

fn pay_in(k: PayTypeKey) -> PayType {
    match k {
        PayTypeKey::Hourly => PayType::Hourly,
        PayTypeKey::Salary => PayType::Salary,
    }
}

fn pay_out(p: PayType) -> PayTypeKey {
    match p {
        PayType::Hourly => PayTypeKey::Hourly,
        PayType::Salary => PayTypeKey::Salary,
    }
}

/// A hire request. The pay is compared with the job title's range and not
/// stored: within it HR approves, otherwise the owner.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HireRequestInput {
    pub company_id: u64,
    pub location_id: Option<u64>,
    /// A rehire: the person already in the directory.
    pub person_id: Option<u64>,
    pub display_name: String,
    /// Where the invite goes; empty to show a QR code to the approver.
    pub email: Option<String>,
    pub job_title_id: Option<u64>,
    pub role: RoleKey,
    pub pay_type: PayTypeKey,
    /// Per hour (hourly) or per year (salary), in cents.
    pub pay_cents: u64,
    /// YYYY-MM-DD.
    pub start_date: String,
}

impl HireRequestInput {
    pub fn to_core(&self) -> Result<h::HireInput, ApiError> {
        Ok(h::HireInput {
            company_id: id(self.company_id)?,
            location_id: self.location_id.map(id).transpose()?,
            person_id: self.person_id.map(id).transpose()?,
            display_name: self.display_name.clone(),
            email: self.email.clone(),
            job_title_id: self.job_title_id.map(id).transpose()?,
            role: self.role.into(),
            pay_type: pay_in(self.pay_type),
            pay_cents: i64::try_from(self.pay_cents)
                .map_err(|_| ApiError::Invalid("the pay is too large".into()))?,
            start_date: self.start_date.clone(),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum HireStatus {
    Submitted,
    Approved,
    Rejected,
    Cancelled,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HireRequestView {
    pub id: u64,
    pub company_id: u64,
    pub location_id: Option<u64>,
    pub person_id: Option<u64>,
    pub display_name: String,
    pub email: Option<String>,
    pub job_title_id: Option<u64>,
    pub role: RoleKey,
    pub pay_type: PayTypeKey,
    /// The pay is outside the title's range (or it has none): the owner approves.
    pub needs_owner: bool,
    pub start_date: String,
    pub status: HireStatus,
    pub requested_by: candid::Principal,
    pub requested_at_ns: u64,
    pub decided_by: Option<candid::Principal>,
    /// Why it was turned down.
    pub note: Option<String>,
}

fn principal(s: &str) -> candid::Principal {
    candid::Principal::from_text(s).unwrap_or_else(|_| candid::Principal::anonymous())
}

impl From<h::HireRequest> for HireRequestView {
    fn from(r: h::HireRequest) -> Self {
        HireRequestView {
            id: u(r.id),
            company_id: u(r.company_id),
            location_id: r.location_id.map(u),
            person_id: r.person_id.map(u),
            display_name: r.display_name,
            email: r.email,
            job_title_id: r.job_title_id.map(u),
            role: r.role.into(),
            pay_type: pay_out(r.pay_type),
            needs_owner: r.needs_owner,
            start_date: r.start_date,
            status: match r.status {
                h::Status::Submitted => HireStatus::Submitted,
                h::Status::Approved => HireStatus::Approved,
                h::Status::Rejected => HireStatus::Rejected,
                h::Status::Cancelled => HireStatus::Cancelled,
            },
            requested_by: principal(&r.requested_by),
            requested_at_ns: r.requested_at_ns,
            decided_by: r.decided_by.as_deref().map(principal),
            note: r.note,
        }
    }
}

/// An approved hire: the invite's code and link are shown this once.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HireApproved {
    pub person_id: u64,
    pub invite: InviteIssued,
    /// Access starts at local midnight on the start date.
    pub starts_at_ns: u64,
}

impl From<h::Approved> for HireApproved {
    fn from(a: h::Approved) -> Self {
        HireApproved {
            person_id: u(a.person_id),
            invite: a.invite.into(),
            starts_at_ns: a.starts_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChecklistKind {
    Onboarding,
    Offboarding,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HrTaskView {
    pub id: u64,
    pub kind: ChecklistKind,
    pub item: String,
    /// The new hire's own item (details, documents, policies).
    pub by_new_hire: bool,
    pub done: bool,
    pub done_at_ns: Option<u64>,
}

impl From<h::Task> for HrTaskView {
    fn from(t: h::Task) -> Self {
        HrTaskView {
            id: u(t.id),
            kind: if t.kind == "offboarding" {
                ChecklistKind::Offboarding
            } else {
                ChecklistKind::Onboarding
            },
            item: t.item,
            by_new_hire: t.by_new_hire,
            done: t.done_at_ns.is_some(),
            done_at_ns: t.done_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LastDayView {
    pub last_day: String,
    pub reason: String,
    /// Every grant ends here: local midnight after the last day.
    pub access_ends_ns: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HrChecklists {
    pub tasks: Vec<HrTaskView>,
    pub last_day: Option<LastDayView>,
}

impl From<(Vec<h::Task>, Option<h::Offboarding>)> for HrChecklists {
    fn from((tasks, off): (Vec<h::Task>, Option<h::Offboarding>)) -> Self {
        HrChecklists {
            tasks: tasks.into_iter().map(Into::into).collect(),
            last_day: off.map(|o| LastDayView {
                last_day: o.last_day,
                reason: o.reason,
                access_ends_ns: o.access_ends_ns,
            }),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LastDayRequest {
    pub person_id: u64,
    /// YYYY-MM-DD: the last day worked. Access ends at local midnight after it.
    pub last_day: String,
    pub reason: String,
}

/// What a new hire sees until their onboarding items are done.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyOnboardingView {
    pub person_id: u64,
    pub display_name: String,
    pub place: String,
    pub start_date: String,
    /// Access to the rest of the app starts here.
    pub starts_at_ns: u64,
    pub tasks: Vec<HrTaskView>,
}

impl From<h::MyOnboarding> for MyOnboardingView {
    fn from(m: h::MyOnboarding) -> Self {
        MyOnboardingView {
            person_id: u(m.person_id),
            display_name: m.display_name,
            place: m.place,
            start_date: m.start_date,
            starts_at_ns: m.starts_at_ns,
            tasks: m.tasks.into_iter().map(Into::into).collect(),
        }
    }
}

/// What a joining or leaving step is waiting for (#590).
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Waiting,
    Late,
    Scheduled,
    NotStarted,
    Skipped,
}

/// Whom a step waits on.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsOn {
    Person,
    Manager,
    Hr,
    Owner,
    App,
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinLeaveStatus {
    Stuck,
    Waiting,
    OnTrack,
    Done,
    Cancelled,
}

/// One step of someone joining or leaving.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JoinLeaveStep {
    /// hire_requested, hire_approved, invite_sent, invite_opened, let_in,
    /// email_confirmed, checklist, access_starts, last_day, invites_cancelled,
    /// access_ends, roles_left.
    pub key: String,
    pub state: StepState,
    pub waits_on: WaitsOn,
    pub who: Option<String>,
    pub at_ns: Option<u64>,
    pub due_ns: Option<u64>,
    /// A checklist item: tick it with set_hr_task.
    pub task_id: Option<u64>,
    pub item: Option<String>,
    pub count: u32,
}

/// Someone joining or leaving, with every step in order.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JoinLeaveView {
    pub leaving: bool,
    pub hire_id: Option<u64>,
    pub person_id: Option<u64>,
    pub name: String,
    pub place_id: u64,
    pub place: String,
    pub job_title: Option<String>,
    /// Start date or last day, YYYY-MM-DD.
    pub date: String,
    pub steps: Vec<JoinLeaveStep>,
    pub status: JoinLeaveStatus,
    /// Index of the next step in `steps`.
    pub next: Option<u32>,
    pub finished_at_ns: Option<u64>,
}

impl From<bos_core::joining::Pipeline> for JoinLeaveView {
    fn from(p: bos_core::joining::Pipeline) -> Self {
        use bos_core::joining as j;
        Self {
            leaving: p.kind == j::Kind::Leaving,
            hire_id: p.hire_id.map(u),
            person_id: p.person_id.map(u),
            name: p.name,
            place_id: u(p.place_id),
            place: p.place,
            job_title: p.job_title,
            date: p.date,
            steps: p
                .steps
                .into_iter()
                .map(|s| JoinLeaveStep {
                    key: s.key,
                    state: match s.state {
                        j::State::Done => StepState::Done,
                        j::State::Waiting => StepState::Waiting,
                        j::State::Late => StepState::Late,
                        j::State::Scheduled => StepState::Scheduled,
                        j::State::NotStarted => StepState::NotStarted,
                        j::State::Skipped => StepState::Skipped,
                    },
                    waits_on: match s.waits_on {
                        j::WaitsOn::Person => WaitsOn::Person,
                        j::WaitsOn::Manager => WaitsOn::Manager,
                        j::WaitsOn::Hr => WaitsOn::Hr,
                        j::WaitsOn::Owner => WaitsOn::Owner,
                        j::WaitsOn::App => WaitsOn::App,
                    },
                    who: s.who,
                    at_ns: s.at_ns,
                    due_ns: s.due_ns,
                    task_id: s.task_id.map(u),
                    item: s.item,
                    count: s.count,
                })
                .collect(),
            status: match p.status {
                j::Status::Stuck => JoinLeaveStatus::Stuck,
                j::Status::Waiting => JoinLeaveStatus::Waiting,
                j::Status::OnTrack => JoinLeaveStatus::OnTrack,
                j::Status::Done => JoinLeaveStatus::Done,
                j::Status::Cancelled => JoinLeaveStatus::Cancelled,
            },
            next: p.next.map(|i| i as u32),
            finished_at_ns: p.finished_at_ns,
        }
    }
}
