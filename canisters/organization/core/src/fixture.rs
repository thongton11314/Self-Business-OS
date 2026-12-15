//! A small sample organization for tests (generated names only, no real data).

use crate::access::{self, GrantInput, Mode, Role};
use crate::org::{self, Basis, EntityInput, EntityType, NodeKind, UnitInput};
use crate::{test_db, Ctx};
use rusqlite::Connection;

pub const OWNER: &str = "owner-principal";
pub const ADMIN: &str = "admin-principal";
pub const CONTROLLER: &str = "controller-principal";
pub const ACCOUNTANT: &str = "accountant-principal";
pub const HR: &str = "hr-principal";
pub const MANAGER: &str = "manager-principal";
pub const STAFF: &str = "staff-principal";
pub const CPA: &str = "cpa-principal";
pub const STRANGER: &str = "stranger-principal";

pub const NOW: u64 = 1_000_000_000_000;
pub const LATER: u64 = NOW + 365 * 24 * 3600 * 1_000_000_000;

pub fn ctx(actor: &str) -> Ctx {
    Ctx {
        actor: actor.to_string(),
        now_ns: NOW,
    }
}

/// Organization > Company A (head office, Location 1, Location 2), Company B
/// (Location 3), and every role granted once.
pub struct Sample {
    pub conn: Connection,
    pub root: i64,
    pub company_a: i64,
    pub company_b: i64,
    pub head_office_a: i64,
    pub location_1: i64,
    pub location_2: i64,
    pub location_3: i64,
}

fn entity(name: &str) -> EntityInput {
    EntityInput {
        name: name.into(),
        entity_type: EntityType::Company,
        tax_id: Some("12-3456789".into()),
        fiscal_year_start_month: 1,
        basis: Basis::Accrual,
        time_zone: "America/Chicago".into(),
    }
}

fn unit(entity: i64, kind: NodeKind, name: &str) -> UnitInput {
    UnitInput {
        legal_entity_id: entity,
        kind,
        name: name.into(),
        time_zone: "America/Chicago".into(),
        address: None,
    }
}

pub fn give(conn: &Connection, by: &str, who: &str, role: Role, node: i64, mode: Mode) -> i64 {
    // Owners come in only by handover or the first-owner invite (decision 0042),
    // and Admins are added by Admins (0051), so test owners and admins are
    // written directly, as the handover does.
    if matches!(role, Role::Owner | Role::Admin) {
        conn.execute(
            "INSERT INTO access_grant
                 (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by, created_at_ns)
             VALUES (?1, ?6, ?2, ?3, ?4, NULL, ?5, ?4)",
            (who, node, mode.key(), NOW as i64, by, role.key()),
        )
        .unwrap();
        return conn.last_insert_rowid();
    }
    let id = access::grant(
        conn,
        &ctx(by),
        &GrantInput {
            custom_role_id: None,
            principal: who.into(),
            role,
            node_id: node,
            mode,
            valid_from_ns: None,
            valid_to_ns: (role == Role::Cpa).then_some(LATER),
        },
    )
    .unwrap_or_else(|e| panic!("grant {role:?} to {who}: {e}"));
    // Tests run at NOW; skip any 24-hour wait so the grant applies.
    conn.execute(
        "UPDATE access_grant SET valid_from_ns = ?1 WHERE id = ?2 AND valid_from_ns > ?1",
        (NOW as i64, id),
    )
    .unwrap();
    id
}

pub fn sample() -> Sample {
    let conn = test_db();
    let o = ctx(OWNER);
    let root = access::bootstrap_owner(
        &conn,
        &Ctx::system(NOW),
        OWNER,
        "Sample Org",
        "America/Chicago",
    )
    .unwrap();
    let company_a = org::create_legal_entity(&conn, &o, &entity("Company A")).unwrap();
    let company_b = org::create_legal_entity(&conn, &o, &entity("Company B")).unwrap();
    let head_office_a = org::create_unit(
        &conn,
        &o,
        &unit(company_a, NodeKind::HeadOffice, "A head office"),
    )
    .unwrap();
    let location_1 = org::create_unit(
        &conn,
        &o,
        &unit(company_a, NodeKind::Location, "Location 1"),
    )
    .unwrap();
    let location_2 = org::create_unit(
        &conn,
        &o,
        &unit(company_a, NodeKind::Location, "Location 2"),
    )
    .unwrap();
    let location_3 = org::create_unit(
        &conn,
        &o,
        &unit(company_b, NodeKind::Location, "Location 3"),
    )
    .unwrap();
    give(&conn, OWNER, ADMIN, Role::Admin, root, Mode::Operate);
    give(
        &conn,
        ADMIN,
        CONTROLLER,
        Role::FinanceController,
        company_a,
        Mode::Oversee,
    );
    give(
        &conn,
        ADMIN,
        ACCOUNTANT,
        Role::Accountant,
        company_a,
        Mode::Operate,
    );
    give(&conn, ADMIN, HR, Role::HrManager, company_a, Mode::Operate);
    give(
        &conn,
        ADMIN,
        MANAGER,
        Role::LocationManager,
        location_1,
        Mode::Operate,
    );
    give(
        &conn,
        MANAGER,
        STAFF,
        Role::Staff,
        location_1,
        Mode::Operate,
    );
    give(&conn, ADMIN, CPA, Role::Cpa, company_a, Mode::Oversee);
    Sample {
        conn,
        root,
        company_a,
        company_b,
        head_office_a,
        location_1,
        location_2,
        location_3,
    }
}
