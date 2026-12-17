//! Salary, date of birth and home address, encrypted end to end with vetKeys
//! (#78; design doc "vetKeys key handling"; decisions 0002 #13, 0003 #12).
//!
//! The browser encrypts the fields with identity-based encryption (IBE) before
//! they reach the canister, twice:
//! - to the company's HR identity (`hr:<company>:v<version>`), whose key the
//!   canister derives only for a caller holding `people.personal.read` at that
//!   company now (HR and the owner);
//! - to the person's own identity (`person:<id>`), whose key goes only to that
//!   person's signed-in principal.
//!
//! The canister never sees the plaintext or a usable key: vetKD returns the key
//! encrypted to a one-time browser key. Ciphertext is returned to anyone who
//! may see the person in the directory, so a manager without HR sees that the
//! fields exist but can't read them. Every key release and every read by HR or
//! the person is audited. Rotating the HR key bumps the version; HR re-encrypts
//! old records in the browser with the old and the new key.

use crate::access::{self, cap};
use crate::{audit, people, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// Domain separator for every derivation (the vetKD "context").
pub const CONTEXT: &[u8] = b"business-os/people-sensitive/v1";
/// Ciphertext size limit for one copy: the fields fit in well under 1 KiB.
pub const MAX_CIPHERTEXT: usize = 4096;
/// Keys one person may have released in an hour (#200): each costs a vetKD
/// call, and the browser keeps the keys it has for the session.
pub const MAX_KEYS_PER_HOUR: i64 = 10;
const HOUR_NS: u64 = 3_600 * 1_000_000_000;

pub fn hr_identity(company_id: i64, version: u32) -> Vec<u8> {
    format!("hr:{company_id}:v{version}").into_bytes()
}

pub fn person_identity(person_id: i64) -> Vec<u8> {
    format!("person:{person_id}").into_bytes()
}

/// Whose key to derive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFor {
    /// A company's HR key; `None` is the current version.
    Company(i64, Option<u32>),
    /// The caller's own key.
    Me,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyGrant {
    /// The derivation input: pass it to vetKD and to the browser's verify step.
    pub identity: Vec<u8>,
    pub version: u32,
}

/// One person's sealed fields at one company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sealed {
    pub person_id: i64,
    pub company_id: i64,
    pub hr_version: u32,
    pub hr_ciphertext: Vec<u8>,
    /// Only to the person themselves.
    pub self_ciphertext: Option<Vec<u8>>,
    pub updated_at_ns: u64,
    /// The caller can fetch the key that opens `hr_ciphertext`.
    pub hr_can_open: bool,
}

pub fn version(conn: &Connection, company_id: i64) -> CoreResult<u32> {
    let v: Option<i64> = conn
        .query_row(
            "SELECT version FROM hr_key_version WHERE company_id = ?1",
            [company_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.map(|v| v as u32).unwrap_or(1))
}

fn is_company(conn: &Connection, id: i64) -> CoreResult<bool> {
    Ok(conn
        .query_row(
            "SELECT kind = 'legal_entity' FROM node WHERE id = ?1",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .optional()?
        .unwrap_or(false))
}

fn my_person(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM person WHERE principal = ?1",
            [&ctx.actor],
            |r| r.get(0),
        )
        .optional()?)
}

/// Checks the caller may have a key and returns what to derive. Audited, so
/// every key release is on record; refusals are audited by the canister.
pub fn key(conn: &Connection, ctx: &Ctx, want: KeyFor) -> CoreResult<KeyGrant> {
    let recent: i64 = conn.query_row(
        "SELECT count(*) FROM audit_event WHERE actor = ?1 AND at_ns > ?2
             AND action = 'people.sensitive_key' AND outcome = 'ok'",
        rusqlite::params![&ctx.actor, ctx.now_ns.saturating_sub(HOUR_NS) as i64],
        |r| r.get(0),
    )?;
    if recent >= MAX_KEYS_PER_HOUR {
        return Err(CoreError::Invalid(
            "too many private-detail key requests this hour; try again later".into(),
        ));
    }
    match want {
        KeyFor::Company(company, v) => {
            if !is_company(conn, company)? {
                return Err(CoreError::Invalid("HR keys are per company".into()));
            }
            access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, company)?;
            let current = version(conn, company)?;
            let version = v.unwrap_or(current);
            if version == 0 || version > current {
                return Err(CoreError::Invalid(format!(
                    "this company's HR key is at version {current}"
                )));
            }
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("people.sensitive_key")
                    .node(company)
                    .record(&format!("hr_key:{company}:v{version}")),
            )?;
            Ok(KeyGrant {
                identity: hr_identity(company, version),
                version,
            })
        }
        KeyFor::Me => {
            let me = my_person(conn, ctx)?
                .ok_or_else(|| CoreError::Denied("you aren't in the team directory".into()))?;
            if access::active_grants(conn, &ctx.actor, ctx.now_ns)?.is_empty() {
                return Err(CoreError::Denied("your access has ended".into()));
            }
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("people.sensitive_key").record(&format!("person:{me}")),
            )?;
            Ok(KeyGrant {
                identity: person_identity(me),
                version: 1,
            })
        }
    }
}

