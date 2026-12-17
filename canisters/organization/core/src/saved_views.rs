//! Saved dashboard views and shared links (#327; board 39, decision 0038).
//!
//! A view keeps a dashboard and its filters under a name, never numbers. It is
//! private, or shared with anyone in the organization who has its link. Opening
//! one runs the normal dashboard read with the viewer's own access, so a shared
//! link never shows more than the viewer could see anyway; a filter naming a
//! place the viewer can't read is dropped, and the screen says so. Only the
//! person who saved a view, or the owner, deletes it; old links then say it's
//! gone.

use crate::access::{self, cap};
use crate::dashboards::{self, Filter, Which};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Views one person may keep.
pub const MAX_PER_PERSON: i64 = 50;
const MAX_NAME: usize = 80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedView {
    pub id: i64,
    pub name: String,
    pub which: Which,
    pub filter: Filter,
    pub shared: bool,
    pub owner: String,
    pub owner_name: String,
    pub mine: bool,
    pub created_at_ns: u64,
}

/// A view as opened from its link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub view: SavedView,
    /// A place filter was left out because the viewer can't read that place.
    pub dropped: bool,
}

fn which_of(key: &str) -> CoreResult<Which> {
    if let Some(id) = key.strip_prefix("saved:") {
        return id
            .parse()
            .map(Which::Saved)
            .map_err(|_| CoreError::Db("bad dashboard key".into()));
    }
    key.strip_prefix("template:")
        .map(|t| Which::Template(t.to_string()))
        .ok_or_else(|| CoreError::Db("bad dashboard key".into()))
}

fn name_of(conn: &Connection, principal: &str) -> CoreResult<String> {
    let n: Option<String> = conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [principal],
            |r| r.get(0),
        )
        .optional()?;
    Ok(n.unwrap_or_else(|| "Someone".into()))
}

/// Owner or Global Admin (0086).
fn is_owner(conn: &Connection, ctx: &Ctx) -> CoreResult<bool> {
    Ok(access::active_grants(conn, &ctx.actor, ctx.now_ns)?
        .iter()
        .any(|g| g.role.is_top()))
}

const COLUMNS: &str =
    "id, owner, dashboard, name, period, company_id, location_id, client_id, shared, created_at_ns";

fn row(ctx: &Ctx, r: &rusqlite::Row<'_>) -> rusqlite::Result<(SavedView, String)> {
    let owner: String = r.get(1)?;
    let key: String = r.get(2)?;
    Ok((
        SavedView {
            id: r.get(0)?,
            name: r.get(3)?,
            which: Which::Template(String::new()),
            filter: Filter {
                period: r.get::<_, Option<i64>>(4)?.map(|p| p as u32),
                company_id: r.get(5)?,
                location_id: r.get(6)?,
                client_id: r.get(7)?,
            },
            shared: r.get::<_, i64>(8)? == 1,
            mine: owner == ctx.actor,
            owner,
            owner_name: String::new(),
            created_at_ns: r.get::<_, i64>(9)? as u64,
        },
        key,
    ))
}

fn finish(conn: &Connection, (mut v, key): (SavedView, String)) -> CoreResult<SavedView> {
    v.which = which_of(&key)?;
    v.owner_name = name_of(conn, &v.owner)?;
    Ok(v)
}

fn clean_name(name: &str) -> CoreResult<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(CoreError::Invalid("give the view a name".into()));
    }
    if n.chars().count() > MAX_NAME {
        return Err(CoreError::Invalid(format!(
            "a name has at most {MAX_NAME} characters"
        )));
    }
    Ok(n.to_string())
}

