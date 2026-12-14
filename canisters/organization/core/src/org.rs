//! Organization structure: the organization, its legal entities (companies and
//! holdings) and their financial units (design doc "Organization and ownership
//! model"; decision 0002 #1 to #3). Nothing is deleted: nodes are archived and
//! restored, with history in the audit trail.

use crate::access::{self, cap};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// US time zones offered for companies and locations (IANA names). The business
/// is US-only for now (design doc "Summary"); more can be added without migration.
pub const TIME_ZONES: &[&str] = &[
    "America/New_York",
    "America/Detroit",
    "America/Indiana/Indianapolis",
    "America/Kentucky/Louisville",
    "America/Chicago",
    "America/Denver",
    "America/Boise",
    "America/Phoenix",
    "America/Los_Angeles",
    "America/Anchorage",
    "Pacific/Honolulu",
    "America/Puerto_Rico",
];

pub const MAX_NAME_LEN: usize = 120;
pub const MAX_ADDRESS_LEN: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Organization,
    LegalEntity,
    HoldingOffice,
    HeadOffice,
    Location,
    /// Grouping nodes for oversight and reports (#315); they hold no money.
    Region,
    District,
}

impl NodeKind {
    pub fn key(self) -> &'static str {
        match self {
            NodeKind::Organization => "organization",
            NodeKind::LegalEntity => "legal_entity",
            NodeKind::HoldingOffice => "holding_office",
            NodeKind::HeadOffice => "head_office",
            NodeKind::Location => "location",
            NodeKind::Region => "region",
            NodeKind::District => "district",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        [
            NodeKind::Organization,
            NodeKind::LegalEntity,
            NodeKind::HoldingOffice,
            NodeKind::HeadOffice,
            NodeKind::Location,
            NodeKind::Region,
            NodeKind::District,
        ]
        .into_iter()
        .find(|n| n.key() == k)
    }
    /// Regions and districts: grouping nodes that hold no money (#315).
    pub fn is_group(self) -> bool {
        matches!(self, NodeKind::Region | NodeKind::District)
    }
    /// Financial units: the places that run their own money.
    pub fn is_unit(self) -> bool {
        matches!(
            self,
            NodeKind::HoldingOffice | NodeKind::HeadOffice | NodeKind::Location
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntityType {
    Company,
    Holding,
}

impl EntityType {
    pub fn key(self) -> &'static str {
        match self {
            EntityType::Company => "company",
            EntityType::Holding => "holding",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        match k {
            "company" => Some(EntityType::Company),
            "holding" => Some(EntityType::Holding),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    Accrual,
    Cash,
}

impl Basis {
    pub fn key(self) -> &'static str {
        match self {
            Basis::Accrual => "accrual",
            Basis::Cash => "cash",
        }
    }
    fn from_key(k: &str) -> Option<Self> {
        match k {
            "accrual" => Some(Basis::Accrual),
            "cash" => Some(Basis::Cash),
            _ => None,
        }
    }
}

/// Legal entity settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntityDetail {
    pub entity_type: EntityType,
    /// Shown only to people with `org.tax_id.read`.
    pub tax_id: Option<String>,
    pub currency: String,
    pub fiscal_year_start_month: u8,
    pub basis: Basis,
}

/// A node as seen by the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub kind: NodeKind,
    pub name: String,
    pub legal_entity_id: Option<i64>,
    pub time_zone: String,
    pub archived: bool,
    pub entity: Option<EntityDetail>,
    /// Street address of an office or location, typed by hand.
    pub address: Option<String>,
}

fn check_name(name: &str) -> CoreResult<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_LEN {
        return Err(CoreError::Invalid(format!(
            "a name of 1 to {MAX_NAME_LEN} characters is required"
        )));
    }
    Ok(n.to_string())
}

/// A trimmed address, or `None` for blank. Only offices and locations have one.
fn check_address(address: &Option<String>) -> CoreResult<Option<String>> {
    match address.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(a)
            if a.chars().count() <= MAX_ADDRESS_LEN
                && !a.chars().any(|c| c.is_control() && c != '\n') =>
        {
            Ok(Some(a.to_string()))
        }
        Some(_) => Err(CoreError::Invalid(format!(
            "an address is up to {MAX_ADDRESS_LEN} characters"
        ))),
    }
}