/// How long earlier copies are kept for the payroll dashboard (#276).
pub const HISTORY_NS: u64 = 120 * 86_400 * 1_000_000_000;

/// Saves a person's sealed fields at a company: HR there (with `people.manage`
/// and `people.personal.read`). People read their own copy but don't change
/// it: the canister can't see inside, so it couldn't stop someone changing
/// their own salary. Both copies are required and the HR copy must be sealed
/// to the company's current key version.
pub fn save(
    conn: &Connection,
    ctx: &Ctx,
    person_id: i64,
    company_id: i64,
    hr_version: u32,
    hr_ct: &[u8],
    self_ct: &[u8],
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, company_id)?;
    if !is_company(conn, company_id)? {
        return Err(CoreError::Invalid(
            "sensitive fields are kept per company".into(),
        ));
    }
    let works_there: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM job WHERE person_id = ?1 AND company_id = ?2)",
        [person_id, company_id],
        |r| r.get(0),
    )?;
    if !works_there {
        return Err(CoreError::Invalid(
            "that person has no job at this company".into(),
        ));
    }
    check_sealed(conn, company_id, hr_version, hr_ct, self_ct)?;
    store(conn, ctx, person_id, company_id, hr_version, hr_ct, self_ct)?;
    let ev = audit::Event::ok("people.sensitive_save")
        .node(company_id)
        .record(&format!("person:{person_id}"))
        .after(hr_ct);
    audit::record(conn, ctx, &ev)?;
    Ok(())
}

/// The checks every sealed save makes: the current HR key version and sizes.
pub fn check_sealed(
    conn: &Connection,
    company_id: i64,
    hr_version: u32,
    hr_ct: &[u8],
    self_ct: &[u8],
) -> CoreResult<()> {
    if hr_version != version(conn, company_id)? {
        return Err(CoreError::Invalid(
            "the HR key changed; reload and try again".into(),
        ));
    }
    for ct in [hr_ct, self_ct] {
        if ct.is_empty() || ct.len() > MAX_CIPHERTEXT {
            return Err(CoreError::Invalid(
                "the encrypted fields are the wrong size".into(),
            ));
        }
    }
    Ok(())
}

/// Writes both copies, keeping the one replaced for the payroll dashboard.
fn store(
    conn: &Connection,
    ctx: &Ctx,
    person_id: i64,
    company_id: i64,
    hr_version: u32,
    hr_ct: &[u8],
    self_ct: &[u8],
) -> CoreResult<()> {
    // Keep the copy being replaced (#276), and drop copies past the lookback.
    conn.execute(
        "INSERT INTO person_sensitive_history (person_id, company_id, hr_version, hr_ciphertext, saved_at_ns, replaced_at_ns, replaced_by)
         SELECT person_id, company_id, hr_version, hr_ciphertext, updated_at_ns, ?3, ?4
         FROM person_sensitive WHERE person_id = ?1 AND company_id = ?2",
        rusqlite::params![person_id, company_id, ctx.now_ns as i64, &ctx.actor],
    )?;
    conn.execute(
        "DELETE FROM person_sensitive_history WHERE company_id = ?1 AND replaced_at_ns < ?2",
        rusqlite::params![company_id, ctx.now_ns.saturating_sub(HISTORY_NS) as i64],
    )?;
    conn.execute(
        "INSERT INTO person_sensitive (person_id, company_id, hr_version, hr_ciphertext, self_ciphertext, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (person_id, company_id) DO UPDATE SET hr_version = ?3, hr_ciphertext = ?4, self_ciphertext = ?5, updated_by = ?6, updated_at_ns = ?7",
        rusqlite::params![person_id, company_id, hr_version as i64, hr_ct, self_ct, &ctx.actor, ctx.now_ns as i64],
    )?;
    Ok(())
}

