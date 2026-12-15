//! The identity link (#394; decisions 0045 and 0046 Q2): which provider a
//! sign-in used and that provider's verified email, as Internet Identity signed
//! them. Only a verified sign-in writes it ([`record`]); nobody edits it by hand.
//!
//! On ICP it is never used to sign in or to authorize a call: access depends
//! only on the principal. It has two uses: an emailed invite can only be
//! redeemed by the sign-in whose verified email matches it, and people could be
//! matched again after a future move off ICP under 0045's rules.

use crate::access::{self, cap};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// The providers Internet Identity verifies an email for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Google,
    Apple,
    Microsoft,
}

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Provider::Google => "google",
            Provider::Apple => "apple",
            Provider::Microsoft => "microsoft",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "google" => Some(Provider::Google),
            "apple" => Some(Provider::Apple),
            "microsoft" => Some(Provider::Microsoft),
            _ => None,
        }
    }
    /// The provider's name as people know it.
    pub fn label(self) -> &'static str {
        match self {
            Provider::Google => "Google",
            Provider::Apple => "Apple",
            Provider::Microsoft => "Microsoft",
        }
    }
}

/// A sign-in's current link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub provider: Provider,
    pub email: String,
    pub first_at_ns: u64,
    pub verified_at_ns: u64,
}

/// An earlier provider and email of the same sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Past {
    pub provider: Provider,
    pub email: String,
    pub from_ns: u64,
    pub until_ns: u64,
}

/// What a person, HR or the owner sees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkView {
    pub current: Link,
    pub history: Vec<Past>,
}

const MAX_EMAIL: usize = 254;

/// Two addresses are the same when they match ignoring letter case. Nothing
/// else is folded: dots in Gmail addresses and `+tags` count (#394 edge cases).
pub fn same_email(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Records what a verified sign-in proved: `ctx.actor` signed in with
/// `provider`, whose verified email is `email`. A changed provider or email
/// replaces the current one and keeps the old pair in the history.
pub fn record(conn: &Connection, ctx: &Ctx, provider: Provider, email: &str) -> CoreResult<()> {
    if ctx.actor.is_empty() || ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("sign in first".into()));
    }
    let email = email.trim();
    if email.is_empty() || email.len() > MAX_EMAIL || !email.contains('@') {
        return Err(CoreError::Invalid(
            "the verified email isn't an address".into(),
        ));
    }
    let now = ctx.now_ns as i64;
    let before = current(conn, &ctx.actor)?;
    match before {
        Some(l) if l.provider == provider && l.email == email => {
            conn.execute(
                "UPDATE identity_link SET verified_at_ns = ?2 WHERE principal = ?1",
                (&ctx.actor, now),
            )?;
            return Ok(());
        }
        Some(l) => {
            conn.execute(
                "INSERT INTO identity_link_history (principal, provider, email, from_ns, until_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                (
                    &ctx.actor,
                    l.provider.key(),
                    &l.email,
                    l.first_at_ns as i64,
                    now,
                ),
            )?;
            conn.execute(
                "UPDATE identity_link SET provider = ?2, email = ?3, first_at_ns = ?4, verified_at_ns = ?4
                 WHERE principal = ?1",
                (&ctx.actor, provider.key(), email, now),
            )?;
        }
        None => {
            conn.execute(
                "INSERT INTO identity_link (principal, provider, email, first_at_ns, verified_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                (&ctx.actor, provider.key(), email, now),
            )?;
        }
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("identity_link.record").record(&format!("identity_link:{}", ctx.actor)),
    )?;
    Ok(())
}