pub(crate) fn check_time_zone(tz: &str) -> CoreResult<()> {
    if TIME_ZONES.contains(&tz) {
        Ok(())
    } else {
        Err(CoreError::Invalid(format!("unknown time zone {tz}")))
    }
}

fn check_tax_id(tax_id: &Option<String>) -> CoreResult<Option<String>> {
    match tax_id.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(t) if t.len() <= 20 && t.chars().all(|c| c.is_ascii_digit() || c == '-') => {
            Ok(Some(t.to_string()))
        }
        Some(_) => Err(CoreError::Invalid(
            "a tax id is digits and dashes, up to 20".into(),
        )),
    }
}

/// The organization's root node, if created.
pub fn root(conn: &Connection) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row("SELECT id FROM node WHERE kind = 'organization'", [], |r| {
            r.get(0)
        })
        .optional()?)
}

fn require_root(conn: &Connection) -> CoreResult<i64> {
    root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))
}

/// Creates the root node. Used only by the owner bootstrap.
pub(crate) fn create_root(conn: &Connection, ctx: &Ctx, name: &str, tz: &str) -> CoreResult<i64> {
    let name = check_name(name)?;
    check_time_zone(tz)?;
    conn.execute(
        "INSERT INTO node (parent_id, kind, name, time_zone, created_at_ns, updated_at_ns)
         VALUES (NULL, 'organization', ?1, ?2, ?3, ?3)",
        (&name, tz, ctx.now_ns as i64),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.create_root")
            .node(id)
            .record(&format!("node:{id}"))
            .after(name.as_bytes()),
    )?;
    Ok(id)
}

#[derive(Clone, Debug)]
pub struct EntityInput {
    pub name: String,
    pub entity_type: EntityType,
    pub tax_id: Option<String>,
    pub fiscal_year_start_month: u8,
    pub basis: Basis,
    pub time_zone: String,
}

/// Adds a company or holding under the organization.
pub fn create_legal_entity(conn: &Connection, ctx: &Ctx, input: &EntityInput) -> CoreResult<i64> {
    let root = require_root(conn)?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, root)?;
    let name = check_name(&input.name)?;
    check_time_zone(&input.time_zone)?;
    let tax_id = check_tax_id(&input.tax_id)?;
    if !(1..=12).contains(&input.fiscal_year_start_month) {
        return Err(CoreError::Invalid(
            "fiscal year starts in month 1 to 12".into(),
        ));
    }
    conn.execute(
        "INSERT INTO node (parent_id, kind, name, time_zone, created_at_ns, updated_at_ns)
         VALUES (?1, 'legal_entity', ?2, ?3, ?4, ?4)",
        (root, &name, &input.time_zone, ctx.now_ns as i64),
    )?;
    let id = conn.last_insert_rowid();
    conn.execute("UPDATE node SET legal_entity_id = ?1 WHERE id = ?1", [id])?;
    conn.execute(
        "INSERT INTO legal_entity (node_id, entity_type, tax_id, fiscal_year_start_month, basis)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        (
            id,
            input.entity_type.key(),
            tax_id.as_deref(),
            input.fiscal_year_start_month,
            input.basis.key(),
        ),
    )?;
    crate::ledger::seed_chart(conn, ctx, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.create_legal_entity")
            .node(id)
            .record(&format!("node:{id}"))
            .after(format!("{name}|{:?}", input.entity_type).as_bytes()),
    )?;
    Ok(id)
}

#[derive(Clone, Debug)]
pub struct UnitInput {
    pub legal_entity_id: i64,
    pub kind: NodeKind,
    pub name: String,
    pub time_zone: String,
    pub address: Option<String>,
}

