//! Candid types for work schedules (#461) and the shift-reminder timer.

use crate::api::{id, ApiError};
use bos_core::schedule as s;
use candid::CandidType;
use serde::Deserialize;

/// How often shift reminders are checked: "starts in 10 minutes" lands 5 to 10
/// minutes before, "ended 5 minutes ago" 5 to 10 minutes after.
pub const REMIND_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Starts the reminder timer (on install and upgrade).
pub fn arm() {
    #[cfg(target_arch = "wasm32")]
    ic_cdk_timers::set_timer_interval(REMIND_INTERVAL, || async {
        if crate::frozen() {
            return;
        }
        let sent =
            crate::db::with_conn(|c| bos_core::with_tx(c, |tx| s::remind(tx, crate::now_ns())));
        if matches!(sent, Ok(n) if n > 0) {
            crate::mailer::kick();
        }
        // Reminders also go to phones with notifications on (#487).
        crate::push_api::kick();
    });
}

/// A shift as entered: `day` is YYYY-MM-DD at the place; minutes after local
/// midnight; an end at or before the start runs past midnight.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftInputView {
    pub id: Option<u64>,
    pub place_id: u64,
    pub person_id: u64,
    pub day: String,
    pub start_min: u16,
    pub end_min: u16,
    /// Schedule them even though a required license is missing or expired
    /// (#587). Without it, such a shift is refused with the reason.
    pub confirm_license: Option<bool>,
}

