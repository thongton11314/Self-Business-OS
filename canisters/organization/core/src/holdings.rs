//! Keys, company cards, equipment, cash drawers and uniforms each person holds
//! (#586, decision 0075, board 93).
//!
//! An item belongs to a place. Handing it to someone opens a holding; it
//! closes as Returned, Not returned or Written off. A place's manager, HR or
//! the owner (`people.staffing` at the place) hands items out and closes them;
//! `people.read` at the place lists them; the person sees their own and can
//! say on their phone that they have it.
//!
//! Leaving: when a last day is recorded, each item the person still holds is
//! its own hand-back row on the leaving page, due on the last day and waiting
//! on the manager. The rows follow the offboarding record, so a changed last
//! day moves them. A written-off card or piece of equipment gives the owner a
//! task. Card numbers are never kept beyond the last 4 digits.

use crate::access::{self, cap};
use crate::hiring::{access_principals, owners};
use crate::{audit, localtime, org, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

pub const KINDS: &[&str] = &[
    "key",
    "card",
    "equipment",
    "cash_drawer",
    "uniform",
    "other",
];
const MAX_LABEL: usize = 80;
const MAX_SERIAL: usize = 60;
const MAX_NOTE: usize = 300;
/// Items listed for one place.
const MAX_LIST: i64 = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Returned,
    NotReturned,
    WrittenOff,
}

impl Outcome {
    pub fn key(self) -> &'static str {
        match self {
            Outcome::Returned => "returned",
            Outcome::NotReturned => "not_returned",
            Outcome::WrittenOff => "written_off",
        }
    }
    pub fn from_key(k: &str) -> Option<Outcome> {
        Some(match k {
            "returned" => Outcome::Returned,
            "not_returned" => Outcome::NotReturned,
            "written_off" => Outcome::WrittenOff,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemInput {
    /// None adds a new item.
    pub id: Option<i64>,
    pub place_id: i64,
    pub kind: String,
    pub label: String,
    pub value_cents: Option<i64>,
    pub serial: Option<String>,
    /// Company cards only: the last 4 digits, never more.
    pub card_last4: Option<String>,
}

/// One item at a place, with who holds it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: i64,
    pub place_id: i64,
    pub place: String,
    pub kind: String,
    pub label: String,
    pub value_cents: Option<i64>,
    pub serial: Option<String>,
    pub card_last4: Option<String>,
    pub archived: bool,
    /// The open holding, if anyone has it.
    pub holding: Option<Holding>,
    /// How the last holding closed, when nobody has it now (`not_returned`
    /// says the last holder kept it).
    pub last_outcome: Option<String>,
    pub last_holder: Option<String>,
}

/// One person having one item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holding {
    pub id: i64,
    pub item_id: i64,
    pub kind: String,
    pub label: String,
    pub card_last4: Option<String>,
    pub place_id: i64,
    pub place: String,
    pub person_id: i64,
    pub person: String,
    pub given_by: String,
    pub given_at_ns: u64,
    pub given_on: String,
    pub confirmed_at_ns: Option<u64>,
    /// `held`, `returned`, `not_returned` or `written_off`.
    pub status: String,
    pub closed_by: Option<String>,
    pub closed_at_ns: Option<u64>,
    pub note: Option<String>,
}

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::Invalid(m.into())
}

fn signed_in(ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in first".into()));
    }
    Ok(())
}

fn record_of(id: i64) -> String {
    format!("holding:{id}")
}

fn line(s: &str, max: usize, what: &str) -> CoreResult<String> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > max || s.contains(['\r', '\n']) {
        return Err(invalid(format!(
            "{what}: one line of up to {max} characters"
        )));
    }
    Ok(s.to_string())
}

fn optional_line(s: &Option<String>, max: usize, what: &str) -> CoreResult<Option<String>> {
    match s.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) => line(v, max, what).map(Some),
    }
}

fn company_of(conn: &Connection, place: i64) -> CoreResult<i64> {
    let n = org::get(conn, place)?;
    Ok(n.legal_entity_id.unwrap_or(n.id))
}

fn place_of_item(conn: &Connection, item: i64) -> CoreResult<i64> {
    conn.query_row(
        "SELECT place_id FROM held_item WHERE id = ?1",
        [item],
        |r| r.get(0),
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound("no such item".into()))
}

