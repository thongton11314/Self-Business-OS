//! Role-by-capability test matrix (issue #39, design doc "Roles").
//!
//! The expected table below is written by hand from the Roles table, not computed
//! from the code, so a change to a role or to how modes apply fails here until the
//! table is updated on purpose. Each role is granted in its usual mode and place;
//! every capability is checked at the organization, a company and a location.

use crate::access::{authorize, cap, Mode, Role};
use crate::fixture::{ctx, give, sample, OWNER};

/// role | target | allowed capabilities ("-" for none).
const EXPECTED: &str = "
owner-operate | root | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.draft ledger.post ledger.approve period.close period.signoff self.service
owner-operate | A    | org.read org.tax_id.read org.manage access.read access.grant
owner-operate | L1   | org.read org.tax_id.read org.manage access.read access.grant
owner-oversee | root | org.read org.tax_id.read access.read audit.read ledger.read ledger.approve period.signoff
owner-oversee | A    | org.read org.tax_id.read access.read audit.read ledger.read ledger.approve period.signoff
owner-oversee | L1   | org.read org.tax_id.read access.read audit.read ledger.read ledger.approve period.signoff
admin      | root | org.read org.tax_id.read org.manage access.read access.grant
admin      | A    | org.read org.tax_id.read org.manage access.read access.grant
admin      | L1   | org.read org.tax_id.read org.manage access.read access.grant
controller | root | -
controller | A    | org.read org.tax_id.read audit.read ledger.read ledger.approve period.signoff
controller | L1   | org.read org.tax_id.read audit.read ledger.read ledger.approve period.signoff
accountant | root | -
accountant | A    | org.read org.tax_id.read ledger.read ledger.draft ledger.post ledger.approve period.close
accountant | L1   | org.read org.tax_id.read
hr         | root | -
hr         | A    | org.read access.read
hr         | L1   | org.read access.read
manager    | root | -
manager    | A    | -
manager    | L1   | org.read access.read access.grant
staff      | root | -
staff      | A    | -
staff      | L1   | org.read self.service
cpa        | root | -
cpa        | A    | org.read org.tax_id.read audit.read ledger.read
cpa        | L1   | org.read org.tax_id.read audit.read ledger.read
";

#[test]
fn every_role_against_every_capability() {
    let s = sample();
    // Fresh principals so only the grant under test applies.
    // The owner is checked once per mode, so neither mode hides the other.
    let roles: [(&str, Role, &str, Mode); 9] = [
        ("owner-operate", Role::Owner, "root", Mode::Operate),
        ("owner-oversee", Role::Owner, "root", Mode::Oversee),
        ("admin", Role::Admin, "root", Mode::Operate),
        ("controller", Role::FinanceController, "A", Mode::Oversee),
        ("accountant", Role::Accountant, "A", Mode::Operate),
        ("hr", Role::HrManager, "A", Mode::Operate),
        ("manager", Role::LocationManager, "L1", Mode::Operate),
        ("staff", Role::Staff, "L1", Mode::Operate),
        ("cpa", Role::Cpa, "A", Mode::Oversee),
    ];
    let node = |t: &str| match t {
        "root" => s.root,
        "A" => s.company_a,
        "L1" => s.location_1,
        _ => panic!("unknown target {t}"),
    };
    for (name, role, at, mode) in roles {
        give(
            &s.conn,
            OWNER,
            &format!("matrix-{name}"),
            role,
            node(at),
            mode,
        );
    }
    let mut checked = 0;
    for line in EXPECTED.lines().filter(|l| !l.trim().is_empty()) {
        let cols: Vec<&str> = line.split('|').map(str::trim).collect();
        let (who, target, allowed) = (cols[0], cols[1], cols[2]);
        let principal = format!("matrix-{who}");
        for c in cap::ALL {
            let expect = allowed.split_whitespace().any(|k| k == c.key);
            let got = authorize(&s.conn, &ctx(&principal), *c, node(target)).is_ok();
            assert_eq!(got, expect, "{who} at {target}: {}", c.key);
            checked += 1;
        }
    }
    assert_eq!(checked, 9 * 3 * cap::ALL.len());
}

/// Every guarded operation, called by someone with no grant at the target, is
/// denied by the core itself. This fails if an operation loses its guard call,
/// whatever the canister wrapper does (issue #39).
#[test]
fn every_guarded_operation_denies_an_outsider() {
    use crate::access::{self, GrantInput};
    use crate::fixture::{CPA, STAFF, STRANGER};
    use crate::org::{self, Basis, EntityInput, EntityType, NodeKind, NodeUpdate, UnitInput};
    use crate::CoreError;

    let s = sample();
    let staff_grant = access::list_grants(&s.conn, &ctx(OWNER), s.location_1)
        .unwrap()
        .into_iter()
        .find(|g| g.principal == STAFF)
        .unwrap()
        .id;
    // A stranger has no grant anywhere; staff at Location 1 reaching Location 2;
    // a CPA (oversee) trying to change things.
    for who in [STRANGER, STAFF, CPA] {
        let c = ctx(who);
        let target = s.location_2;
        let checks: Vec<(&str, Result<(), CoreError>)> = vec![
            (
                "create_legal_entity",
                org::create_legal_entity(
                    &s.conn,
                    &c,
                    &EntityInput {
                        name: "X".into(),
                        entity_type: EntityType::Company,
                        tax_id: None,
                        fiscal_year_start_month: 1,
                        basis: Basis::Accrual,
                        time_zone: "America/Chicago".into(),
                    },
                )
                .map(|_| ()),
            ),
            (
                "create_unit",
                org::create_unit(
                    &s.conn,
                    &c,
                    &UnitInput {
                        legal_entity_id: s.company_a,
                        kind: NodeKind::Location,
                        name: "X".into(),
                        time_zone: "America/Chicago".into(),
                    },
                )
                .map(|_| ()),
            ),
            (
                "update_node",
                org::update_node(
                    &s.conn,
                    &c,
                    target,
                    &NodeUpdate {
                        name: Some("Renamed".into()),
                        time_zone: None,
                        tax_id: None,
                        fiscal_year_start_month: None,
                        basis: None,
                    },
                ),
            ),
            ("archive_node", org::set_archived(&s.conn, &c, target, true)),
            (
                "grant_access",
                access::grant(
                    &s.conn,
                    &c,
                    &GrantInput {
                        principal: "someone-new".into(),
                        role: Role::Staff,
                        node_id: target,
                        mode: Mode::Operate,
                        valid_from_ns: None,
                        valid_to_ns: None,
                    },
                )
                .map(|_| ()),
            ),
            ("revoke_access", access::revoke(&s.conn, &c, staff_grant)),
            (
                "list_grants",
                access::list_grants(&s.conn, &c, target).map(|_| ()),
            ),
        ];
        for (op, r) in checks {
            assert!(
                matches!(r, Err(CoreError::Denied(_))),
                "{op} by {who} at Location 2: {r:?}"
            );
        }
    }
}
