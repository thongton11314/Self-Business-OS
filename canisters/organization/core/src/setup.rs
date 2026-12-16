//! Guided setup (#74; design doc "Guided setup", mockup board 4): the checklist a
//! new owner works through on Home. Most steps finish on their own from the data
//! (a company exists, a location exists, someone was invited). The owner can skip
//! any step except the first and come back later; a few steps whose feature has
//! not shipped yet can only be skipped. Skips and manual "done" marks are audited.

use crate::access::{self, cap};
use crate::{audit, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// The steps, in the order the checklist shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Companies and holdings, with fiscal year and time zone.
    Entities,
    /// Offices and locations under each company.
    Locations,
    /// Bank accounts (done once any company has one).
    Banks,
    /// Opening balances (done once a company has entered them).
    OpeningBalances,
    /// Invites to managers, accountants and staff.
    Team,
    /// Approval limits per role (suggested limits apply until changed).
    Limits,
    /// Point of sale per location (done once one is connected).
    PointOfSale,
    /// Starting dashboard (arrives with the dashboard builder).
    Dashboard,
}

impl Step {
    pub const ALL: [Step; 8] = [
        Step::Entities,
        Step::Locations,
        Step::Banks,
        Step::OpeningBalances,
        Step::Team,
        Step::Limits,
        Step::PointOfSale,
        Step::Dashboard,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Step::Entities => "entities",
            Step::Locations => "locations",
            Step::Banks => "banks",
            Step::OpeningBalances => "opening_balances",
            Step::Team => "team",
            Step::Limits => "limits",
            Step::PointOfSale => "point_of_sale",
            Step::Dashboard => "dashboard",
        }
    }

    pub fn from_key(k: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|s| s.key() == k)
    }

    /// Whether the screen this step leads to exists in this build. Steps that
    /// aren't available can only be skipped until their feature ships.
    pub fn available(self) -> bool {
        // Bank, Books and Sales have shipped, so their steps lead to them (#527).
        !matches!(self, Step::Dashboard)
    }

    /// Whether the owner can skip it. The first company is the only thing
    /// required up front (design doc "Guided setup").
    pub fn skippable(self) -> bool {
        self != Step::Entities
    }

    /// Whether the owner can mark it done by hand: approval limits start from
    /// the suggested values, so accepting them finishes the step.
    pub fn manual_done(self) -> bool {
        self == Step::Limits
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    NotStarted,
    Done,
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepState {
    pub step: Step,
    pub status: StepStatus,
    pub available: bool,
    pub skippable: bool,
    pub manual_done: bool,
}

/// What the caller can change. `Reopen` removes a skip or a manual done mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepChange {
    Skip,
    MarkDone,
    Reopen,
}

fn root_for(conn: &Connection, ctx: &Ctx, c: access::Cap) -> CoreResult<i64> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    access::authorize(conn, ctx, c, root)?;
    Ok(root)
}

fn exists(conn: &Connection, sql: &str) -> CoreResult<bool> {
    Ok(conn.query_row(&format!("SELECT EXISTS ({sql})"), [], |r| r.get(0))?)
}

/// Whether the data already shows the step finished.
fn done_from_data(conn: &Connection, step: Step) -> CoreResult<bool> {
    match step {
        Step::Entities => exists(
            conn,
            "SELECT 1 FROM node WHERE kind = 'legal_entity' AND status = 'active'",
        ),
        // A remote business needs no locations: its step is the business
        // address on an office, and optional (0056).
        Step::Locations => Ok(exists(
            conn,
            "SELECT 1 FROM node WHERE kind = 'location' AND status = 'active'",
        )? || (crate::work_style::style(conn)?
            == crate::work_style::WorkStyle::Remote
            && exists(
                conn,
                "SELECT 1 FROM node WHERE kind IN ('head_office', 'holding_office')
                     AND status = 'active' AND address IS NOT NULL",
            )?)),
        // Anyone besides the owner was given access, or an invite went out.
        Step::Team => Ok(
            exists(conn, "SELECT 1 FROM access_grant WHERE role <> 'owner'")?
                || exists(conn, "SELECT 1 FROM staff_invite")?,
        ),
        Step::Limits => exists(conn, "SELECT 1 FROM approval_limit"),
        // Any company has a bank account, added by hand, from a file or a feed (#527).
        Step::Banks => exists(conn, "SELECT 1 FROM bank_account WHERE archived = 0"),
        Step::OpeningBalances => exists(conn, "SELECT 1 FROM journal WHERE source = 'opening'"),
        // Square or sales files are connected for a location.
        Step::PointOfSale => exists(conn, "SELECT 1 FROM pos_connection"),
        Step::Dashboard => Ok(false),
    }
}

fn recorded(conn: &Connection, step: Step) -> CoreResult<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT status FROM setup_step WHERE step = ?1",
            [step.key()],
            |r| r.get(0),
        )
        .optional()?)
}