fn is_me(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<bool> {
    Ok(access_principals(conn, person)?.contains(&ctx.actor))
}

/// The places of every job the person has had.
fn places_of(conn: &Connection, person: i64) -> CoreResult<Vec<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT DISTINCT COALESCE(location_id, company_id) FROM job WHERE person_id = ?1",
        )?
        .query_map([person], |r| r.get(0))?
        .collect::<Result<_, _>>()?)
}

/// Adds or changes an item at a place (people.staffing there).
pub fn save_item(conn: &Connection, ctx: &Ctx, input: &ItemInput) -> CoreResult<i64> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::PEOPLE_STAFFING, input.place_id)?;
    if !KINDS.contains(&input.kind.as_str()) {
        return Err(invalid("unknown kind of item"));
    }
    let label = line(&input.label, MAX_LABEL, "the item's name")?;
    let serial = optional_line(&input.serial, MAX_SERIAL, "the serial number")?;
    let last4 = match input.card_last4.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d)
            if input.kind == "card" && d.len() == 4 && d.bytes().all(|b| b.is_ascii_digit()) =>
        {
            Some(d.to_string())
        }
        Some(_) => {
            return Err(invalid(
                "only a company card keeps its number, and only the last 4 digits",
            ))
        }
    };
    if input.value_cents.is_some_and(|v| v < 0) {
        return Err(invalid("a value can't be negative"));
    }
    let id = match input.id {
        Some(id) => {
            let place = place_of_item(conn, id)?;
            access::authorize(conn, ctx, cap::PEOPLE_STAFFING, place)?;
            conn.execute(
                "UPDATE held_item SET place_id = ?2, kind = ?3, label = ?4, value_cents = ?5,
                     serial = ?6, card_last4 = ?7, updated_by = ?8, updated_at_ns = ?9
                 WHERE id = ?1",
                rusqlite::params![
                    id,
                    input.place_id,
                    input.kind,
                    label,
                    input.value_cents,
                    serial,
                    last4,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO held_item (place_id, kind, label, value_cents, serial, card_last4,
                     updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    input.place_id,
                    input.kind,
                    label,
                    input.value_cents,
                    serial,
                    last4,
                    ctx.actor,
                    ctx.now_ns as i64
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("held_item.save")
            .node(input.place_id)
            .record(&format!("held_item:{id}")),
    )?;
    Ok(id)
}

/// Hands an item to a person with a job in the item's company. Someone who
/// hasn't started yet gets it on their start date.
pub fn give(conn: &Connection, ctx: &Ctx, item: i64, person: i64) -> CoreResult<i64> {
    signed_in(ctx)?;
    let place = place_of_item(conn, item)?;
    access::authorize(conn, ctx, cap::PEOPLE_STAFFING, place)?;
    let archived: bool = conn.query_row(
        "SELECT archived FROM held_item WHERE id = ?1",
        [item],
        |r| r.get(0),
    )?;
    if archived {
        return Err(invalid("this item was written off"));
    }
    let company = company_of(conn, place)?;
    let tz = org::get(conn, place)?.time_zone;
    let today = localtime::local_date(ctx.now_ns, &tz);
    let works_here: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM job WHERE person_id = ?1 AND company_id = ?2
             AND (end_date IS NULL OR end_date >= ?3))",
        rusqlite::params![person, company, today],
        |r| r.get(0),
    )?;
    if !works_here {
        return Err(invalid("they don't work for this company"));
    }
    let held: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM holding WHERE item_id = ?1 AND status = 'held')",
        [item],
        |r| r.get(0),
    )?;
    if held {
        return Err(invalid("someone has this item: mark it returned first"));
    }
    let start: Option<String> = conn
        .query_row(
            "SELECT start_date FROM hire_request WHERE person_id = ?1 AND status = 'approved'
             ORDER BY id DESC LIMIT 1",
            [person],
            |r| r.get(0),
        )
        .optional()?;
    let given_on = match start {
        Some(s) if s > today => s,
        _ => today,
    };
    conn.execute(
        "INSERT INTO holding (item_id, person_id, given_by, given_at_ns, given_on)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![item, person, ctx.actor, ctx.now_ns as i64, given_on],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("holding.give")
            .node(place)
            .record(&record_of(id)),
    )?;
    Ok(id)
}

