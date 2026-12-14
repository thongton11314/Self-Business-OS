//! Regions and districts (#315): grouping nodes for oversight and reports.
//!
//! A region sits under the organization; a district sits under a region or the
//! organization. They hold no money and belong to no company. A location joins
//! at most one group (its nearest) through `group_member`, and
//! `access::ancestors` then lists that group and the groups above it, so an
//! oversee grant on Region North reads and reviews its locations. Groups only
//! take oversee grants, so nothing is posted, paid or approved through one.
//! Groupings are current-only: moving a location moves its past figures too.

use crate::access::{self, cap};
use crate::home::{self, Health};
use crate::org::NodeKind;
use crate::{audit, localtime, CoreError, CoreResult, Ctx};
use rusqlite::{params, Connection, OptionalExtension};

/// Most groups an organization keeps.
pub const MAX_GROUPS: i64 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: i64,
    pub kind: NodeKind,
    pub name: String,
    /// The region a district sits under; None under the organization.
    pub parent_group_id: Option<i64>,
    /// Locations placed directly in this group.
    pub unit_ids: Vec<i64>,
    /// The caller may open Compare for it.
    pub can_compare: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overseer {
    pub principal: String,
    pub name: Option<String>,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub unit_id: i64,
    pub name: String,
    pub company_id: i64,
    pub company_name: String,
    pub sales_cents: i64,
    /// Approved budget's sales for the month; None without one.
    pub budget_sales_cents: Option<i64>,
    pub expense_cents: i64,
    pub labor_cents: i64,
    /// Cash in this location's cash accounts.
    pub cash_cents: i64,
    pub health: Health,
    pub reason: Option<String>,
    /// Open tasks at this location.
    pub open_items: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    /// None: every location the caller reads.
    pub group_id: Option<i64>,
    pub name: String,
    /// YYYYMM, in the organization's time zone.
    pub period: u32,
    pub rows: Vec<Row>,
    pub companies: u32,
    pub overseers: Vec<Overseer>,
    /// A sentence on the location that most needs a look, if any.
    pub needs_look: Option<String>,
}

fn root(conn: &Connection) -> CoreResult<i64> {
    crate::org::root(conn)?.ok_or_else(|| CoreError::NotFound("no organization yet".into()))
}

fn group_row(conn: &Connection, id: i64) -> CoreResult<(NodeKind, String, i64, bool)> {
    let (kind, name, parent, status): (String, String, Option<i64>, String) = conn
        .query_row(
            "SELECT kind, name, parent_id, status FROM node WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("group {id}")))?;
    let kind = NodeKind::from_key(&kind).filter(|k| k.is_group());
    let Some(kind) = kind else {
        return Err(CoreError::Invalid("that isn't a region or district".into()));
    };
    Ok((kind, name, parent.unwrap_or_default(), status == "active"))
}

fn check_name(name: &str) -> CoreResult<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 80 {
        return Err(CoreError::Invalid("a name of 1 to 80 characters".into()));
    }
    Ok(n.to_string())
}

/// Adds a region or district. `parent` is a region for a district, or None for
/// the organization. Owner and admins (`org.manage` at the organization).
pub fn create(
    conn: &Connection,
    ctx: &Ctx,
    kind: NodeKind,
    name: &str,
    parent: Option<i64>,
) -> CoreResult<i64> {
    let top = root(conn)?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, top)?;
    if !kind.is_group() {
        return Err(CoreError::Invalid(
            "a group is a region or a district".into(),
        ));
    }
    let name = check_name(name)?;
    let parent_id = match parent {
        None => top,
        Some(p) => {
            let (pk, _, _, active) = group_row(conn, p)?;
            if kind != NodeKind::District || pk != NodeKind::Region || !active {
                return Err(CoreError::Invalid(
                    "a district sits under an active region; a region under the organization"
                        .into(),
                ));
            }
            p
        }
    };
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM node WHERE kind IN ('region', 'district') AND status = 'active'",
        [],
        |r| r.get(0),
    )?;
    if count >= MAX_GROUPS {
        return Err(CoreError::Invalid(format!(
            "at most {MAX_GROUPS} regions and districts"
        )));
    }
    let dup: bool = conn.query_row(
        "SELECT count(*) > 0 FROM node WHERE kind IN ('region', 'district')
           AND status = 'active' AND lower(name) = lower(?1)",
        [&name],
        |r| r.get(0),
    )?;
    if dup {
        return Err(CoreError::Invalid(format!("{name} already exists")));
    }
    let tz = home::org_time_zone(conn)?;
    conn.execute(
        "INSERT INTO node (parent_id, kind, name, time_zone, created_at_ns, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![parent_id, kind.key(), name, tz, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.group.create")
            .node(id)
            .record(&format!("node:{id}"))
            .after(format!("{}|{name}|{parent_id}", kind.key()).as_bytes()),
    )?;
    Ok(id)
}