/// Every step with its status, for people who manage the organization. A
/// remote business has no point-of-sale step (0056).
pub fn progress(conn: &Connection, ctx: &Ctx) -> CoreResult<Vec<StepState>> {
    root_for(conn, ctx, cap::ORG_MANAGE)?;
    let remote = crate::work_style::style(conn)? == crate::work_style::WorkStyle::Remote;
    Step::ALL
        .into_iter()
        .filter(|s| !(remote && *s == Step::PointOfSale))
        .map(|step| {
            let status = if done_from_data(conn, step)? {
                StepStatus::Done
            } else {
                match recorded(conn, step)?.as_deref() {
                    Some("done") => StepStatus::Done,
                    Some("skipped") => StepStatus::Skipped,
                    _ => StepStatus::NotStarted,
                }
            };
            Ok(StepState {
                step,
                status,
                available: step.available(),
                skippable: step.skippable(),
                manual_done: step.manual_done(),
            })
        })
        .collect()
}

/// Skips a step, marks it done by hand, or reopens it.
pub fn change(conn: &Connection, ctx: &Ctx, step: Step, change: StepChange) -> CoreResult<()> {
    let root = root_for(conn, ctx, cap::ORG_MANAGE)?;
    let before = recorded(conn, step)?;
    let after = match change {
        StepChange::Skip if !step.skippable() => {
            return Err(CoreError::Invalid(
                "the first company is needed before anything else".into(),
            ))
        }
        StepChange::MarkDone if !step.manual_done() => {
            return Err(CoreError::Invalid(
                "this step finishes on its own once it's set up".into(),
            ))
        }
        StepChange::Skip => Some("skipped"),
        StepChange::MarkDone => Some("done"),
        StepChange::Reopen => None,
    };
    match after {
        Some(status) => conn.execute(
            "INSERT INTO setup_step (step, status, updated_by, updated_at_ns)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (step) DO UPDATE SET status = ?2, updated_by = ?3, updated_at_ns = ?4",
            (step.key(), status, &ctx.actor, ctx.now_ns as i64),
        )?,
        None => conn.execute("DELETE FROM setup_step WHERE step = ?1", [step.key()])?,
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("setup.change")
            .node(root)
            .record(&format!("setup:{}", step.key()))
            .before(before.as_deref().unwrap_or("not_started").as_bytes())
            .after(after.unwrap_or("not_started").as_bytes()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;
    use crate::test_db;

    fn empty_org() -> Connection {
        let conn = test_db();
        access::bootstrap_owner(
            &conn,
            &Ctx::system(NOW),
            OWNER,
            "New Org",
            "America/Chicago",
        )
        .unwrap();
        conn
    }

    fn status(conn: &Connection, ctx: &Ctx, step: Step) -> StepStatus {
        progress(conn, ctx)
            .unwrap()
            .into_iter()
            .find(|x| x.step == step)
            .unwrap()
            .status
    }

    #[test]
    fn steps_finish_from_the_data() {
        let s = sample();
        let o = ctx(OWNER);
        let all = progress(&s.conn, &o).unwrap();
        assert_eq!(all.len(), 8);
        // The sample has companies, locations and staff with grants.
        assert_eq!(status(&s.conn, &o, Step::Entities), StepStatus::Done);
        assert_eq!(status(&s.conn, &o, Step::Locations), StepStatus::Done);
        assert_eq!(status(&s.conn, &o, Step::Team), StepStatus::Done);
        assert_eq!(status(&s.conn, &o, Step::Banks), StepStatus::NotStarted);
        assert!(
            all.iter()
                .find(|x| x.step == Step::Banks)
                .unwrap()
                .available
        );
        assert!(
            !all.iter()
                .find(|x| x.step == Step::Dashboard)
                .unwrap()
                .available
        );
    }

    #[test]
    fn a_bank_account_ticks_the_bank_step_until_none_is_left() {
        use crate::bank::{save_account, set_archived, AccountInput, AccountKind, UnitFrom};
        let s = sample();
        let o = ctx(OWNER);
        change(&s.conn, &o, Step::Banks, StepChange::Skip).unwrap();
        let ledger: i64 = s
            .conn
            .query_row(
                "SELECT id FROM account WHERE legal_entity_id = ?1 AND code = '1000'",
                [s.company_a],
                |r| r.get(0),
            )
            .unwrap();
        let id = save_account(
            &s.conn,
            &o,
            &AccountInput {
                id: None,
                legal_entity_id: s.company_a,
                name: "Operating checking".into(),
                institution: "Sample Bank".into(),
                last4: "1234".into(),
                kind: AccountKind::Checking,
                ledger_account_id: ledger,
                first_unit: Some(UnitFrom {
                    effective_on: "2026-01-01".into(),
                    unit_id: s.location_1,
                }),
            },
        )
        .unwrap();
        // A skipped step that is later done shows as done.
        assert_eq!(status(&s.conn, &o, Step::Banks), StepStatus::Done);
        set_archived(&s.conn, &o, id, true).unwrap();
        assert_eq!(status(&s.conn, &o, Step::Banks), StepStatus::Skipped);
        change(&s.conn, &o, Step::Banks, StepChange::Reopen).unwrap();
        assert_eq!(status(&s.conn, &o, Step::Banks), StepStatus::NotStarted);
    }

    #[test]
    fn a_connected_point_of_sale_ticks_its_step() {
        let s = sample();
        let o = ctx(OWNER);
        assert_eq!(
            status(&s.conn, &o, Step::PointOfSale),
            StepStatus::NotStarted
        );
        s.conn
            .execute(
                "INSERT INTO pos_connection (unit_id, provider, updated_by, updated_at_ns) VALUES (?1, 'file', 'x', 0)",
                [s.location_1],
            )
            .unwrap();
        assert_eq!(status(&s.conn, &o, Step::PointOfSale), StepStatus::Done);
    }

    #[test]
    fn a_new_organization_starts_with_nothing_done() {
        let conn = empty_org();
        let o = ctx(OWNER);
        assert!(progress(&conn, &o)
            .unwrap()
            .iter()
            .all(|x| x.status == StepStatus::NotStarted));
    }

    #[test]
    fn skip_reopen_and_mark_limits_done() {
        let conn = empty_org();
        let o = ctx(OWNER);
        change(&conn, &o, Step::Banks, StepChange::Skip).unwrap();
        assert_eq!(status(&conn, &o, Step::Banks), StepStatus::Skipped);
        change(&conn, &o, Step::Banks, StepChange::Reopen).unwrap();
        assert_eq!(status(&conn, &o, Step::Banks), StepStatus::NotStarted);
        change(&conn, &o, Step::Limits, StepChange::MarkDone).unwrap();
        assert_eq!(status(&conn, &o, Step::Limits), StepStatus::Done);
        let n = audit::count(&conn).unwrap();
        change(&conn, &o, Step::Team, StepChange::Skip).unwrap();
        assert_eq!(
            audit::count(&conn).unwrap(),
            n + 1,
            "every change is audited"
        );
    }

    #[test]
    fn the_first_company_cant_be_skipped_and_data_steps_cant_be_marked_done() {
        let conn = empty_org();
        let o = ctx(OWNER);
        assert!(matches!(
            change(&conn, &o, Step::Entities, StepChange::Skip),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            change(&conn, &o, Step::Locations, StepChange::MarkDone),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn a_remote_business_skips_point_of_sale_and_needs_only_an_address() {
        use crate::work_style::{set, WorkStyle};
        let conn = empty_org();
        let o = ctx(OWNER);
        set(&conn, &o, WorkStyle::Remote).unwrap();
        let all = progress(&conn, &o).unwrap();
        assert_eq!(all.len(), 7);
        assert!(all.iter().all(|x| x.step != Step::PointOfSale));
        assert_eq!(status(&conn, &o, Step::Locations), StepStatus::NotStarted);
        let company = org::create_legal_entity(
            &conn,
            &o,
            &org::EntityInput {
                name: "Remote Co".into(),
                entity_type: org::EntityType::Company,
                tax_id: None,
                fiscal_year_start_month: 1,
                basis: org::Basis::Accrual,
                time_zone: "America/Los_Angeles".into(),
            },
        )
        .unwrap();
        let office = org::create_unit(
            &conn,
            &o,
            &org::UnitInput {
                legal_entity_id: company,
                kind: org::NodeKind::HeadOffice,
                name: "Mailing address".into(),
                time_zone: "America/Los_Angeles".into(),
                address: Some("500 Pine St, Suite 300, Seattle, WA 98101".into()),
            },
        )
        .unwrap();
        assert!(office > 0);
        assert_eq!(status(&conn, &o, Step::Locations), StepStatus::Done);
        set(&conn, &o, WorkStyle::Mixed).unwrap();
        assert_eq!(progress(&conn, &o).unwrap().len(), 8);
        assert_eq!(status(&conn, &o, Step::Locations), StepStatus::NotStarted);
    }

    #[test]
    fn data_beats_a_skip() {
        let s = sample();
        let o = ctx(OWNER);
        change(&s.conn, &o, Step::Locations, StepChange::Skip).unwrap();
        assert_eq!(status(&s.conn, &o, Step::Locations), StepStatus::Done);
    }

    #[test]
    fn only_people_who_manage_the_organization_see_or_change_setup() {
        let s = sample();
        assert!(progress(&s.conn, &ctx(ADMIN)).is_ok());
        let staff = ctx(STAFF);
        assert!(matches!(
            progress(&s.conn, &staff),
            Err(CoreError::Denied(_))
        ));
        assert!(matches!(
            change(&s.conn, &staff, Step::Banks, StepChange::Skip),
            Err(CoreError::Denied(_))
        ));
    }
}