/// The person says on their phone that they have it.
pub fn confirm(conn: &Connection, ctx: &Ctx, holding: i64) -> CoreResult<()> {
    signed_in(ctx)?;
    let h = load(conn, holding)?;
    if !is_me(conn, ctx, h.person_id)? {
        return Err(CoreError::Denied(
            "only the person holding it confirms".into(),
        ));
    }
    if h.status != "held" {
        return Err(invalid("this item was already handed back"));
    }
    conn.execute(
        "UPDATE holding SET confirmed_at_ns = COALESCE(confirmed_at_ns, ?2) WHERE id = ?1",
        rusqlite::params![holding, ctx.now_ns as i64],
    )?;
    Ok(())
}

/// Closes a holding: Returned, Not returned (they kept it) or Written off (the
/// item is gone for good). A written-off card or piece of equipment gives the
/// owner a task.
pub fn close(
    conn: &Connection,
    ctx: &Ctx,
    holding: i64,
    outcome: Outcome,
    note: Option<&str>,
) -> CoreResult<()> {
    signed_in(ctx)?;
    let h = load(conn, holding)?;
    access::authorize(conn, ctx, cap::PEOPLE_STAFFING, h.place_id)?;
    if h.status != "held" {
        return Err(invalid("this item was already closed"));
    }
    let note = optional_line(&note.map(str::to_string), MAX_NOTE, "the note")?;
    if outcome != Outcome::Returned && note.is_none() {
        return Err(invalid("say what happened, in one line"));
    }
    conn.execute(
        "UPDATE holding SET status = ?2, closed_by = ?3, closed_at_ns = ?4, note = ?5 WHERE id = ?1",
        rusqlite::params![holding, outcome.key(), ctx.actor, ctx.now_ns as i64, note],
    )?;
    if outcome == Outcome::WrittenOff {
        conn.execute(
            "UPDATE held_item SET archived = 1, updated_by = ?2, updated_at_ns = ?3 WHERE id = ?1",
            rusqlite::params![h.item_id, ctx.actor, ctx.now_ns as i64],
        )?;
        if matches!(h.kind.as_str(), "card" | "equipment") {
            let title = format!("Written off: {} ({})", h.label, h.person);
            for who in owners(conn, ctx.now_ns)? {
                if who != ctx.actor {
                    tasks::assign(
                        conn,
                        ctx,
                        &who,
                        &title,
                        &record_of(holding),
                        Some(h.place_id),
                        None,
                    )?;
                }
            }
        }
    }
    let action = if outcome == Outcome::WrittenOff {
        "holding.write_off"
    } else {
        "holding.return"
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(action)
            .node(h.place_id)
            .record(&record_of(holding))
            .after(outcome.key().as_bytes()),
    )?;
    Ok(())
}

const COLUMNS: &str = "h.id, h.item_id, i.kind, i.label, i.card_last4, i.place_id, n.name,
     h.person_id, p.display_name, h.given_by, h.given_at_ns, h.given_on, h.confirmed_at_ns,
     h.status, h.closed_by, h.closed_at_ns, h.note";
const FROM: &str = "FROM holding h JOIN held_item i ON i.id = h.item_id
     JOIN node n ON n.id = i.place_id JOIN person p ON p.id = h.person_id";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Holding> {
    Ok(Holding {
        id: r.get(0)?,
        item_id: r.get(1)?,
        kind: r.get(2)?,
        label: r.get(3)?,
        card_last4: r.get(4)?,
        place_id: r.get(5)?,
        place: r.get(6)?,
        person_id: r.get(7)?,
        person: r.get(8)?,
        given_by: r.get(9)?,
        given_at_ns: r.get::<_, i64>(10)? as u64,
        given_on: r.get(11)?,
        confirmed_at_ns: r.get::<_, Option<i64>>(12)?.map(|v| v as u64),
        status: r.get(13)?,
        closed_by: r.get(14)?,
        closed_at_ns: r.get::<_, Option<i64>>(15)?.map(|v| v as u64),
        note: r.get(16)?,
    })
}

fn load(conn: &Connection, id: i64) -> CoreResult<Holding> {
    conn.query_row(
        &format!("SELECT {COLUMNS} {FROM} WHERE h.id = ?1"),
        [id],
        row,
    )
    .optional()?
    .ok_or_else(|| CoreError::NotFound("no such item".into()))
}