/// Puts a location in a group, or takes it out (`group` None). It changes who
/// oversees the location, so it needs `org.manage` and `access.grant` at the
/// organization, and the owner hears about it when someone else does it.
pub fn set_member(conn: &Connection, ctx: &Ctx, unit: i64, group: Option<i64>) -> CoreResult<()> {
    let top = root(conn)?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, top)?;
    access::authorize(conn, ctx, cap::ACCESS_GRANT, top)?;
    let (kind, unit_name): (String, String) = conn
        .query_row(
            "SELECT kind, name FROM node WHERE id = ?1 AND status = 'active'",
            [unit],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("place {unit}")))?;
    if kind != "location" {
        return Err(CoreError::Invalid(
            "only locations go in a region or district".into(),
        ));
    }
    let before: Option<i64> = conn
        .query_row(
            "SELECT group_id FROM group_member WHERE unit_id = ?1",
            [unit],
            |r| r.get(0),
        )
        .optional()?;
    if before == group {
        return Ok(());
    }
    let mut group_name = None;
    match group {
        Some(g) => {
            let (_, name, _, active) = group_row(conn, g)?;
            if !active {
                return Err(CoreError::Invalid("that group was removed".into()));
            }
            group_name = Some(name);
            conn.execute(
                "INSERT INTO group_member (unit_id, group_id, added_by, added_at_ns)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (unit_id) DO UPDATE SET group_id = ?2, added_by = ?3, added_at_ns = ?4",
                params![unit, g, ctx.actor, ctx.now_ns as i64],
            )?;
        }
        None => {
            conn.execute("DELETE FROM group_member WHERE unit_id = ?1", [unit])?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.group.member")
            .node(unit)
            .record(&format!("node:{unit}"))
            .before(format!("{before:?}").as_bytes())
            .after(format!("{group:?}").as_bytes()),
    )?;
    if !crate::ops::is_owner(conn, ctx).unwrap_or(false) {
        let text = match &group_name {
            Some(g) => format!(
                "{} put {unit_name} in {g}. Whoever oversees {g} can now read and review it. \
                 If you didn't expect this, move it back in Admin.",
                ctx.actor
            ),
            None => format!(
                "{} took {unit_name} out of its region or district. If you didn't expect \
                 this, put it back in Admin.",
                ctx.actor
            ),
        };
        crate::email::notify_owner(conn, ctx, "A location changed groups", &text)?;
    }
    Ok(())
}

/// Removes an empty group: no locations, no districts and no access under it.
/// It stays in the history as removed (archived).
pub fn remove(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let top = root(conn)?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, top)?;
    let (_, _, _, active) = group_row(conn, id)?;
    if !active {
        return Ok(());
    }
    let busy: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM group_member WHERE group_id = ?1)
             OR EXISTS (SELECT 1 FROM node WHERE parent_id = ?1 AND status = 'active')
             OR EXISTS (SELECT 1 FROM access_grant WHERE node_id = ?1 AND revoked_at_ns IS NULL
                          AND (valid_to_ns IS NULL OR valid_to_ns > ?2))",
        params![id, ctx.now_ns as i64],
        |r| r.get(0),
    )?;
    if busy {
        return Err(CoreError::Invalid(
            "move its locations and districts out and end its access first".into(),
        ));
    }
    conn.execute(
        "UPDATE node SET status = 'archived', updated_at_ns = ?2 WHERE id = ?1",
        params![id, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("org.group.remove")
            .node(id)
            .record(&format!("node:{id}")),
    )?;
    Ok(())
}