/// Adds a financial unit (holding office, head office or location) to a legal entity.
pub fn create_unit(conn: &Connection, ctx: &Ctx, input: &UnitInput) -> CoreResult<i64> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, input.legal_entity_id)?;
    if !input.kind.is_unit() {
        return Err(CoreError::Invalid(
            "only offices and locations are units".into(),
        ));
    }
    let entity = get(conn, input.legal_entity_id)?;
    let Some(detail) = entity.entity.as_ref() else {
        return Err(CoreError::Invalid(
            "units belong to a company or holding".into(),
        ));
    };
    if entity.archived {
        return Err(CoreError::Invalid("that company is archived".into()));
    }
    if input.kind == NodeKind::HoldingOffice && detail.entity_type != EntityType::Holding {
        return Err(CoreError::Invalid(
            "a holding office belongs to a holding company".into(),
        ));
    }
    let name = check_name(&input.name)?;
    check_time_zone(&input.time_zone)?;
    let address = check_address(&input.address)?;
    conn.execute(
        "INSERT INTO node (parent_id, kind, name, legal_entity_id, time_zone, address, created_at_ns, updated_at_ns)
         VALUES (?1, ?2, ?3, ?1, ?4, ?5, ?6, ?6)",
        (
            input.legal_entity_id,
            input.kind.key(),
            &name,
            &input.time_zone,
            address.as_deref(),
            ctx.now_ns as i64,
        ),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.create_unit")
            .node(id)
            .record(&format!("node:{id}"))
            .after(format!("{name}|{}", input.kind.key()).as_bytes()),
    )?;
    Ok(id)
}

/// Fields that can change on a node; `None` keeps the current value.
#[derive(Clone, Debug, Default)]
pub struct NodeUpdate {
    pub name: Option<String>,
    pub time_zone: Option<String>,
    pub tax_id: Option<String>,
    pub fiscal_year_start_month: Option<u8>,
    pub basis: Option<Basis>,
    /// `Some("")` clears the address.
    pub address: Option<String>,
}

/// Changes a node's settings. Fiscal year and basis changes become owner-only once
/// the entity has a closed period (decision 0002 #2); periods arrive with #95.
pub fn update_node(conn: &Connection, ctx: &Ctx, id: i64, u: &NodeUpdate) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, id)?;
    let before = get(conn, id)?;
    if let Some(name) = &u.name {
        let name = check_name(name)?;
        conn.execute("UPDATE node SET name = ?2 WHERE id = ?1", (id, name))?;
    }
    if let Some(tz) = &u.time_zone {
        check_time_zone(tz)?;
        conn.execute("UPDATE node SET time_zone = ?2 WHERE id = ?1", (id, tz))?;
    }
    if u.address.is_some() {
        if !before.kind.is_unit() {
            return Err(CoreError::Invalid(
                "only offices and locations have an address".into(),
            ));
        }
        let a = check_address(&u.address)?;
        conn.execute("UPDATE node SET address = ?2 WHERE id = ?1", (id, a))?;
    }
    let entity_change =
        u.tax_id.is_some() || u.fiscal_year_start_month.is_some() || u.basis.is_some();
    if entity_change {
        if before.entity.is_none() {
            return Err(CoreError::Invalid(
                "only companies have tax and fiscal settings".into(),
            ));
        }
        if u.tax_id.is_some() {
            let t = check_tax_id(&u.tax_id)?;
            conn.execute(
                "UPDATE legal_entity SET tax_id = ?2 WHERE node_id = ?1",
                (id, t),
            )?;
        }
        if let Some(m) = u.fiscal_year_start_month {
            if !(1..=12).contains(&m) {
                return Err(CoreError::Invalid(
                    "fiscal year starts in month 1 to 12".into(),
                ));
            }
            conn.execute(
                "UPDATE legal_entity SET fiscal_year_start_month = ?2 WHERE node_id = ?1",
                (id, m),
            )?;
        }
        if let Some(b) = u.basis {
            conn.execute(
                "UPDATE legal_entity SET basis = ?2 WHERE node_id = ?1",
                (id, b.key()),
            )?;
        }
    }
    conn.execute(
        "UPDATE node SET updated_at_ns = ?2 WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    let after = get(conn, id)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.update_node")
            .node(id)
            .record(&format!("node:{id}"))
            .before(format!("{before:?}").as_bytes())
            .after(format!("{after:?}").as_bytes()),
    )?;
    Ok(())
}

