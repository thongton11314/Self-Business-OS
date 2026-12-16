//! Locations map (#102; design doc "Locations map", decision 0020 #3, mockup
//! board 3b).
//!
//! Every office and location the viewer's grants reach, with its pin, health
//! dot and reason, and this month's numbers for the side panel. The map is a
//! Google map once the owner connects a browser key on the Integrations page;
//! an admin can switch to the open map (OpenStreetMap) or turn the map off.
//! With the map off, or Google chosen and no key, the browser loads no map
//! script at all. No staff addresses are ever placed on the map: only offices,
//! locations and client job sites (#330).

use crate::access::{self, cap};
use crate::home::{self, Health};
use crate::{audit, integrations, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Google,
    Open,
    Off,
}

impl Provider {
    fn key(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Open => "open",
            Provider::Off => "off",
        }
    }
    fn from_key(k: &str) -> Self {
        match k {
            "open" => Provider::Open,
            "off" => Provider::Off,
            _ => Provider::Google,
        }
    }
}

/// One office or location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub node_id: i64,
    pub company_id: i64,
    pub name: String,
    pub address: Option<String>,
    /// Degrees times one million; none until someone places the pin.
    pub lat_e6: Option<i64>,
    pub lng_e6: Option<i64>,
    pub health: Health,
    pub reason: Option<String>,
    pub revenue_cents: i64,
    pub expense_cents: i64,
    pub margin_bp: Option<i64>,
    pub target_margin_bp: Option<i64>,
    /// The viewer may move this pin.
    pub can_edit: bool,
    /// Home's alerts about this place, worst first (hover card, #549).
    pub alerts: Vec<PinAlert>,
}

/// One thing that needs the owner at a place, and where it is acted on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinAlert {
    pub text: String,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapView {
    /// The map the organization chose.
    pub provider: Provider,
    /// The browser key, only when Google is chosen, connected and the viewer
    /// sees at least one place.
    pub google_key: Option<String>,
    pub pins: Vec<Pin>,
    /// Client job sites the viewer may see (#330).
    pub sites: Vec<crate::client_sites::Site>,
    /// The viewer may change the map setting.
    pub can_configure: bool,
}

fn org_root(conn: &Connection) -> CoreResult<i64> {
    conn.query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or_else(|| CoreError::NotFound("organization".into()))
}