/// Writes a record HR sealed earlier for a dated pay change (#589), when the
/// date comes: the app's own write, audited as a sensitive save. The caller
/// already checked the record is still the one it was built on.
pub fn write_system(
    conn: &Connection,
    ctx: &Ctx,
    person_id: i64,
    company_id: i64,
    hr_version: u32,
    hr_ct: &[u8],
    self_ct: &[u8],
) -> CoreResult<()> {
    check_sealed(conn, company_id, hr_version, hr_ct, self_ct)?;
    store(conn, ctx, person_id, company_id, hr_version, hr_ct, self_ct)?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.sensitive_save")
            .node(company_id)
            .record(&format!("person:{person_id}"))
            .after(hr_ct),
    )
    .map(|_| ())
}

/// Re-seals the HR copy after a rotation (HR with `people.manage`).
pub fn reseal(
    conn: &Connection,
    ctx: &Ctx,
    person_id: i64,
    company_id: i64,
    hr_version: u32,
    hr_ct: &[u8],
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, company_id)?;
    if hr_version != version(conn, company_id)? {
        return Err(CoreError::Invalid(
            "the HR key changed; reload and try again".into(),
        ));
    }
    if hr_ct.is_empty() || hr_ct.len() > MAX_CIPHERTEXT {
        return Err(CoreError::Invalid(
            "the encrypted fields are the wrong size".into(),
        ));
    }
    let n = conn.execute(
        "UPDATE person_sensitive SET hr_version = ?3, hr_ciphertext = ?4, updated_by = ?5, updated_at_ns = ?6 WHERE person_id = ?1 AND company_id = ?2",
        rusqlite::params![person_id, company_id, hr_version as i64, hr_ct, &ctx.actor, ctx.now_ns as i64],
    )?;
    if n == 0 {
        return Err(CoreError::NotFound(format!(
            "sensitive fields for person {person_id}"
        )));
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.sensitive_reseal")
            .node(company_id)
            .record(&format!("person:{person_id}")),
    )?;
    Ok(())
}

/// Starts a new HR key version for a company (HR with `people.manage`, or the
/// owner), for when someone with HR access leaves on bad terms. Old records stay
/// readable with the old version until HR re-seals them.
pub fn rotate(conn: &Connection, ctx: &Ctx, company_id: i64) -> CoreResult<u32> {
    if !is_company(conn, company_id)? {
        return Err(CoreError::Invalid("HR keys are per company".into()));
    }
    access::authorize(conn, ctx, cap::PEOPLE_MANAGE, company_id)?;
    access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, company_id)?;
    let next = version(conn, company_id)? + 1;
    // Earlier copies are sealed to keys someone leaving may hold: drop them.
    conn.execute(
        "DELETE FROM person_sensitive_history WHERE company_id = ?1",
        [company_id],
    )?;
    conn.execute(
        "INSERT INTO hr_key_version (company_id, version, updated_by, updated_at_ns) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (company_id) DO UPDATE SET version = ?2, updated_by = ?3, updated_at_ns = ?4",
        rusqlite::params![company_id, next as i64, &ctx.actor, ctx.now_ns as i64],
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("people.sensitive_rotate")
            .node(company_id)
            .record(&format!("hr_key:{company_id}:v{next}")),
    )?;
    Ok(next)
}

/// One stored row: company, HR version, HR copy, own copy, updated.
type Row = (i64, i64, Vec<u8>, Vec<u8>, i64);

