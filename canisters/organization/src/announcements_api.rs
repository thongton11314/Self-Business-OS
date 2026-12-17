//! Candid types for announcements staff confirm they read (#628).

use bos_core::announcements as a;
use candid::CandidType;
use serde::Deserialize;

/// Who it is for. Empty lists mean all of that kind; no companies and no
/// places is everyone.
#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct AudienceView {
    pub companies: Vec<u64>,
    pub places: Vec<u64>,
    pub job_titles: Vec<u64>,
}

fn ids(v: Vec<u64>) -> Vec<i64> {
    v.into_iter()
        .map(|i| i64::try_from(i).unwrap_or(-1))
        .collect()
}

fn out(v: Vec<i64>) -> Vec<u64> {
    v.into_iter().map(|i| i as u64).collect()
}

impl From<AudienceView> for a::Audience {
    fn from(x: AudienceView) -> Self {
        a::Audience {
            companies: ids(x.companies),
            places: ids(x.places),
            job_titles: ids(x.job_titles),
        }
    }
}

impl From<a::Audience> for AudienceView {
    fn from(x: a::Audience) -> Self {
        AudienceView {
            companies: out(x.companies),
            places: out(x.places),
            job_titles: out(x.job_titles),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AnnouncementDraft {
    /// None for a new one.
    pub id: Option<u64>,
    pub title: String,
    pub body: String,
    pub ask_read: bool,
    pub notify: bool,
    /// YYYY-MM-DD, the last day it shows on Today.
    pub show_until: String,
    pub audience: AudienceView,
}

impl From<AnnouncementDraft> for a::Draft {
    fn from(x: AnnouncementDraft) -> Self {
        a::Draft {
            id: x.id.map(|i| i64::try_from(i).unwrap_or(-1)),
            title: x.title,
            body: x.body,
            ask_read: x.ask_read,
            notify: x.notify,
            show_until: x.show_until,
            audience: x.audience.into(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AnnouncementView {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub ask_read: bool,
    pub notify: bool,
    pub show_until: String,
    pub audience: AudienceView,
    pub audience_label: String,
    pub sent: bool,
    pub sent_at_ns: Option<u64>,
    pub created_by: String,
    pub audience_count: u32,
    pub read_count: u32,
    pub can_remind: bool,
}

impl From<a::Announcement> for AnnouncementView {
    fn from(x: a::Announcement) -> Self {
        AnnouncementView {
            id: x.id as u64,
            title: x.title,
            body: x.body,
            ask_read: x.ask_read,
            notify: x.notify,
            show_until: x.show_until,
            audience: x.audience.into(),
            audience_label: x.audience_label,
            sent: x.sent,
            sent_at_ns: x.sent_at_ns,
            created_by: x.created_by,
            audience_count: x.audience_count,
            read_count: x.read_count,
            can_remind: x.can_remind,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MyAnnouncementView {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub ask_read: bool,
    pub show_until: String,
    pub sent_at_ns: u64,
    pub read: bool,
}

impl From<a::Mine> for MyAnnouncementView {
    fn from(x: a::Mine) -> Self {
        MyAnnouncementView {
            id: x.id as u64,
            title: x.title,
            body: x.body,
            ask_read: x.ask_read,
            show_until: x.show_until,
            sent_at_ns: x.sent_at_ns,
            read: x.read,
        }
    }
}
