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
owner      | root | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.draft ledger.post ledger.approve period.close period.signoff self.service
owner      | A    | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.approve period.signoff
owner      | L1   | org.read org.tax_id.read org.manage access.read access.grant audit.read ledger.read ledger.approve period.signoff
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
    let roles: [(&str, Role, &str, Mode); 7] = [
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
        let principal = if who == "owner" {
            OWNER.to_string()
        } else {
            format!("matrix-{who}")
        };
        for c in cap::ALL {
            let expect = allowed.split_whitespace().any(|k| k == c.key);
            let got = authorize(&s.conn, &ctx(&principal), *c, node(target)).is_ok();
            assert_eq!(got, expect, "{who} at {target}: {}", c.key);
            checked += 1;
        }
    }
    assert_eq!(checked, 8 * 3 * cap::ALL.len());
}
