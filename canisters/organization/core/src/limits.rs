//! Approval limits per company, role and kind of item (#75; design doc "Suggested
//! approval limits", 0003 #7). The canister enforces them: an approver whose
//! limit is under an item's total sends it to the next level. Only the owner
//! changes them, per company; every change is audited.

use crate::access::{self, cap, Role};
use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// What a limit applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    /// Manual journal entries.
    Journal,
    /// Expense claims and vendor bills.
    Expense,
}

impl LimitKind {
    pub const ALL: [LimitKind; 2] = [LimitKind::Journal, LimitKind::Expense];

    pub fn key(self) -> &'static str {
        match self {
            LimitKind::Journal => "journal",
            LimitKind::Expense => "expense",
        }
    }

    /// Roles whose limit can be changed for this kind. The owner always has no
    /// limit; other roles can't approve this kind at all.
    pub fn settable_roles(self) -> &'static [Role] {
        match self {
            LimitKind::Journal => &[Role::FinanceController, Role::Accountant],
            LimitKind::Expense => &[
                Role::FinanceController,
                Role::Accountant,
                Role::LocationManager,
            ],
        }
    }
}

/// The suggested defaults in cents. `None` means no limit.
pub fn default_cents(kind: LimitKind, role: Role) -> Option<i64> {
    match (kind, role) {
        // The owner and Global Admins approve any amount (0086).
        (_, Role::Owner | Role::Admin) => None,
        (LimitKind::Journal, Role::FinanceController) => Some(2_500_000),
        (LimitKind::Journal, Role::Accountant) => Some(500_000),
        (LimitKind::Expense, Role::FinanceController) => Some(1_000_000),
        (LimitKind::Expense, Role::Accountant) => Some(250_000),
        (LimitKind::Expense, Role::LocationManager) => Some(50_000),
        _ => Some(0),
    }
}

/// Largest limit that can be set: $1 billion, the largest journal line.
pub const MAX_LIMIT_CENTS: i64 = crate::ledger::MAX_LINE_CENTS;

/// One role's limit at a company.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    pub kind: LimitKind,
    pub role: Role,
    pub limit_cents: Option<i64>,
    /// True when no one has changed the suggested default.
    pub is_default: bool,
}

/// The limit for `role` at a company (the default unless the owner changed it).
pub fn limit_for(
    conn: &Connection,
    entity: i64,
    kind: LimitKind,
    role: Role,
) -> CoreResult<Option<i64>> {
    if role.is_top() || !kind.settable_roles().contains(&role) {
        return Ok(default_cents(kind, role));
    }
    let row: Option<Option<i64>> = conn
        .query_row(
            "SELECT limit_cents FROM approval_limit
             WHERE legal_entity_id = ?1 AND kind = ?2 AND role = ?3",
            (entity, kind.key(), role.key()),
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.unwrap_or_else(|| default_cents(kind, role)))
}

fn require_company(conn: &Connection, entity: i64) -> CoreResult<()> {
    let kind: Option<String> = conn
        .query_row("SELECT kind FROM node WHERE id = ?1", [entity], |r| {
            r.get(0)
        })
        .optional()?;
    match kind.as_deref() {
        Some("legal_entity") => Ok(()),
        Some(_) => Err(CoreError::Invalid("limits are set per company".into())),
        None => Err(CoreError::NotFound(format!("company {entity}"))),
    }
}

