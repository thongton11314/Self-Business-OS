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
        }
    }
}
