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
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MapView {
    pub provider: MapProviderKey,
    pub google_key: Option<String>,
    pub pins: Vec<MapPinView>,
    pub can_configure: bool,
}

impl From<m::MapView> for MapView {
    fn from(v: m::MapView) -> Self {
        Self {
            provider: v.provider.into(),
            google_key: v.google_key,
            can_configure: v.can_configure,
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
                })
                .collect(),
        }
    }
}
