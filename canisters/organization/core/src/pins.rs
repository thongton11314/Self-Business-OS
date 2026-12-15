//! Pinned screens (#391; decision 0044; mockup board 49). Each person keeps a
//! short list of app addresses, like `/bank?tab=inbox`, with the menu's name
//! for each, shown on Home and first in Search. Only the person reads or
//! changes their own list. A pin holds no business data, and opening one
//! still checks access on that screen; the app hides pins to screens the
//! person can no longer open.

use crate::access;
use crate::{audit, org, CoreError, CoreResult, Ctx};
use rusqlite::Connection;

/// Most pins one person keeps.
pub const MAX_PINS: usize = 12;
pub const MAX_PATH: usize = 300;
pub const MAX_TITLE: usize = 80;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// An address inside the app: starts with `/`.
    pub path: String,
    pub title: String,
}

fn member(conn: &Connection, ctx: &Ctx) -> CoreResult<()> {
    if ctx.actor == access::ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
        return Err(CoreError::Denied(
            "needs access to this organization".into(),
        ));
    }
    Ok(())
}

/// An app address: `/` then letters, digits and `/?&=-_.,%+:`, no `//`.
pub fn check_path(p: &str) -> CoreResult<()> {
    let ok = p.starts_with('/')
        && !p.starts_with("//")
        && p.len() <= MAX_PATH
        && p.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/?&=-_.,%+:".contains(c));
    if ok {
        Ok(())
    } else {
        Err(CoreError::Invalid(
            "a pin is an address inside the app".into(),
        ))
    }
}

/// The caller's pins, in their order.
pub fn my_pins(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<Pin>> {
    member(conn, ctx)?;
    let mut stmt = conn.prepare_cached(
        "SELECT path, title FROM user_pin WHERE principal = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([&ctx.actor], |r| {
        Ok(Pin {
            path: r.get(0)?,
            title: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Replaces the caller's pins with `pins`, in that order. Duplicates of one
/// address keep the first.
pub fn set_pins(conn: &Connection, ctx: &Ctx, pins: &[Pin]) -> CoreResult<()> {
    member(conn, ctx)?;
    if pins.len() > MAX_PINS {
        return Err(CoreError::Invalid(format!(
            "keep up to {MAX_PINS} pins; unpin one first"
        )));
    }
    let mut clean: Vec<Pin> = Vec::new();
    for p in pins {
        check_path(&p.path)?;
        let title = p.title.trim();
        if title.is_empty()
            || title.chars().count() > MAX_TITLE
            || title.chars().any(char::is_control)
        {
            return Err(CoreError::Invalid(format!(
                "a pin's name is 1 to {MAX_TITLE} characters"
            )));
        }
        if !clean.iter().any(|c| c.path == p.path) {
            clean.push(Pin {
                path: p.path.clone(),
                title: title.to_string(),
            });
        }
    }
    let before = my_pins(conn, ctx)?;
    if before == clean {
        return Ok(());
    }
    conn.execute("DELETE FROM user_pin WHERE principal = ?1", [&ctx.actor])?;
    for (i, p) in clean.iter().enumerate() {
        conn.execute(
            "INSERT INTO user_pin (principal, position, path, title) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![&ctx.actor, i as i64, p.path, p.title],
        )?;
    }
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    let list = |v: &[Pin]| {
        v.iter()
            .map(|p| p.path.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.pins.update")
            .node(root)
            .record(&format!("user_pin:{}", ctx.actor))
            .before(list(&before).as_bytes())
            .after(list(&clean).as_bytes()),
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, MANAGER, OWNER, STRANGER};

    fn pin(path: &str, title: &str) -> Pin {
        Pin {
            path: path.into(),
            title: title.into(),
        }
    }

    #[test]
    fn each_person_keeps_their_own_short_list() {
        let s = sample();
        assert!(my_pins(&s.conn, &ctx(OWNER)).unwrap().is_empty());
        set_pins(
            &s.conn,
            &ctx(OWNER),
            &[
                pin("/bank?tab=inbox", "Bank · Inbox"),
                pin("/reports", " Reports "),
                pin("/bank?tab=inbox", "Again"),
            ],
        )
        .unwrap();
        let mine = my_pins(&s.conn, &ctx(OWNER)).unwrap();
        assert_eq!(
            mine,
            [
                pin("/bank?tab=inbox", "Bank · Inbox"),
                pin("/reports", "Reports")
            ]
        );
        // Someone else's list is their own.
        assert!(my_pins(&s.conn, &ctx(MANAGER)).unwrap().is_empty());
        assert!(my_pins(&s.conn, &ctx(STRANGER)).is_err());
        assert!(set_pins(&s.conn, &ctx(STRANGER), &[]).is_err());
        // Only app addresses, short names, and a limit.
        for bad in [
            "https://evil.example",
            "//evil.example",
            "/a b",
            "/<script>",
        ] {
            assert!(
                set_pins(&s.conn, &ctx(OWNER), &[pin(bad, "x")]).is_err(),
                "{bad}"
            );
        }
        assert!(set_pins(&s.conn, &ctx(OWNER), &[pin("/home", "")]).is_err());
        let many: Vec<Pin> = (0..13).map(|i| pin(&format!("/p{i}"), "x")).collect();
        assert!(set_pins(&s.conn, &ctx(OWNER), &many).is_err());
        // Unpinning everything; each change is audited, none when nothing changed.
        let events = audit::count(&s.conn).unwrap();
        set_pins(&s.conn, &ctx(OWNER), &mine).unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), events);
        set_pins(&s.conn, &ctx(OWNER), &[]).unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), events + 1);
        assert!(my_pins(&s.conn, &ctx(OWNER)).unwrap().is_empty());
    }
}
