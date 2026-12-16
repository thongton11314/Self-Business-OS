//! Candid types for clock in and out (#81). Kept apart from `api.rs` so Time can
//! grow without touching the shared types.

use crate::api::{id, ApiError};
use bos_core::time as t;
use candid::CandidType;
use serde::Deserialize;

fn opt_id(v: Option<u64>) -> Result<Option<i64>, ApiError> {
    v.map(id).transpose()
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeEntryView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub job_id: u64,
    pub place_id: u64,
    pub started_at_ns: u64,
    pub ended_at_ns: Option<u64>,
    pub client_id: Option<u64>,
    pub project: Option<String>,
    pub cash_tips_cents: u64,
    /// The start or end came from an offline phone's clock.
    pub offline: bool,
    pub note: Option<String>,
    /// Still clocked in 16 hours later.
    pub forgotten: bool,
    /// How the clock-in was checked (#444).
    pub check: ClockCheckKind,
    /// The first clock-in from a phone set up after an earlier one.
    pub check_new_device: bool,
    /// Why a clock-in at a checked place wasn't checked.
    pub check_reason: Option<String>,
    /// A clock-in photo is kept (30 days).
    pub has_photo: bool,
    /// Clocked out automatically at the place's limit, not fixed yet (#460).
    pub auto_closed: bool,
}

use bos_core::clock_check as cc;

/// How a clock-in was checked (#444).
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockCheckKind {
    /// The place doesn't check.
    NotAsked,
    FaceId,
    Photo,
    NotChecked,
}

impl From<cc::Kind> for ClockCheckKind {
    fn from(k: cc::Kind) -> Self {
        match k {
            cc::Kind::None => Self::NotAsked,
            cc::Kind::Passkey => Self::FaceId,
            cc::Kind::Photo => Self::Photo,
            cc::Kind::Unchecked => Self::NotChecked,
        }
    }
}

/// What a place asks for at clock-in.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockCheckMode {
    Off,
    FaceId,
    Photo,
}

impl From<cc::Mode> for ClockCheckMode {
    fn from(m: cc::Mode) -> Self {
        match m {
            cc::Mode::Off => Self::Off,
            cc::Mode::Passkey => Self::FaceId,
            cc::Mode::Photo => Self::Photo,
        }
    }
}