pub fn provider(conn: &Connection) -> CoreResult<Provider> {
    Ok(conn
        .query_row("SELECT provider FROM map_setting WHERE id = 1", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .map_or(Provider::Google, |p| Provider::from_key(&p)))
}

/// The map for the viewer: their places only (Home's place list), with pins.
pub fn view(conn: &Connection, ctx: &Ctx) -> CoreResult<MapView> {
    let h = home::home(conn, ctx)?;
    let mut pins = Vec::new();
    let home_alerts = h.alerts;
    for p in h.places {
        let (address, lat, lng): (Option<String>, Option<i64>, Option<i64>) = conn.query_row(
            "SELECT n.address, p.lat_e6, p.lng_e6 FROM node n LEFT JOIN node_pin p ON p.node_id = n.id WHERE n.id = ?1",
            [p.unit_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        pins.push(Pin {
            node_id: p.unit_id,
            company_id: p.company_id,
            name: p.name,
            address,
            lat_e6: lat,
            lng_e6: lng,
            health: p.health,
            reason: p.reason,
            revenue_cents: p.revenue_cents,
            expense_cents: p.expense_cents,
            margin_bp: p.margin_bp,
            target_margin_bp: p.target_margin_bp,
            can_edit: access::allows(conn, ctx, cap::ORG_MANAGE, p.unit_id),
            alerts: home_alerts
                .iter()
                .filter(|a| a.node_id == Some(p.unit_id))
                .map(|a| PinAlert {
                    text: a.text.clone(),
                    path: a.path.clone(),
                })
                .collect(),
        });
    }
    let placed: Vec<(String, i64, i64)> = pins
        .iter()
        .filter_map(|p| Some((p.name.clone(), p.lat_e6?, p.lng_e6?)))
        .collect();
    let sites = crate::client_sites::for_map(conn, ctx, &placed)?;
    let provider = provider(conn)?;
    let can_configure = access::allows(conn, ctx, cap::ORG_MANAGE, org_root(conn)?);
    // Admins get the key with no places yet too: Business setup adds the first
    // location by Google search (#545).
    let google_key = if provider == Provider::Google
        && (can_configure || !(pins.is_empty() && sites.is_empty()))
    {
        integrations::secret_for(conn, ctx.now_ns, integrations::GOOGLE_MAPS.key)?.map(|(k, _)| k)
    } else {
        None
    };
    Ok(MapView {
        provider,
        google_key,
        pins,
        sites,
        can_configure,
    })
}

/// Places or moves a pin (admins and the owner, for an office or location).
pub fn set_pin(
    conn: &Connection,
    ctx: &Ctx,
    node_id: i64,
    lat_e6: i64,
    lng_e6: i64,
    from_search: bool,
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, node_id)?;
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM node WHERE id = ?1", [node_id], |r| {
            r.get(0)
        })
        .optional()?;
    match kind.as_deref() {
        Some("holding_office" | "head_office" | "location") => {}
        Some(_) => {
            return Err(CoreError::Invalid(
                "only offices and locations go on the map".into(),
            ))
        }
        None => return Err(CoreError::NotFound(format!("place {node_id}"))),
    }
    if !(-90_000_000..=90_000_000).contains(&lat_e6)
        || !(-180_000_000..=180_000_000).contains(&lng_e6)
    {
        return Err(CoreError::Invalid("that point is not on the map".into()));
    }
    conn.execute(
        "INSERT INTO node_pin (node_id, lat_e6, lng_e6, source, updated_by, updated_at_ns) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (node_id) DO UPDATE SET lat_e6 = excluded.lat_e6, lng_e6 = excluded.lng_e6, source = excluded.source,
             updated_by = excluded.updated_by, updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![node_id, lat_e6, lng_e6, if from_search { "search" } else { "manual" }, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("map.pin")
            .record(&format!("node:{node_id}"))
            .after(format!("{lat_e6},{lng_e6}").as_bytes()),
    )?;
    Ok(())
}

/// Records that the caller owns or runs the business Google lists as
/// `google_place_id`, and that it is this office or location (#544, decision
/// 0073). Admins and the owner only, like placing the pin; the audit trail keeps
/// who confirmed it, when, for which place, and a digest of Google's place id.
pub fn confirm_owner(
    conn: &Connection,
    ctx: &Ctx,
    node_id: i64,
    google_place_id: &str,
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, node_id)?;
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM node WHERE id = ?1", [node_id], |r| {
            r.get(0)
        })
        .optional()?;
    match kind.as_deref() {
        Some("holding_office" | "head_office" | "location") => {}
        Some(_) => {
            return Err(CoreError::Invalid(
                "only offices and locations go on the map".into(),
            ))
        }
        None => return Err(CoreError::NotFound(format!("place {node_id}"))),
    }
    let id = google_place_id.trim();
    if id.is_empty()
        || id.len() > 256
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(CoreError::Invalid("that isn't a Google place".into()));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("map.owner_confirmed")
            .node(node_id)
            .record(&format!("node:{node_id}"))
            .after(id.as_bytes()),
    )?;
    Ok(())
}