/// Every settable limit at a company, for anyone who can see the company.
pub fn list(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<Vec<Limit>> {
    access::authorize(conn, ctx, cap::ORG_READ, entity)?;
    require_company(conn, entity)?;
    let mut out = Vec::new();
    for kind in LimitKind::ALL {
        for &role in kind.settable_roles() {
            let row: Option<Option<i64>> = conn
                .query_row(
                    "SELECT limit_cents FROM approval_limit
                     WHERE legal_entity_id = ?1 AND kind = ?2 AND role = ?3",
                    (entity, kind.key(), role.key()),
                    |r| r.get(0),
                )
                .optional()?;
            out.push(Limit {
                kind,
                role,
                limit_cents: row.unwrap_or_else(|| default_cents(kind, role)),
                is_default: row.is_none(),
            });
        }
    }
    Ok(out)
}

/// Sets a role's limit at a company. `None` means no limit. Owner only.
pub fn set(
    conn: &Connection,
    ctx: &Ctx,
    entity: i64,
    kind: LimitKind,
    role: Role,
    limit_cents: Option<i64>,
) -> CoreResult<()> {
    access::authorize(conn, ctx, cap::LIMITS_MANAGE, entity)?;
    require_company(conn, entity)?;
    if !kind.settable_roles().contains(&role) {
        return Err(CoreError::Invalid(format!(
            "the {} role has no {} limit to set",
            role.key(),
            kind.key()
        )));
    }
    if limit_cents.is_some_and(|c| !(0..=MAX_LIMIT_CENTS).contains(&c)) {
        return Err(CoreError::Invalid("that limit is out of range".into()));
    }
    let before = limit_for(conn, entity, kind, role)?;
    conn.execute(
        "INSERT INTO approval_limit (legal_entity_id, kind, role, limit_cents, updated_by, updated_at_ns)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (legal_entity_id, kind, role) DO UPDATE SET
             limit_cents = excluded.limit_cents,
             updated_by = excluded.updated_by,
             updated_at_ns = excluded.updated_at_ns",
        (
            entity,
            kind.key(),
            role.key(),
            limit_cents,
            &ctx.actor,
            ctx.now_ns as i64,
        ),
    )?;
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("limits.set")
            .node(entity)
            .record(&format!("limit:{}:{}", kind.key(), role.key()))
            .before(format!("{before:?}").as_bytes())
            .after(format!("{limit_cents:?}").as_bytes()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    fn denied<T: std::fmt::Debug>(r: CoreResult<T>) -> bool {
        matches!(r, Err(CoreError::Denied(_)))
    }

    #[test]
    fn defaults_follow_the_design_doc() {
        let s = sample();
        let l = list(&s.conn, &ctx(OWNER), s.company_a).unwrap();
        let get = |k, r| {
            l.iter()
                .find(|x| x.kind == k && x.role == r)
                .unwrap()
                .clone()
        };
        assert_eq!(
            get(LimitKind::Journal, Role::Accountant).limit_cents,
            Some(500_000)
        );
        assert_eq!(
            get(LimitKind::Journal, Role::FinanceController).limit_cents,
            Some(2_500_000)
        );
        assert_eq!(
            get(LimitKind::Expense, Role::LocationManager).limit_cents,
            Some(50_000)
        );
        assert_eq!(
            get(LimitKind::Expense, Role::Accountant).limit_cents,
            Some(250_000)
        );
        assert_eq!(
            get(LimitKind::Expense, Role::FinanceController).limit_cents,
            Some(1_000_000)
        );
        assert!(l.iter().all(|x| x.is_default));
        assert_eq!(
            limit_for(&s.conn, s.company_a, LimitKind::Journal, Role::Owner).unwrap(),
            None
        );
    }

    #[test]
    fn only_the_owner_changes_limits_and_it_is_audited() {
        let s = sample();
        for who in [ACCOUNTANT, CONTROLLER, MANAGER] {
            assert!(denied(set(
                &s.conn,
                &ctx(who),
                s.company_a,
                LimitKind::Journal,
                Role::Accountant,
                Some(1)
            )));
        }
        let before = audit::count(&s.conn).unwrap();
        set(
            &s.conn,
            &ctx(OWNER),
            s.company_a,
            LimitKind::Journal,
            Role::Accountant,
            Some(100_000),
        )
        .unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), before + 1);
        assert_eq!(
            limit_for(&s.conn, s.company_a, LimitKind::Journal, Role::Accountant).unwrap(),
            Some(100_000)
        );
        // Per company: Company B keeps the default.
        assert_eq!(
            limit_for(&s.conn, s.company_b, LimitKind::Journal, Role::Accountant).unwrap(),
            Some(500_000)
        );
        set(
            &s.conn,
            &ctx(OWNER),
            s.company_a,
            LimitKind::Journal,
            Role::Accountant,
            None,
        )
        .unwrap();
        assert_eq!(
            limit_for(&s.conn, s.company_a, LimitKind::Journal, Role::Accountant).unwrap(),
            None
        );
    }

    #[test]
    fn bad_limits_are_refused() {
        let s = sample();
        let o = ctx(OWNER);
        assert!(set(
            &s.conn,
            &o,
            s.company_a,
            LimitKind::Journal,
            Role::Staff,
            Some(1)
        )
        .is_err());
        assert!(set(
            &s.conn,
            &o,
            s.company_a,
            LimitKind::Journal,
            Role::LocationManager,
            Some(1)
        )
        .is_err());
        assert!(set(
            &s.conn,
            &o,
            s.company_a,
            LimitKind::Journal,
            Role::Accountant,
            Some(-1)
        )
        .is_err());
        assert!(set(
            &s.conn,
            &o,
            s.company_a,
            LimitKind::Journal,
            Role::Accountant,
            Some(MAX_LIMIT_CENTS + 1)
        )
        .is_err());
        assert!(set(
            &s.conn,
            &o,
            s.location_1,
            LimitKind::Journal,
            Role::Accountant,
            Some(1)
        )
        .is_err());
    }
}