/// Saves the dashboard and filters under a name. The caller must be able to
/// open that dashboard; returns the new view's id.
pub fn save(
    conn: &Connection,
    ctx: &Ctx,
    which: &Which,
    name: &str,
    filter: &Filter,
    shared: bool,
) -> CoreResult<i64> {
    dashboards::open(conn, ctx, which)?;
    let name = clean_name(name)?;
    let count: i64 = conn.query_row(
        "SELECT count(*) FROM saved_view WHERE owner = ?1 AND deleted_at_ns IS NULL",
        [&ctx.actor],
        |r| r.get(0),
    )?;
    if count >= MAX_PER_PERSON {
        return Err(CoreError::Invalid(format!(
            "you can keep at most {MAX_PER_PERSON} views; delete one first"
        )));
    }
    let key = dashboards::key_of(which);
    let clash: i64 = conn.query_row(
        "SELECT count(*) FROM saved_view
         WHERE owner = ?1 AND dashboard = ?2 AND lower(name) = lower(?3) AND deleted_at_ns IS NULL",
        (&ctx.actor, &key, &name),
        |r| r.get(0),
    )?;
    if clash > 0 {
        return Err(CoreError::Invalid(
            "you already have a view with this name here".into(),
        ));
    }
    for node in [filter.company_id, filter.location_id]
        .into_iter()
        .flatten()
    {
        access::authorize(conn, ctx, cap::ORG_READ, node)?;
    }
    conn.execute(
        "INSERT INTO saved_view
             (owner, dashboard, name, period, company_id, location_id, client_id, shared, created_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        rusqlite::params![
            &ctx.actor,
            &key,
            &name,
            filter.period.map(|p| p as i64),
            filter.company_id,
            filter.location_id,
            filter.client_id,
            shared as i64,
            ctx.now_ns as i64
        ],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("dashboard.view.save")
            .record(&format!("saved_view:{id}"))
            .after(format!("{key}|shared:{shared}").as_bytes()),
    )?;
    Ok(id)
}

/// The caller's own views of a dashboard, and views others shared on it.
pub fn list(conn: &Connection, ctx: &Ctx, which: &Which) -> CoreResult<Vec<SavedView>> {
    dashboards::open(conn, ctx, which)?;
    let key = dashboards::key_of(which);
    let mut s = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM saved_view
         WHERE dashboard = ?1 AND deleted_at_ns IS NULL AND (owner = ?2 OR shared = 1)
         ORDER BY owner <> ?2, lower(name)"
    ))?;
    let rows: Vec<_> = s
        .query_map((&key, &ctx.actor), |r| row(ctx, r))?
        .collect::<Result<_, _>>()?;
    rows.into_iter().map(|r| finish(conn, r)).collect()
}

/// Opens a view from its link: the viewer's own, or one shared. A place the
/// viewer can't read is left out of the filter.
pub fn open(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<Opened> {
    let gone = || CoreError::NotFound("this view was deleted or isn't shared with you".into());
    let found = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM saved_view WHERE id = ?1 AND deleted_at_ns IS NULL"),
            [id],
            |r| row(ctx, r),
        )
        .optional()?
        .ok_or_else(gone)?;
    let mut v = finish(conn, found)?;
    if !v.mine && !v.shared {
        return Err(gone());
    }
    dashboards::open(conn, ctx, &v.which).map_err(|_| gone())?;
    let mut dropped = false;
    for slot in [&mut v.filter.company_id, &mut v.filter.location_id] {
        if let Some(node) = *slot {
            if !access::allows(conn, ctx, cap::ORG_READ, node) {
                *slot = None;
                dropped = true;
            }
        }
    }
    Ok(Opened { view: v, dropped })
}