/// Chooses the map (admins and the owner).
pub fn set_provider(conn: &Connection, ctx: &Ctx, p: Provider) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, org_root(conn)?)?;
    conn.execute(
        "INSERT INTO map_setting (id, provider, updated_by, updated_at_ns) VALUES (1, ?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET provider = excluded.provider, updated_by = excluded.updated_by,
             updated_at_ns = excluded.updated_at_ns",
        rusqlite::params![p.key(), &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("map.provider").after(p.key().as_bytes()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{sample, ADMIN, MANAGER, OWNER, STAFF};

    /// 2026-12-11.
    const NOW: u64 = 1_797_000_000_000_000_000;

    fn at(who: &str) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: NOW,
        }
    }

    #[test]
    fn only_admins_confirm_they_own_a_place_and_it_is_audited() {
        let s = sample();
        let place = "ChIJN1t_tDeuEmsRUsoyG83frY4";
        for who in [MANAGER, STAFF] {
            assert!(matches!(
                confirm_owner(&s.conn, &at(who), s.location_1, place),
                Err(CoreError::Denied(_))
            ));
        }
        for bad in ["", "  ", "x/../y", "<script>", &"a".repeat(257)] {
            assert!(matches!(
                confirm_owner(&s.conn, &at(ADMIN), s.location_1, bad),
                Err(CoreError::Invalid(_))
            ));
        }
        assert!(confirm_owner(&s.conn, &at(ADMIN), 999_999, place).is_err());
        confirm_owner(&s.conn, &at(OWNER), s.location_1, place).unwrap();
        let (actor, record, after): (String, String, Vec<u8>) = s
            .conn
            .query_row(
                "SELECT actor, record, after_digest FROM audit_event WHERE action = 'map.owner_confirmed' ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(actor, OWNER);
        assert_eq!(record, format!("node:{}", s.location_1));
        assert_eq!(after, audit::digest(place.as_bytes()).to_vec());
    }

    #[test]
    fn managers_see_their_own_places_and_only_admins_move_pins() {
        let s = sample();
        set_pin(
            &s.conn,
            &at(ADMIN),
            s.location_1,
            45_515_200,
            -122_678_400,
            true,
        )
        .unwrap();
        let owner = view(&s.conn, &at(OWNER)).unwrap();
        assert!(owner.pins.len() >= 2);
        let l1 = owner
            .pins
            .iter()
            .find(|p| p.node_id == s.location_1)
            .unwrap();
        assert_eq!(
            (l1.lat_e6, l1.lng_e6),
            (Some(45_515_200), Some(-122_678_400))
        );
        assert!(owner
            .pins
            .iter()
            .find(|p| p.node_id == s.location_2)
            .unwrap()
            .lat_e6
            .is_none());
        let mgr = view(&s.conn, &at(MANAGER)).unwrap();
        assert_eq!(
            mgr.pins.iter().map(|p| p.node_id).collect::<Vec<_>>(),
            vec![s.location_1]
        );
        assert!(!mgr.can_configure && !mgr.pins[0].can_edit);
        assert!(set_pin(&s.conn, &at(MANAGER), s.location_1, 1, 1, false).is_err());
        assert!(matches!(
            set_pin(&s.conn, &at(ADMIN), s.company_a, 1, 1, false),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            set_pin(&s.conn, &at(ADMIN), s.location_1, 91_000_000, 1, false),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn admins_get_the_key_before_the_first_place_for_business_setup() {
        let conn = crate::test_db();
        access::bootstrap_owner(
            &conn,
            &Ctx::system(NOW),
            OWNER,
            "Sample Org",
            "America/Chicago",
        )
        .unwrap();
        integrations::connect(&conn, &at(OWNER), "google-maps", "AIzaTestKey1234", None).unwrap();
        let v = view(&conn, &at(OWNER)).unwrap();
        assert!(v.pins.is_empty());
        assert_eq!(v.google_key.as_deref(), Some("AIzaTestKey1234"));
    }

    #[test]
    fn the_key_reaches_the_browser_only_for_google_with_places_to_show() {
        let s = sample();
        let owner = view(&s.conn, &at(OWNER)).unwrap();
        assert_eq!(
            (owner.provider, owner.google_key.clone()),
            (Provider::Google, None),
            "no key: map hidden"
        );
        integrations::connect(&s.conn, &at(OWNER), "google-maps", "AIzaTestKey1234", None).unwrap();
        assert_eq!(
            view(&s.conn, &at(OWNER)).unwrap().google_key.as_deref(),
            Some("AIzaTestKey1234")
        );
        assert_eq!(
            view(&s.conn, &at(MANAGER)).unwrap().google_key.as_deref(),
            Some("AIzaTestKey1234")
        );
        // Staff have no places on the map, so no key.
        assert!(view(&s.conn, &at(STAFF))
            .map(|v| v.google_key)
            .unwrap_or(None)
            .is_none());
        assert!(set_provider(&s.conn, &at(MANAGER), Provider::Off).is_err());
        set_provider(&s.conn, &at(ADMIN), Provider::Off).unwrap();
        let off = view(&s.conn, &at(OWNER)).unwrap();
        assert_eq!(
            (off.provider, off.google_key),
            (Provider::Off, None),
            "map off: no key, no script"
        );
        set_provider(&s.conn, &at(ADMIN), Provider::Open).unwrap();
        assert_eq!(view(&s.conn, &at(OWNER)).unwrap().google_key, None);
    }
}
