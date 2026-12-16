//! Candid types for the locations map (#102).

use crate::home_api::HealthKey;
use bos_core::locations_map as m;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapProviderKey {
    Google,
    Open,
    Off,
}

impl From<m::Provider> for MapProviderKey {
    fn from(v: m::Provider) -> Self {
        match v {
            m::Provider::Google => MapProviderKey::Google,
            m::Provider::Open => MapProviderKey::Open,
            m::Provider::Off => MapProviderKey::Off,
        }
    }
}

impl From<MapProviderKey> for m::Provider {
    fn from(v: MapProviderKey) -> Self {
        match v {
            MapProviderKey::Google => m::Provider::Google,
            MapProviderKey::Open => m::Provider::Open,
            MapProviderKey::Off => m::Provider::Off,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MapPinView {
    pub node_id: u64,
    pub company_id: u64,
    pub name: String,
    pub address: Option<String>,
    pub lat_e6: Option<i64>,
    pub lng_e6: Option<i64>,
    pub health: HealthKey,
    pub reason: Option<String>,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub margin_bp: Option<i64>,
    pub target_margin_bp: Option<i64>,
    pub can_edit: bool,
    /// Home's alerts about this place, worst first (#549).
    pub alerts: Vec<MapPinAlertView>,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MapPinAlertView {
    pub text: String,
    /// Where it is acted on, such as `/plans?tab=actual`.
    pub path: String,
}

/// Today at one place, for the map's hover card (#549).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PlaceTodayView {
    pub node_id: u64,
    /// The place's local date, YYYY-MM-DD.
    pub day: String,
    pub sales_cents: Option<i64>,
    /// Average full-day sales on this weekday over the last 8 weeks.
    pub usual_sales_cents: Option<i64>,
    pub on_now: Option<u32>,
    pub scheduled_now: Option<u32>,
    /// Scheduled now but not clocked in (schedule managers only).
    pub not_in: Vec<String>,
    /// Labor so far today at the job titles' cost rates.
    pub labor_cents: Option<i64>,
    /// This month's labor as a share of revenue, in basis points.
    pub month_labor_bp: Option<i64>,
}

impl From<bos_core::place_today::PlaceToday> for PlaceTodayView {
    fn from(t: bos_core::place_today::PlaceToday) -> Self {
        Self {
            node_id: t.node_id as u64,
            day: t.day,
            sales_cents: t.sales_cents,
            usual_sales_cents: t.usual_sales_cents,
            on_now: t.on_now,
            scheduled_now: t.scheduled_now,
            not_in: t.not_in,
            labor_cents: t.labor_cents,
            month_labor_bp: t.month_labor_bp,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MapView {
    pub provider: MapProviderKey,
    pub google_key: Option<String>,
    pub pins: Vec<MapPinView>,
    /// Client job sites the viewer may see (#330).
    pub sites: Vec<JobSiteView>,
    pub can_configure: bool,
}

/// A client job site (#330).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobSiteView {
    pub id: u64,
    pub client_id: u64,
    pub client_name: String,
    pub name: String,
    pub address: String,
    pub lat_e6: Option<i64>,
    pub lng_e6: Option<i64>,
    /// YYYY-MM-DD.
    pub next_visit_on: Option<String>,
    pub next_visit_note: String,
    /// The next visit is within the next 7 days.
    pub this_week: bool,
    /// The nearest placed office or location the viewer sees.
    pub nearest_name: Option<String>,
    pub nearest_m: Option<u64>,
    pub can_edit: bool,
}

/// Adds (id 0) or changes a client job site.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct JobSiteInput {
    pub id: u64,
    pub client_id: u64,
    pub name: String,
    pub address: String,
    pub next_visit_on: Option<String>,
    pub next_visit_note: String,
}

impl JobSiteInput {
    pub fn to_core(&self) -> Result<bos_core::client_sites::SiteInput, crate::api::ApiError> {
        Ok(bos_core::client_sites::SiteInput {
            id: crate::api::id(self.id)?,
            client_id: crate::api::id(self.client_id)?,
            name: self.name.clone(),
            address: self.address.clone(),
            next_visit_on: self.next_visit_on.clone(),
            next_visit_note: self.next_visit_note.clone(),
        })
    }
}

impl From<bos_core::client_sites::Site> for JobSiteView {
    fn from(s: bos_core::client_sites::Site) -> Self {
        let (nearest_name, nearest_m) = match s.nearest {
            Some((n, d)) => (Some(n), Some(d.max(0) as u64)),
            None => (None, None),
        };
        Self {
            id: s.id as u64,
            client_id: s.client_id as u64,
            client_name: s.client_name,
            name: s.name,
            address: s.address,
            lat_e6: s.lat_e6,
            lng_e6: s.lng_e6,
            next_visit_on: s.next_visit_on,
            next_visit_note: s.next_visit_note,
            this_week: s.this_week,
            nearest_name,
            nearest_m,
            can_edit: s.can_edit,
        }
    }
}

impl From<m::MapView> for MapView {
    fn from(v: m::MapView) -> Self {
        Self {
            provider: v.provider.into(),
            google_key: v.google_key,
            can_configure: v.can_configure,
            sites: v.sites.into_iter().map(Into::into).collect(),
            pins: v
                .pins
                .into_iter()
                .map(|p| MapPinView {
                    node_id: p.node_id as u64,
                    company_id: p.company_id as u64,
                    name: p.name,
                    address: p.address,
                    lat_e6: p.lat_e6,
                    lng_e6: p.lng_e6,
                    health: p.health.into(),
                    reason: p.reason,
                    revenue_cents: p.revenue_cents,
                    expense_cents: p.expense_cents,
                    margin_bp: p.margin_bp,
                    target_margin_bp: p.target_margin_bp,
                    can_edit: p.can_edit,
                    alerts: p
                        .alerts
                        .into_iter()
                        .map(|a| MapPinAlertView {
                            text: a.text,
                            path: a.path,
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}