impl From<ClockCheckMode> for cc::Mode {
    fn from(m: ClockCheckMode) -> Self {
        match m {
            ClockCheckMode::Off => Self::Off,
            ClockCheckMode::FaceId => Self::Passkey,
            ClockCheckMode::Photo => Self::Photo,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockCheckSetting {
    pub place_id: u64,
    pub mode: ClockCheckMode,
}

/// The phone's Face ID answer (WebAuthn assertion).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FaceIdAnswer {
    pub credential_id: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub client_data_json: Vec<u8>,
    pub signature: Vec<u8>,
}

/// What the phone sends with a clock-in at a place that checks.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ClockProof {
    FaceId(FaceIdAnswer),
    /// A small front-camera photo (JPEG or WebP).
    Photo(Vec<u8>),
    /// Skipped, with the phone's reason ("no screen lock").
    Skipped(String),
}

impl ClockProof {
    pub fn to_core(&self) -> cc::Proof {
        match self {
            ClockProof::FaceId(a) => cc::Proof::Passkey(cc::Assertion {
                credential_id: a.credential_id.clone(),
                authenticator_data: a.authenticator_data.clone(),
                client_data_json: a.client_data_json.clone(),
                signature: a.signature.clone(),
            }),
            ClockProof::Photo(b) => cc::Proof::Photo(b.clone()),
            ClockProof::Skipped(r) => cc::Proof::Skipped(r.clone()),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockInRequest {
    pub job_id: u64,
    /// The phone's clock, when it was offline.
    pub device_time_ns: Option<u64>,
    pub proof: Option<ClockProof>,
}

/// A Face ID passkey just set up on the phone (WebAuthn registration).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewFaceId {
    pub credential_id: Vec<u8>,
    /// The browser's getPublicKey(): SubjectPublicKeyInfo DER (P-256).
    pub public_key: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub client_data_json: Vec<u8>,
}

impl NewFaceId {
    pub fn to_core(&self) -> cc::NewPasskey {
        cc::NewPasskey {
            credential_id: self.credential_id.clone(),
            public_key_spki: self.public_key.clone(),
            authenticator_data: self.authenticator_data.clone(),
            client_data_json: self.client_data_json.clone(),
        }
    }
}

impl From<t::Entry> for TimeEntryView {
    fn from(e: t::Entry) -> Self {
        Self {
            id: e.id as u64,
            person_id: e.person_id as u64,
            person_name: e.person_name,
            job_id: e.job_id as u64,
            place_id: e.place_id as u64,
            started_at_ns: e.started_at_ns,
            ended_at_ns: e.ended_at_ns,
            client_id: e.client_id.map(|v| v as u64),
            project: e.project,
            cash_tips_cents: e.cash_tips_cents.max(0) as u64,
            offline: e.offline,
            note: e.note,
            forgotten: e.forgotten,
            check: e.check.into(),
            check_new_device: e.check_new_device,
            check_reason: e.check_reason,
            has_photo: e.has_photo,
            auto_closed: e.auto_closed,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockPlaceView {
    pub job_id: u64,
    pub place_id: u64,
    pub job_title: Option<String>,
    pub tag_required: bool,
    /// What this place asks for at clock-in (#444).
    pub check: ClockCheckMode,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyTimeView {
    /// False until HR adds the caller to the team and links their sign-in.
    pub in_directory: bool,
    pub places: Vec<ClockPlaceView>,
    pub open: Option<TimeEntryView>,
    /// The credential ids of the caller's Face ID passkeys (#444).
    pub passkeys: Vec<Vec<u8>>,
    pub recent: Vec<TimeEntryView>,
}

impl From<t::MyTime> for MyTimeView {
    fn from(m: t::MyTime) -> Self {
        Self {
            in_directory: m.in_directory,
            places: m
                .places
                .into_iter()
                .map(|p| ClockPlaceView {
                    job_id: p.job_id as u64,
                    place_id: p.place_id as u64,
                    job_title: p.job_title,
                    tag_required: p.tag_required,
                    check: p.check.into(),
                })
                .collect(),
            open: m.open.map(Into::into),
            passkeys: m.passkeys,
            recent: m.recent.into_iter().map(Into::into).collect(),
        }
    }
}

/// A client or project for the time.
#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct TimeTag {
    pub client_id: Option<u64>,
    pub project: Option<String>,
}

impl TimeTag {
    pub fn to_core(&self) -> Result<t::Tag, ApiError> {
        Ok(t::Tag {
            client_id: opt_id(self.client_id)?,
            project: self.project.clone(),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockOutRequest {
    pub tag: TimeTag,
    pub cash_tips_cents: u64,
    pub note: Option<String>,
    /// The phone's clock, when it was offline.
    pub device_time_ns: Option<u64>,
}

impl ClockOutRequest {
    pub fn to_core(&self) -> Result<t::ClockOut, ApiError> {
        Ok(t::ClockOut {
            tag: self.tag.to_core()?,
            cash_tips_cents: i64::try_from(self.cash_tips_cents).unwrap_or(i64::MAX),
            note: self.note.clone(),
            device_time_ns: self.device_time_ns,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagRuleScope {
    Place,
    JobTitle,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TagRuleView {
    pub scope: TagRuleScope,
    pub scope_id: u64,
}

impl From<t::TagRule> for TagRuleView {
    fn from(r: t::TagRule) -> Self {
        Self {
            scope: match r.scope {
                t::RuleScope::Place => TagRuleScope::Place,
                t::RuleScope::JobTitle => TagRuleScope::JobTitle,
            },
            scope_id: r.scope_id as u64,
        }
    }
}

impl TagRuleView {
    pub fn to_core(&self) -> Result<t::TagRule, ApiError> {
        Ok(t::TagRule {
            scope: match self.scope {
                TagRuleScope::Place => t::RuleScope::Place,
                TagRuleScope::JobTitle => t::RuleScope::JobTitle,
            },
            scope_id: id(self.scope_id)?,
        })
    }
}

// ---------------------------------------------------------------- timesheets (#82)

use bos_core::timesheet as ts;

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum TimesheetStatus {
    Submitted,
    Approved,
    SentBack,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimesheetView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub place_id: u64,
    /// The Monday that starts the week, YYYY-MM-DD.
    pub week_start: String,
    pub status: TimesheetStatus,
    pub minutes: u64,
    /// The person's overtime for the whole week (over 40 hours, all places).
    pub overtime_minutes: u64,
    /// More than 10 hours of overtime: the owner decides.
    pub needs_owner: bool,
    pub note: Option<String>,
    pub decided_by: Option<String>,
}

impl From<ts::Sheet> for TimesheetView {
    fn from(s: ts::Sheet) -> Self {
        Self {
            id: s.id as u64,
            person_id: s.person_id as u64,
            person_name: s.person_name,
            place_id: s.place_id as u64,
            week_start: s.week_start,
            status: match s.status {
                ts::Status::Submitted => TimesheetStatus::Submitted,
                ts::Status::Approved => TimesheetStatus::Approved,
                ts::Status::SentBack => TimesheetStatus::SentBack,
            },
            minutes: s.minutes.max(0) as u64,
            overtime_minutes: s.overtime_minutes.max(0) as u64,
            needs_owner: s.needs_owner,
            note: s.note,
            decided_by: s.decided_by,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimesheetDetailView {
    pub sheet: TimesheetView,
    pub entries: Vec<TimeEntryView>,
}

impl From<ts::SheetDetail> for TimesheetDetailView {
    fn from(d: ts::SheetDetail) -> Self {
        Self {
            sheet: d.sheet.into(),
            entries: d.entries.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimesheetWeekView {
    pub week_start: String,
    pub minutes: u64,
    pub overtime_minutes: u64,
    pub entries: Vec<TimeEntryView>,
    pub sheets: Vec<TimesheetView>,
}

impl From<ts::Week> for TimesheetWeekView {
    fn from(w: ts::Week) -> Self {
        Self {
            week_start: w.week_start,
            minutes: w.minutes.max(0) as u64,
            overtime_minutes: w.overtime_minutes.max(0) as u64,
            entries: w.entries.into_iter().map(Into::into).collect(),
            sheets: w.sheets.into_iter().map(Into::into).collect(),
        }
    }
}

// ---------------------------------------------------------------- time-off requests (#396)

use bos_core::time_off as to;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeOffRequestKind {
    Vacation,
    Sick,
    Unpaid,
}

impl From<TimeOffRequestKind> for to::Kind {
    fn from(k: TimeOffRequestKind) -> Self {
        match k {
            TimeOffRequestKind::Vacation => to::Kind::Vacation,
            TimeOffRequestKind::Sick => to::Kind::Sick,
            TimeOffRequestKind::Unpaid => to::Kind::Unpaid,
        }
    }
}

impl From<to::Kind> for TimeOffRequestKind {
    fn from(k: to::Kind) -> Self {
        match k {
            to::Kind::Vacation => TimeOffRequestKind::Vacation,
            to::Kind::Sick => TimeOffRequestKind::Sick,
            to::Kind::Unpaid => TimeOffRequestKind::Unpaid,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeOffRequestStatus {
    Waiting,
    Approved,
    SentBack,
    Cancelled,
}

impl From<to::Status> for TimeOffRequestStatus {
    fn from(s: to::Status) -> Self {
        match s {
            to::Status::Waiting => TimeOffRequestStatus::Waiting,
            to::Status::Approved => TimeOffRequestStatus::Approved,
            to::Status::SentBack => TimeOffRequestStatus::SentBack,
            to::Status::Cancelled => TimeOffRequestStatus::Cancelled,
        }
    }
}

/// A request for days off, from the person (#396).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeOffRequestInput {
    /// YYYY-MM-DD.
    pub first_day: String,
    pub last_day: String,
    pub kind: TimeOffRequestKind,
    /// Hours per day in minutes, a quarter hour to 12 hours.
    pub minutes_per_day: u32,
    pub note: String,
}

impl From<TimeOffRequestInput> for to::Input {
    fn from(i: TimeOffRequestInput) -> Self {
        to::Input {
            first_day: i.first_day,
            last_day: i.last_day,
            kind: i.kind.into(),
            minutes_per_day: i64::from(i.minutes_per_day),
            note: i.note,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeOffRequestView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub place_id: u64,
    pub first_day: String,
    pub last_day: String,
    pub kind: TimeOffRequestKind,
    pub minutes_per_day: u32,
    /// Weekdays in the range: what payroll counts.
    pub weekdays: u32,
    pub note: String,
    pub status: TimeOffRequestStatus,
    pub requested_at_ns: u64,
    pub decided_by_name: Option<String>,
    pub decided_at_ns: Option<u64>,
    pub reason: Option<String>,
}

impl From<to::Request> for TimeOffRequestView {
    fn from(r: to::Request) -> Self {
        TimeOffRequestView {
            id: r.id as u64,
            person_id: r.person_id as u64,
            person_name: r.person_name,
            place_id: r.place_id as u64,
            first_day: r.first_day,
            last_day: r.last_day,
            kind: r.kind.into(),
            minutes_per_day: r.minutes_per_day as u32,
            weekdays: r.weekdays as u32,
            note: r.note,
            status: r.status.into(),
            requested_at_ns: r.requested_at_ns,
            decided_by_name: r.decided_by_name,
            decided_at_ns: r.decided_at_ns,
            reason: r.reason,
        }
    }
}

/// One clock-in to clock-out bar on the timeline (#390).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimelineBarView {
    pub entry_id: u64,
    pub place_id: u64,
    pub started_at_ns: u64,
    /// None while still clocked in.
    pub ended_at_ns: Option<u64>,
    pub forgotten: bool,
    pub offline: bool,
    /// Who changed the times, when it wasn't the person.
    pub edited_by: Option<String>,
    /// How the clock-in was checked (#444).
    pub check: ClockCheckKind,
    pub check_new_device: bool,
    pub check_reason: Option<String>,
    pub has_photo: bool,
    /// Clocked out automatically at the place's limit, not fixed yet (#460).
    pub auto_closed: bool,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimelineRowView {
    pub person_id: u64,
    pub person_name: String,
    pub bars: Vec<TimelineBarView>,
    pub minutes: u64,
    pub overtime_minutes: u64,
    /// Days with more clock-ins and outs than the place allows (#459).
    pub busy_days: Vec<BusyDayView>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BusyDayView {
    pub date: String,
    pub punches: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimelineView {
    pub from_ns: u64,
    pub to_ns: u64,
    pub rows: Vec<TimelineRowView>,
    /// The caller sees only their own row.
    pub own_only: bool,
}

impl From<bos_core::timeline::Timeline> for TimelineView {
    fn from(t: bos_core::timeline::Timeline) -> Self {
        Self {
            from_ns: t.from_ns,
            to_ns: t.to_ns,
            own_only: t.own_only,
            rows: t
                .rows
                .into_iter()
                .map(|r| TimelineRowView {
                    person_id: r.person_id as u64,
                    person_name: r.person_name,
                    minutes: r.minutes,
                    overtime_minutes: r.overtime_minutes,
                    busy_days: r
                        .busy_days
                        .into_iter()
                        .map(|(date, punches)| BusyDayView { date, punches })
                        .collect(),
                    bars: r
                        .bars
                        .into_iter()
                        .map(|b| TimelineBarView {
                            entry_id: b.entry_id as u64,
                            place_id: b.place_id as u64,
                            started_at_ns: b.started_at_ns,
                            ended_at_ns: b.ended_at_ns,
                            forgotten: b.forgotten,
                            offline: b.offline,
                            edited_by: b.edited_by,
                            check: b.check.into(),
                            check_new_device: b.check_new_device,
                            check_reason: b.check_reason,
                            has_photo: b.has_photo,
                            auto_closed: b.auto_closed,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

// ---------------------------------------------------------------- forgotten punches (#459)

use bos_core::time_fix as tf;

/// Team hours (#535): one person's numbers for the range.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TeamHoursRowView {
    pub person_id: u64,
    pub person_name: String,
    /// Where they worked or were scheduled most in the range.
    pub place_id: Option<u64>,
    pub minutes: u64,
    pub scheduled_minutes: u64,
    /// Over 40 hours in each Monday-to-Sunday week.
    pub overtime_minutes: u64,
    /// Worked in the week holding the range's end.
    pub last_week_minutes: u64,
    pub on_time: u32,
    pub late: u32,
    pub no_shows: u32,
    pub not_in_yet: u32,
    /// Out of 100; none without started shifts.
    pub on_time_pct: Option<u32>,
    pub first_in_ns: Option<u64>,
    pub last_out_ns: Option<u64>,
    pub clocked_in_now: bool,
    pub missed_clock_outs: u32,
    pub time_off_days: u32,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TeamHoursView {
    pub from_ns: u64,
    pub to_ns: u64,
    pub rows: Vec<TeamHoursRowView>,
    /// The caller sees only their own row.
    pub own_only: bool,
}

/// Labor cost against posted sales at one place, or the total (#547).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LaborShareView {
    /// None for the total.
    pub place_id: Option<u64>,
    pub sales_cents: i64,
    /// None when fewer than 3 people worked there, so nobody's pay shows.
    pub labor_cents: Option<i64>,
    pub people: u32,
    /// Labor as a whole percent of sales; none without sales or when hidden.
    pub pct: Option<u32>,
}

impl From<bos_core::team_hours::LaborShare> for LaborShareView {
    fn from(l: bos_core::team_hours::LaborShare) -> Self {
        Self {
            pct: l.pct(),
            place_id: l.place_id.map(|p| p as u64),
            sales_cents: l.sales_cents,
            labor_cents: l.labor_cents,
            people: l.people,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LaborSharesView {
    pub places: Vec<LaborShareView>,
    pub total: LaborShareView,
}

impl From<bos_core::team_hours::TeamHours> for TeamHoursView {
    fn from(t: bos_core::team_hours::TeamHours) -> Self {
        Self {
            from_ns: t.from_ns,
            to_ns: t.to_ns,
            own_only: t.own_only,
            rows: t
                .rows
                .into_iter()
                .map(|r| TeamHoursRowView {
                    on_time_pct: r.on_time_pct(),
                    person_id: r.person_id as u64,
                    person_name: r.person_name,
                    place_id: r.place_id.map(|p| p as u64),
                    minutes: r.minutes,
                    scheduled_minutes: r.scheduled_minutes,
                    overtime_minutes: r.overtime_minutes,
                    last_week_minutes: r.last_week_minutes,
                    on_time: r.on_time,
                    late: r.late,
                    no_shows: r.no_shows,
                    not_in_yet: r.not_in_yet,
                    first_in_ns: r.first_in_ns,
                    last_out_ns: r.last_out_ns,
                    clocked_in_now: r.clocked_in_now,
                    missed_clock_outs: r.missed_clock_outs,
                    time_off_days: r.time_off_days,
                })
                .collect(),
        }
    }
}

/// A place's own clock rules; an empty field follows the place above.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClockRulesView {
    pub node_id: u64,
    /// Clock people out automatically after this many hours (4 to 24; default 12).
    pub auto_out_hours: Option<u32>,
    /// Flag a day with more clock-ins and outs than this (2 to 50; default 6).
    pub busy_punches: Option<u32>,
    /// Staff can ask to fix time this many days back (1 to 31; default 7).
    pub fix_days: Option<u32>,
    /// Minutes after a shift's start that still count as on time (0 to 60; default 5).
    pub late_grace_min: Option<u32>,
}

impl ClockRulesView {
    pub fn to_core(&self) -> tf::RuleSetting {
        tf::RuleSetting {
            auto_out_hours: self.auto_out_hours,
            busy_punches: self.busy_punches,
            fix_days: self.fix_days,
            late_grace_min: self.late_grace_min,
        }
    }
    pub fn from_core(node: i64, s: tf::RuleSetting) -> Self {
        ClockRulesView {
            node_id: node as u64,
            auto_out_hours: s.auto_out_hours,
            busy_punches: s.busy_punches,
            fix_days: s.fix_days,
            late_grace_min: s.late_grace_min,
        }
    }
}

/// What Undo took back.
#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoneKind {
    ClockIn,
    ClockOut,
}

impl From<tf::Undone> for UndoneKind {
    fn from(u: tf::Undone) -> Self {
        match u {
            tf::Undone::ClockIn => UndoneKind::ClockIn,
            tf::Undone::ClockOut => UndoneKind::ClockOut,
        }
    }
}

/// A fix the caller asks for: new times on one of their entries, or a shift
/// they didn't clock (`entry_id` empty, `job_id` set).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeFixInput {
    pub entry_id: Option<u64>,
    pub job_id: Option<u64>,
    pub start_ns: Option<u64>,
    pub end_ns: Option<u64>,
    pub reason: String,
}

impl TimeFixInput {
    pub fn to_core(&self) -> Result<tf::FixInput, ApiError> {
        Ok(tf::FixInput {
            entry_id: self.entry_id.map(id).transpose()?,
            job_id: self.job_id.map(id).transpose()?,
            start_ns: self.start_ns,
            end_ns: self.end_ns,
            reason: self.reason.clone(),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeFixStatus {
    Pending,
    Approved,
    SentBack,
    Cancelled,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TimeFixView {
    pub id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub place_id: u64,
    pub entry_id: Option<u64>,
    /// The entry's times now, to show next to the asked-for ones.
    pub was_start_ns: Option<u64>,
    pub was_end_ns: Option<u64>,
    pub start_ns: Option<u64>,
    pub end_ns: Option<u64>,
    pub reason: String,
    pub status: TimeFixStatus,
    pub note: Option<String>,
    pub created_at_ns: u64,
}

impl From<tf::Fix> for TimeFixView {
    fn from(f: tf::Fix) -> Self {
        TimeFixView {
            id: f.id as u64,
            person_id: f.person_id as u64,
            person_name: f.person_name,
            place_id: f.place_id as u64,
            entry_id: f.entry_id.map(|v| v as u64),
            was_start_ns: f.was_start_ns,
            was_end_ns: f.was_end_ns,
            start_ns: f.start_ns,
            end_ns: f.end_ns,
            reason: f.reason,
            status: match f.status {
                tf::Status::Pending => TimeFixStatus::Pending,
                tf::Status::Approved => TimeFixStatus::Approved,
                tf::Status::SentBack => TimeFixStatus::SentBack,
                tf::Status::Cancelled => TimeFixStatus::Cancelled,
            },
            note: f.note,
            created_at_ns: f.created_at_ns,
        }
    }
}
