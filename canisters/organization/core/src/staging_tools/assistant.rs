//! Staging only (decision 0093): the main canister creates the assistant
//! gateway (#522, #677) on its own subnet, so no laptop and no new key is
//! needed. These are the checks and the audit record; the canister makes the
//! management canister call between them.

use crate::audit;
use crate::{CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// The most cycles the gateway may start with: the 1T the owner approved.
pub const MAX_CYCLES: u128 = 1_000_000_000_000;
/// What the main canister must still hold after paying for the gateway, so
/// staging keeps running.
pub const KEEP_CYCLES: u128 = 2_000_000_000_000;
/// Most controllers a canister can have.
pub const MAX_CONTROLLERS: usize = 10;
/// The audit action; its `record` is the new canister's id.
pub const ACTION: &str = "ops.staging_create_assistant";
const ANONYMOUS: &str = "2vxsx-fae";

/// The gateway this tool already created, if any (from the audit trail, which
/// survives the module swap the workflow does).
pub fn created(conn: &Connection) -> CoreResult<Option<String>> {
    conn.query_row(
        "SELECT record FROM audit_event WHERE action = ?1 AND outcome = 'ok'
         ORDER BY id DESC LIMIT 1",
        [ACTION],
        |r| r.get::<_, Option<String>>(0),
    )
    .optional()
    .map(Option::flatten)
    .map_err(Into::into)
}

/// What one creation asks for.
pub struct Ask<'a> {
    /// Who calls (a controller of the main canister).
    pub caller: &'a str,
    /// The new canister's controllers.
    pub controllers: &'a [String],
    /// Cycles to load beyond the creation fee.
    pub cycles: u128,
    /// The creation fee the network charges now.
    pub fee: u128,
    /// The main canister's balance now.
    pub balance: u128,
    /// The gateway id icp-cli already set on this canister, if any.
    pub wired: Option<&'a str>,
}

/// Refuses unless one more gateway is wanted and the ask is safe.
pub fn check(conn: &Connection, ask: &Ask<'_>) -> CoreResult<()> {
    let bad = |m: &str| Err(CoreError::Invalid(m.into()));
    if let Some(id) = ask.wired {
        return bad(&format!("staging already has its assistant gateway ({id})"));
    }
    if let Some(id) = created(conn)? {
        return bad(&format!(
            "this tool already created the gateway ({id}); add it to staging.ids.json instead"
        ));
    }
    if ask.controllers.is_empty() || ask.controllers.len() > MAX_CONTROLLERS {
        return bad("give between 1 and 10 controllers");
    }
    if ask
        .controllers
        .iter()
        .any(|c| c.is_empty() || c == ANONYMOUS)
    {
        return bad("a controller can't be anonymous or empty");
    }
    let mut seen = ask.controllers.to_vec();
    seen.sort();
    seen.dedup();
    if seen.len() != ask.controllers.len() {
        return bad("a controller is listed twice");
    }
    if !ask.controllers.iter().any(|c| c == ask.caller) {
        return bad("the caller must stay a controller of the new canister");
    }
    if ask.cycles == 0 || ask.cycles > MAX_CYCLES {
        return bad("load between 1 cycle and 1T cycles");
    }
    let spend = ask.cycles.saturating_add(ask.fee);
    if ask.balance < spend.saturating_add(KEEP_CYCLES) {
        return bad("the main canister would keep under 2T cycles: top it up first");
    }
    Ok(())
}

/// Records the new gateway. Call it after the management canister replied.
pub fn record(conn: &Connection, ctx: &Ctx, id: &str, ask: &Ask<'_>) -> CoreResult<()> {
    let detail = format!("{}|{}|{}", ask.controllers.join(","), ask.cycles, ask.fee);
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(ACTION).record(id).after(detail.as_bytes()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::sample;

    const ME: &str = "rnapg-wfkjj-sebg5-b4lvl-x3i3q-jv5pt-63kjw-hvo72-svlz5-sdbxx-iqe";
    const NNS: &str = "lxm4i-4t3s4-ni2pq-i2rha-p656u-6duve-ucci2-ze56i-m4vgt-utdrz-vae";
    const T: u128 = 1_000_000_000_000;

    fn ask<'a>(controllers: &'a [String]) -> Ask<'a> {
        Ask {
            caller: ME,
            controllers,
            cycles: T,
            fee: T / 2,
            balance: 5 * T,
            wired: None,
        }
    }

    fn two() -> Vec<String> {
        vec![ME.to_string(), NNS.to_string()]
    }

    #[test]
    fn allows_one_safe_creation_and_records_it() {
        let s = sample();
        let c = two();
        check(&s.conn, &ask(&c)).unwrap();
        let ctx = Ctx {
            actor: ME.into(),
            now_ns: 1,
        };
        record(&s.conn, &ctx, "abcde-aaaaa-aaaaa-aaaaa-cai", &ask(&c)).unwrap();
        assert_eq!(
            created(&s.conn).unwrap().as_deref(),
            Some("abcde-aaaaa-aaaaa-aaaaa-cai")
        );
        let e = check(&s.conn, &ask(&c)).unwrap_err();
        assert!(format!("{e:?}").contains("already created"), "{e:?}");
    }

    #[test]
    fn refuses_when_staging_already_has_a_gateway() {
        let s = sample();
        let c = two();
        let a = Ask {
            wired: Some("x"),
            ..ask(&c)
        };
        assert!(check(&s.conn, &a).is_err());
    }

    #[test]
    fn refuses_bad_controllers() {
        let s = sample();
        for list in [
            vec![],
            vec![NNS.to_string()],
            vec![ME.to_string(), ANONYMOUS.to_string()],
            vec![ME.to_string(), String::new()],
            vec![ME.to_string(), ME.to_string()],
            (0..11).map(|i| format!("{ME}{i}")).collect(),
        ] {
            assert!(check(&s.conn, &ask(&list)).is_err(), "{list:?}");
        }
    }

    #[test]
    fn caps_the_load_and_keeps_a_reserve() {
        let s = sample();
        let c = two();
        let over = Ask {
            cycles: T + 1,
            ..ask(&c)
        };
        assert!(check(&s.conn, &over).is_err());
        let none = Ask {
            cycles: 0,
            ..ask(&c)
        };
        assert!(check(&s.conn, &none).is_err());
        let poor = Ask {
            balance: 3 * T,
            ..ask(&c)
        };
        let e = check(&s.conn, &poor).unwrap_err();
        assert!(format!("{e:?}").contains("top it up"), "{e:?}");
        let just = Ask {
            balance: T + T / 2 + KEEP_CYCLES,
            ..ask(&c)
        };
        check(&s.conn, &just).unwrap();
    }
}