/// Every holding of a person, open ones first (people.read at one of their
/// places, or the person).
pub fn of_person(conn: &Connection, ctx: &Ctx, person: i64) -> CoreResult<Vec<Holding>> {
    signed_in(ctx)?;
    let ok = is_me(conn, ctx, person)?
        || places_of(conn, person)?
            .iter()
            .any(|p| access::authorize(conn, ctx, cap::PEOPLE_READ, *p).is_ok());
    if !ok {
        return Err(CoreError::Denied(
            "you can't see this person's items".into(),
        ));
    }
    list_of(conn, person)
}

pub(crate) fn list_of(conn: &Connection, person: i64) -> CoreResult<Vec<Holding>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {COLUMNS} {FROM} WHERE h.person_id = ?1
             ORDER BY (h.status = 'held') DESC, h.id DESC"
        ))?
        .query_map([person], row)?
        .collect::<Result<_, _>>()?)
}

/// The caller's own items (Me).
pub fn mine(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Holding>> {
    signed_in(ctx)?;
    let person: Option<i64> = conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?;
    match person {
        Some(p) => list_of(conn, p),
        None => Ok(Vec::new()),
    }
}

/// A place's items and who holds each (people.read at the place). Items of
/// places under it are listed too.
pub fn at_place(conn: &Connection, ctx: &Ctx, place: i64, archived: bool) -> CoreResult<Vec<Item>> {
    signed_in(ctx)?;
    access::authorize(conn, ctx, cap::PEOPLE_READ, place)?;
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE under(id) AS (
             SELECT ?1 UNION SELECT n.id FROM node n JOIN under u ON n.parent_id = u.id
         )
         SELECT i.id, i.place_id, n.name, i.kind, i.label, i.value_cents, i.serial, i.card_last4,
                i.archived,
                (SELECT h.id FROM holding h WHERE h.item_id = i.id AND h.status = 'held'),
                (SELECT h.status FROM holding h WHERE h.item_id = i.id ORDER BY h.id DESC LIMIT 1),
                (SELECT p.display_name FROM holding h JOIN person p ON p.id = h.person_id
                  WHERE h.item_id = i.id ORDER BY h.id DESC LIMIT 1)
         FROM held_item i JOIN node n ON n.id = i.place_id
         WHERE i.place_id IN (SELECT id FROM under) AND (i.archived = 0 OR ?2)
         ORDER BY n.name, i.kind, i.label LIMIT ?3",
    )?;
    let rows: Vec<(Item, Option<i64>)> = stmt
        .query_map(rusqlite::params![place, archived, MAX_LIST], |r| {
            let open: Option<i64> = r.get(9)?;
            let (last_outcome, last_holder) = if open.is_none() {
                (r.get(10)?, r.get(11)?)
            } else {
                (None, None)
            };
            Ok((
                Item {
                    id: r.get(0)?,
                    place_id: r.get(1)?,
                    place: r.get(2)?,
                    kind: r.get(3)?,
                    label: r.get(4)?,
                    value_cents: r.get(5)?,
                    serial: r.get(6)?,
                    card_last4: r.get(7)?,
                    archived: r.get(8)?,
                    holding: None,
                    last_outcome,
                    last_holder,
                },
                open,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (mut item, open) in rows {
        if let Some(h) = open {
            item.holding = Some(load(conn, h)?);
        }
        out.push(item);
    }
    Ok(out)
}

/// The hand-back rows for someone leaving: what they still hold, and what was
/// closed since their last day was recorded.
pub(crate) fn hand_back(
    conn: &Connection,
    person: i64,
    recorded_at_ns: u64,
) -> CoreResult<Vec<Holding>> {
    let mut rows: Vec<Holding> = list_of(conn, person)?
        .into_iter()
        .filter(|h| h.status == "held" || h.closed_at_ns.is_some_and(|c| c >= recorded_at_ns))
        .collect();
    // In the order they were handed out.
    rows.sort_by_key(|h| h.id);
    Ok(rows)
}

/// Items the person holds at a place (a move asks about them).
pub(crate) fn held_at(conn: &Connection, person: i64, place: i64) -> CoreResult<Vec<String>> {
    Ok(list_of(conn, person)?
        .into_iter()
        .filter(|h| h.status == "held" && h.place_id == place)
        .map(|h| h.label)
        .collect())
}

#[cfg(test)]
mod tests;