/// Deletes a view: the person who saved it, or the owner.
pub fn delete(conn: &Connection, ctx: &Ctx, id: i64) -> CoreResult<()> {
    let owner: String = conn
        .query_row(
            "SELECT owner FROM saved_view WHERE id = ?1 AND deleted_at_ns IS NULL",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("view {id}")))?;
    if owner != ctx.actor && !is_owner(conn, ctx)? {
        return Err(CoreError::Denied(
            "only the person who saved a view deletes it".into(),
        ));
    }
    conn.execute(
        "UPDATE saved_view SET deleted_at_ns = ?2 WHERE id = ?1",
        (id, ctx.now_ns as i64),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("dashboard.view.delete").record(&format!("saved_view:{id}")),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::Mode;
    use crate::fixture::{ctx, give, sample, MANAGER, OWNER, STAFF, STRANGER};

    fn owner_board() -> Which {
        Which::Template("owner".into())
    }

    #[test]
    fn a_saved_view_keeps_filters_and_opens_again() {
        let s = sample();
        let f = Filter {
            period: Some(202612),
            company_id: Some(s.company_a),
            location_id: Some(s.location_1),
            client_id: None,
        };
        let id = save(
            &s.conn,
            &ctx(OWNER),
            &owner_board(),
            "Region North, this month",
            &f,
            false,
        )
        .unwrap();
        let mine = list(&s.conn, &ctx(OWNER), &owner_board()).unwrap();
        assert_eq!(mine.len(), 1);
        assert!(mine[0].mine && !mine[0].shared);
        let o = open(&s.conn, &ctx(OWNER), id).unwrap();
        assert_eq!(o.view.filter, f);
        assert!(!o.dropped);
        assert!(matches!(
            save(
                &s.conn,
                &ctx(OWNER),
                &owner_board(),
                "region north, THIS month",
                &f,
                true
            ),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            save(&s.conn, &ctx(OWNER), &owner_board(), "  ", &f, true),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn private_views_stay_private_and_shared_ones_respect_access() {
        let s = sample();
        let board = Which::Template("location_manager".into());
        // A second location manager, at Location 2.
        give(
            &s.conn,
            OWNER,
            "manager-2",
            crate::access::Role::LocationManager,
            s.location_2,
            Mode::Operate,
        );
        let here = Filter {
            location_id: Some(s.location_1),
            ..Default::default()
        };
        let private = save(
            &s.conn,
            &ctx(MANAGER),
            &board,
            "Mine",
            &Filter::default(),
            false,
        )
        .unwrap();
        let shared = save(&s.conn, &ctx(MANAGER), &board, "Location 1", &here, true).unwrap();
        let seen: Vec<_> = list(&s.conn, &ctx("manager-2"), &board)
            .unwrap()
            .into_iter()
            .map(|v| (v.id, v.mine, v.owner_name))
            .collect();
        assert_eq!(seen.len(), 1, "only the shared one: {seen:?}");
        assert_eq!(seen[0].0, shared);
        assert!(!seen[0].1);
        let o = open(&s.conn, &ctx("manager-2"), shared).unwrap();
        assert_eq!(
            o.view.filter.location_id, None,
            "a place they can't read is dropped"
        );
        assert!(o.dropped);
        assert!(!open(&s.conn, &ctx(MANAGER), shared).unwrap().dropped);
        assert!(matches!(
            open(&s.conn, &ctx("manager-2"), private),
            Err(CoreError::NotFound(_))
        ));
        assert!(open(&s.conn, &ctx(STRANGER), shared).is_err());
    }

    #[test]
    fn only_the_saver_or_the_owner_deletes_and_old_links_say_gone() {
        let s = sample();
        let id = save(
            &s.conn,
            &ctx(MANAGER),
            &Which::Template("location_manager".into()),
            "Mine",
            &Filter::default(),
            true,
        )
        .unwrap();
        assert!(matches!(
            delete(&s.conn, &ctx(STAFF), id),
            Err(CoreError::Denied(_) | CoreError::NotFound(_))
        ));
        delete(&s.conn, &ctx(OWNER), id).unwrap();
        let e = open(&s.conn, &ctx(MANAGER), id).unwrap_err();
        assert!(matches!(&e, CoreError::NotFound(m) if m.contains("deleted")));
        assert!(delete(&s.conn, &ctx(MANAGER), id).is_err());
    }

    #[test]
    fn a_person_keeps_at_most_50_views() {
        let s = sample();
        for i in 0..MAX_PER_PERSON {
            save(
                &s.conn,
                &ctx(OWNER),
                &owner_board(),
                &format!("View {i}"),
                &Filter::default(),
                false,
            )
            .unwrap();
        }
        assert!(matches!(
            save(
                &s.conn,
                &ctx(OWNER),
                &owner_board(),
                "One more",
                &Filter::default(),
                false
            ),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn a_view_of_a_dashboard_you_cant_open_is_refused() {
        let s = sample();
        assert!(save(
            &s.conn,
            &ctx(STRANGER),
            &owner_board(),
            "x",
            &Filter::default(),
            false
        )
        .is_err());
        assert!(save(
            &s.conn,
            &ctx(MANAGER),
            &owner_board(),
            "x",
            &Filter {
                company_id: Some(s.company_b),
                ..Default::default()
            },
            false
        )
        .is_err());
    }
}