/// Archives (`archived = true`) or restores a node. The organization itself
/// cannot be archived; archiving keeps every record and its history.
pub fn set_archived(conn: &Connection, ctx: &Ctx, id: i64, archived: bool) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::ORG_MANAGE, id)?;
    let n = get(conn, id)?;
    if n.kind == NodeKind::Organization {
        return Err(CoreError::Invalid(
            "the organization cannot be archived".into(),
        ));
    }
    if n.kind.is_group() {
        return Err(CoreError::Invalid(
            "a region or district isn't archived; empty it and remove it".into(),
        ));
    }
    if !archived {
        if let Some(parent) = n.parent_id {
            if get(conn, parent)?.archived {
                return Err(CoreError::Invalid("restore the company first".into()));
            }
        }
    }
    if n.archived == archived {
        return Ok(());
    }
    let status = if archived { "archived" } else { "active" };
    conn.execute(
        "UPDATE node SET status = ?2, updated_at_ns = ?3 WHERE id = ?1",
        (id, status, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if archived {
            "org.archive"
        } else {
            "org.restore"
        })
        .node(id)
        .record(&format!("node:{id}")),
    )?;
    Ok(())
}

pub(crate) fn get(conn: &Connection, id: i64) -> CoreResult<Node> {
    conn.query_row(
        "SELECT n.id, n.parent_id, n.kind, n.name, n.legal_entity_id, n.time_zone, n.status,
                e.entity_type, e.tax_id, e.currency, e.fiscal_year_start_month, e.basis,
                n.address
         FROM node n LEFT JOIN legal_entity e ON e.node_id = n.id
         WHERE n.id = ?1",
        [id],
        row_to_node,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound(format!("node {id}")))
}

fn row_to_node(r: &rusqlite::Row<'_>) -> rusqlite::Result<Node> {
    let kind: String = r.get(2)?;
    let status: String = r.get(6)?;
    let entity_type: Option<String> = r.get(7)?;
    let entity = match entity_type.as_deref().and_then(EntityType::from_key) {
        Some(entity_type) => Some(EntityDetail {
            entity_type,
            tax_id: r.get(8)?,
            currency: r.get(9)?,
            fiscal_year_start_month: r.get(10)?,
            basis: Basis::from_key(&r.get::<_, String>(11)?).unwrap_or(Basis::Accrual),
        }),
        None => None,
    };
    Ok(Node {
        id: r.get(0)?,
        parent_id: r.get(1)?,
        kind: NodeKind::from_key(&kind).unwrap_or(NodeKind::Location),
        name: r.get(3)?,
        legal_entity_id: r.get(4)?,
        time_zone: r.get(5)?,
        archived: status == "archived",
        entity,
        address: r.get(12)?,
    })
}