impl ShiftInputView {
    pub fn to_core(&self) -> Result<s::ShiftInput, ApiError> {
        Ok(s::ShiftInput {
            id: self.id.map(id).transpose()?,
            place_id: id(self.place_id)?,
            person_id: id(self.person_id)?,
            day: self.day.clone(),
            start_min: u32::from(self.start_min),
            end_min: u32::from(self.end_min),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftView {
    pub id: u64,
    pub place_id: u64,
    pub person_id: u64,
    pub person_name: String,
    pub day: String,
    pub start_min: u16,
    pub end_min: u16,
    pub start_ns: u64,
    pub end_ns: u64,
    /// False while it is a draft the person can't see yet.
    pub published: bool,
    /// On the manager's week: "License expired on ..." (#587). Warn only.
    pub license_warning: Option<String>,
    /// Unpaid break in minutes (#598).
    pub break_min: u16,
    /// A note for the person (#598).
    pub note: Option<String>,
    /// When the person confirmed it, once published (#598).
    pub confirmed_at_ns: Option<u64>,
    /// What the person said is wrong with it (#598).
    pub problem: Option<String>,
}

impl From<s::Shift> for ShiftView {
    fn from(v: s::Shift) -> Self {
        Self {
            id: v.id as u64,
            place_id: v.place_id as u64,
            person_id: v.person_id as u64,
            person_name: v.person_name,
            day: v.day,
            start_min: v.start_min as u16,
            end_min: v.end_min as u16,
            start_ns: v.start_ns,
            end_ns: v.end_ns,
            published: v.published,
            license_warning: v.license_warning,
            break_min: v.break_min as u16,
            note: v.note,
            confirmed_at_ns: v.confirmed_at_ns,
            problem: v.problem,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SchedulePersonView {
    pub id: u64,
    pub name: String,
    /// Required training that is late or expired (#627): scheduling them asks
    /// to confirm. Empty when all is done.
    pub training_late: Vec<String>,
    pub training_expired: bool,
}

/// A place's week, Monday first, drafts included.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScheduleWeekView {
    pub place_id: u64,
    pub week_start: String,
    pub time_zone: String,
    pub people: Vec<SchedulePersonView>,
    pub shifts: Vec<ShiftView>,
    /// Days the place is closed this week (#598).
    pub closed: Vec<ClosedDayView>,
    /// People usually on the floor, Monday first; 0 when not set (#598).
    pub usual_need: Vec<u16>,
}

/// A day the place is closed (#598).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClosedDayView {
    pub day: String,
    pub name: String,
}

fn closed_views(v: Vec<(String, String)>) -> Vec<ClosedDayView> {
    v.into_iter()
        .map(|(day, name)| ClosedDayView { day, name })
        .collect()
}

impl From<s::Week> for ScheduleWeekView {
    fn from(v: s::Week) -> Self {
        let training = v.training;
        Self {
            place_id: v.place_id as u64,
            week_start: v.week_start,
            time_zone: v.time_zone,
            people: v
                .people
                .into_iter()
                .map(|(id, name)| {
                    let t = training.iter().find(|x| x.0 == id);
                    SchedulePersonView {
                        id: id as u64,
                        name,
                        training_late: t.map(|x| x.1.clone()).unwrap_or_default(),
                        training_expired: t.is_some_and(|x| x.2),
                    }
                })
                .collect(),
            shifts: v.shifts.into_iter().map(Into::into).collect(),
            closed: closed_views(v.closed),
            usual_need: v.usual_need.into_iter().map(|n| n as u16).collect(),
        }
    }
}

/// Where one of the caller's places is, in degrees times one million.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlacePinView {
    pub place_id: u64,
    pub lat_e6: i64,
    pub lng_e6: i64,
}

/// The caller's published shifts ahead, and their places' pins (for the
/// opt-in near-work reminder, compared on the phone only).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyScheduleView {
    pub shifts: Vec<ShiftView>,
    pub pins: Vec<PlacePinView>,
    /// Per place: what the caller can ask for there (#598).
    pub asks: Vec<PlaceAsksView>,
}

/// What staff can ask for at a place, by its rules (#598).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaceAsksView {
    pub place_id: u64,
    pub open_shifts: bool,
    pub any_time: bool,
}

impl From<s::Mine> for MyScheduleView {
    fn from(v: s::Mine) -> Self {
        Self {
            shifts: v.shifts.into_iter().map(Into::into).collect(),
            pins: v
                .pins
                .into_iter()
                .map(|(p, lat, lng)| PlacePinView {
                    place_id: p as u64,
                    lat_e6: lat,
                    lng_e6: lng,
                })
                .collect(),
            asks: v
                .asks
                .into_iter()
                .map(|(p, open_shifts, any_time)| PlaceAsksView {
                    place_id: p as u64,
                    open_shifts,
                    any_time,
                })
                .collect(),
        }
    }
}

// ---------------------------------------------------------------- planning (#598)

use bos_core::schedule_plan as plan;

/// Shifts to add from the planner's dialog: a person, or open shifts when
/// `person_id` is empty; weekdays 0 = Monday; repeat weekly until a day.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AddShiftsInput {
    pub place_id: u64,
    pub person_id: Option<u64>,
    pub week_of: String,
    pub weekdays: Vec<u8>,
    pub start_min: u16,
    pub end_min: u16,
    pub break_min: u16,
    pub until: Option<String>,
    pub note: Option<String>,
}

impl AddShiftsInput {
    pub fn to_core(&self) -> Result<plan::AddInput, ApiError> {
        if self.weekdays.len() > 7 {
            return Err(ApiError::Invalid("pick at most 7 days".into()));
        }
        Ok(plan::AddInput {
            place_id: id(self.place_id)?,
            person_id: self.person_id.map(id).transpose()?,
            week_of: self.week_of.clone(),
            weekdays: self.weekdays.iter().map(|d| u32::from(*d)).collect(),
            start_min: u32::from(self.start_min),
            end_min: u32::from(self.end_min),
            break_min: u32::from(self.break_min),
            until: self.until.clone(),
            note: self.note.clone(),
        })
    }
}

/// A day already at or past the place's usual need.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CrowdedDayView {
    pub day: String,
    pub people: u16,
    pub usual: u16,
}

/// What adding would do. `clashes` and `closed` refuse; the rest warn.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ShiftChecksView {
    pub days: Vec<String>,
    pub weeks: u32,
    pub stops_after: Option<String>,
    pub outside_availability: Vec<String>,
    pub time_off: Vec<String>,
    pub clashes: Vec<String>,
    pub closed: Vec<String>,
    pub week_min: u32,
    pub over_40: Vec<String>,
    pub crowded: Vec<CrowdedDayView>,
}

