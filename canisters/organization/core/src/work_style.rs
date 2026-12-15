//! Remote and virtual-office teams (#443, decision 0056, mockup boards 53 to 55).
//!
//! One setting says how the whole business works: at its own places, remotely
//! (any office is a mailing address), or a mix. Each job is at its place or
//! remote; a remote job keeps the US state the person works from (payroll
//! taxes) and the time zone its clock-ins, days and weeks are counted in. It
//! still belongs to its place for books and approvals. Nothing here tracks
//! where anyone is: only a state and a time zone are stored, and the home
//! address stays sealed with the person's private details.

use crate::access::{self, cap};
use crate::{audit, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkStyle {
    /// People come to offices, shops or sites the business runs.
    Places,
    /// Everyone works from home or on the road.
    Remote,
    /// Some at the business's places, some remote.
    Mixed,
}

impl WorkStyle {
    pub fn key(self) -> &'static str {
        match self {
            WorkStyle::Places => "places",
            WorkStyle::Remote => "remote",
            WorkStyle::Mixed => "mixed",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        [WorkStyle::Places, WorkStyle::Remote, WorkStyle::Mixed]
            .into_iter()
            .find(|s| s.key() == k)
    }
}

/// The setting as stored: `None` until the owner or an admin picks one, which
/// behaves as `Places` so installs from before it look as they did.
pub fn chosen(conn: &Connection) -> CoreResult<Option<WorkStyle>> {
    let k: Option<String> = conn
        .query_row("SELECT style FROM work_style WHERE id = 1", [], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(k.as_deref().and_then(WorkStyle::from_key))
}

/// How the business works, `Places` until chosen.
pub fn style(conn: &Connection) -> CoreResult<WorkStyle> {
    Ok(chosen(conn)?.unwrap_or(WorkStyle::Places))
}

/// The setting for any signed-in member: it shapes setup, jobs and Home.
pub fn get(conn: &Connection, ctx: &Ctx) -> CoreResult<Option<WorkStyle>> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    chosen(conn)
}

/// Picks how the business works (owner and admins: `org.manage` at the
/// organization). Audited. Jobs already set to remote stay remote.
pub fn set(conn: &Connection, ctx: &Ctx, s: WorkStyle) -> CoreResult<()> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    access::authorize(conn, ctx, cap::ORG_MANAGE, root)?;
    let before = chosen(conn)?;
    conn.execute(
        "INSERT INTO work_style (id, style, updated_by, updated_at_ns) VALUES (1, ?1, ?2, ?3)
         ON CONFLICT (id) DO UPDATE SET style = ?1, updated_by = ?2, updated_at_ns = ?3",
        (s.key(), &ctx.actor, ctx.now_ns as i64),
    )?;
    let mut e = audit::Event::ok("org.work_style.set")
        .node(root)
        .record("work_style")
        .after(s.key().as_bytes());
    if let Some(b) = before {
        e = e.before(b.key().as_bytes());
    }
    audit::record(conn, ctx, &e)?;
    Ok(())
}

// ---------------------------------------------------------------- states

