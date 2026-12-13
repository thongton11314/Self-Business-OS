//! Comments with @mentions on any record (#72; design doc module 14, decision
//! 0002 #16, mockup board 10).
//!
//! Anyone who can read a record can comment on it and read its comments. A
//! record is named like `bill:12`; the canister works out its place and checks
//! the reader's grants, never trusting the screen. Naming people (by their
//! People record) gives each a task in their inbox, if they can read the record
//! too; someone whose access ended is skipped. Comments may hold personal data,
//! so the audit trail notes that a comment was added, never its text.

use crate::access::{self, cap};
use crate::{audit, bills, claims, people, tasks, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

pub const MAX_BODY: usize = 2_000;
const MAX_MENTIONS: usize = 10;
/// Comments returned for one record, newest last.
const MAX_LIST: i64 = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub id: i64,
    pub record: String,
    pub author: String,
    pub author_name: String,
    pub body: String,
    pub at_ns: u64,
    pub mine: bool,
}

fn parse(record: &str) -> CoreResult<(&str, i64)> {
    record
        .split_once(':')
        .and_then(|(k, id)| id.parse::<i64>().ok().filter(|n| *n > 0).map(|n| (k, n)))
        .ok_or_else(|| CoreError::Invalid("a record looks like bill:12".into()))
}

fn entity_of(conn: &Connection, table: &str, id: i64) -> CoreResult<i64> {
    let sql = match table {
        "invoice" => "SELECT unit_id FROM invoice WHERE id = ?1",
        "journal" => "SELECT legal_entity_id FROM journal WHERE id = ?1",
        "vendor" => "SELECT legal_entity_id FROM vendor WHERE id = ?1",
        "client" => "SELECT legal_entity_id FROM client WHERE id = ?1",
        _ => return Err(CoreError::Invalid("unknown record".into())),
    };
    conn.query_row(sql, [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("{table} {id}")))
}

/// The place a record belongs to, if `ctx` may read it; an error otherwise.
pub fn readable(conn: &Connection, ctx: &Ctx, record: &str) -> CoreResult<i64> {
    let (kind, id) = parse(record)?;
    let denied = || CoreError::Denied("you can't see that record".into());
    match kind {
        "bill" => Ok(bills::get(conn, ctx, id)?.unit_id),
        "claim" => Ok(claims::get(conn, ctx, id)?.location_id),
        "invoice" | "journal" | "vendor" | "client" => {
            let node = entity_of(conn, kind, id)?;
            if access::allows(conn, ctx, cap::LEDGER_READ, node)
                || access::allows(conn, ctx, cap::REPORTS_READ, node)
            {
                Ok(node)
            } else {
                Err(denied())
            }
        }
        "node" => {
            let exists: Option<i64> = conn
                .query_row("SELECT id FROM node WHERE id = ?1", [id], |r| r.get(0))
                .optional()?;
            match exists {
                Some(n) if access::allows(conn, ctx, cap::ORG_READ, n) => Ok(n),
                Some(_) => Err(denied()),
                None => Err(CoreError::NotFound(format!("place {id}"))),
            }
        }
        _ => Err(CoreError::Invalid(format!(
            "comments aren't available on {kind} records yet"
        ))),
    }
}