/// Nodes the caller can see (`org.read`), with tax ids only for those allowed to
/// see them. Ordered parents before children.
pub fn list_nodes(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Node>> {
    let mut stmt = conn.prepare_cached(
        "SELECT n.id, n.parent_id, n.kind, n.name, n.legal_entity_id, n.time_zone, n.status,
                e.entity_type, e.tax_id, e.currency, e.fiscal_year_start_month, e.basis,
                n.address
         FROM node n LEFT JOIN legal_entity e ON e.node_id = n.id
         ORDER BY n.id",
    )?;
    let all = stmt
        .query_map([], row_to_node)?
        .collect::<Result<Vec<_>, _>>()?;
    // The caller's grants and the tree, loaded once (not per node).
    let grants = if ctx.actor == access::ANONYMOUS || ctx.actor == crate::audit::SYSTEM_ACTOR {
        Vec::new()
    } else {
        access::active_grants(conn, &ctx.actor, ctx.now_ns)?
    };
    let parent: std::collections::HashMap<i64, Option<i64>> =
        all.iter().map(|n| (n.id, n.parent_id)).collect();
    // Region or district of each grouped location (#315), as access::ancestors.
    let member: std::collections::HashMap<i64, i64> = conn
        .prepare_cached("SELECT unit_id, group_id FROM group_member")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let ancestors_of = |id: i64| {
        let mut anc = vec![id];
        let mut at = id;
        while let Some(Some(p)) = parent.get(&at) {
            if anc.contains(p) {
                break; // never happens: the schema keeps a tree
            }
            anc.push(*p);
            at = *p;
        }
        let mut g = member.get(&id).copied();
        while let Some(at) = g {
            if anc.contains(&at) {
                break;
            }
            anc.push(at);
            g = parent.get(&at).copied().flatten();
        }
        anc
    };
    let mut out = Vec::new();
    for mut n in all.iter().cloned() {
        let anc = ancestors_of(n.id);
        if !access::grants_allow(&grants, cap::ORG_READ, &anc) {
            continue;
        }
        if !access::grants_allow(&grants, cap::ORG_TAX_ID_READ, &anc) {
            if let Some(e) = n.entity.as_mut() {
                e.tax_id = None;
            }
        }
        out.push(n);
    }
    if out.is_empty() && grants.is_empty() {
        return Err(CoreError::Denied("org.read needs a grant".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    fn loc(entity: i64, name: &str) -> UnitInput {
        UnitInput {
            legal_entity_id: entity,
            kind: NodeKind::Location,
            name: name.into(),
            time_zone: "America/New_York".into(),
            address: None,
        }
    }

    #[test]
    fn every_location_belongs_to_one_legal_entity() {
        let s = sample();
        let nodes = list_nodes(&s.conn, &ctx(OWNER)).unwrap();
        for n in nodes.iter().filter(|n| n.kind.is_unit()) {
            let le = n.legal_entity_id.expect("unit has a legal entity");
            assert_eq!(n.parent_id, Some(le));
            assert!(nodes
                .iter()
                .any(|e| e.id == le && e.kind == NodeKind::LegalEntity));
        }
        let l1 = nodes.iter().find(|n| n.id == s.location_1).unwrap();
        assert_eq!(l1.legal_entity_id, Some(s.company_a));
    }

    #[test]
    fn staff_and_managers_cannot_add_companies_or_locations() {
        let s = sample();
        for who in [STAFF, MANAGER, ACCOUNTANT, CONTROLLER, CPA, STRANGER] {
            assert!(
                matches!(
                    create_unit(&s.conn, &ctx(who), &loc(s.company_a, "X")),
                    Err(CoreError::Denied(_))
                ),
                "{who}"
            );
        }
        assert!(create_unit(&s.conn, &ctx(ADMIN), &loc(s.company_a, "Location 4")).is_ok());
    }

    #[test]
    fn archive_and_restore_keep_history() {
        let s = sample();
        let a = ctx(ADMIN);
        let before = audit::count(&s.conn).unwrap();
        set_archived(&s.conn, &a, s.location_2, true).unwrap();
        let n = list_nodes(&s.conn, &ctx(OWNER)).unwrap();
        assert!(n.iter().find(|x| x.id == s.location_2).unwrap().archived);
        set_archived(&s.conn, &a, s.location_2, false).unwrap();
        let n = list_nodes(&s.conn, &ctx(OWNER)).unwrap();
        assert!(!n.iter().find(|x| x.id == s.location_2).unwrap().archived);
        assert_eq!(audit::count(&s.conn).unwrap(), before + 2);
        assert!(set_archived(&s.conn, &ctx(OWNER), s.root, true).is_err());
    }

    #[test]
    fn archived_places_take_no_new_units_or_grants() {
        let s = sample();
        set_archived(&s.conn, &ctx(ADMIN), s.company_b, true).unwrap();
        assert!(matches!(
            create_unit(&s.conn, &ctx(ADMIN), &loc(s.company_b, "Y")),
            Err(CoreError::Invalid(_))
        ));
        // A location can't come back while its company is archived.
        set_archived(&s.conn, &ctx(ADMIN), s.location_3, true).unwrap();
        assert!(set_archived(&s.conn, &ctx(ADMIN), s.location_3, false).is_err());
    }

    #[test]
    fn tax_ids_are_shown_only_to_owner_admin_accountant_and_cpa() {
        let s = sample();
        let tax = |who: &str| {
            list_nodes(&s.conn, &ctx(who))
                .unwrap()
                .into_iter()
                .find(|n| n.id == s.company_a)
                .and_then(|n| n.entity)
                .and_then(|e| e.tax_id)
        };
        for who in [OWNER, ADMIN, ACCOUNTANT, CPA] {
            assert_eq!(tax(who).as_deref(), Some("12-3456789"), "{who}");
        }
        for who in [CONTROLLER, HR] {
            assert_eq!(tax(who), None, "{who}");
        }
    }

    #[test]
    fn people_see_only_their_places() {
        let s = sample();
        let ids = |who: &str| -> Vec<i64> {
            list_nodes(&s.conn, &ctx(who))
                .unwrap()
                .into_iter()
                .map(|n| n.id)
                .collect()
        };
        assert_eq!(ids(STAFF), vec![s.location_1]);
        assert_eq!(ids(MANAGER), vec![s.location_1]);
        let c = ids(CONTROLLER);
        assert!(
            c.contains(&s.company_a) && c.contains(&s.location_2) && c.contains(&s.head_office_a)
        );
        assert!(!c.contains(&s.location_3) && !c.contains(&s.root));
        assert!(matches!(
            list_nodes(&s.conn, &ctx(STRANGER)),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn inputs_are_checked() {
        let s = sample();
        let a = ctx(ADMIN);
        let mut bad = loc(s.company_a, "Z");
        bad.time_zone = "Mars/Olympus".into();
        assert!(matches!(
            create_unit(&s.conn, &a, &bad),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            create_unit(&s.conn, &a, &loc(s.company_a, "   ")),
            Err(CoreError::Invalid(_))
        ));
        let mut office = loc(s.company_a, "Holding office");
        office.kind = NodeKind::HoldingOffice;
        assert!(matches!(
            create_unit(&s.conn, &a, &office),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            create_unit(&s.conn, &a, &loc(s.location_1, "Nested")),
            Err(CoreError::Invalid(_))
        ));
        let u = NodeUpdate {
            fiscal_year_start_month: Some(13),
            ..Default::default()
        };
        assert!(matches!(
            update_node(&s.conn, &a, s.company_a, &u),
            Err(CoreError::Invalid(_))
        ));
        let u = NodeUpdate {
            tax_id: Some("not a tax id".into()),
            ..Default::default()
        };
        assert!(matches!(
            update_node(&s.conn, &a, s.company_a, &u),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn locations_keep_a_typed_address() {
        let s = sample();
        let a = ctx(ADMIN);
        let mut input = loc(s.company_a, "Downtown");
        input.address = Some("  12 Pike St, Seattle, WA 98101 ".into());
        let id = create_unit(&s.conn, &a, &input).unwrap();
        assert_eq!(
            get(&s.conn, id).unwrap().address.as_deref(),
            Some("12 Pike St, Seattle, WA 98101")
        );
        let clear = NodeUpdate {
            address: Some(String::new()),
            ..Default::default()
        };
        update_node(&s.conn, &a, id, &clear).unwrap();
        assert_eq!(get(&s.conn, id).unwrap().address, None);
        let on_company = NodeUpdate {
            address: Some("1 Main St".into()),
            ..Default::default()
        };
        assert!(matches!(
            update_node(&s.conn, &a, s.company_a, &on_company),
            Err(CoreError::Invalid(_))
        ));
        input.address = Some("x".repeat(MAX_ADDRESS_LEN + 1));
        assert!(matches!(
            create_unit(&s.conn, &a, &input),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn updates_are_audited_with_digests() {
        let s = sample();
        let u = NodeUpdate {
            name: Some("Location One".into()),
            ..Default::default()
        };
        update_node(&s.conn, &ctx(ADMIN), s.location_1, &u).unwrap();
        let (b, a): (Vec<u8>, Vec<u8>) = s
            .conn
            .query_row(
                "SELECT before_digest, after_digest FROM audit_event
                 WHERE action = 'org.update_node' ORDER BY id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(b.len(), 32);
        assert_ne!(a, b);
    }
}
