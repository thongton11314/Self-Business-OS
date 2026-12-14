//! Candid types for dashboards and the widget library (#101).

use crate::api::{id, ApiError, RoleKey};
use bos_core::dashboards as d;
use candid::CandidType;
use serde::Deserialize;

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureKey {
    Money,
    Count,
    Minutes,
    Days,
    Percent,
}

impl From<d::Measure> for MeasureKey {
    fn from(v: d::Measure) -> Self {
        match v {
            d::Measure::Money => MeasureKey::Money,
            d::Measure::Count => MeasureKey::Count,
            d::Measure::Minutes => MeasureKey::Minutes,
            d::Measure::Days => MeasureKey::Days,
            d::Measure::Percent => MeasureKey::Percent,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodLockKey {
    ThisMonth,
    LastMonth,
}

impl From<d::PeriodLock> for PeriodLockKey {
    fn from(v: d::PeriodLock) -> Self {
        match v {
            d::PeriodLock::ThisMonth => PeriodLockKey::ThisMonth,
            d::PeriodLock::LastMonth => PeriodLockKey::LastMonth,
        }
    }
}

impl From<PeriodLockKey> for d::PeriodLock {
    fn from(v: PeriodLockKey) -> Self {
        match v {
            PeriodLockKey::ThisMonth => d::PeriodLock::ThisMonth,
            PeriodLockKey::LastMonth => d::PeriodLock::LastMonth,
        }
    }
}

/// One entry in the widget library.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WidgetInfoView {
    pub key: String,
    pub title: String,
    pub chart: String,
    pub measure: MeasureKey,
    pub series: Vec<String>,
}

pub fn library() -> Vec<WidgetInfoView> {
    d::LIBRARY
        .iter()
        .map(|w| WidgetInfoView {
            key: w.key.into(),
            title: w.title.into(),
            chart: w.chart.into(),
            measure: w.measure.into(),
            series: w.series.iter().map(|s| s.to_string()).collect(),
        })
        .collect()
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SlotView {
    pub widget: String,
    pub wide: bool,
    pub period_lock: Option<PeriodLockKey>,
}

impl From<d::Slot> for SlotView {
    fn from(v: d::Slot) -> Self {
        Self {
            widget: v.widget,
            wide: v.wide,
            period_lock: v.period_lock.map(Into::into),
        }
    }
}

impl SlotView {
    fn to_core(&self) -> d::Slot {
        d::Slot {
            widget: self.widget.clone(),
            wide: self.wide,
            period_lock: self.period_lock.map(Into::into),
        }
    }
}

/// A saved dashboard (id above 0) or a template (id 0, `template` set).
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DashboardView {
    pub id: u64,
    pub template: Option<String>,
    pub name: String,
    pub roles: Vec<RoleKey>,
    pub allow_personal: bool,
    pub widgets: Vec<SlotView>,
}

impl From<d::Dashboard> for DashboardView {
    fn from(v: d::Dashboard) -> Self {
        Self {
            id: v.id as u64,
            template: v.template,
            name: v.name,
            roles: v.roles.into_iter().map(Into::into).collect(),
            allow_personal: v.allow_personal,
            widgets: v.widgets.into_iter().map(Into::into).collect(),
        }
    }
}

impl DashboardView {
    pub fn to_core(&self) -> Result<d::DashboardInput, ApiError> {
        Ok(d::DashboardInput {
            id: if self.id == 0 {
                None
            } else {
                Some(id(self.id)?)
            },
            template: self.template.clone(),
            name: self.name.clone(),
            roles: self.roles.iter().map(|r| (*r).into()).collect(),
            allow_personal: self.allow_personal,
            widgets: self.widgets.iter().map(SlotView::to_core).collect(),
        })
    }
}

/// Which dashboard to open: a saved id, or a template key.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum WhichView {
    Saved(u64),
    Template(String),
}

impl WhichView {
    pub fn to_core(&self) -> Result<d::Which, ApiError> {
        Ok(match self {
            WhichView::Saved(v) => d::Which::Saved(id(*v)?),
            WhichView::Template(t) => d::Which::Template(t.clone()),
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct DashboardFilterView {
    pub period: Option<u32>,
    pub company_id: Option<u64>,
    pub location_id: Option<u64>,
    pub client_id: Option<u64>,
}

impl DashboardFilterView {
    pub fn to_core(&self) -> Result<d::Filter, ApiError> {
        let opt = |v: Option<u64>| v.map(id).transpose();
        Ok(d::Filter {
            period: self.period,
            company_id: opt(self.company_id)?,
            location_id: opt(self.location_id)?,
            client_id: opt(self.client_id)?,
        })
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WidgetRowView {
    pub label: String,
    pub node_id: Option<u64>,
    pub client_id: Option<u64>,
    pub values: Vec<i64>,
    pub status: u8,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WidgetDataView {
    pub widget: String,
    pub title: String,
    pub chart: String,
    pub measure: MeasureKey,
    pub series: Vec<String>,
    pub finding: String,
    pub period: u32,
    pub wide: bool,
    pub rows: Vec<WidgetRowView>,
}

impl From<d::WidgetData> for WidgetDataView {
    fn from(v: d::WidgetData) -> Self {
        Self {
            widget: v.widget,
            title: v.title,
            chart: v.chart,
            measure: v.measure.into(),
            series: v.series,
            finding: v.finding,
            period: v.period,
            wide: v.wide,
            rows: v
                .rows
                .into_iter()
                .map(|r| WidgetRowView {
                    label: r.label,
                    node_id: r.node_id.map(|n| n as u64),
                    client_id: r.client_id.map(|n| n as u64),
                    values: r.values,
                    status: r.status,
                })
                .collect(),
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DashboardDataView {
    pub dashboard: DashboardView,
    pub hidden: Vec<String>,
    pub added: Vec<String>,
    pub widgets: Vec<WidgetDataView>,
}

impl From<d::View> for DashboardDataView {
    fn from(v: d::View) -> Self {
        Self {
            dashboard: v.dashboard.into(),
            hidden: v.hidden,
            added: v.added,
            widgets: v.widgets.into_iter().map(Into::into).collect(),
        }
    }
}

// ---------------------------------------------------------------- saved views (#327)

impl From<d::Which> for WhichView {
    fn from(w: d::Which) -> Self {
        match w {
            d::Which::Saved(v) => WhichView::Saved(v as u64),
            d::Which::Template(t) => WhichView::Template(t),
        }
    }
}

impl From<d::Filter> for DashboardFilterView {
    fn from(f: d::Filter) -> Self {
        Self {
            period: f.period,
            company_id: f.company_id.map(|v| v as u64),
            location_id: f.location_id.map(|v| v as u64),
            client_id: f.client_id.map(|v| v as u64),
        }
    }
}

/// A saved view: a dashboard and its filters under a name, never numbers.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedViewView {
    pub id: u64,
    pub name: String,
    pub which: WhichView,
    pub filter: DashboardFilterView,
    /// Anyone in the organization with the link can open it.
    pub shared: bool,
    pub owner_name: String,
    /// The caller saved it (and can delete it).
    pub mine: bool,
    pub created_at_ns: u64,
}

impl From<bos_core::saved_views::SavedView> for SavedViewView {
    fn from(v: bos_core::saved_views::SavedView) -> Self {
        Self {
            id: v.id as u64,
            name: v.name,
            which: v.which.into(),
            filter: v.filter.into(),
            shared: v.shared,
            owner_name: v.owner_name,
            mine: v.mine,
            created_at_ns: v.created_at_ns,
        }
    }
}

/// A view opened from its link.
#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OpenedViewView {
    pub view: SavedViewView,
    /// A place in the filter was left out: the caller can't read it.
    pub dropped: bool,
}

impl From<bos_core::saved_views::Opened> for OpenedViewView {
    fn from(o: bos_core::saved_views::Opened) -> Self {
        Self {
            view: o.view.into(),
            dropped: o.dropped,
        }
    }
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewSavedView {
    pub which: WhichView,
    pub name: String,
    pub filter: DashboardFilterView,
    pub shared: bool,
}