fn name_of(conn: &Connection, principal: &str) -> CoreResult<String> {
    Ok(conn
        .query_row(
            "SELECT display_name FROM person WHERE principal = ?1",
            [principal],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_else(|| "Someone".into()))
}

/// Comments on a record, oldest first.
pub fn list(conn: &Connection, ctx: &Ctx, record: &str) -> CoreResult<Vec<Comment>> {
    readable(conn, ctx, record)?;
    let mut stmt = conn.prepare_cached(
        "SELECT c.id, c.author, coalesce(p.display_name, 'Someone'), c.body, c.created_at_ns FROM comment c
         LEFT JOIN person p ON p.principal = c.author
         WHERE c.record = ?1 ORDER BY c.id LIMIT ?2",
    )?;
    let rows = stmt.query_map(rusqlite::params![record, MAX_LIST], |r| {
        let author: String = r.get(1)?;
        Ok(Comment {
            id: r.get(0)?,
            record: record.to_string(),
            mine: author == ctx.actor,
            author,
            author_name: r.get(2)?,
            body: r.get(3)?,
            at_ns: r.get::<_, i64>(4)? as u64,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Adds a comment, telling each person named in `mentions` (People ids) who can
/// read the record. Returns the comment and how many people were told.
pub fn add(
    conn: &Connection,
    ctx: &Ctx,
    record: &str,
    body: &str,
    mentions: &[i64],
) -> CoreResult<(Comment, u32)> {
    let node = readable(conn, ctx, record)?;
    let body = body.trim();
    if body.is_empty() || body.chars().count() > MAX_BODY {
        return Err(CoreError::Invalid(format!(
            "a comment is 1 to {MAX_BODY} characters"
        )));
    }
    if mentions.len() > MAX_MENTIONS {
        return Err(CoreError::Invalid(format!(
            "name up to {MAX_MENTIONS} people in one comment"
        )));
    }
    conn.execute(
        "INSERT INTO comment (record, node_id, author, body, created_at_ns) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![record, node, &ctx.actor, body, ctx.now_ns as i64],
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("comment.add")
            .node(node)
            .record(&format!("comment:{id}")),
    )?;
    let mut told = 0;
    let mut seen = std::collections::HashSet::new();
    for person in mentions {
        // Each person once, and only people the author sees in the directory
        // (#200), so a mention can't probe who else is in the business.
        if !seen.insert(*person) || people::get_person(conn, ctx, *person).is_err() {
            continue;
        }
        let principal: Option<String> = conn
            .query_row(
                "SELECT principal FROM person WHERE id = ?1",
                [person],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let Some(p) = principal else { continue };
        let them = Ctx {
            actor: p.clone(),
            now_ns: ctx.now_ns,
        };
        // They must be able to read the record; an ended grant fails here too.
        if readable(conn, &them, record).is_err() {
            continue;
        }
        if tasks::mention(conn, ctx, &p, record, Some(node), body)?.is_some() {
            told += 1;
        }
    }
    let c = Comment {
        id,
        record: record.into(),
        author: ctx.actor.clone(),
        author_name: name_of(conn, &ctx.actor)?,
        body: body.into(),
        at_ns: ctx.now_ns,
        mine: true,
    };
    Ok((c, told))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::access::{Mode, Role};
    use crate::fixture::{give, sample, Sample, ADMIN, CPA, OWNER, STAFF};

    /// 2026-12-11.
    const NOW: u64 = 1_797_000_000_000_000_000;
    const MAI: &str = "ccccc-ccccc";
    const LAN: &str = "ddddd-ddddd";

    fn at(who: &str) -> Ctx {
        Ctx {
            actor: who.into(),
            now_ns: NOW,
        }
    }

    fn person(s: &Sample, name: &str, principal: &str) -> i64 {
        s.conn
            .execute(
                "INSERT INTO person (principal, display_name, updated_by, updated_at_ns) VALUES (?1, ?2, 'test', 0)",
                rusqlite::params![principal, name],
            )
            .unwrap();
        let id = s.conn.last_insert_rowid();
        s.conn
            .execute(
                "INSERT INTO job (person_id, company_id, location_id, start_date, pay_type, updated_by, updated_at_ns) VALUES (?1, ?2, ?3, '2026-01-01', 'hourly', 'test', 0)",
                rusqlite::params![id, s.company_a, s.location_1],
            )
            .unwrap();
        id
    }

    fn journal(s: &Sample) -> String {
        format!("node:{}", s.location_1)
    }

    #[test]
    fn a_mention_gives_the_named_person_a_task() {
        let s = sample();
        let mai_grant = give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        let mai = person(&s, "Mai", MAI);
        let lan = person(&s, "Lan", LAN);
        let staff = person(&s, "Sam", STAFF);
        let rec = journal(&s);
        let (c, told) = add(
            &s.conn,
            &at(OWNER),
            &rec,
            "@Mai can you check the rent here?",
            &[mai, lan, staff],
        )
        .unwrap();
        assert_eq!(told, 2, "Mai and staff at the place; Lan has no access");
        assert!(c.mine && c.body.starts_with("@Mai"));
        let inbox = tasks::inbox(&s.conn, &at(MAI)).unwrap();
        let t = inbox
            .iter()
            .find(|t| t.kind == tasks::Kind::Mention)
            .unwrap();
        assert_eq!(t.record.as_deref(), Some(rec.as_str()));
        assert!(t.title.contains("can you check the rent"));
        // An ended grant: the mention is skipped.
        access::revoke(&s.conn, &at(ADMIN), mai_grant).unwrap();
        assert_eq!(
            add(&s.conn, &at(OWNER), &rec, "again", &[mai]).unwrap().1,
            0
        );
        // The same person twice is told once; someone who can't see the
        // directory tells nobody.
        let mai_again = give(
            &s.conn,
            ADMIN,
            MAI,
            Role::LocationManager,
            s.location_1,
            Mode::Operate,
        );
        assert!(mai_again > 0);
        assert_eq!(
            add(&s.conn, &at(OWNER), &rec, "twice", &[mai, mai])
                .unwrap()
                .1,
            1
        );
        assert_eq!(add(&s.conn, &at(STAFF), &rec, "hi", &[mai]).unwrap().1, 0);
        // The audit notes the comment, not its words.
        let n: i64 = s.conn.query_row("SELECT count(*) FROM audit_event WHERE action = 'comment.add' AND after_digest IS NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 4);
    }

    #[test]
    fn only_readers_comment_and_read_comments() {
        let s = sample();
        let rec = format!("node:{}", s.location_2);
        add(&s.conn, &at(OWNER), &rec, "Lease renews in March", &[]).unwrap();
        assert_eq!(list(&s.conn, &at(OWNER), &rec).unwrap().len(), 1);
        assert!(list(&s.conn, &at("eeeee-eeeee"), &rec).is_err());
        assert!(matches!(
            add(&s.conn, &at(OWNER), "rocket:1", "x", &[]),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            add(&s.conn, &at(OWNER), &rec, "  ", &[]),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            add(&s.conn, &at(OWNER), "bill:999", "x", &[]),
            Err(CoreError::NotFound(_))
        ));
        let _ = CPA;
    }
}