/// US states, DC and Puerto Rico: code, name and the time zone most of the
/// state uses. States with two zones take the larger; the job can change it.
pub const STATES: &[(&str, &str, &str)] = &[
    ("AL", "Alabama", "America/Chicago"),
    ("AK", "Alaska", "America/Anchorage"),
    ("AZ", "Arizona", "America/Phoenix"),
    ("AR", "Arkansas", "America/Chicago"),
    ("CA", "California", "America/Los_Angeles"),
    ("CO", "Colorado", "America/Denver"),
    ("CT", "Connecticut", "America/New_York"),
    ("DE", "Delaware", "America/New_York"),
    ("DC", "District of Columbia", "America/New_York"),
    ("FL", "Florida", "America/New_York"),
    ("GA", "Georgia", "America/New_York"),
    ("HI", "Hawaii", "Pacific/Honolulu"),
    ("ID", "Idaho", "America/Boise"),
    ("IL", "Illinois", "America/Chicago"),
    ("IN", "Indiana", "America/Indiana/Indianapolis"),
    ("IA", "Iowa", "America/Chicago"),
    ("KS", "Kansas", "America/Chicago"),
    ("KY", "Kentucky", "America/Kentucky/Louisville"),
    ("LA", "Louisiana", "America/Chicago"),
    ("ME", "Maine", "America/New_York"),
    ("MD", "Maryland", "America/New_York"),
    ("MA", "Massachusetts", "America/New_York"),
    ("MI", "Michigan", "America/Detroit"),
    ("MN", "Minnesota", "America/Chicago"),
    ("MS", "Mississippi", "America/Chicago"),
    ("MO", "Missouri", "America/Chicago"),
    ("MT", "Montana", "America/Denver"),
    ("NE", "Nebraska", "America/Chicago"),
    ("NV", "Nevada", "America/Los_Angeles"),
    ("NH", "New Hampshire", "America/New_York"),
    ("NJ", "New Jersey", "America/New_York"),
    ("NM", "New Mexico", "America/Denver"),
    ("NY", "New York", "America/New_York"),
    ("NC", "North Carolina", "America/New_York"),
    ("ND", "North Dakota", "America/Chicago"),
    ("OH", "Ohio", "America/New_York"),
    ("OK", "Oklahoma", "America/Chicago"),
    ("OR", "Oregon", "America/Los_Angeles"),
    ("PA", "Pennsylvania", "America/New_York"),
    ("PR", "Puerto Rico", "America/Puerto_Rico"),
    ("RI", "Rhode Island", "America/New_York"),
    ("SC", "South Carolina", "America/New_York"),
    ("SD", "South Dakota", "America/Chicago"),
    ("TN", "Tennessee", "America/Chicago"),
    ("TX", "Texas", "America/Chicago"),
    ("UT", "Utah", "America/Denver"),
    ("VT", "Vermont", "America/New_York"),
    ("VA", "Virginia", "America/New_York"),
    ("WA", "Washington", "America/Los_Angeles"),
    ("WV", "West Virginia", "America/New_York"),
    ("WI", "Wisconsin", "America/Chicago"),
    ("WY", "Wyoming", "America/Denver"),
];

/// The usual time zone of a state code.
pub fn state_zone(code: &str) -> Option<&'static str> {
    STATES.iter().find(|s| s.0 == code).map(|s| s.2)
}

/// A remote job's state and time zone, checked: a known state code and one of
/// the US time zones. A blank zone takes the state's usual one.
pub fn check_remote(state: &str, time_zone: Option<&str>) -> CoreResult<(String, String)> {
    let code = state.trim().to_ascii_uppercase();
    let usual = state_zone(&code)
        .ok_or_else(|| CoreError::Invalid("Pick the state this person works from".into()))?;
    let tz = match time_zone.map(str::trim) {
        None | Some("") => usual.to_string(),
        Some(tz) => {
            org::check_time_zone(tz)?;
            tz.to_string()
        }
    };
    Ok((code, tz))
}

/// The state code in a US street address: the last ", XX" followed by a ZIP
/// code or the end, such as "500 Pine St, Seattle, WA 98101".
pub fn state_from_address(address: &str) -> Option<&'static str> {
    let bytes = address.as_bytes();
    let mut found = None;
    for i in 0..bytes.len() {
        if bytes[i] != b',' {
            continue;
        }
        let rest = address[i + 1..].trim_start();
        let Some(code) = rest.get(..2) else { continue };
        let after = &rest[2..];
        let ends = after.is_empty()
            || after.starts_with(' ')
                && after.trim().chars().all(|c| c.is_ascii_digit() || c == '-');
        if ends {
            if let Some(s) = STATES.iter().find(|s| s.0.eq_ignore_ascii_case(code)) {
                found = Some(s.0);
            }
        }
    }
    found
}

// ---------------------------------------------------------------- time zones

