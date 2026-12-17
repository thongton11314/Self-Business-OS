//! Candid types for training programs (#625, decision 0081, boards 107 to 109).

use crate::announcements_api::AudienceView;
use bos_core::training as t;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainingStepKind {
    Read,
    Watch,
    Quiz,
    Show,
}

impl From<TrainingStepKind> for t::StepKind {
    fn from(x: TrainingStepKind) -> Self {
        match x {
            TrainingStepKind::Read => t::StepKind::Read,
            TrainingStepKind::Watch => t::StepKind::Watch,
            TrainingStepKind::Quiz => t::StepKind::Quiz,
            TrainingStepKind::Show => t::StepKind::Show,
        }
    }
}

impl From<t::StepKind> for TrainingStepKind {
    fn from(x: t::StepKind) -> Self {
        match x {
            t::StepKind::Read => TrainingStepKind::Read,
            t::StepKind::Watch => TrainingStepKind::Watch,
            t::StepKind::Quiz => TrainingStepKind::Quiz,
            t::StepKind::Show => TrainingStepKind::Show,
            // A new variant would break existing clients (docs/testing.md):
            // a Sign step goes out as Read with its document set (#645).
            t::StepKind::Sign => TrainingStepKind::Read,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingQuestionView {
    pub prompt: String,
    pub answers: Vec<String>,
    /// Index of the right answer.
    pub right: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingStepView {
    pub kind: TrainingStepKind,
    pub title: String,
    pub body: String,
    /// Read: a PDF in Files.
    pub file_id: Option<u64>,
    /// Watch: a YouTube or Vimeo link.
    pub url: Option<String>,
    pub minutes: u32,
    /// Quiz: right answers needed to pass.
    pub pass_mark: u32,
    /// Quiz: tries before a manager resets it; 0 means no limit.
    pub max_tries: u32,
    pub questions: Vec<TrainingQuestionView>,
    /// Sign (#645): the onboarding document to sign. A step with one is a
    /// Sign step whatever `kind` says; `kind` then reads Read.
    pub doc_id: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingPlanView {
    pub title: String,
    pub audience: AudienceView,
    /// New people: due this many days after their start date.
    pub due_new_days: Option<u32>,
    /// People already here: due on this date (YYYY-MM-DD).
    pub due_fixed: Option<String>,
    pub repeat_months: Option<u32>,
    pub steps: Vec<TrainingStepView>,
}

impl From<TrainingPlanView> for t::Plan {
    fn from(x: TrainingPlanView) -> Self {
        t::Plan {
            title: x.title,
            audience: x.audience.into(),
            due_new_days: x.due_new_days,
            due_fixed: x.due_fixed,
            repeat_months: x.repeat_months,
            steps: x
                .steps
                .into_iter()
                .map(|s| t::Step {
                    kind: if s.doc_id.is_some() {
                        t::StepKind::Sign
                    } else {
                        s.kind.into()
                    },
                    title: s.title,
                    body: s.body,
                    file_id: s.file_id.map(|i| i64::try_from(i).unwrap_or(-1)),
                    url: s.url,
                    minutes: s.minutes,
                    pass_mark: s.pass_mark,
                    max_tries: s.max_tries,
                    questions: s
                        .questions
                        .into_iter()
                        .map(|q| t::Question {
                            prompt: q.prompt,
                            answers: q.answers,
                            right: q.right,
                        })
                        .collect(),
                    doc_id: s.doc_id.map(|i| i64::try_from(i).unwrap_or(-1)),
                })
                .collect(),
        }
    }
}

impl From<t::Plan> for TrainingPlanView {
    fn from(x: t::Plan) -> Self {
        TrainingPlanView {
            title: x.title,
            audience: x.audience.into(),
            due_new_days: x.due_new_days,
            due_fixed: x.due_fixed,
            repeat_months: x.repeat_months,
            steps: x
                .steps
                .into_iter()
                .map(|s| TrainingStepView {
                    kind: s.kind.into(),
                    title: s.title,
                    body: s.body,
                    file_id: s.file_id.map(|i| i as u64),
                    url: s.url,
                    minutes: s.minutes,
                    pass_mark: s.pass_mark,
                    max_tries: s.max_tries,
                    questions: s
                        .questions
                        .into_iter()
                        .map(|q| TrainingQuestionView {
                            prompt: q.prompt,
                            answers: q.answers,
                            right: q.right,
                        })
                        .collect(),
                    doc_id: s.doc_id.map(|i| i as u64),
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingProgramView {
    pub id: u64,
    /// draft, published or archived.
    pub status: String,
    pub live_version: u32,
    /// The version being edited, when there are unpublished changes.
    pub draft_version: Option<u32>,
    pub plan: TrainingPlanView,
    pub audience_label: String,
    /// People the shown plan reaches today.
    pub reach: u32,
    pub can_edit: bool,
    pub updated_at_ns: u64,
}

impl From<t::Program> for TrainingProgramView {
    fn from(x: t::Program) -> Self {
        TrainingProgramView {
            id: x.id as u64,
            status: x.status,
            live_version: x.live_version,
            draft_version: x.draft_version,
            plan: x.plan.into(),
            audience_label: x.audience_label,
            reach: x.reach,
            can_edit: x.can_edit,
            updated_at_ns: x.updated_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingSummaryView {
    pub id: u64,
    pub title: String,
    pub status: String,
    pub live_version: u32,
    pub has_draft: bool,
    pub audience_label: String,
    pub steps: u32,
    pub minutes: u32,
    pub due_new_days: Option<u32>,
    pub due_fixed: Option<String>,
    pub repeat_months: Option<u32>,
    pub assigned: u32,
    pub done: u32,
    pub late: u32,
    /// A manager's own program: their name.
    pub made_by_manager: Option<String>,
    pub can_edit: bool,
}

impl From<t::Summary> for TrainingSummaryView {
    fn from(x: t::Summary) -> Self {
        TrainingSummaryView {
            id: x.id as u64,
            title: x.title,
            status: x.status,
            live_version: x.live_version,
            has_draft: x.has_draft,
            audience_label: x.audience_label,
            steps: x.steps,
            minutes: x.minutes,
            due_new_days: x.due_new_days,
            due_fixed: x.due_fixed,
            repeat_months: x.repeat_months,
            assigned: x.assigned,
            done: x.done,
            late: x.late,
            made_by_manager: x.made_by_manager,
            can_edit: x.can_edit,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingGroupCount {
    pub label: String,
    pub count: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingPublishPreview {
    pub version: u32,
    pub first: bool,
    pub reach: u32,
    pub finished: u32,
    pub working: u32,
    pub groups: Vec<TrainingGroupCount>,
    pub due_now: String,
}

impl From<t::PublishPreview> for TrainingPublishPreview {
    fn from(x: t::PublishPreview) -> Self {
        TrainingPublishPreview {
            version: x.version,
            first: x.first,
            reach: x.reach,
            finished: x.finished,
            working: x.working,
            groups: x
                .groups
                .into_iter()
                .map(|(label, count)| TrainingGroupCount { label, count })
                .collect(),
            due_now: x.due_now,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingTemplateView {
    pub key: String,
    pub title: String,
}

// ---- staff side (#626, boards 110 and 111) ----

use bos_core::training::doing as d;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainingStepState {
    Done,
    Now,
    Waiting,
    Locked,
    Later,
}

impl From<d::StepState> for TrainingStepState {
    fn from(x: d::StepState) -> Self {
        match x {
            d::StepState::Done => TrainingStepState::Done,
            d::StepState::Now => TrainingStepState::Now,
            d::StepState::Waiting => TrainingStepState::Waiting,
            d::StepState::Locked => TrainingStepState::Locked,
            d::StepState::Later => TrainingStepState::Later,
        }
    }
}

/// One of the caller's training copies, for Today and Me › Training.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyTrainingView {
    pub id: u64,
    pub program_id: u64,
    pub title: String,
    pub due_date: String,
    /// Days past the due date; 0 when not late.
    pub late_days: u32,
    pub steps: u32,
    pub steps_done: u32,
    pub minutes: u32,
    pub completed_at_ns: Option<u64>,
}

impl From<d::MyCopy> for MyTrainingView {
    fn from(x: d::MyCopy) -> Self {
        MyTrainingView {
            id: x.id as u64,
            program_id: x.program_id as u64,
            title: x.title,
            due_date: x.due_date,
            late_days: x.late_days,
            steps: x.steps,
            steps_done: x.steps_done,
            minutes: x.minutes,
            completed_at_ns: x.completed_at_ns,
        }
    }
}

/// A quiz question as staff see it: no right answer.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingStaffQuestion {
    pub prompt: String,
    pub answers: Vec<String>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingStaffStep {
    pub kind: TrainingStepKind,
    pub title: String,
    pub body: String,
    pub file_id: Option<u64>,
    pub url: Option<String>,
    pub minutes: u32,
    pub pass_mark: u32,
    pub max_tries: u32,
    pub questions: Vec<TrainingStaffQuestion>,
    /// Sign (#645): the document's latest text and the person's signature.
    /// A step with one is a Sign step; `kind` then reads Read.
    pub doc: Option<TrainingStepDoc>,
    pub state: TrainingStepState,
    pub tries: u32,
    pub score: Option<u32>,
}

/// The document a Sign step asks the person to sign.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingStepDoc {
    pub doc_id: u64,
    pub name: String,
    pub version: u32,
    pub body: String,
    pub sha256: String,
    /// They signed the latest version already.
    pub signed_latest: bool,
    /// Their newest signature of any version, for the signed copy.
    pub signature_id: Option<u64>,
    pub signed_at_ns: Option<u64>,
}

/// One training copy opened on the phone.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingCopyView {
    pub id: u64,
    pub title: String,
    pub version: u32,
    pub due_date: String,
    pub late_days: u32,
    pub steps: Vec<TrainingStaffStep>,
    /// Who can sign off Show a manager steps.
    pub sign_off_by: Vec<String>,
    /// Clocked in now, so the minutes already count as work.
    pub on_clock: bool,
    pub completed_at_ns: Option<u64>,
}

impl From<d::Copy> for TrainingCopyView {
    fn from(x: d::Copy) -> Self {
        TrainingCopyView {
            id: x.id as u64,
            title: x.title,
            version: x.version,
            due_date: x.due_date,
            late_days: x.late_days,
            steps: x
                .steps
                .into_iter()
                .map(|s| TrainingStaffStep {
                    kind: s.kind.into(),
                    title: s.title,
                    body: s.body,
                    file_id: s.file_id.map(|v| v as u64),
                    url: s.url,
                    minutes: s.minutes,
                    pass_mark: s.pass_mark,
                    max_tries: s.max_tries,
                    questions: s
                        .questions
                        .into_iter()
                        .map(|q| TrainingStaffQuestion {
                            prompt: q.prompt,
                            answers: q.answers,
                        })
                        .collect(),
                    doc: s.doc.map(|d| TrainingStepDoc {
                        doc_id: d.doc_id as u64,
                        name: d.name,
                        version: d.version,
                        body: d.body,
                        sha256: d.sha256,
                        signed_latest: d.signed_latest,
                        signature_id: d.signature.map(|x| x.0 as u64),
                        signed_at_ns: d.signature.map(|x| x.1),
                    }),
                    state: s.state.into(),
                    tries: s.tries,
                    score: s.score,
                })
                .collect(),
            sign_off_by: x.sign_off_by,
            on_clock: x.on_clock,
            completed_at_ns: x.completed_at_ns,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingQuizResult {
    pub score: u32,
    pub passed: bool,
    /// Tries left; none when there's no limit.
    pub tries_left: Option<u32>,
    pub locked: bool,
    pub copy: TrainingCopyView,
}

impl From<d::QuizResult> for TrainingQuizResult {
    fn from(x: d::QuizResult) -> Self {
        TrainingQuizResult {
            score: x.score,
            passed: x.passed,
            tries_left: x.tries_left,
            locked: x.locked,
            copy: x.copy.into(),
        }
    }
}

// ---- progress for managers (#627, boards 112 and 113) ----

use bos_core::training::progress as pg;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrainingCellStatus {
    Done,
    InProgress,
    SignOff,
    Locked,
    Late,
    Expired,
    NotStarted,
    NotNeeded,
}

impl From<pg::CellStatus> for TrainingCellStatus {
    fn from(x: pg::CellStatus) -> Self {
        match x {
            pg::CellStatus::Done => TrainingCellStatus::Done,
            pg::CellStatus::InProgress => TrainingCellStatus::InProgress,
            pg::CellStatus::SignOff => TrainingCellStatus::SignOff,
            pg::CellStatus::Locked => TrainingCellStatus::Locked,
            pg::CellStatus::Late => TrainingCellStatus::Late,
            pg::CellStatus::Expired => TrainingCellStatus::Expired,
            pg::CellStatus::NotStarted => TrainingCellStatus::NotStarted,
            pg::CellStatus::NotNeeded => TrainingCellStatus::NotNeeded,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingCellView {
    pub program_id: u64,
    pub copy_id: Option<u64>,
    pub status: TrainingCellStatus,
    /// Done: the day finished. Otherwise the due date.
    pub date: Option<String>,
    pub steps: u32,
    pub steps_done: u32,
    pub late_days: u32,
    pub version: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingColumnView {
    pub program_id: u64,
    pub title: String,
    pub repeat_months: Option<u32>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingRowView {
    pub person_id: u64,
    pub name: String,
    pub job_title: Option<String>,
    /// Their job here starts on this date.
    pub starts: Option<String>,
    pub cells: Vec<TrainingCellView>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingSignOffView {
    pub copy_id: u64,
    pub step: u32,
    pub person: String,
    pub program: String,
    pub step_title: String,
    pub steps_done: u32,
    pub steps: u32,
    pub quiz_score: Option<u32>,
    pub quiz_questions: Option<u32>,
    /// False on the caller's own copy.
    pub can_sign: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingLockedView {
    pub copy_id: u64,
    pub step: u32,
    pub person: String,
    pub program: String,
    pub tries: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingLateView {
    pub copy_id: u64,
    pub person: String,
    pub program: String,
    pub due_date: String,
    pub expired: bool,
    pub late_days: u32,
    pub reminded: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TrainingGridView {
    pub place_id: u64,
    pub columns: Vec<TrainingColumnView>,
    pub rows: Vec<TrainingRowView>,
    pub sign_offs: Vec<TrainingSignOffView>,
    pub locked: Vec<TrainingLockedView>,
    pub late: Vec<TrainingLateView>,
}

impl From<pg::Grid> for TrainingGridView {
    fn from(g: pg::Grid) -> Self {
        TrainingGridView {
            place_id: g.place_id as u64,
            columns: g
                .columns
                .into_iter()
                .map(|c| TrainingColumnView {
                    program_id: c.program_id as u64,
                    title: c.title,
                    repeat_months: c.repeat_months,
                })
                .collect(),
            rows: g
                .rows
                .into_iter()
                .map(|r| TrainingRowView {
                    person_id: r.person_id as u64,
                    name: r.name,
                    job_title: r.job_title,
                    starts: r.starts,
                    cells: r
                        .cells
                        .into_iter()
                        .map(|c| TrainingCellView {
                            program_id: c.program_id as u64,
                            copy_id: c.copy_id.map(|v| v as u64),
                            status: c.status.into(),
                            date: c.date,
                            steps: c.steps,
                            steps_done: c.steps_done,
                            late_days: c.late_days,
                            version: c.version,
                        })
                        .collect(),
                })
                .collect(),
            sign_offs: g
                .sign_offs
                .into_iter()
                .map(|s| TrainingSignOffView {
                    copy_id: s.copy_id as u64,
                    step: s.step,
                    person: s.person,
                    program: s.program,
                    step_title: s.step_title,
                    steps_done: s.steps_done,
                    steps: s.steps,
                    quiz_score: s.quiz.map(|q| q.0),
                    quiz_questions: s.quiz.map(|q| q.1),
                    can_sign: s.can_sign,
                })
                .collect(),
            locked: g
                .locked
                .into_iter()
                .map(|l| TrainingLockedView {
                    copy_id: l.copy_id as u64,
                    step: l.step,
                    person: l.person,
                    program: l.program,
                    tries: l.tries,
                })
                .collect(),
            late: g
                .late
                .into_iter()
                .map(|l| TrainingLateView {
                    copy_id: l.copy_id as u64,
                    person: l.person,
                    program: l.program,
                    due_date: l.due_date,
                    expired: l.expired,
                    late_days: l.late_days,
                    reminded: l.reminded,
                })
                .collect(),
        }
    }
}