/// A person's sealed fields, for anyone who may see them in the directory.
/// HR and the person reading are audited (a view); others get ciphertext only.
pub fn read(conn: &Connection, ctx: &Ctx, person_id: i64) -> CoreResult<Vec<Sealed>> {
    let mine = my_person(conn, ctx)? == Some(person_id);
    if !mine {
        // The directory decides who may see this person at all.
        people::get_person(conn, ctx, person_id)?;
    }
    let mut stmt = conn.prepare_cached(
        "SELECT company_id, hr_version, hr_ciphertext, self_ciphertext, updated_at_ns FROM person_sensitive WHERE person_id = ?1 ORDER BY company_id",
    )?;
    let rows: Vec<Row> = stmt
        .query_map([person_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (company, v, hr, own, at) in rows {
        let hr_can_open = access::allows(conn, ctx, cap::PEOPLE_PERSONAL_READ, company);
        if mine || hr_can_open {
            audit::record(
                conn,
                ctx,
                &audit::Event::ok("people.sensitive_view")
                    .node(company)
                    .record(&format!("person:{person_id}")),
            )?;
        }
        out.push(Sealed {
            person_id,
            company_id: company,
            hr_version: v as u32,
            hr_ciphertext: hr,
            self_ciphertext: mine.then_some(own),
            updated_at_ns: at as u64,
            hr_can_open,
        });
    }
    Ok(out)
}

/// The company's current HR key version, for sealing (not secret). Anyone with
/// HR access there.
pub fn current_version(conn: &Connection, ctx: &Ctx, company_id: i64) -> CoreResult<u32> {
    access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, company_id)?;
    version(conn, company_id)
}

/// Records sealed to an older HR key at a company, for re-sealing.
pub fn stale(conn: &Connection, ctx: &Ctx, company_id: i64) -> CoreResult<Vec<Sealed>> {
    access::authorize(conn, ctx, cap::PEOPLE_PERSONAL_READ, company_id)?;
    let current = version(conn, company_id)?;
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, hr_version, hr_ciphertext, updated_at_ns FROM person_sensitive WHERE company_id = ?1 AND hr_version < ?2 ORDER BY person_id LIMIT 200",
    )?;
    let out = stmt
        .query_map(rusqlite::params![company_id, current as i64], |r| {
            Ok(Sealed {
                person_id: r.get(0)?,
                company_id,
                hr_version: r.get::<_, i64>(1)? as u32,
                hr_ciphertext: r.get(2)?,
                self_ciphertext: None,
                updated_at_ns: r.get::<_, i64>(3)? as u64,
                hr_can_open: true,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{ctx, sample, Sample, HR, MANAGER, OWNER, STAFF, STRANGER};

    fn person_with_job(s: &Sample, principal: Option<&str>, location: i64) -> i64 {
        s.conn
            .execute("INSERT INTO person (principal, display_name, updated_by, updated_at_ns) VALUES (?1, 'Ann', 'test', 0)", [principal])
            .unwrap();
        let id = s.conn.last_insert_rowid();
        s.conn
            .execute(
                "INSERT INTO job (person_id, company_id, location_id, start_date, pay_type, updated_by, updated_at_ns) VALUES (?1, ?2, ?3, '2026-01-01', 'hourly', 'test', 0)",
                rusqlite::params![id, s.company_a, location],
            )
            .unwrap();
        id
    }

    fn views(s: &Sample) -> i64 {
        s.conn
            .query_row(
                "SELECT count(*) FROM audit_event WHERE action = 'people.sensitive_view'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn a_manager_without_hr_gets_ciphertext_and_no_key() {
        let s = sample();
        let ann = person_with_job(&s, Some(STAFF), s.location_1);
        save(
            &s.conn,
            &ctx(HR),
            ann,
            s.company_a,
            1,
            b"hr-sealed",
            b"self-sealed",
        )
        .unwrap();
        assert!(matches!(
            key(&s.conn, &ctx(MANAGER), KeyFor::Company(s.company_a, None)),
            Err(CoreError::Denied(_))
        ));
        let seen = read(&s.conn, &ctx(MANAGER), ann).unwrap();
        assert_eq!(seen.len(), 1);
        assert!(!seen[0].hr_can_open);
        assert_eq!(seen[0].self_ciphertext, None);
        assert_eq!(views(&s), 0, "a manager seeing ciphertext is not a view");
        assert!(read(&s.conn, &ctx(STRANGER), ann).is_err());
    }

    #[test]
    fn hr_views_are_logged_and_keys_follow_grants() {
        let s = sample();
        let ann = person_with_job(&s, Some(STAFF), s.location_1);
        save(&s.conn, &ctx(HR), ann, s.company_a, 1, b"hr", b"own").unwrap();
        let k = key(&s.conn, &ctx(HR), KeyFor::Company(s.company_a, None)).unwrap();
        assert_eq!(k.identity, hr_identity(s.company_a, 1));
        let seen = read(&s.conn, &ctx(HR), ann).unwrap();
        assert!(seen[0].hr_can_open);
        assert_eq!(views(&s), 1);
        // The person reads their own copy and gets their own key, not HR's.
        let mine = read(&s.conn, &ctx(STAFF), ann).unwrap();
        assert_eq!(mine[0].self_ciphertext.as_deref(), Some(b"own".as_slice()));
        assert_eq!(
            key(&s.conn, &ctx(STAFF), KeyFor::Me).unwrap().identity,
            person_identity(ann)
        );
        assert!(key(&s.conn, &ctx(STAFF), KeyFor::Company(s.company_a, None)).is_err());
        assert_eq!(views(&s), 2);
        // Keys are per company, never per location.
        assert!(key(&s.conn, &ctx(OWNER), KeyFor::Company(s.location_1, None)).is_err());
    }

    #[test]
    fn rotation_bumps_the_version_and_old_records_reseal() {
        let s = sample();
        let ann = person_with_job(&s, Some(STAFF), s.location_1);
        save(&s.conn, &ctx(HR), ann, s.company_a, 1, b"v1", b"own").unwrap();
        assert_eq!(rotate(&s.conn, &ctx(HR), s.company_a).unwrap(), 2);
        assert!(
            matches!(
                save(&s.conn, &ctx(HR), ann, s.company_a, 1, b"x", b"y"),
                Err(CoreError::Invalid(_))
            ),
            "old version refused"
        );
        // The old key can still be fetched to open old records.
        assert_eq!(
            key(&s.conn, &ctx(HR), KeyFor::Company(s.company_a, Some(1)))
                .unwrap()
                .identity,
            hr_identity(s.company_a, 1)
        );
        assert!(key(&s.conn, &ctx(HR), KeyFor::Company(s.company_a, Some(3))).is_err());
        assert_eq!(stale(&s.conn, &ctx(HR), s.company_a).unwrap().len(), 1);
        reseal(&s.conn, &ctx(HR), ann, s.company_a, 2, b"v2").unwrap();
        assert!(stale(&s.conn, &ctx(HR), s.company_a).unwrap().is_empty());
        assert!(rotate(&s.conn, &ctx(MANAGER), s.company_a).is_err());
    }

    #[test]
    fn only_hr_saves_and_only_where_the_person_works() {
        let s = sample();
        let ann = person_with_job(&s, Some(STAFF), s.location_1);
        assert!(
            matches!(
                save(&s.conn, &ctx(STAFF), ann, s.company_a, 1, b"hr", b"own"),
                Err(CoreError::Denied(_))
            ),
            "not even their own"
        );
        save(&s.conn, &ctx(HR), ann, s.company_a, 1, b"hr", b"own").unwrap();
        assert!(save(&s.conn, &ctx(OWNER), ann, s.company_b, 1, b"hr", b"own").is_err());
        assert!(matches!(
            save(&s.conn, &ctx(MANAGER), ann, s.company_a, 1, b"hr", b"own"),
            Err(CoreError::Denied(_))
        ));
        assert!(save(
            &s.conn,
            &ctx(HR),
            ann,
            s.company_a,
            1,
            &[0; MAX_CIPHERTEXT + 1],
            b"own"
        )
        .is_err());
        assert!(save(&s.conn, &ctx(HR), ann, s.company_a, 1, b"", b"own").is_err());
    }

    #[test]
    fn the_eleventh_key_in_an_hour_is_refused() {
        let s = sample();
        let at = |ns: u64| Ctx {
            actor: HR.into(),
            now_ns: ns,
        };
        let want = KeyFor::Company(s.company_a, None);
        let start = crate::fixture::NOW;
        for i in 0..MAX_KEYS_PER_HOUR as u64 {
            key(&s.conn, &at(start + i), want).unwrap();
        }
        assert!(matches!(
            key(&s.conn, &at(start + 20), want),
            Err(CoreError::Invalid(_))
        ));
        // An hour after the first, there is room again.
        key(&s.conn, &at(start + HOUR_NS), want).unwrap();
    }
}