/// The sign-in's current link, if it ever signed in with a provider.
pub fn current(conn: &Connection, principal: &str) -> CoreResult<Option<Link>> {
    Ok(conn
        .query_row(
            "SELECT provider, email, first_at_ns, verified_at_ns FROM identity_link WHERE principal = ?1",
            [principal],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?
        .and_then(|(p, email, first, at)| {
            Some(Link {
                provider: Provider::from_key(&p)?,
                email,
                first_at_ns: first as u64,
                verified_at_ns: at as u64,
            })
        }))
}

/// The link of a person in the directory: the person themselves, HR (personal
/// details at one of their places) or the owner. `None` when they never signed
/// in with a provider or have no sign-in yet.
pub fn for_person(conn: &Connection, ctx: &Ctx, person_id: i64) -> CoreResult<Option<LinkView>> {
    let principal: Option<String> = conn
        .query_row(
            "SELECT principal FROM person WHERE id = ?1",
            [person_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| CoreError::NotFound(format!("person {person_id}")))?;
    let Some(principal) = principal else {
        return Ok(None);
    };
    if principal != ctx.actor {
        let places: Vec<i64> = conn
            .prepare(
                "SELECT DISTINCT COALESCE(location_id, company_id) FROM job WHERE person_id = ?1",
            )?
            .query_map([person_id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let allowed = places
            .iter()
            .any(|p| access::allows(conn, ctx, cap::PEOPLE_PERSONAL_READ, *p));
        if !allowed {
            return Err(CoreError::Denied(
                "only the person, HR or the owner sees how they sign in".into(),
            ));
        }
    }
    let Some(current) = current(conn, &principal)? else {
        return Ok(None);
    };
    let history = conn
        .prepare(
            "SELECT provider, email, from_ns, until_ns FROM identity_link_history
             WHERE principal = ?1 ORDER BY until_ns DESC LIMIT 20",
        )?
        .query_map([&principal], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter_map(|(p, email, from, until)| {
            Some(Past {
                provider: Provider::from_key(&p)?,
                email,
                from_ns: from as u64,
                until_ns: until as u64,
            })
        })
        .collect();
    Ok(Some(LinkView { current, history }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogs::PayType;
    use crate::fixture::{sample, Sample, HR, NOW, OWNER, STRANGER};
    use crate::people::{self, JobInput, PersonInput};

    const STAFF: &str = "aaaaa-aaaaa";

    fn at(actor: &str, now_ns: u64) -> Ctx {
        Ctx {
            actor: actor.into(),
            now_ns,
        }
    }

    fn person(s: &Sample, who: &str) -> i64 {
        people::save_person(
            &s.conn,
            &at(HR, NOW),
            &PersonInput {
                id: None,
                display_name: "Alex".into(),
                work_email: None,
                work_phone: None,
                principal: Some(who.into()),
                personal: None,
            },
            Some(&JobInput {
                id: None,
                person_id: 0,
                company_id: s.company_a,
                location_id: Some(s.location_1),
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: PayType::Hourly,
                remote: None,
            }),
        )
        .unwrap()
    }

    #[test]
    fn a_changed_email_is_kept_in_the_history() {
        let s = sample();
        record(&s.conn, &at(STAFF, NOW), Provider::Google, "alex@gmail.com").unwrap();
        record(
            &s.conn,
            &at(STAFF, NOW + 1),
            Provider::Google,
            "alex@gmail.com",
        )
        .unwrap();
        let first = current(&s.conn, STAFF).unwrap().unwrap();
        assert_eq!((first.first_at_ns, first.verified_at_ns), (NOW, NOW + 1));
        record(
            &s.conn,
            &at(STAFF, NOW + 2),
            Provider::Microsoft,
            "alex@outlook.com",
        )
        .unwrap();
        let id = person(&s, STAFF);
        let view = for_person(&s.conn, &at(STAFF, NOW + 3), id)
            .unwrap()
            .unwrap();
        assert_eq!(
            (view.current.provider, view.current.email.as_str()),
            (Provider::Microsoft, "alex@outlook.com")
        );
        assert_eq!(view.history.len(), 1);
        assert_eq!(
            (
                view.history[0].email.as_str(),
                view.history[0].from_ns,
                view.history[0].until_ns
            ),
            ("alex@gmail.com", NOW, NOW + 2)
        );
    }

    #[test]
    fn the_person_hr_and_the_owner_see_it_and_nobody_else() {
        let s = sample();
        record(&s.conn, &at(STAFF, NOW), Provider::Apple, "alex@icloud.com").unwrap();
        let id = person(&s, STAFF);
        for who in [STAFF, HR, OWNER] {
            assert!(
                for_person(&s.conn, &at(who, NOW), id).unwrap().is_some(),
                "{who}"
            );
        }
        assert!(matches!(
            for_person(&s.conn, &at(STRANGER, NOW), id),
            Err(CoreError::Denied(_))
        ));
    }

    #[test]
    fn only_a_signed_in_caller_with_an_address_is_recorded() {
        let s = sample();
        assert!(record(
            &s.conn,
            &at(access::ANONYMOUS, NOW),
            Provider::Google,
            "a@b.c"
        )
        .is_err());
        assert!(record(&s.conn, &at(STAFF, NOW), Provider::Google, "not an address").is_err());
        assert!(same_email(" Alex@Gmail.com", "alex@gmail.com"));
        assert!(!same_email("a.lex@gmail.com", "alex@gmail.com"));
    }
}