/// Active groups the caller can see (`org.read` there), each with its
/// locations, in tree order: regions by name, each followed by its districts.
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Group>> {
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let rows: Vec<(i64, String, String, Option<i64>)> = conn
        .prepare_cached(
            "SELECT n.id, n.kind, n.name, CASE WHEN p.kind = 'region' THEN p.id END
             FROM node n JOIN node p ON p.id = n.parent_id
             WHERE n.kind IN ('region', 'district') AND n.status = 'active'
             ORDER BY coalesce(CASE WHEN p.kind = 'region' THEN p.name END, n.name),
                      CASE WHEN p.kind = 'region' THEN 1 ELSE 0 END, n.name",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (id, kind, name, parent) in rows {
        let anc = access::ancestors(conn, id)?;
        if !access::grants_allow(&grants, cap::ORG_READ, &anc) {
            continue;
        }
        let unit_ids = conn
            .prepare_cached(
                "SELECT m.unit_id FROM group_member m JOIN node n ON n.id = m.unit_id
                 WHERE m.group_id = ?1 AND n.status = 'active' ORDER BY n.name",
            )?
            .query_map([id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        out.push(Group {
            id,
            kind: NodeKind::from_key(&kind).unwrap_or(NodeKind::Region),
            name,
            parent_group_id: parent,
            unit_ids,
            can_compare: access::grants_allow(&grants, cap::LEDGER_READ, &anc),
        });
    }
    Ok(out)
}

/// Locations in a group and the districts under it.
fn members(conn: &Connection, group: i64) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT m.unit_id FROM group_member m JOIN node g ON g.id = m.group_id
             WHERE g.status = 'active' AND (g.id = ?1 OR g.parent_id = ?1)",
        )?
        .query_map([group], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

fn overseers(conn: &Connection, node: i64, now_ns: u64) -> CoreResult<Vec<Overseer>> {
    let rows: Vec<(String, String, Option<i64>)> = conn
        .prepare_cached(
            "SELECT principal, role, custom_role_id FROM access_grant
             WHERE node_id = ?1 AND mode = 'oversee' AND revoked_at_ns IS NULL
               AND valid_from_ns <= ?2 AND (valid_to_ns IS NULL OR valid_to_ns > ?2)
             ORDER BY id",
        )?
        .query_map(params![node, now_ns as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (principal, role, custom) in rows {
        let role = match custom {
            Some(id) => crate::roles::custom_name(conn, id)?,
            None => access::Role::from_key(&role)
                .map(crate::invitations::role_label)
                .unwrap_or("")
                .to_string(),
        };
        let name = conn
            .query_row(
                "SELECT display_name FROM person WHERE principal = ?1 LIMIT 1",
                [&principal],
                |r| r.get(0),
            )
            .optional()?;
        out.push(Overseer {
            principal,
            name,
            role,
        });
    }
    Ok(out)
}

/// One location's month for Compare.
fn row(conn: &Connection, ctx: &Ctx, unit: i64) -> CoreResult<Row> {
    let (name, company, company_name, ctz): (String, i64, String, String) = conn.query_row(
        "SELECT n.name, c.id, c.name, c.time_zone FROM node n JOIN node c ON c.id = n.legal_entity_id
         WHERE n.id = ?1",
        [unit],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let local = localtime::local_date(ctx.now_ns, &ctz);
    let local_n = localtime::day_number(&local).unwrap_or(0);
    let period = home::period_of(&local);
    let (sales, expense, labor) = home::month_of(conn, company, Some(unit), period)?;
    let margin = (sales > 0).then(|| (sales - expense) * 10_000 / sales);
    let target: Option<i64> = conn
        .query_row(
            "SELECT target_margin_bp FROM home_target WHERE node_id IN (?1, ?2)
               AND target_margin_bp IS NOT NULL
             ORDER BY node_id = ?1 DESC LIMIT 1",
            params![unit, company],
            |r| r.get(0),
        )
        .optional()?;
    let oldest: Option<String> = conn.query_row(
        "SELECT min(due_date) FROM invoice WHERE unit_id = ?1 AND status = 'sent'
           AND due_date < ?2 AND total_cents - paid_cents - credited_cents > 0",
        params![unit, local],
        |r| r.get(0),
    )?;
    let overdue = oldest
        .and_then(|d| localtime::day_number(&d))
        .map(|d| local_n - d);
    let (mut health, mut reason) = home::health(margin, target, overdue);
    let plan = crate::budget_actual::unit_plan(conn, company, unit, period)?;
    if let Some((_, Some(h))) = plan {
        if h > health {
            health = h;
            let why = "Margin is under its budget".to_string();
            reason = Some(match reason {
                Some(r) => format!("{why}; {r}"),
                None => why,
            });
        }
    }
    let cash: i64 = conn.query_row(
        "SELECT coalesce(sum(b.debit_cents - b.credit_cents), 0) FROM balance b
         JOIN account a ON a.id = b.account_id
         WHERE b.legal_entity_id = ?1 AND b.unit_id = ?2 AND a.code >= '1000' AND a.code < '1100'",
        params![company, unit],
        |r| r.get(0),
    )?;
    let open: i64 = conn.query_row(
        "SELECT count(DISTINCT coalesce(record, 'task:' || id)) FROM task
         WHERE node_id = ?1 AND done_at_ns IS NULL",
        [unit],
        |r| r.get(0),
    )?;
    Ok(Row {
        unit_id: unit,
        name,
        company_id: company,
        company_name,
        sales_cents: sales,
        budget_sales_cents: plan.map(|p| p.0),
        expense_cents: expense,
        labor_cents: labor,
        cash_cents: cash,
        health,
        reason,
        open_items: open,
    })
}

/// Compare: this month's figures for each location in a group (or, with None,
/// every location the caller reads), side by side. Readers need `ledger.read`
/// at the group, which oversee there gives.
pub fn compare(conn: &Connection, ctx: &Ctx, group: Option<i64>) -> CoreResult<Comparison> {
    let tz = home::org_time_zone(conn)?;
    let period = home::period_of(&localtime::local_date(ctx.now_ns, &tz));
    let (name, units, overseers) = match group {
        Some(g) => {
            access::authorize(conn, ctx, cap::LEDGER_READ, g)?;
            let (_, name, _, _) = group_row(conn, g)?;
            (name, members(conn, g)?, overseers(conn, g, ctx.now_ns)?)
        }
        None => {
            let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
            let all: Vec<i64> = conn
                .prepare_cached(
                    "SELECT n.id FROM node n JOIN node c ON c.id = n.legal_entity_id
                     WHERE n.kind = 'location' AND n.status = 'active' AND c.status = 'active'",
                )?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let mut mine = Vec::new();
            for u in all {
                if access::grants_allow(&grants, cap::LEDGER_READ, &access::ancestors(conn, u)?) {
                    mine.push(u);
                }
            }
            if mine.is_empty() {
                return Err(CoreError::Denied("ledger.read at a location".into()));
            }
            ("All locations".to_string(), mine, Vec::new())
        }
    };
    let mut rows = Vec::new();
    for u in units {
        let active: bool = conn.query_row(
            "SELECT n.status = 'active' AND c.status = 'active' FROM node n
             JOIN node c ON c.id = n.legal_entity_id WHERE n.id = ?1",
            [u],
            |r| r.get(0),
        )?;
        if active {
            rows.push(row(conn, ctx, u)?);
        }
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.unit_id.cmp(&b.unit_id)));
    let companies = rows
        .iter()
        .map(|r| r.company_id)
        .collect::<std::collections::BTreeSet<_>>()
        .len() as u32;
    let needs_look = rows
        .iter()
        .filter(|r| r.health > Health::Green)
        .max_by_key(|r| (r.health, r.open_items))
        .map(|r| match &r.reason {
            Some(why) => format!("{}: {why}.", r.name),
            None => format!("{} needs a look.", r.name),
        });
    Ok(Comparison {
        group_id: group,
        name,
        period,
        rows,
        companies,
        overseers,
        needs_look,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::fixture::*;

    struct Tree {
        north: i64,
        east: i64,
        south: i64,
    }

    fn tree(s: &Sample) -> Tree {
        let o = ctx(OWNER);
        let north = create(&s.conn, &o, NodeKind::Region, "Region North", None).unwrap();
        let east = create(
            &s.conn,
            &o,
            NodeKind::District,
            "District East",
            Some(north),
        )
        .unwrap();
        let south = create(&s.conn, &o, NodeKind::Region, "Region South", None).unwrap();
        set_member(&s.conn, &o, s.location_1, Some(east)).unwrap();
        set_member(&s.conn, &o, s.location_2, Some(north)).unwrap();
        set_member(&s.conn, &o, s.location_3, Some(north)).unwrap();
        Tree { north, east, south }
    }

    #[test]
    fn a_region_lists_its_locations_across_companies_with_a_total() {
        let s = sample();
        let t = tree(&s);
        let c = compare(&s.conn, &ctx(OWNER), Some(t.north)).unwrap();
        let ids: Vec<i64> = c.rows.iter().map(|r| r.unit_id).collect();
        assert_eq!(ids, vec![s.location_1, s.location_2, s.location_3]);
        assert_eq!(c.companies, 2);
        let d = compare(&s.conn, &ctx(OWNER), Some(t.east)).unwrap();
        assert_eq!(d.rows.len(), 1);
        assert!(compare(&s.conn, &ctx(OWNER), Some(t.south))
            .unwrap()
            .rows
            .is_empty());
        let groups = list(&s.conn, &ctx(OWNER)).unwrap();
        let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["Region North", "District East", "Region South"]);
        assert_eq!(groups[1].parent_group_id, Some(t.north));
    }

    #[test]
    fn oversee_on_a_region_reads_and_reviews_but_never_posts() {
        let s = sample();
        let t = tree(&s);
        let lan = "lan-pham";
        give(
            &s.conn,
            OWNER,
            lan,
            Role::FinanceController,
            t.north,
            Mode::Oversee,
        );
        let l = ctx(lan);
        assert!(compare(&s.conn, &l, Some(t.north)).is_ok());
        assert!(compare(&s.conn, &l, Some(t.south)).is_err());
        for loc in [s.location_1, s.location_2, s.location_3] {
            assert!(access::allows(&s.conn, &l, cap::LEDGER_READ, loc));
            assert!(access::allows(&s.conn, &l, cap::LEDGER_APPROVE, loc));
            assert!(!access::allows(&s.conn, &l, cap::LEDGER_POST, loc));
            assert!(!access::allows(&s.conn, &l, cap::BANK_OPERATE, loc));
            assert!(!access::allows(&s.conn, &l, cap::PAYROLL_APPROVE, loc));
        }
        // Not the companies: their books stay with the company's own people.
        assert!(!access::allows(&s.conn, &l, cap::LEDGER_READ, s.company_a));
        // Home shows her region's places.
        let h = crate::home::home(&s.conn, &l).unwrap();
        assert_eq!(h.places.len(), 3);
        // Taking a location out of the region ends her reach there.
        set_member(&s.conn, &ctx(OWNER), s.location_3, None).unwrap();
        assert!(!access::allows(&s.conn, &l, cap::LEDGER_READ, s.location_3));
        let c = compare(&s.conn, &l, Some(t.north)).unwrap();
        assert_eq!(c.overseers.len(), 1);
        assert_eq!(c.rows.len(), 2);
    }

    #[test]
    fn a_region_takes_oversee_grants_only_and_holds_no_money() {
        let s = sample();
        let t = tree(&s);
        let r = access::grant(
            &s.conn,
            &ctx(OWNER),
            &access::GrantInput {
                principal: "x".into(),
                role: Role::Accountant,
                node_id: t.north,
                mode: Mode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
                custom_role_id: None,
            },
        );
        assert!(r.is_err());
        let legal: Option<i64> = s
            .conn
            .query_row(
                "SELECT legal_entity_id FROM node WHERE id = ?1",
                [t.north],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(legal, None);
        // It never appears among a company's units.
        let units: i64 = s
            .conn
            .query_row(
                "SELECT count(*) FROM node WHERE legal_entity_id = ?1 AND kind = 'region'",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(units, 0);
    }

    #[test]
    fn only_owner_and_admin_shape_groups_and_removal_needs_an_empty_group() {
        let s = sample();
        let t = tree(&s);
        assert!(create(&s.conn, &ctx(ACCOUNTANT), NodeKind::Region, "X", None).is_err());
        assert!(set_member(&s.conn, &ctx(MANAGER), s.location_1, None).is_err());
        assert!(create(&s.conn, &ctx(ADMIN), NodeKind::Region, "West", None).is_ok());
        // Districts sit under a region, never under a district.
        assert!(create(&s.conn, &ctx(OWNER), NodeKind::District, "Y", Some(t.east)).is_err());
        assert!(create(&s.conn, &ctx(OWNER), NodeKind::Region, "region north", None).is_err());
        // Only locations join.
        assert!(set_member(&s.conn, &ctx(OWNER), s.head_office_a, Some(t.north)).is_err());
        assert!(remove(&s.conn, &ctx(OWNER), t.north).is_err());
        remove(&s.conn, &ctx(OWNER), t.south).unwrap();
        assert!(list(&s.conn, &ctx(OWNER))
            .unwrap()
            .iter()
            .all(|g| g.id != t.south));
        // An admin's change is emailed to the owner.
        crate::email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        let before: i64 = s
            .conn
            .query_row("SELECT count(*) FROM email_outbox", [], |r| r.get(0))
            .unwrap();
        set_member(&s.conn, &ctx(ADMIN), s.location_2, Some(t.east)).unwrap();
        let after: i64 = s
            .conn
            .query_row("SELECT count(*) FROM email_outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(after, before + 1, "the owner is told");
        assert!(crate::org::set_archived(&s.conn, &ctx(OWNER), t.east, true).is_err());
    }
}