/// Remote jobs' time zones by (person, place). A person has one current job per
/// place, so a timesheet's (person, place) names its job; an ended remote job
/// still counts its own past weeks unless a later job at the place replaced it.
pub(crate) fn remote_zones(conn: &Connection) -> CoreResult<HashMap<(i64, i64), String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT person_id, COALESCE(location_id, company_id), work_mode, time_zone FROM job
         ORDER BY (end_date IS NULL), end_date, start_date, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            (r.get::<_, i64>(0)?, r.get::<_, i64>(1)?),
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (key, mode, tz) = row?;
        match (mode.as_str(), tz) {
            ("remote", Some(tz)) => {
                out.insert(key, tz);
            }
            _ => {
                out.remove(&key);
            }
        }
    }
    Ok(out)
}

/// The zone a person's time at a place is counted in: the remote job's, else
/// the place's, else UTC.
pub(crate) fn zone_of<'a>(
    remote: &'a HashMap<(i64, i64), String>,
    places: &'a HashMap<i64, String>,
    person: i64,
    place: i64,
) -> &'a str {
    remote
        .get(&(person, place))
        .or_else(|| places.get(&place))
        .map(String::as_str)
        .unwrap_or("UTC")
}

/// The zone of one person's time at one place, for a single lookup. Reads
/// only that person's jobs at the place (index `job_person`), in the same
/// order as [`remote_zones`] backwards: clock in and out call this, and
/// reading every job cost ~7M instructions per clock in at 500 people (#465).
pub(crate) fn zone_for(conn: &Connection, person: i64, place: i64) -> CoreResult<String> {
    let latest: Option<(String, Option<String>)> = conn
        .prepare_cached(
            "SELECT work_mode, time_zone FROM job
             WHERE person_id = ?1 AND COALESCE(location_id, company_id) = ?2
             ORDER BY (end_date IS NULL) DESC, end_date DESC, start_date DESC, id DESC
             LIMIT 1",
        )?
        .query_row([person, place], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    if let Some((mode, Some(tz))) = latest {
        if mode == "remote" {
            return Ok(tz);
        }
    }
    Ok(conn
        .query_row("SELECT time_zone FROM node WHERE id = ?1", [place], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_else(|| "UTC".to_string()))
}

// ---------------------------------------------------------------- work state

/// The state a person works in at a place, for the payroll export: the remote
/// job's state, else the state in the place's address (a company-wide job uses
/// the company's head office).
pub fn work_state(conn: &Connection, person: i64, place: i64) -> CoreResult<Option<String>> {
    let remote: Option<String> = conn
        .query_row(
            "SELECT work_state FROM job
             WHERE person_id = ?1 AND COALESCE(location_id, company_id) = ?2 AND work_mode = 'remote'
             ORDER BY (end_date IS NULL) DESC, start_date DESC LIMIT 1",
            (person, place),
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if remote.is_some() {
        return Ok(remote);
    }
    let address: Option<String> = conn
        .query_row(
            "SELECT COALESCE(n.address,
                    (SELECT h.address FROM node h WHERE h.parent_id = n.id
                        AND h.kind = 'head_office' AND h.address IS NOT NULL ORDER BY h.id LIMIT 1))
             FROM node n WHERE n.id = ?1",
            [place],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    Ok(address
        .as_deref()
        .and_then(state_from_address)
        .map(str::to_string))
}

/// A person's work state for the company: their current job's, remote first.
pub fn person_work_state(
    conn: &Connection,
    person: i64,
    company: i64,
) -> CoreResult<Option<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT COALESCE(location_id, company_id) FROM job
         WHERE person_id = ?1 AND company_id = ?2
         ORDER BY (end_date IS NULL) DESC, (work_mode = 'remote') DESC, start_date DESC",
    )?;
    let places: Vec<i64> = stmt
        .query_map((person, company), |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    for p in places {
        if let Some(s) = work_state(conn, person, p)? {
            return Ok(Some(s));
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------- team by state

/// One group on the "Your team" card: remote people in one state, or the people
/// at one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamGroup {
    /// Remote people: their state code.
    pub state: Option<String>,
    /// People at a place: the place.
    pub place_id: Option<i64>,
    pub place_name: Option<String>,
    pub remote: bool,
    pub people: u32,
    /// Clocked in now; counted only where the viewer reads time.
    pub clocked_in: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Team {
    pub style: WorkStyle,
    /// Largest first.
    pub groups: Vec<TeamGroup>,
    pub people: u32,
    pub remote: u32,
    pub clocked_in: u32,
    pub states: u32,
}

/// Current jobs the viewer can read (`people.read` at the job's place), grouped
/// by remote state or by place. One core read for Home, the endpoint and Ask's
/// `team_by_state` (0037). Counts only: no names.
pub fn team_by_state(conn: &Connection, ctx: &Ctx) -> CoreResult<Team> {
    if ctx.actor == access::ANONYMOUS {
        return Err(CoreError::Denied("needs a signed-in user".into()));
    }
    let style = style(conn)?;
    let today = crate::people::date_at(ctx.now_ns);
    let grants = access::active_grants(conn, &ctx.actor, ctx.now_ns)?;
    let mut anc: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT j.id, j.person_id, COALESCE(j.location_id, j.company_id), n.name, j.work_mode,
                j.work_state,
                EXISTS (SELECT 1 FROM time_entry e WHERE e.job_id = j.id AND e.ended_at_ns IS NULL)
         FROM job j JOIN node n ON n.id = COALESCE(j.location_id, j.company_id)
         WHERE j.end_date IS NULL OR j.end_date >= ?1",
    )?;
    // (job, person, place, place name, work mode, work state, clocked in).
    type JobRow = (i64, i64, i64, String, String, Option<String>, bool);
    let rows: Vec<JobRow> = stmt
        .query_map([&today], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    // (remote, state or place) → (place name, people, clocked in people).
    type Key = (bool, String);
    type Group = (Option<i64>, String, Vec<i64>, Vec<i64>);
    let mut groups: BTreeMap<Key, Group> = BTreeMap::new();
    for (_job, person, place, name, mode, state, open) in rows {
        let a = match anc.get(&place) {
            Some(a) => a,
            None => anc.entry(place).or_insert(access::ancestors(conn, place)?),
        };
        if !access::grants_allow(&grants, cap::PEOPLE_READ, a) {
            continue;
        }
        let sees_time = access::grants_allow(&grants, cap::TIME_READ, a);
        let remote = mode == "remote";
        let key = if remote {
            (true, state.unwrap_or_default())
        } else {
            (false, place.to_string())
        };
        let g = groups
            .entry(key)
            .or_insert_with(|| ((!remote).then_some(place), name, Vec::new(), Vec::new()));
        if !g.2.contains(&person) {
            g.2.push(person);
        }
        if open && sees_time && !g.3.contains(&person) {
            g.3.push(person);
        }
    }
    let mut everyone: Vec<i64> = Vec::new();
    let mut remote_people: Vec<i64> = Vec::new();
    let mut clocked: Vec<i64> = Vec::new();
    let mut states = 0u32;
    let mut out: Vec<TeamGroup> = Vec::new();
    for ((remote, k), (place_id, name, people, open)) in groups {
        for p in &people {
            if !everyone.contains(p) {
                everyone.push(*p);
            }
            if remote && !remote_people.contains(p) {
                remote_people.push(*p);
            }
        }
        for p in &open {
            if !clocked.contains(p) {
                clocked.push(*p);
            }
        }
        if remote {
            states += 1;
        }
        out.push(TeamGroup {
            state: remote.then(|| k.clone()),
            place_id,
            place_name: (!remote).then_some(name),
            remote,
            people: people.len() as u32,
            clocked_in: open.len() as u32,
        });
    }
    out.sort_by(|a, b| b.people.cmp(&a.people).then(a.remote.cmp(&b.remote)));
    Ok(Team {
        style,
        groups: out,
        people: everyone.len() as u32,
        remote: remote_people.len() as u32,
        clocked_in: clocked.len() as u32,
        states,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    #[test]
    fn the_setting_starts_as_places_and_only_managers_change_it() {
        let s = sample();
        assert_eq!(chosen(&s.conn).unwrap(), None);
        assert_eq!(style(&s.conn).unwrap(), WorkStyle::Places);
        assert!(matches!(
            set(&s.conn, &ctx(STAFF), WorkStyle::Remote),
            Err(CoreError::Denied(_))
        ));
        let n = audit::count(&s.conn).unwrap();
        set(&s.conn, &ctx(OWNER), WorkStyle::Remote).unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), n + 1);
        set(&s.conn, &ctx(ADMIN), WorkStyle::Mixed).unwrap();
        assert_eq!(get(&s.conn, &ctx(STAFF)).unwrap(), Some(WorkStyle::Mixed));
    }

    #[test]
    fn states_and_zones_are_checked() {
        assert_eq!(
            check_remote("wa", None).unwrap(),
            ("WA".into(), "America/Los_Angeles".into())
        );
        assert_eq!(
            check_remote("ID", Some("America/Los_Angeles")).unwrap().1,
            "America/Los_Angeles"
        );
        assert!(
            matches!(check_remote("", None), Err(CoreError::Invalid(m)) if m.contains("state"))
        );
        assert!(check_remote("ZZ", None).is_err());
        assert!(check_remote("TX", Some("Europe/Paris")).is_err());
        assert_eq!(STATES.len(), 52);
        assert!(STATES.iter().all(|s| org::TIME_ZONES.contains(&s.2)));
    }

    fn hire(
        s: &Sample,
        name: &str,
        location: Option<i64>,
        remote: Option<(&str, Option<&str>)>,
    ) -> CoreResult<i64> {
        crate::people::save_person(
            &s.conn,
            &ctx(HR),
            &crate::people::PersonInput {
                id: None,
                display_name: name.into(),
                work_email: None,
                work_phone: None,
                principal: None,
                personal: None,
            },
            Some(&crate::people::JobInput {
                id: None,
                person_id: 0,
                company_id: s.company_a,
                location_id: location,
                job_title_id: None,
                manager_id: None,
                start_date: "2026-01-05".into(),
                end_date: None,
                pay_type: crate::catalogs::PayType::Hourly,
                remote: remote.map(|(st, tz)| crate::people::RemoteInput {
                    state: st.into(),
                    time_zone: tz.map(str::to_string),
                }),
            }),
        )
    }

    /// #465: the single lookup agrees with the full map for every person and
    /// place, with ended, open, remote and on-site jobs mixed.
    #[test]
    fn one_persons_zone_matches_the_full_map() {
        let s = sample();
        let bo = hire(&s, "Bo", None, Some(("wa", None))).unwrap();
        let cy = hire(&s, "Cy", Some(s.location_1), Some(("TX", None))).unwrap();
        hire(&s, "Di", Some(s.location_1), None).unwrap();
        let add = |person: i64,
                   location: Option<i64>,
                   start: &str,
                   end: Option<&str>,
                   tz: Option<&str>| {
            s.conn
                .execute(
                    "INSERT INTO job (person_id, company_id, location_id, start_date, end_date,
                         pay_type, updated_by, updated_at_ns, work_mode, work_state, time_zone)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'hourly', 'test', 0, ?6, ?7, ?8)",
                    rusqlite::params![
                        person,
                        s.company_a,
                        location,
                        start,
                        end,
                        if tz.is_some() { "remote" } else { "onsite" },
                        tz.map(|_| "OR"),
                        tz
                    ],
                )
                .unwrap();
        };
        // Bo: an older ended on-site job at the company; the open remote job wins.
        add(bo, None, "2025-01-06", Some("2025-12-31"), None);
        // Cy: the remote job ended, a new on-site one is open at the same place.
        s.conn
            .execute(
                "UPDATE job SET end_date = '2026-06-30' WHERE person_id = ?1",
                [cy],
            )
            .unwrap();
        add(cy, Some(s.location_1), "2026-07-01", None, None);
        // Two ended remote jobs at one place: the one that ended last wins.
        add(
            cy,
            Some(s.location_2),
            "2025-01-06",
            Some("2025-03-31"),
            Some("America/Denver"),
        );
        add(
            cy,
            Some(s.location_2),
            "2025-04-01",
            Some("2025-09-30"),
            Some("America/Los_Angeles"),
        );
        let map = remote_zones(&s.conn).unwrap();
        let keys: Vec<(i64, i64)> = s
            .conn
            .prepare("SELECT DISTINCT person_id, COALESCE(location_id, company_id) FROM job")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert!(keys.len() >= 4);
        for (person, place) in keys {
            let place_zone: String = s
                .conn
                .query_row("SELECT time_zone FROM node WHERE id = ?1", [place], |r| {
                    r.get(0)
                })
                .unwrap();
            let expected = map.get(&(person, place)).cloned().unwrap_or(place_zone);
            assert_eq!(
                zone_for(&s.conn, person, place).unwrap(),
                expected,
                "{person} at {place}"
            );
        }
        assert_eq!(
            zone_for(&s.conn, cy, s.location_2).unwrap(),
            "America/Los_Angeles"
        );
    }

    #[test]
    fn remote_jobs_need_a_state_and_show_by_state() {
        let s = sample();
        assert!(matches!(
            hire(&s, "Nobody", None, Some(("", None))),
            Err(CoreError::Invalid(m)) if m.contains("state")
        ));
        let bo = hire(&s, "Bo", None, Some(("wa", None))).unwrap();
        hire(&s, "Cy", None, Some(("WA", Some("America/Boise")))).unwrap();
        hire(&s, "Di", Some(s.location_1), Some(("OR", None))).unwrap();
        hire(&s, "Ed", Some(s.location_1), None).unwrap();
        let p = crate::people::get_person(&s.conn, &ctx(HR), bo).unwrap();
        assert_eq!(
            p.jobs[0].remote,
            Some(crate::people::Remote {
                state: "WA".into(),
                time_zone: "America/Los_Angeles".into()
            })
        );
        let t = team_by_state(&s.conn, &ctx(OWNER)).unwrap();
        let wa = t
            .groups
            .iter()
            .find(|g| g.state.as_deref() == Some("WA"))
            .unwrap();
        assert_eq!((wa.people, wa.remote), (2, true));
        assert!(t.groups.iter().any(|g| g.state.as_deref() == Some("OR")));
        let loc = t
            .groups
            .iter()
            .find(|g| g.place_id == Some(s.location_1))
            .unwrap();
        assert!(loc.people >= 1 && !loc.remote);
        assert_eq!(t.remote, 3);
        assert_eq!(t.states, 2);
        // The location manager reads people only at Location 1: Di (remote,
        // belongs to Location 1) and Ed, never the company-wide remote people.
        let m = team_by_state(&s.conn, &ctx(MANAGER)).unwrap();
        assert!(m.groups.iter().all(|g| g.state.as_deref() != Some("WA")));
        assert!(m.groups.iter().any(|g| g.state.as_deref() == Some("OR")));
        assert!(matches!(
            team_by_state(&s.conn, &ctx(access::ANONYMOUS)),
            Err(CoreError::Denied(_))
        ));
        // The payroll work state: the remote job's, else the place's address.
        assert_eq!(
            work_state(&s.conn, bo, s.company_a).unwrap().as_deref(),
            Some("WA")
        );
        s.conn
            .execute(
                "UPDATE node SET address = '1 Main St, Austin, TX 78701' WHERE id = ?1",
                [s.location_1],
            )
            .unwrap();
        let ed: i64 = s
            .conn
            .query_row("SELECT id FROM person WHERE display_name = 'Ed'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(
            work_state(&s.conn, ed, s.location_1).unwrap().as_deref(),
            Some("TX")
        );
        assert_eq!(
            person_work_state(&s.conn, ed, s.company_a)
                .unwrap()
                .as_deref(),
            Some("TX")
        );
    }

    #[test]
    fn addresses_give_their_state() {
        assert_eq!(
            state_from_address("500 Pine St, Suite 300, Seattle, WA 98101"),
            Some("WA")
        );
        assert_eq!(state_from_address("1 Main St, Austin, tx"), Some("TX"));
        assert_eq!(state_from_address("1 Main St, Austin TX 78701"), None);
        assert_eq!(
            state_from_address("PO Box 12, Wa Street, Denver, CO 80202-1234"),
            Some("CO")
        );
        assert_eq!(state_from_address(""), None);
    }
}