impl From<plan::Checks> for ShiftChecksView {
    fn from(v: plan::Checks) -> Self {
        Self {
            days: v.days,
            weeks: v.weeks,
            stops_after: v.stops_after,
            outside_availability: v.outside_availability,
            time_off: v.time_off,
            clashes: v.clashes,
            closed: v.closed,
            week_min: v.week_min,
            over_40: v.over_40,
            crowded: v
                .crowded
                .into_iter()
                .map(|(day, people, usual)| CrowdedDayView {
                    day,
                    people: people as u16,
                    usual: usual as u16,
                })
                .collect(),
        }
    }
}

/// Someone who hasn't confirmed their published week.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ConfirmWaitingView {
    pub person_id: u64,
    pub name: String,
    pub problem: Option<String>,
    pub remind_from_ns: Option<u64>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScheduleConfirmationsView {
    pub week_start: String,
    pub people: u32,
    pub confirmed: u32,
    pub waiting: Vec<ConfirmWaitingView>,
}

impl From<plan::Confirmations> for ScheduleConfirmationsView {
    fn from(v: plan::Confirmations) -> Self {
        Self {
            week_start: v.week_start,
            people: v.people,
            confirmed: v.confirmed,
            waiting: v
                .waiting
                .into_iter()
                .map(|w| ConfirmWaitingView {
                    person_id: w.person_id as u64,
                    name: w.name,
                    problem: w.problem,
                    remind_from_ns: w.remind_from_ns,
                })
                .collect(),
        }
    }
}

/// A place's scheduling rules (#598).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScheduleRulesInput {
    /// Staff can ask for open shifts.
    pub open_requests: bool,
    /// Staff can ask for any day and time.
    pub any_requests: bool,
    /// Swaps and give-aways need a manager's OK.
    pub swaps_need_ok: bool,
    /// Requests and swaps close this many hours before the shift (1 to 168).
    pub close_hours: u16,
    /// Remind the approver after this many hours (1 to 168).
    pub remind_after_hours: u16,
    /// Remind the planners to publish next week: weekday (0 = Monday).
    pub publish_by_weekday: Option<u8>,
    /// ... and minute after midnight.
    pub publish_by_min: Option<u16>,
    /// People usually on the floor, Monday first (7 numbers).
    pub usual_need: Vec<u16>,
    /// Closed days from today on; the list replaces them.
    pub closed: Vec<ClosedDayView>,
}

impl ScheduleRulesInput {
    pub fn to_core(&self) -> Result<(plan::Rules, Vec<(String, String)>), ApiError> {
        if self.usual_need.len() != 7 {
            return Err(ApiError::Invalid("give 7 numbers, Monday first".into()));
        }
        if self.closed.len() > 100 {
            return Err(ApiError::Invalid("at most 100 closed days".into()));
        }
        let mut need = [0u32; 7];
        for (i, n) in self.usual_need.iter().enumerate() {
            need[i] = u32::from(*n);
        }
        Ok((
            plan::Rules {
                open_requests: self.open_requests,
                any_requests: self.any_requests,
                swaps_need_ok: self.swaps_need_ok,
                close_hours: u32::from(self.close_hours),
                remind_after_hours: u32::from(self.remind_after_hours),
                publish_by: self
                    .publish_by_weekday
                    .map(u32::from)
                    .zip(self.publish_by_min.map(u32::from)),
                usual_need: need,
            },
            self.closed
                .iter()
                .map(|c| (c.day.clone(), c.name.clone()))
                .collect(),
        ))
    }
}

/// The rules as the planner sees them.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScheduleRulesView {
    pub rules: ScheduleRulesInput,
    /// The caller can change them (Owners and Global Admins).
    pub can_change: bool,
}

impl From<plan::PlaceRules> for ScheduleRulesView {
    fn from(v: plan::PlaceRules) -> Self {
        let r = v.rules;
        Self {
            rules: ScheduleRulesInput {
                open_requests: r.open_requests,
                any_requests: r.any_requests,
                swaps_need_ok: r.swaps_need_ok,
                close_hours: r.close_hours as u16,
                remind_after_hours: r.remind_after_hours as u16,
                publish_by_weekday: r.publish_by.map(|(d, _)| d as u8),
                publish_by_min: r.publish_by.map(|(_, m)| m as u16),
                usual_need: r.usual_need.iter().map(|n| *n as u16).collect(),
                closed: closed_views(v.closed),
            },
            can_change: v.can_change,
        }
    }
}
