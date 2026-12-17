//! Access: roles, grants and the central guard (design doc "Access model", "Roles";
//! decisions 0003 #4 to #7).
//!
//! A grant places a role on one node as **operate** (do the work, exact node only)
//! or **oversee** (read and review the node and everything under it). Every public
//! canister method calls [`authorize`] first; deny is the default.

use crate::{audit, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

/// The anonymous principal. Never granted anything.
pub const ANONYMOUS: &str = "2vxsx-fae";

/// What kind of thing a capability lets you do, which decides how modes apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// See data. Operate: exact node. Oversee: node and everything under it.
    Read,
    /// Approve, sign off, request corrections. Same reach as Read.
    Review,
    /// Create and change records. Operate only, exact node.
    Operate,
    /// Settings over a part of the organization (companies, locations, people).
    /// Operate only, node and everything under it.
    Manage,
    /// See the structure, settings and people of a place and everything under it,
    /// in either mode (an admin operating the organization must see its locations).
    Browse,
}

/// A named permission, such as `ledger.post`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cap {
    pub key: &'static str,
    pub kind: Kind,
}

/// Every capability. Modules add theirs here as they arrive.
pub mod cap {
    use super::{Cap, Kind::*};
    pub const ORG_READ: Cap = Cap {
        key: "org.read",
        kind: Browse,
    };
    pub const ORG_TAX_ID_READ: Cap = Cap {
        key: "org.tax_id.read",
        kind: Browse,
    };
    pub const ORG_MANAGE: Cap = Cap {
        key: "org.manage",
        kind: Manage,
    };
    pub const ACCESS_READ: Cap = Cap {
        key: "access.read",
        kind: Browse,
    };
    pub const ACCESS_GRANT: Cap = Cap {
        key: "access.grant",
        kind: Manage,
    };
    pub const AUDIT_READ: Cap = Cap {
        key: "audit.read",
        kind: Read,
    };
    pub const LEDGER_READ: Cap = Cap {
        key: "ledger.read",
        kind: Read,
    };
    pub const LEDGER_DRAFT: Cap = Cap {
        key: "ledger.draft",
        kind: Operate,
    };
    pub const LEDGER_POST: Cap = Cap {
        key: "ledger.post",
        kind: Operate,
    };
    pub const LEDGER_APPROVE: Cap = Cap {
        key: "ledger.approve",
        kind: Review,
    };
    pub const PERIOD_CLOSE: Cap = Cap {
        key: "period.close",
        kind: Operate,
    };
    pub const PERIOD_SIGNOFF: Cap = Cap {
        key: "period.signoff",
        kind: Review,
    };
    /// Statements for one place, without the ledger behind them: a location
    /// manager's own location (#97).
    pub const REPORTS_READ: Cap = Cap {
        key: "reports.read",
        kind: Read,
    };
    /// Reopen a hard-closed month (owner only, 24-hour wait; #95).
    pub const PERIOD_REOPEN: Cap = Cap {
        key: "period.reopen",
        kind: Review,
    };
    /// Approval limits per company (owner only, design doc "Suggested approval limits").
    pub const LIMITS_MANAGE: Cap = Cap {
        key: "limits.manage",
        kind: Manage,
    };
    pub const SELF_SERVICE: Cap = Cap {
        key: "self.service",
        kind: Operate,
    };
    /// Connect, test and disconnect outside services (#70).
    pub const INTEGRATIONS_MANAGE: Cap = Cap {
        key: "integrations.manage",
        kind: Manage,
    };
    /// Where the owner's alerts go; owner only, so an admin can't redirect them.
    pub const OWNER_ALERTS: Cap = Cap {
        key: "owner.alerts",
        kind: Manage,
    };

    /// Loans and past-year totals: money data, owner only (decision 0013).
    pub const FINANCE_PLAN: Cap = Cap {
        key: "finance.plan",
        kind: Manage,
    };

    /// The team directory and job records (#76): HR, location managers (their
    /// location) and admins.
    pub const PEOPLE_READ: Cap = Cap {
        key: "people.read",
        kind: Browse,
    };
    /// Personal fields (legal name, emergency contact): HR and the person only.
    pub const PEOPLE_PERSONAL_READ: Cap = Cap {
        key: "people.personal.read",
        kind: Browse,
    };
    /// Add people and change job records: HR, per company.
    pub const PEOPLE_MANAGE: Cap = Cap {
        key: "people.manage",
        kind: Manage,
    };
    /// Open hire requests and record someone's last day (#77): HR, and location
    /// managers at their location. HR or the owner approves a hire.
    pub const PEOPLE_STAFFING: Cap = Cap {
        key: "people.staffing",
        kind: Manage,
    };
    /// Bank accounts and the bank inbox (#87): read, and operate (accountants).
    pub const BANK_READ: Cap = Cap {
        key: "bank.read",
        kind: Read,
    };
    pub const BANK_OPERATE: Cap = Cap {
        key: "bank.operate",
        kind: Operate,
    };
    /// Sales from the point of sale (#90): read at a place, its company or the
    /// organization; connect a location's point of sale (owner and admins).
    pub const SALES_READ: Cap = Cap {
        key: "sales.read",
        kind: Read,
    };
    pub const SALES_CONNECT: Cap = Cap {
        key: "sales.connect",
        kind: Manage,
    };
    /// Import a point-of-sale file for a location without Square (#91):
    /// location managers at their place, accountants at their company.
    pub const SALES_IMPORT: Cap = Cap {
        key: "sales.import",
        kind: Operate,
    };
    /// Customer records (#93): first name, last initial and visits (staff and
    /// up); full contact details, each view logged (managers and the owner);
    /// edit, consent, export and delete on request (managers and the owner).
    pub const CUSTOMERS_READ: Cap = Cap {
        key: "customers.read",
        kind: Read,
    };
    pub const CUSTOMERS_CONTACT: Cap = Cap {
        key: "customers.contact",
        kind: Read,
    };
    pub const CUSTOMERS_MANAGE: Cap = Cap {
        key: "customers.manage",
        kind: Operate,
    };

    /// See time entries and who is clocked in (#81): managers at their location,
    /// HR at their company.
    pub const TIME_READ: Cap = Cap {
        key: "time.read",
        kind: Browse,
    };
    /// Fix someone's clock times (a forgotten clock-out): location managers.
    pub const TIME_MANAGE: Cap = Cap {
        key: "time.manage",
        kind: Manage,
    };

    /// Approve or send back weekly timesheets (#82): location managers.
    pub const TIME_APPROVE: Cap = Cap {
        key: "time.approve",
        kind: Review,
    };
    /// Approve a timesheet with more than 10 hours of overtime: the owner only.
    /// See and send back other people's expense claims at a location or its
    /// company (#83); approving within limits comes with #85.
    pub const CLAIMS_REVIEW: Cap = Cap {
        key: "claims.review",
        kind: Review,
    };
    /// Approve and post vendor bills within one's expense limit, never one's
    /// own (#84, maker-checker).
    pub const BILLS_APPROVE: Cap = Cap {
        key: "bills.approve",
        kind: Review,
    };
    pub const TIME_APPROVE_OVERTIME: Cap = Cap {
        key: "time.approve_overtime",
        kind: Review,
    };
    /// Approve a client invoice credit or write-off over the accountant's $500
    /// (owner only, design doc "Suggested approval limits"; #86).
    pub const INVOICE_CREDIT_APPROVE: Cap = Cap {
        key: "invoice.credit_approve",
        kind: Review,
    };

    /// Share a company's files by expiring link (#80): accountant, owner, CPA.
    pub const FILES_SHARE: Cap = Cap {
        key: "files.share",
        kind: Review,
    };

    /// Cash drawers (#92): set up a location's drawer, take paid-outs and close
    /// it with a blind count (location managers and the owner).
    pub const CASH_OPERATE: Cap = Cap {
        key: "cash.operate",
        kind: Operate,
    };
    /// Review a close more than $10 off, and reopen a close (the owner and
    /// finance controllers).
    pub const CASH_REVIEW: Cap = Cap {
        key: "cash.review",
        kind: Review,
    };

    /// See pay periods: hours, overtime and tips per person (#259; the owner and
    /// HR managers).
    pub const PAYROLL_READ: Cap = Cap {
        key: "payroll.read",
        kind: Read,
    };
    /// Approve a pay period and export it for the payroll provider (the owner).
    pub const PAYROLL_APPROVE: Cap = Cap {
        key: "payroll.approve",
        kind: Review,
    };

    /// Draft a budget for an office or location and everything under the
    /// grant (#311): location managers and finance.
    pub const BUDGET_DRAFT: Cap = Cap {
        key: "budget.draft",
        kind: Manage,
    };
    /// Approve or send back a budget (the owner).
    pub const BUDGET_APPROVE: Cap = Cap {
        key: "budget.approve",
        kind: Review,
    };
    /// Build, save and compare what-if scenarios (#314): the owner and the
    /// finance controller. Scenarios never change the books.
    pub const SCENARIO_PLAN: Cap = Cap {
        key: "scenario.plan",
        kind: Review,
    };

    pub const ALL: &[Cap] = &[
        ORG_READ,
        ORG_TAX_ID_READ,
        ORG_MANAGE,
        ACCESS_READ,
        ACCESS_GRANT,
        AUDIT_READ,
        LEDGER_READ,
        LEDGER_DRAFT,
        LEDGER_POST,
        LEDGER_APPROVE,
        PERIOD_CLOSE,
        PERIOD_SIGNOFF,
        PERIOD_REOPEN,
        REPORTS_READ,
        LIMITS_MANAGE,
        SELF_SERVICE,
        INTEGRATIONS_MANAGE,
        OWNER_ALERTS,
        FINANCE_PLAN,
        PEOPLE_READ,
        PEOPLE_PERSONAL_READ,
        PEOPLE_MANAGE,
        PEOPLE_STAFFING,
        BANK_READ,
        BANK_OPERATE,
        SALES_READ,
        SALES_CONNECT,
        SALES_IMPORT,
        CUSTOMERS_READ,
        CUSTOMERS_CONTACT,
        CUSTOMERS_MANAGE,
        TIME_READ,
        TIME_MANAGE,
        TIME_APPROVE,
        TIME_APPROVE_OVERTIME,
        INVOICE_CREDIT_APPROVE,
        CLAIMS_REVIEW,
        BILLS_APPROVE,
        FILES_SHARE,
        CASH_OPERATE,
        CASH_REVIEW,
        PAYROLL_READ,
        PAYROLL_APPROVE,
        BUDGET_DRAFT,
        BUDGET_APPROVE,
        SCENARIO_PLAN,
    ];
}

/// The eight built-in roles (design doc "Roles").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Owner,
    Admin,
    FinanceController,
    Accountant,
    HrManager,
    LocationManager,
    Staff,
    Cpa,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Operate,
    Oversee,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Operate => "operate",
            Mode::Oversee => "oversee",
        }
    }
    pub fn from_key(k: &str) -> Option<Self> {
        match k {
            "operate" => Some(Mode::Operate),
            "oversee" => Some(Mode::Oversee),
            _ => None,
        }
    }
}

impl Role {
    pub const ALL: [Role; 8] = [
        Role::Owner,
        Role::Admin,
        Role::FinanceController,
        Role::Accountant,
        Role::HrManager,
        Role::LocationManager,
        Role::Staff,
        Role::Cpa,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Admin => "admin",
            Role::FinanceController => "finance_controller",
            Role::Accountant => "accountant",
            Role::HrManager => "hr_manager",
            Role::LocationManager => "location_manager",
            Role::Staff => "staff",
            Role::Cpa => "cpa",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Role::ALL.into_iter().find(|r| r.key() == k)
    }

    /// Capabilities the role carries. Global Admin is the top role and holds
    /// every Owner permission, money included (decision 0086).
    pub fn caps(self) -> &'static [Cap] {
        use cap::*;
        match self {
            Role::Owner | Role::Admin => cap::ALL,
            // No tax ids: admin, accountant, owner and CPA only (#67).
            Role::FinanceController => &[
                ORG_READ,
                LEDGER_READ,
                LEDGER_APPROVE,
                PERIOD_SIGNOFF,
                AUDIT_READ,
                BANK_READ,
                SALES_READ,
                CLAIMS_REVIEW,
                BILLS_APPROVE,
                CASH_REVIEW,
                SCENARIO_PLAN,
            ],
            Role::Accountant => &[
                ORG_READ,
                ORG_TAX_ID_READ,
                LEDGER_READ,
                LEDGER_DRAFT,
                LEDGER_POST,
                LEDGER_APPROVE,
                PERIOD_CLOSE,
                BANK_READ,
                BANK_OPERATE,
                SALES_READ,
                CLAIMS_REVIEW,
                BILLS_APPROVE,
                FILES_SHARE,
                SALES_IMPORT,
                BUDGET_DRAFT,
            ],
            Role::HrManager => &[
                ORG_READ,
                ACCESS_READ,
                PEOPLE_READ,
                PEOPLE_PERSONAL_READ,
                PEOPLE_MANAGE,
                PEOPLE_STAFFING,
                TIME_READ,
                PAYROLL_READ,
            ],
            Role::LocationManager => &[
                ORG_READ,
                ACCESS_READ,
                ACCESS_GRANT,
                REPORTS_READ,
                PEOPLE_READ,
                PEOPLE_STAFFING,
                SALES_READ,
                SALES_IMPORT,
                CUSTOMERS_READ,
                CUSTOMERS_CONTACT,
                CUSTOMERS_MANAGE,
                TIME_READ,
                TIME_MANAGE,
                TIME_APPROVE,
                CLAIMS_REVIEW,
                BILLS_APPROVE,
                CASH_OPERATE,
                BUDGET_DRAFT,
            ],
            Role::Staff => &[ORG_READ, SELF_SERVICE, CUSTOMERS_READ],
            Role::Cpa => &[
                ORG_READ,
                ORG_TAX_ID_READ,
                LEDGER_READ,
                AUDIT_READ,
                BANK_READ,
                FILES_SHARE,
            ],
        }
    }

    pub fn has(self, c: Cap) -> bool {
        self.caps().iter().any(|x| x.key == c.key)
    }

    /// Owner or Global Admin: the roles that hold the owner's powers (0086).
    pub fn is_top(self) -> bool {
        matches!(self, Role::Owner | Role::Admin)
    }

    /// Roles this role may hand out (with `access.grant`). Admins sit above
    /// owners for access (decision 0051): they give Admin too, and an owner gives
    /// Admin only while the organization has no Admin (`check_admin_rule`). Owner
    /// comes only by the handover or a co-owner offer; a location manager adds
    /// staff at their own location.
    pub fn may_assign(self, other: Role) -> bool {
        match self {
            Role::Owner => true,
            Role::Admin => other != Role::Owner,
            Role::LocationManager => other == Role::Staff,
            _ => false,
        }
    }

    /// Modes allowed for the role (design doc "Roles" table).
    pub fn allows_mode(self, mode: Mode) -> bool {
        match self {
            Role::Owner => true,
            Role::FinanceController | Role::Cpa => mode == Mode::Oversee,
            _ => mode == Mode::Operate,
        }
    }
}

/// Does grant `g` give `c` at the target with these ancestors (target first)?
/// [`mode_covers`], plus one owner rule (#435, decision 0054): an owner's
/// operating grant works the bank inbox (`bank.operate`) of every company below
/// it, so in a company with one accountant the owner can be the second person
/// on an imported statement (#211). Every other Operate capability stays exact.
///
/// A Global Admin grant is given in operate mode only, but stands for both of
/// the owner's grants (oversee and operate), so it covers what either mode
/// would (decision 0086).
pub fn grant_covers(g: &Grant, c: Cap, ancestors_of_target: &[i64]) -> bool {
    mode_covers(g.mode, c, g.node_id, ancestors_of_target)
        || (g.role == Role::Admin && mode_covers(Mode::Oversee, c, g.node_id, ancestors_of_target))
        || (g.role.is_top()
            && g.mode == Mode::Operate
            && c.key == cap::BANK_OPERATE.key
            && ancestors_of_target.contains(&g.node_id))
}

thread_local! {
    /// (owner, company) pairs whose bank-inbox step is running (#435).
    static OWNER_BANK_STEP: std::cell::RefCell<Vec<(String, i64)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// While alive, the owner's bank-inbox step at one company may post the
/// payment, deposit or category it files. Ends when dropped, so the owner never
/// gets `ledger.post` in a company's books outside that step.
#[must_use]
pub struct BankStep(Option<(String, i64)>);

impl Drop for BankStep {
    fn drop(&mut self) {
        if let Some(e) = self.0.take() {
            OWNER_BANK_STEP.with(|s| {
                let mut v = s.borrow_mut();
                if let Some(i) = v.iter().rposition(|x| *x == e) {
                    v.remove(i);
                }
            });
        }
    }
}

/// Authorizes a bank-inbox step that posts (match, categorize, transfer, rule)
/// at `entity`: `bank.operate` and `ledger.post`. Accountants hold both. The
/// owner holds `bank.operate` everywhere but oversees the books, so for them the
/// posting is allowed only for the step's own entries, like an approval the
/// owner already gave (`ledger::post_approved_journal`).
pub fn bank_step(conn: &Connection, ctx: &Ctx, entity: i64) -> CoreResult<BankStep> {
    authorize(conn, ctx, cap::BANK_OPERATE, entity)?;
    match authorize(conn, ctx, cap::LEDGER_POST, entity) {
        Ok(_) => Ok(BankStep(None)),
        Err(e) => {
            let anc = ancestors(conn, entity)?;
            let owner = active_grants(conn, &ctx.actor, ctx.now_ns)?
                .iter()
                .any(|g| g.role.is_top() && g.mode == Mode::Operate && anc.contains(&g.node_id));
            if !owner {
                return Err(e);
            }
            let entry = (ctx.actor.clone(), entity);
            OWNER_BANK_STEP.with(|s| s.borrow_mut().push(entry.clone()));
            Ok(BankStep(Some(entry)))
        }
    }
}

/// The owner's grant posts inside a running [`bank_step`] at the target's company.
fn in_bank_step(actor: &str, g: &Grant, c: Cap, anc: &[i64]) -> bool {
    g.role.is_top()
        && g.mode == Mode::Operate
        && (c.key == cap::LEDGER_POST.key || c.key == cap::LEDGER_DRAFT.key)
        && anc.contains(&g.node_id)
        && OWNER_BANK_STEP.with(|s| {
            s.borrow()
                .iter()
                .any(|(a, e)| a == actor && anc.contains(e))
        })
}

/// Does a grant of `mode` at `grant_node` give `cap` at `target`, given the
/// target's ancestors (target first, root last)?
pub fn mode_covers(mode: Mode, cap: Cap, grant_node: i64, ancestors_of_target: &[i64]) -> bool {
    let exact = ancestors_of_target.first() == Some(&grant_node);
    let subtree = ancestors_of_target.contains(&grant_node);
    match (mode, cap.kind) {
        (Mode::Operate, Kind::Read | Kind::Review | Kind::Operate) => exact,
        (Mode::Operate, Kind::Manage) => subtree,
        (_, Kind::Browse) => subtree,
        (Mode::Oversee, Kind::Read | Kind::Review) => subtree,
        (Mode::Oversee, Kind::Operate | Kind::Manage) => false,
    }
}

/// The node and its ancestors, nearest first. Empty if the node does not exist.
pub fn ancestors(conn: &Connection, node_id: i64) -> CoreResult<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE up(id, parent_id, depth) AS (
             SELECT id, parent_id, 0 FROM node WHERE id = ?1
             UNION ALL
             SELECT n.id, n.parent_id, up.depth + 1 FROM node n JOIN up ON n.id = up.parent_id
         )
         SELECT id FROM up ORDER BY depth",
    )?;
    let mut ids = stmt
        .query_map([node_id], |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    // A location in a region or district (#315) also sits under that group and
    // the groups above it, after its own chain: oversee there reaches it, and
    // "exact" (the first id) is still the place itself.
    if ids.is_empty() {
        return Ok(ids);
    }
    let mut group: Option<i64> = conn
        .prepare_cached("SELECT group_id FROM group_member WHERE unit_id = ?1")?
        .query_row([node_id], |r| r.get(0))
        .optional()?;
    while let Some(g) = group {
        if ids.contains(&g) {
            break;
        }
        ids.push(g);
        group = conn
            .prepare_cached(
                "SELECT parent_id FROM node WHERE id = ?1 AND kind IN ('region', 'district')",
            )?
            .query_row([g], |r| r.get::<_, Option<i64>>(0))
            .optional()?
            .flatten();
    }
    Ok(ids)
}

/// One grant row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub id: i64,
    pub principal: String,
    pub role: Role,
    pub node_id: i64,
    pub mode: Mode,
    pub valid_from_ns: u64,
    pub valid_to_ns: Option<u64>,
    /// The custom role this grant gives, copied from `role` (#242).
    pub custom_role_id: Option<i64>,
    /// What the grant allows now: the role's defaults with any changes an admin or
    /// the owner made (#242). Set when grants are loaded.
    pub caps: Vec<Cap>,
}

impl Grant {
    /// Does this grant's role carry `c` (defaults plus changes)?
    pub fn has(&self, c: Cap) -> bool {
        self.caps.iter().any(|x| x.key == c.key)
    }
}

fn row_to_grant(r: &rusqlite::Row<'_>) -> rusqlite::Result<Option<Grant>> {
    let role: String = r.get(2)?;
    let mode: String = r.get(4)?;
    let (Some(role), Some(mode)) = (Role::from_key(&role), Mode::from_key(&mode)) else {
        return Ok(None); // unknown role key from a newer version: grants nothing
    };
    Ok(Some(Grant {
        id: r.get(0)?,
        principal: r.get(1)?,
        role,
        node_id: r.get(3)?,
        mode,
        valid_from_ns: r.get::<_, i64>(5)? as u64,
        valid_to_ns: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
        custom_role_id: r.get(7)?,
        caps: role.caps().to_vec(),
    }))
}

const GRANT_COLUMNS: &str =
    "id, principal, role, node_id, mode, valid_from_ns, valid_to_ns, custom_role_id FROM access_grant";

/// Loads grant rows and applies role changes in force at `now_ns` (#242).
fn load_grants<P: rusqlite::Params>(
    conn: &Connection,
    sql: &str,
    params: P,
    now_ns: u64,
) -> CoreResult<Vec<Grant>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(params, row_to_grant)?;
    let mut out = Vec::new();
    for g in rows {
        if let Some(mut g) = g? {
            g.caps = crate::roles::effective_caps(conn, g.role, g.custom_role_id, now_ns)?;
            out.push(g);
        }
    }
    Ok(out)
}

/// Grants in force for `principal` at `now_ns`: started, not ended, not revoked.
pub fn active_grants(conn: &Connection, principal: &str, now_ns: u64) -> CoreResult<Vec<Grant>> {
    load_grants(
        conn,
        &format!(
            "SELECT {GRANT_COLUMNS}
             WHERE principal = ?1 AND revoked_at_ns IS NULL
               AND valid_from_ns <= ?2 AND (valid_to_ns IS NULL OR valid_to_ns > ?2)
             ORDER BY id"
        ),
        (principal, now_ns as i64),
        now_ns,
    )
}

/// Every grant in force at `now_ns`, for anyone (decision 0083 counts who can
/// work a company's books).
pub fn all_active_grants(conn: &Connection, now_ns: u64) -> CoreResult<Vec<Grant>> {
    load_grants(
        conn,
        &format!(
            "SELECT {GRANT_COLUMNS}
             WHERE revoked_at_ns IS NULL
               AND valid_from_ns <= ?1 AND (valid_to_ns IS NULL OR valid_to_ns > ?1)
             ORDER BY id"
        ),
        [now_ns as i64],
        now_ns,
    )
}

/// Grants `principal` holds now or that start later: not revoked, not ended.
pub fn current_and_future_grants(
    conn: &Connection,
    principal: &str,
    now_ns: u64,
) -> CoreResult<Vec<Grant>> {
    load_grants(
        conn,
        &format!(
            "SELECT {GRANT_COLUMNS}
             WHERE principal = ?1 AND revoked_at_ns IS NULL
               AND (valid_to_ns IS NULL OR valid_to_ns > ?2)
             ORDER BY id"
        ),
        (principal, now_ns as i64),
        now_ns,
    )
}

/// The central guard. Returns the grant that allows `cap` at `node_id` for the
/// caller, or `Denied`. Every public method calls this (or a wrapper) first.
pub fn authorize(conn: &Connection, ctx: &Ctx, c: Cap, node_id: i64) -> CoreResult<Grant> {
    if ctx.actor == ANONYMOUS || ctx.actor == audit::SYSTEM_ACTOR {
        return Err(CoreError::Denied(format!(
            "{} needs a signed-in user",
            c.key
        )));
    }
    let anc = ancestors(conn, node_id)?;
    if anc.is_empty() {
        return Err(CoreError::Denied(format!("{} at an unknown place", c.key)));
    }
    let grants = active_grants(conn, &ctx.actor, ctx.now_ns)?;
    if let Some(g) = grants
        .iter()
        .find(|g| g.has(c) && (grant_covers(g, c, &anc) || in_bank_step(&ctx.actor, g, c, &anc)))
    {
        return Ok(g.clone());
    }
    // Decision 0083: an owner who is the only person on a company's books may
    // draft its journals, then approve them as a marked self-approval.
    if c.key == cap::LEDGER_DRAFT.key {
        if let Some(g) = grants
            .iter()
            .find(|g| g.role.is_top() && g.mode == Mode::Operate && anc.contains(&g.node_id))
        {
            if crate::self_approval::is_sole_bookkeeper(conn, ctx, node_id)? {
                return Ok(g.clone());
            }
        }
    }
    Err(CoreError::Denied(format!("{} at node {node_id}", c.key)))
}

/// True if one of `grants` gives `c` at a node with these ancestors (nearest
/// first). For lists: load the caller's grants once, then check each row.
pub fn grants_allow(grants: &[Grant], c: Cap, ancestors_of_target: &[i64]) -> bool {
    !ancestors_of_target.is_empty()
        && grants
            .iter()
            .any(|g| g.has(c) && grant_covers(g, c, ancestors_of_target))
}

/// True if the caller holds `cap` at `node_id` (no audit; for filtering lists).
pub fn allows(conn: &Connection, ctx: &Ctx, c: Cap, node_id: i64) -> bool {
    authorize(conn, ctx, c, node_id).is_ok()
}

/// One refused-call audit row per caller and method in this window.
pub const DENIED_AUDIT_GAP_NS: u64 = 60 * 1_000_000_000;

/// Records a denied action. Call it outside the failed transaction so the denial
/// is kept even though the change was rolled back.
pub fn audit_denied(conn: &Connection, ctx: &Ctx, action: &str, node_id: Option<i64>) {
    // At most one refused-call row per caller and method a minute (#200), so a
    // script retrying a refused call can't grow the log without bound.
    let recent: rusqlite::Result<i64> = conn.query_row(
        "SELECT count(*) FROM audit_event WHERE actor = ?1 AND at_ns > ?2
             AND action = ?3 AND outcome = 'denied'",
        rusqlite::params![
            &ctx.actor,
            ctx.now_ns.saturating_sub(DENIED_AUDIT_GAP_NS) as i64,
            action
        ],
        |r| r.get(0),
    );
    if matches!(recent, Ok(n) if n > 0) {
        return;
    }
    let mut ev = audit::Event::denied(action);
    ev.node_id = node_id;
    // A failure to audit must not hide the denial from the caller.
    let _ = audit::record(conn, ctx, &ev);
}

/// Request to give someone a role at a place.
#[derive(Clone, Debug)]
pub struct GrantInput {
    pub principal: String,
    pub role: Role,
    pub node_id: i64,
    pub mode: Mode,
    pub valid_from_ns: Option<u64>,
    pub valid_to_ns: Option<u64>,
    /// A custom role copied from `role` (#242); `role` must be its built-in role.
    pub custom_role_id: Option<i64>,
}

fn grant_digest(input: &GrantInput) -> Vec<u8> {
    let custom = input
        .custom_role_id
        .map(|c| format!("|custom:{c}"))
        .unwrap_or_default();
    format!(
        "{}|{}|{}|{}|{:?}{custom}",
        input.principal,
        input.role.key(),
        input.node_id,
        input.mode.key(),
        input.valid_to_ns
    )
    .into_bytes()
}

fn node_is_active(conn: &Connection, node_id: i64) -> CoreResult<bool> {
    let status: Option<String> = conn
        .query_row("SELECT status FROM node WHERE id = ?1", [node_id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(status.as_deref() == Some("active"))
}

/// Checks that the caller may hand out `role` at `node_id`: holds `access.grant`
/// there through a role that may assign it (delegation rule, 0003 #6).
pub fn check_delegation(conn: &Connection, ctx: &Ctx, role: Role, node_id: i64) -> CoreResult<()> {
    let anc = ancestors(conn, node_id)?;
    let ok = active_grants(conn, &ctx.actor, ctx.now_ns)?
        .into_iter()
        .any(|g| {
            g.has(cap::ACCESS_GRANT)
                && g.role.may_assign(role)
                && mode_covers(g.mode, cap::ACCESS_GRANT, g.node_id, &anc)
                // A location manager hands out access at their own location only.
                && (g.role != Role::LocationManager || g.node_id == node_id)
        });
    if ok {
        Ok(())
    } else {
        Err(CoreError::Denied(format!(
            "you cannot give the {} role here",
            role.key()
        )))
    }
}

/// High-risk changes wait this long before they take effect, so the owner can
/// cancel them (0003 #9).
pub const HIGH_RISK_DELAY_NS: u64 = 24 * 60 * 60 * 1_000_000_000;

/// Admin and Owner grants are high-risk: they start 24 hours after they are made
/// at the earliest, and can be cancelled (revoked) until then. The owner's
/// direct grants are the exception (0063).
pub fn is_delayed(role: Role) -> bool {
    matches!(role, Role::Owner | Role::Admin)
}

/// Roles that open private HR details or post to the books. Given by anyone but
/// the owner, they wait 24 hours like Admin grants (decision 0028 #2, #198).
/// Judged on the role as changed (#242), and on what it will carry once changes
/// still waiting their 24 hours take effect.
pub fn is_sensitive(
    conn: &Connection,
    role: Role,
    custom_role_id: Option<i64>,
    now_ns: u64,
) -> CoreResult<bool> {
    let sensitive = |caps: &[Cap]| {
        caps.iter()
            .any(|c| c.key == cap::PEOPLE_PERSONAL_READ.key || c.key == cap::LEDGER_POST.key)
    };
    let later = now_ns.saturating_add(HIGH_RISK_DELAY_NS);
    Ok(sensitive(&crate::roles::effective_caps(
        conn,
        role,
        custom_role_id,
        now_ns,
    )?) || sensitive(&crate::roles::effective_caps(
        conn,
        role,
        custom_role_id,
        later,
    )?))
}

/// Gives someone a role at a place. Nobody can grant themselves anything.
/// Admin and Owner grants start no sooner than 24 hours from now (except the
/// owner's direct grants, [`grant_direct`], 0063), and so do HR and posting
/// roles given by anyone but the owner. The owner is emailed about every grant
/// someone else makes and about their own Admin and Owner grants (0003 #9).
pub fn grant(conn: &Connection, ctx: &Ctx, input: &GrantInput) -> CoreResult<i64> {
    check_admin_rule(conn, ctx, input.role)?;
    grant_with(conn, ctx, input, false)
}

/// [`grant`] made directly to a sign-in ID (the access screen and endpoint):
/// when the owner makes it, it starts at once, Admin and Owner too (0063).
pub fn grant_direct(conn: &Connection, ctx: &Ctx, input: &GrantInput) -> CoreResult<i64> {
    check_admin_rule(conn, ctx, input.role)?;
    grant_with(conn, ctx, input, true)
}

/// Admins add and remove Admins (decision 0051); an owner does only while the
/// organization has no Admin, so a business is never stuck.
pub fn check_admin_rule(conn: &Connection, ctx: &Ctx, role: Role) -> CoreResult<()> {
    if role != Role::Admin || crate::owners::acts_as_admin(conn, &ctx.actor, ctx.now_ns)? {
        return Ok(());
    }
    Err(CoreError::Denied(
        "only a Global Admin adds or removes Global Admins".into(),
    ))
}

/// `grant` without the Admin rule: moving a sign-in re-grants the person's own
/// roles as the owner who started it (0043).
pub(crate) fn grant_unchecked_admin(
    conn: &Connection,
    ctx: &Ctx,
    input: &GrantInput,
) -> CoreResult<i64> {
    grant_with(conn, ctx, input, false)
}

fn grant_with(
    conn: &Connection,
    ctx: &Ctx,
    input: &GrantInput,
    owner_starts_at_once: bool,
) -> CoreResult<i64> {
    authorize(conn, ctx, cap::ACCESS_GRANT, input.node_id)?;
    if input.principal == ctx.actor {
        return Err(CoreError::Denied(
            "you cannot change your own access".into(),
        ));
    }
    check_delegation(conn, ctx, input.role, input.node_id)?;
    let by_owner = crate::ops::has_owner_powers(conn, ctx).unwrap_or(false);
    // The owner's and Global Admins' own grants by sign-in ID start at once
    // (0063, 0086). Invites and
    // sign-in moves, where someone else holds the link, still wait.
    let owner_now = by_owner && owner_starts_at_once;
    let delayed = !owner_now
        && (is_delayed(input.role)
            || (!by_owner && is_sensitive(conn, input.role, input.custom_role_id, ctx.now_ns)?));
    let input = &GrantInput {
        valid_from_ns: if delayed {
            let earliest = ctx.now_ns.saturating_add(HIGH_RISK_DELAY_NS);
            Some(input.valid_from_ns.unwrap_or(0).max(earliest))
        } else {
            input.valid_from_ns
        },
        ..input.clone()
    };
    validate_grant(conn, input, ctx.now_ns)?;
    let from = input.valid_from_ns.unwrap_or(ctx.now_ns);
    conn.execute(
        "INSERT INTO access_grant
             (principal, role, node_id, mode, valid_from_ns, valid_to_ns, created_by, created_at_ns,
              custom_role_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        (
            &input.principal,
            input.role.key(),
            input.node_id,
            input.mode.key(),
            from as i64,
            input.valid_to_ns.map(|v| v as i64),
            &ctx.actor,
            ctx.now_ns as i64,
            input.custom_role_id,
        ),
    )?;
    let id = conn.last_insert_rowid();
    audit::record(
        conn,
        ctx,
        &audit::Event::ok(if delayed {
            "access.grant.delayed"
        } else {
            "access.grant"
        })
        .node(input.node_id)
        .record(&format!("grant:{id}"))
        .after(&grant_digest(input)),
    )?;
    // A Global Admin's grants start like the owner's, but the owner still
    // hears about them (0086).
    let by_the_owner = crate::ops::is_owner(conn, ctx).unwrap_or(false);
    if delayed || !by_the_owner || is_delayed(input.role) {
        // The owner hears about every grant someone else makes, every delayed
        // one while it can still be cancelled (0003 #9, #198), and every Admin
        // or Owner grant of their own, in case their session was stolen (0063).
        // Queued in the same transaction as the grant.
        let place: String = conn
            .query_row(
                "SELECT name FROM node WHERE id = ?1",
                [input.node_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_default();
        let role = match input.custom_role_id {
            Some(id) => crate::roles::custom_name(conn, id)?,
            None => crate::invitations::role_label(input.role).to_string(),
        };
        crate::email::notify_owner(
            conn,
            ctx,
            &format!("{role} access granted"),
            &if delayed {
                format!(
                    "{} gave {} the {role} role at {place}. It starts 24 hours after it was \
                     made at the earliest. If you didn't expect this, cancel it in Admin before then.",
                    ctx.actor, input.principal
                )
            } else {
                format!(
                    "{} gave {} the {role} role at {place}. If you didn't expect this, remove \
                     it in Admin.",
                    ctx.actor, input.principal
                )
            },
        )?;
    }
    Ok(id)
}

pub fn validate_grant(conn: &Connection, input: &GrantInput, now_ns: u64) -> CoreResult<()> {
    if input.principal.is_empty() || input.principal == ANONYMOUS {
        return Err(CoreError::Invalid("a signed-in person is required".into()));
    }
    // A new owner comes in only by the ownership handover, with confirmed emails,
    // authenticator codes on both sides and a 72-hour wait (decision 0042).
    if input.role == Role::Owner {
        return Err(CoreError::Invalid(
            "a new owner is added only by handing over ownership (Admin, Owner)".into(),
        ));
    }
    if !input.role.allows_mode(input.mode) {
        return Err(CoreError::Invalid(format!(
            "the {} role cannot be given in {} mode",
            input.role.key(),
            input.mode.key()
        )));
    }
    if let Some(id) = input.custom_role_id {
        crate::roles::check_custom_grant(conn, id, input.role)?;
    }
    if input.role == Role::Cpa && input.valid_to_ns.is_none() {
        return Err(CoreError::Invalid("CPA access needs an end date".into()));
    }
    let from = input.valid_from_ns.unwrap_or(now_ns);
    // Stored as SQLite integers: larger values would wrap and change meaning.
    if from > i64::MAX as u64 || input.valid_to_ns.is_some_and(|t| t > i64::MAX as u64) {
        return Err(CoreError::Invalid("that date is out of range".into()));
    }
    let kind: Option<String> = conn
        .query_row(
            "SELECT kind FROM node WHERE id = ?1",
            [input.node_id],
            |r| r.get(0),
        )
        .optional()?;
    match (input.role, kind.as_deref()) {
        (Role::Owner, Some(k)) if k != "organization" => {
            return Err(CoreError::Invalid(
                "the owner role is given for the whole organization".into(),
            ))
        }
        (Role::LocationManager, Some(k)) if k != "location" => {
            return Err(CoreError::Invalid(
                "a location manager is given at a location".into(),
            ))
        }
        // Staff see only the places they are assigned to (#673): never a whole
        // company, region or the business, which would show every location.
        (Role::Staff, Some(k)) if !matches!(k, "location" | "head_office" | "holding_office") => {
            return Err(CoreError::Invalid(
                "staff is given at a location or office".into(),
            ))
        }
        // Regions and districts group places for oversight only (#315): nobody
        // operates there, so nothing can be posted or paid through one.
        (_, Some("region" | "district")) if input.mode != Mode::Oversee => {
            return Err(CoreError::Invalid(
                "access on a region or district is oversee only".into(),
            ))
        }
        _ => {}
    }
    if let Some(to) = input.valid_to_ns {
        if to <= from || to <= now_ns {
            return Err(CoreError::Invalid(
                "the end date must be in the future".into(),
            ));
        }
    }
    if !node_is_active(conn, input.node_id)? {
        return Err(CoreError::Invalid(
            "that place is archived or missing".into(),
        ));
    }
    Ok(())
}

/// A role change for someone already on the team (0048): the role, place and
/// mode they move to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleChange {
    pub grant_id: i64,
    pub role: Role,
    /// The same place when empty.
    pub node_id: Option<i64>,
    pub mode: Mode,
    pub custom_role_id: Option<i64>,
}

/// Changes someone's role (0048): gives the new role like any grant (Admin,
/// HR and posting roles wait 24 hours, the owner hears about it) and ends the
/// old grant at the moment the new one starts, so they never hold both. The
/// caller needs the right to give both. Nobody changes their own role, and the
/// owner role changes only by the handover. Returns the new grant's id.
pub fn change_role(conn: &Connection, ctx: &Ctx, change: &RoleChange) -> CoreResult<i64> {
    let old = conn
        .query_row(
            &format!(
                "SELECT {GRANT_COLUMNS} WHERE id = ?1 AND revoked_at_ns IS NULL
                   AND (valid_to_ns IS NULL OR valid_to_ns > ?2)"
            ),
            (change.grant_id, ctx.now_ns as i64),
            row_to_grant,
        )
        .optional()?
        .flatten()
        .ok_or_else(|| CoreError::NotFound(format!("grant {}", change.grant_id)))?;
    authorize(conn, ctx, cap::ACCESS_GRANT, old.node_id)?;
    if old.principal == ctx.actor {
        return Err(CoreError::Denied(
            "you cannot change your own access".into(),
        ));
    }
    if old.role == Role::Owner {
        return Err(CoreError::Invalid(
            "the owner role changes only by handing over ownership (Admin, Owner)".into(),
        ));
    }
    // An Admin leaves Admin only by the 24-hour removal (decision 0051).
    if old.role == Role::Admin && old.valid_from_ns <= ctx.now_ns {
        return Err(CoreError::Invalid(
            "remove a Global Admin in Admin, Owner; it waits 24 hours".into(),
        ));
    }
    check_delegation(conn, ctx, old.role, old.node_id)?;
    let node_id = change.node_id.unwrap_or(old.node_id);
    if change.role == old.role
        && node_id == old.node_id
        && change.mode == old.mode
        && change.custom_role_id == old.custom_role_id
    {
        return Err(CoreError::Invalid("that is already their role".into()));
    }
    let new_id = grant(
        conn,
        ctx,
        &GrantInput {
            principal: old.principal.clone(),
            role: change.role,
            node_id,
            mode: change.mode,
            valid_from_ns: None,
            valid_to_ns: old.valid_to_ns,
            custom_role_id: change.custom_role_id,
        },
    )?;
    let starts: i64 = conn.query_row(
        "SELECT valid_from_ns FROM access_grant WHERE id = ?1",
        [new_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "UPDATE access_grant SET replaces_grant_id = ?2, replaced_valid_to_ns = ?3 WHERE id = ?1",
        (new_id, old.id, old.valid_to_ns.map(|t| t as i64)),
    )?;
    conn.execute(
        "UPDATE access_grant SET valid_to_ns = ?2 WHERE id = ?1",
        (old.id, starts),
    )?;
    let digest = |g: &Grant| {
        grant_digest(&GrantInput {
            principal: g.principal.clone(),
            role: g.role,
            node_id: g.node_id,
            mode: g.mode,
            valid_from_ns: Some(g.valid_from_ns),
            valid_to_ns: g.valid_to_ns,
            custom_role_id: g.custom_role_id,
        })
    };
    let after = GrantInput {
        principal: old.principal.clone(),
        role: change.role,
        node_id,
        mode: change.mode,
        valid_from_ns: Some(starts as u64),
        valid_to_ns: old.valid_to_ns,
        custom_role_id: change.custom_role_id,
    };
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.change_role")
            .node(node_id)
            .record(&format!("grant:{new_id}"))
            .before(&digest(&old))
            .after(&grant_digest(&after)),
    )?;
    Ok(new_id)
}

/// Ends a grant now. The caller needs the same right as to give it. The last
/// owner grant can never be revoked, so the organization always has an owner.
pub fn revoke(conn: &Connection, ctx: &Ctx, grant_id: i64) -> CoreResult<()> {
    revoke_with(conn, ctx, grant_id, false)
}

/// `revoke` for moving a sign-in (0043): the old sign-in's Admin grant ends at
/// once because the same role was just given to the new one.
pub(crate) fn revoke_moved(conn: &Connection, ctx: &Ctx, grant_id: i64) -> CoreResult<()> {
    revoke_with(conn, ctx, grant_id, true)
}

fn revoke_with(conn: &Connection, ctx: &Ctx, grant_id: i64, moving: bool) -> CoreResult<()> {
    let g = conn
        .query_row(
            &format!("SELECT {GRANT_COLUMNS} WHERE id = ?1 AND revoked_at_ns IS NULL"),
            [grant_id],
            row_to_grant,
        )
        .optional()?
        .flatten()
        .ok_or_else(|| CoreError::NotFound(format!("grant {grant_id}")))?;
    authorize(conn, ctx, cap::ACCESS_GRANT, g.node_id)?;
    if g.principal == ctx.actor {
        return Err(CoreError::Denied(
            "you cannot change your own access".into(),
        ));
    }
    check_delegation(conn, ctx, g.role, g.node_id)?;
    if !moving {
        check_admin_rule(conn, ctx, g.role)?;
        // An Admin leaves only by the 24-hour removal (decision 0051); a
        // waiting Admin grant can still be cancelled here.
        if g.role == Role::Admin && g.valid_from_ns <= ctx.now_ns {
            return Err(CoreError::Invalid(
                "remove a Global Admin in Admin, Owner; it waits 24 hours".into(),
            ));
        }
    }
    // An owner leaves only by the 24-hour removal on Admin, Owner, which any
    // other owner can cancel (decision 0050); never at once from here.
    if g.role == Role::Owner && g.valid_from_ns <= ctx.now_ns && g.valid_to_ns.is_none() {
        return Err(CoreError::Invalid(
            "remove an owner in Admin, Owner; it waits 24 hours".into(),
        ));
    }
    if g.role == Role::Owner {
        // Someone must keep a started, permanent owner grant that can manage
        // access (operate mode), or the organization could lock itself out when
        // a temporary owner's grant ends.
        let keepers: i64 = conn.query_row(
            "SELECT COUNT(DISTINCT principal) FROM access_grant
             WHERE role = 'owner' AND mode = 'operate' AND revoked_at_ns IS NULL
               AND valid_from_ns <= ?1 AND valid_to_ns IS NULL AND id != ?2",
            (ctx.now_ns as i64, grant_id),
            |r| r.get(0),
        )?;
        if keepers == 0 {
            return Err(CoreError::Invalid(
                "the organization must keep an owner".into(),
            ));
        }
    }
    conn.execute(
        "UPDATE access_grant SET revoked_at_ns = ?2, revoked_by = ?3 WHERE id = ?1",
        (grant_id, ctx.now_ns as i64, &ctx.actor),
    )?;
    // Cancelling a role change before it starts puts the old role back (0048).
    if g.valid_from_ns > ctx.now_ns {
        conn.execute(
            "UPDATE access_grant
                SET valid_to_ns = (SELECT replaced_valid_to_ns FROM access_grant WHERE id = ?1)
              WHERE id = (SELECT replaces_grant_id FROM access_grant WHERE id = ?1)
                AND revoked_at_ns IS NULL",
            [grant_id],
        )?;
    }
    audit::record(
        conn,
        ctx,
        &audit::Event::ok("access.revoke")
            .node(g.node_id)
            .record(&format!("grant:{grant_id}")),
    )?;
    Ok(())
}

/// Grants made but not started yet at or under `node_id` (Admin and Owner grants
/// waiting out their 24 hours, or dated grants), for people with `access.read` there.
pub fn list_pending_grants(conn: &Connection, ctx: &Ctx, node_id: i64) -> CoreResult<Vec<Grant>> {
    authorize(conn, ctx, cap::ACCESS_READ, node_id)?;
    let sql = format!(
        "WITH RECURSIVE sub(id) AS (
             SELECT ?2
             UNION ALL
             SELECT n.id FROM node n JOIN sub ON n.parent_id = sub.id
         )
         SELECT {GRANT_COLUMNS}
         WHERE node_id IN (SELECT id FROM sub)
           AND revoked_at_ns IS NULL AND valid_from_ns > ?1
         ORDER BY valid_from_ns, id"
    );
    load_grants(conn, &sql, (ctx.now_ns as i64, node_id), ctx.now_ns)
}

/// Grants in force at or under `node_id`, for people with `access.read` there.
pub fn list_grants(conn: &Connection, ctx: &Ctx, node_id: i64) -> CoreResult<Vec<Grant>> {
    authorize(conn, ctx, cap::ACCESS_READ, node_id)?;
    let sql = format!(
        "WITH RECURSIVE sub(id) AS (
             SELECT ?2
             UNION ALL
             SELECT n.id FROM node n JOIN sub ON n.parent_id = sub.id
         )
         SELECT {GRANT_COLUMNS}
         WHERE node_id IN (SELECT id FROM sub)
           AND revoked_at_ns IS NULL AND valid_from_ns <= ?1
           AND (valid_to_ns IS NULL OR valid_to_ns > ?1)
         ORDER BY id"
    );
    load_grants(conn, &sql, (ctx.now_ns as i64, node_id), ctx.now_ns)
}

/// Makes `principal` the owner of a new organization: creates the root node and
/// gives the owner role in oversee and operate mode there. Only works once, while
/// no owner exists. The canister allows it only for a controller.
pub fn bootstrap_owner(
    conn: &Connection,
    ctx: &Ctx,
    principal: &str,
    org_name: &str,
    time_zone: &str,
) -> CoreResult<i64> {
    let has_owner: i64 = conn.query_row(
        "SELECT COUNT(*) FROM access_grant WHERE role = 'owner' AND revoked_at_ns IS NULL",
        [],
        |r| r.get(0),
    )?;
    if has_owner > 0 {
        return Err(CoreError::Invalid(
            "this organization already has an owner".into(),
        ));
    }
    if principal.is_empty() || principal == ANONYMOUS {
        return Err(CoreError::Invalid("a signed-in person is required".into()));
    }
    let root = match crate::org::root(conn)? {
        Some(id) => id,
        None => crate::org::create_root(conn, ctx, org_name, time_zone)?,
    };
    for mode in [Mode::Oversee, Mode::Operate] {
        conn.execute(
            "INSERT INTO access_grant
                 (principal, role, node_id, mode, valid_from_ns, created_by, created_at_ns)
             VALUES (?1, 'owner', ?2, ?3, ?4, ?5, ?4)",
            (principal, root, mode.key(), ctx.now_ns as i64, &ctx.actor),
        )?;
        let id = conn.last_insert_rowid();
        audit::record(
            conn,
            ctx,
            &audit::Event::ok("access.bootstrap_owner")
                .node(root)
                .record(&format!("grant:{id}"))
                .after(&grant_digest(&GrantInput {
                    principal: principal.to_string(),
                    role: Role::Owner,
                    node_id: root,
                    mode,
                    valid_from_ns: None,
                    valid_to_ns: None,
                    custom_role_id: None,
                })),
        )?;
    }
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    fn denied<T: std::fmt::Debug>(r: CoreResult<T>) -> bool {
        matches!(r, Err(CoreError::Denied(_)))
    }

    #[test]
    fn staff_cannot_read_another_location() {
        let s = sample();
        assert!(authorize(&s.conn, &ctx(STAFF), cap::ORG_READ, s.location_1).is_ok());
        assert!(denied(authorize(
            &s.conn,
            &ctx(STAFF),
            cap::ORG_READ,
            s.location_2
        )));
        assert!(denied(authorize(
            &s.conn,
            &ctx(STAFF),
            cap::ORG_READ,
            s.company_a
        )));
    }

    #[test]
    fn oversee_reads_and_reviews_below_but_never_posts() {
        let s = sample();
        let c = ctx(CONTROLLER);
        assert!(authorize(&s.conn, &c, cap::LEDGER_READ, s.location_1).is_ok());
        assert!(authorize(&s.conn, &c, cap::LEDGER_APPROVE, s.location_2).is_ok());
        assert!(denied(authorize(
            &s.conn,
            &c,
            cap::LEDGER_POST,
            s.location_1
        )));
        assert!(denied(authorize(
            &s.conn,
            &c,
            cap::LEDGER_POST,
            s.company_a
        )));
        assert!(denied(authorize(
            &s.conn,
            &c,
            cap::LEDGER_READ,
            s.location_3
        )));
    }

    #[test]
    fn operate_is_exact_node_only() {
        let s = sample();
        let a = ctx(ACCOUNTANT);
        assert!(authorize(&s.conn, &a, cap::LEDGER_POST, s.company_a).is_ok());
        assert!(denied(authorize(
            &s.conn,
            &a,
            cap::LEDGER_POST,
            s.location_1
        )));
        assert!(denied(authorize(
            &s.conn,
            &a,
            cap::LEDGER_POST,
            s.company_b
        )));
    }

    #[test]
    fn owner_oversees_everything_but_needs_operate_to_post() {
        let s = sample();
        let o = ctx(OWNER);
        assert!(authorize(&s.conn, &o, cap::LEDGER_READ, s.location_3).is_ok());
        assert!(authorize(&s.conn, &o, cap::ORG_MANAGE, s.location_3).is_ok());
        assert!(denied(authorize(
            &s.conn,
            &o,
            cap::LEDGER_POST,
            s.company_a
        )));
    }

    #[test]
    fn a_global_admin_holds_every_owner_permission() {
        // Decision 0088: the Admin grant (operate mode at the root) covers what
        // the owner's oversee and operate grants cover, no more.
        let s = sample();
        for c in cap::ALL {
            for node in [s.root, s.company_a, s.location_2] {
                assert_eq!(
                    authorize(&s.conn, &ctx(ADMIN), *c, node).is_ok(),
                    authorize(&s.conn, &ctx(OWNER), *c, node).is_ok(),
                    "{} at {node}",
                    c.key
                );
            }
        }
        assert!(authorize(&s.conn, &ctx(ADMIN), cap::LEDGER_READ, s.company_a).is_ok());
        assert!(authorize(&s.conn, &ctx(ADMIN), cap::LEDGER_APPROVE, s.company_a).is_ok());
        assert!(authorize(&s.conn, &ctx(ADMIN), cap::ORG_MANAGE, s.location_2).is_ok());
        // Operating a company's books stays with its accountants, as for the owner.
        assert!(denied(authorize(
            &s.conn,
            &ctx(ADMIN),
            cap::LEDGER_POST,
            s.company_a
        )));
    }

    #[test]
    fn anonymous_system_and_strangers_are_denied() {
        let s = sample();
        for who in [ANONYMOUS, audit::SYSTEM_ACTOR, STRANGER] {
            assert!(
                denied(authorize(&s.conn, &ctx(who), cap::ORG_READ, s.root)),
                "{who}"
            );
        }
    }

    #[test]
    fn unknown_node_is_denied() {
        let s = sample();
        assert!(denied(authorize(
            &s.conn,
            &ctx(OWNER),
            cap::ORG_READ,
            99_999
        )));
    }

    #[test]
    fn expired_and_revoked_grants_stop_on_the_next_call() {
        let s = sample();
        let later = Ctx {
            actor: CPA.into(),
            now_ns: LATER + 1,
        };
        assert!(authorize(&s.conn, &ctx(CPA), cap::LEDGER_READ, s.company_a).is_ok());
        assert!(denied(authorize(
            &s.conn,
            &later,
            cap::LEDGER_READ,
            s.company_a
        )));

        let g = active_grants(&s.conn, STAFF, NOW).unwrap()[0].id;
        revoke(&s.conn, &ctx(MANAGER), g).unwrap();
        assert!(denied(authorize(
            &s.conn,
            &ctx(STAFF),
            cap::ORG_READ,
            s.location_1
        )));
    }

    #[test]
    fn grants_from_the_future_do_not_count_yet() {
        let s = sample();
        grant(
            &s.conn,
            &ctx(MANAGER),
            &GrantInput {
                custom_role_id: None,
                principal: STRANGER.into(),
                role: Role::Staff,
                node_id: s.location_1,
                mode: Mode::Operate,
                valid_from_ns: Some(NOW + 10),
                valid_to_ns: None,
            },
        )
        .unwrap();
        assert!(denied(authorize(
            &s.conn,
            &ctx(STRANGER),
            cap::ORG_READ,
            s.location_1
        )));
        let then = Ctx {
            actor: STRANGER.into(),
            now_ns: NOW + 10,
        };
        assert!(authorize(&s.conn, &then, cap::ORG_READ, s.location_1).is_ok());
    }

    fn try_give(s: &Sample, by: &str, role: Role, node: i64, mode: Mode) -> CoreResult<i64> {
        grant(
            &s.conn,
            &ctx(by),
            &GrantInput {
                custom_role_id: None,
                principal: STRANGER.into(),
                role,
                node_id: node,
                mode,
                valid_from_ns: None,
                valid_to_ns: (role == Role::Cpa).then_some(LATER),
            },
        )
    }

    #[test]
    fn staff_only_at_an_office_or_location() {
        // #673: Staff see only the places they are given, so a whole company,
        // the business or a region is refused; locations and offices work.
        let s = sample();
        for at in [s.company_a, s.root] {
            assert!(matches!(
                try_give(&s, ADMIN, Role::Staff, at, Mode::Operate),
                Err(CoreError::Invalid(m)) if m == "staff is given at a location or office"
            ));
        }
        assert!(try_give(&s, ADMIN, Role::Staff, s.location_2, Mode::Operate).is_ok());
        let office = grant(
            &s.conn,
            &ctx(ADMIN),
            &GrantInput {
                custom_role_id: None,
                principal: "office-staff".into(),
                role: Role::Staff,
                node_id: s.head_office_a,
                mode: Mode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
            },
        );
        assert!(office.is_ok());
    }

    #[test]
    fn people_see_only_the_places_they_are_given() {
        // The owner's ask (#673): several places per person, and each person
        // sees exactly those. Staff at Location 1 and Location 3 (another
        // company); HR at both companies.
        let s = sample();
        give(
            &s.conn,
            ADMIN,
            STAFF,
            Role::Staff,
            s.location_3,
            Mode::Operate,
        );
        give(
            &s.conn,
            ADMIN,
            HR,
            Role::HrManager,
            s.company_b,
            Mode::Operate,
        );
        let names = |who: &str| -> Vec<String> {
            crate::org::list_nodes(&s.conn, &ctx(who))
                .unwrap()
                .into_iter()
                .map(|n| n.name)
                .collect()
        };
        assert_eq!(names(STAFF), ["Location 1", "Location 3"]);
        assert_eq!(names(MANAGER), ["Location 1"]);
        assert_eq!(
            names(HR),
            [
                "Company A",
                "Company B",
                "A head office",
                "Location 1",
                "Location 2",
                "Location 3"
            ]
        );
    }

    #[test]
    fn delegation_rules() {
        let s = sample();
        // Admins hand out Admin (0051); while an Admin exists the owner can't.
        assert!(try_give(&s, ADMIN, Role::Admin, s.root, Mode::Operate).is_ok());
        assert!(denied(grant(
            &s.conn,
            &ctx(OWNER),
            &GrantInput {
                principal: "admin-two".into(),
                ..grant_input(Role::Admin, s.root, None, None)
            },
        )));
        // Nobody is given Owner on the Access screen.
        assert!(denied(try_give(
            &s,
            ADMIN,
            Role::Owner,
            s.root,
            Mode::Oversee
        )));
        // A location manager adds staff at their own location only.
        assert!(try_give(&s, MANAGER, Role::Staff, s.location_1, Mode::Operate).is_ok());
        assert!(denied(try_give(
            &s,
            MANAGER,
            Role::Staff,
            s.location_2,
            Mode::Operate
        )));
        assert!(denied(try_give(
            &s,
            MANAGER,
            Role::Accountant,
            s.location_1,
            Mode::Operate
        )));
        // Roles without access.grant hand out nothing.
        for who in [ACCOUNTANT, CONTROLLER, HR, STAFF, CPA] {
            assert!(
                denied(try_give(&s, who, Role::Staff, s.location_1, Mode::Operate)),
                "{who}"
            );
        }
    }

    #[test]
    fn nobody_changes_their_own_access() {
        let s = sample();
        let r = grant(
            &s.conn,
            &ctx(ADMIN),
            &GrantInput {
                custom_role_id: None,
                principal: ADMIN.into(),
                role: Role::Accountant,
                node_id: s.company_a,
                mode: Mode::Operate,
                valid_from_ns: None,
                valid_to_ns: None,
            },
        );
        assert!(denied(r));
        let own = active_grants(&s.conn, MANAGER, NOW).unwrap()[0].id;
        assert!(denied(revoke(&s.conn, &ctx(MANAGER), own)));
    }

    #[test]
    fn modes_and_end_dates_follow_the_roles_table() {
        let s = sample();
        assert!(matches!(
            try_give(&s, ADMIN, Role::Accountant, s.company_a, Mode::Oversee),
            Err(CoreError::Invalid(_))
        ));
        let no_end = grant(
            &s.conn,
            &ctx(ADMIN),
            &GrantInput {
                custom_role_id: None,
                principal: STRANGER.into(),
                role: Role::Cpa,
                node_id: s.company_a,
                mode: Mode::Oversee,
                valid_from_ns: None,
                valid_to_ns: None,
            },
        );
        assert!(matches!(no_end, Err(CoreError::Invalid(_))));
    }

    #[test]
    fn owners_hand_over_but_never_leave_none() {
        let s = sample();
        let o2 = "owner-two";
        give(&s.conn, OWNER, o2, Role::Owner, s.root, Mode::Operate);
        // Owners leave only by the 24-hour removal (decision 0050), never here.
        for g in active_grants(&s.conn, OWNER, NOW).unwrap() {
            assert!(revoke(&s.conn, &ctx(o2), g.id).is_err());
        }
        assert!(!active_grants(&s.conn, OWNER, NOW).unwrap().is_empty());
        let last = active_grants(&s.conn, o2, NOW).unwrap()[0].id;
        assert!(denied(revoke(&s.conn, &ctx(o2), last)));
        assert!(denied(revoke(&s.conn, &ctx(ADMIN), last)));
    }

    #[test]
    fn bootstrap_works_once() {
        let s = sample();
        let r = bootstrap_owner(
            &s.conn,
            &Ctx::system(NOW),
            STRANGER,
            "Other",
            "America/Chicago",
        );
        assert!(matches!(r, Err(CoreError::Invalid(_))));
    }

    #[test]
    fn grants_and_revokes_are_audited() {
        let s = sample();
        let before = audit::count(&s.conn).unwrap();
        let id = try_give(&s, MANAGER, Role::Staff, s.location_1, Mode::Operate).unwrap();
        revoke(&s.conn, &ctx(MANAGER), id).unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), before + 2);
    }

    #[test]
    fn list_grants_shows_the_subtree() {
        let s = sample();
        let at_l1 = list_grants(&s.conn, &ctx(MANAGER), s.location_1).unwrap();
        assert!(at_l1.iter().all(|g| g.node_id == s.location_1));
        assert!(at_l1.iter().any(|g| g.principal == STAFF));
        assert!(denied(list_grants(&s.conn, &ctx(MANAGER), s.company_a)));
        assert!(denied(list_grants(&s.conn, &ctx(STAFF), s.location_1)));
    }

    fn grant_input(role: Role, node: i64, from: Option<u64>, to: Option<u64>) -> GrantInput {
        GrantInput {
            custom_role_id: None,
            principal: STRANGER.into(),
            role,
            node_id: node,
            mode: Mode::Operate,
            valid_from_ns: from,
            valid_to_ns: to,
        }
    }

    #[test]
    fn nobody_is_granted_owner_directly() {
        // Decision 0042: a new owner comes in only by the ownership handover.
        let s = sample();
        let r = grant(
            &s.conn,
            &ctx(OWNER),
            &GrantInput {
                principal: "owner-temp".into(),
                ..grant_input(Role::Owner, s.root, None, Some(LATER))
            },
        );
        assert!(matches!(r, Err(CoreError::Invalid(_))), "{r:?}");
        assert!(
            active_grants(&s.conn, "owner-temp", NOW + HIGH_RISK_DELAY_NS + 1)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_admin_grant_waits_24_hours_and_an_admin_can_cancel_it() {
        let s = sample();
        let before = crate::audit::count(&s.conn).unwrap();
        let id = grant(
            &s.conn,
            &ctx(ADMIN),
            &grant_input(Role::Admin, s.root, None, None),
        )
        .unwrap();
        assert_eq!(crate::audit::count(&s.conn).unwrap(), before + 1);
        // Not in force yet: nothing works, and it's listed as pending.
        assert!(denied(authorize(
            &s.conn,
            &ctx(STRANGER),
            cap::ORG_MANAGE,
            s.root
        )));
        let pending = list_pending_grants(&s.conn, &ctx(OWNER), s.root).unwrap();
        assert_eq!(pending.iter().map(|g| g.id).collect::<Vec<_>>(), vec![id]);
        assert_eq!(pending[0].valid_from_ns, NOW + HIGH_RISK_DELAY_NS);
        assert!(list_grants(&s.conn, &ctx(OWNER), s.root)
            .unwrap()
            .iter()
            .all(|g| g.id != id));
        // While an Admin exists the owner can't cancel it; an Admin can (0051).
        assert!(denied(revoke(&s.conn, &ctx(OWNER), id)));
        revoke(&s.conn, &ctx(ADMIN), id).unwrap();
        assert!(list_pending_grants(&s.conn, &ctx(OWNER), s.root)
            .unwrap()
            .is_empty());
        let after = Ctx {
            actor: STRANGER.into(),
            now_ns: NOW + HIGH_RISK_DELAY_NS + 1,
        };
        assert!(denied(authorize(&s.conn, &after, cap::ORG_MANAGE, s.root)));
    }

    /// 0063: the owner's direct grant of Admin starts at once and still emails
    /// the owner; an Admin's, and any invite or sign-in move, still waits.
    #[test]
    fn the_owners_direct_admin_grant_starts_at_once() {
        let s = sample();
        crate::email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        // Owners add Admins only while there is none (0051).
        s.conn
            .execute("DELETE FROM access_grant WHERE principal = ?1", [ADMIN])
            .unwrap();
        grant_direct(
            &s.conn,
            &ctx(OWNER),
            &grant_input(Role::Admin, s.root, None, None),
        )
        .unwrap();
        assert!(authorize(&s.conn, &ctx(STRANGER), cap::ORG_MANAGE, s.root).is_ok());
        assert!(list_pending_grants(&s.conn, &ctx(OWNER), s.root)
            .unwrap()
            .is_empty());
        assert_eq!(crate::email::counts(&s.conn).unwrap(), (1, 0));
        let mail = crate::email::due(&s.conn, NOW, 10).unwrap();
        assert!(
            mail[0].text.contains("remove it in Admin"),
            "{}",
            mail[0].text
        );
        // A Global Admin's own direct grant starts at once too, like the
        // owner's (0088), and the owner still hears about it.
        grant_direct(
            &s.conn,
            &ctx(STRANGER),
            &GrantInput {
                principal: "second-admin".into(),
                ..grant_input(Role::Admin, s.root, None, None)
            },
        )
        .unwrap();
        assert!(list_pending_grants(&s.conn, &ctx(OWNER), s.root)
            .unwrap()
            .is_empty());
        assert_eq!(crate::email::counts(&s.conn).unwrap(), (2, 0));
    }

    #[test]
    fn the_owner_is_emailed_about_admin_owner_and_others_grants() {
        let s = sample();
        crate::email::set_owner_address(&s.conn, "owner@example.com").unwrap();
        grant(
            &s.conn,
            &ctx(OWNER),
            &grant_input(Role::Staff, s.location_1, None, None),
        )
        .unwrap();
        assert_eq!(crate::email::counts(&s.conn).unwrap(), (0, 0));
        grant(
            &s.conn,
            &ctx(ADMIN),
            &grant_input(Role::Admin, s.root, None, None),
        )
        .unwrap();
        assert_eq!(crate::email::counts(&s.conn).unwrap(), (1, 0));
        let mail = crate::email::due(&s.conn, NOW + HIGH_RISK_DELAY_NS, 10).unwrap();
        assert_eq!(mail[0].to, "owner@example.com");
        assert_eq!(mail[0].subject, "Global Admin access granted");
        assert!(mail[0].text.contains(STRANGER));
        assert!(mail[0].text.contains("cancel it in Admin"));
        // A Global Admin giving HR starts at once, like the owner (0088);
        // giving Staff too; the owner hears about both (#198).
        let hr = grant(
            &s.conn,
            &ctx(ADMIN),
            &grant_input(Role::HrManager, s.company_a, None, None),
        )
        .unwrap();
        let from: i64 = s
            .conn
            .query_row(
                "SELECT valid_from_ns FROM access_grant WHERE id = ?1",
                [hr],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(from as u64, NOW);
        let staff = grant(
            &s.conn,
            &ctx(ADMIN),
            &GrantInput {
                principal: "someone-else".into(),
                ..grant_input(Role::Staff, s.location_1, None, None)
            },
        )
        .unwrap();
        let from: i64 = s
            .conn
            .query_row(
                "SELECT valid_from_ns FROM access_grant WHERE id = ?1",
                [staff],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(from as u64, NOW);
        assert_eq!(crate::email::counts(&s.conn).unwrap(), (3, 0));
    }

    #[test]
    fn an_uncancelled_admin_grant_starts_after_24_hours() {
        let s = sample();
        // Asking for an earlier start is moved to the end of the wait.
        grant(
            &s.conn,
            &ctx(ADMIN),
            &grant_input(Role::Admin, s.root, Some(NOW), None),
        )
        .unwrap();
        let just_before = Ctx {
            actor: STRANGER.into(),
            now_ns: NOW + HIGH_RISK_DELAY_NS - 1,
        };
        assert!(denied(authorize(
            &s.conn,
            &just_before,
            cap::ORG_MANAGE,
            s.root
        )));
        let after = Ctx {
            actor: STRANGER.into(),
            now_ns: NOW + HIGH_RISK_DELAY_NS,
        };
        assert!(authorize(&s.conn, &after, cap::ORG_MANAGE, s.root).is_ok());
    }

    #[test]
    fn other_grants_start_now_and_an_expired_grant_is_denied_on_the_next_call() {
        let s = sample();
        let end = NOW + 1_000;
        grant(
            &s.conn,
            &ctx(OWNER),
            &grant_input(Role::Staff, s.location_1, None, Some(end)),
        )
        .unwrap();
        assert!(authorize(&s.conn, &ctx(STRANGER), cap::SELF_SERVICE, s.location_1).is_ok());
        let expired = Ctx {
            actor: STRANGER.into(),
            now_ns: end,
        };
        assert!(denied(authorize(
            &s.conn,
            &expired,
            cap::SELF_SERVICE,
            s.location_1
        )));
    }

    #[test]
    fn owner_and_manager_roles_fit_their_place() {
        let s = sample();
        let o = ctx(OWNER);
        let at = |role, node| grant(&s.conn, &o, &grant_input(role, node, None, None));
        assert!(matches!(
            at(Role::Owner, s.company_a),
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            at(Role::LocationManager, s.company_a),
            Err(CoreError::Invalid(_))
        ));
        assert!(at(Role::LocationManager, s.location_2).is_ok());
    }

    #[test]
    fn a_manager_hands_out_access_only_at_their_location() {
        let s = sample();
        assert!(try_give(&s, MANAGER, Role::Staff, s.location_1, Mode::Operate).is_ok());
        assert!(denied(try_give(
            &s,
            MANAGER,
            Role::Staff,
            s.location_2,
            Mode::Operate
        )));
        assert!(denied(try_give(
            &s,
            MANAGER,
            Role::Staff,
            s.company_a,
            Mode::Operate
        )));
    }

    #[test]
    fn dates_beyond_the_stored_range_are_refused() {
        let s = sample();
        let o = ctx(OWNER);
        let far = 1u64 << 63;
        for (from, to) in [(Some(far), None), (None, Some(far))] {
            let r = grant(
                &s.conn,
                &o,
                &grant_input(Role::Staff, s.location_1, from, to),
            );
            assert!(matches!(r, Err(CoreError::Invalid(_))), "{r:?}");
        }
    }

    #[test]
    fn scheduled_grants_are_not_listed_until_they_start() {
        let s = sample();
        grant(
            &s.conn,
            &ctx(OWNER),
            &grant_input(Role::Staff, s.location_1, Some(LATER), None),
        )
        .unwrap();
        let listed = list_grants(&s.conn, &ctx(OWNER), s.location_1).unwrap();
        assert!(listed.iter().all(|g| g.principal != STRANGER));
    }

    #[test]
    fn refused_calls_are_logged_once_a_minute_per_caller_and_method() {
        let s = sample();
        let denied = |s: &Sample| -> i64 {
            s.conn
                .query_row(
                    "SELECT count(*) FROM audit_event WHERE outcome = 'denied'",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let at = |who: &str, ns: u64| Ctx {
            actor: who.into(),
            now_ns: ns,
        };
        audit_denied(&s.conn, &at(STRANGER, NOW), "save_bill", None);
        audit_denied(&s.conn, &at(STRANGER, NOW + 1), "save_bill", None);
        assert_eq!(denied(&s), 1);
        audit_denied(&s.conn, &at(STRANGER, NOW + 2), "pay_bill", None);
        audit_denied(&s.conn, &at(STAFF, NOW + 3), "save_bill", None);
        assert_eq!(denied(&s), 3);
        audit_denied(
            &s.conn,
            &at(STRANGER, NOW + DENIED_AUDIT_GAP_NS + 1),
            "save_bill",
            None,
        );
        assert_eq!(denied(&s), 4);
    }
    fn staff_grant(s: &Sample) -> Grant {
        active_grants(&s.conn, STAFF, NOW).unwrap().remove(0)
    }

    fn change(s: &Sample, by: &str, role: Role, node: Option<i64>, at: u64) -> CoreResult<i64> {
        change_role(
            &s.conn,
            &Ctx {
                actor: by.into(),
                now_ns: at,
            },
            &RoleChange {
                grant_id: staff_grant(s).id,
                role,
                node_id: node,
                mode: Mode::Operate,
                custom_role_id: None,
            },
        )
    }

    /// 0048: a role change replaces the role; the old grant ends as the new one starts.
    #[test]
    fn a_role_change_replaces_the_role() {
        let s = sample();
        let new_id = change(&s, OWNER, Role::LocationManager, None, NOW + 1).unwrap();
        let now: Vec<_> = active_grants(&s.conn, STAFF, NOW + 2)
            .unwrap()
            .into_iter()
            .map(|g| (g.id, g.role))
            .collect();
        assert_eq!(now, vec![(new_id, Role::LocationManager)]);
        let audited: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM audit_event WHERE action = 'access.change_role'
                   AND before_digest IS NOT NULL AND after_digest IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1);
    }

    /// 0048: moving up to Admin waits 24 hours; the person keeps their role
    /// until then, and cancelling puts it back as it was.
    #[test]
    fn a_change_to_admin_waits_and_can_be_cancelled() {
        let s = sample();
        let old = staff_grant(&s);
        let new_id = change(&s, ADMIN, Role::Admin, Some(s.root), NOW + 1).unwrap();
        let roles = |t| {
            active_grants(&s.conn, STAFF, t)
                .unwrap()
                .into_iter()
                .map(|g| g.role)
                .collect::<Vec<_>>()
        };
        assert_eq!(roles(NOW + 2), vec![Role::Staff]);
        assert_eq!(roles(NOW + 1 + HIGH_RISK_DELAY_NS), vec![Role::Admin]);
        revoke(
            &s.conn,
            &Ctx {
                actor: ADMIN.into(),
                now_ns: NOW + 3,
            },
            new_id,
        )
        .unwrap();
        assert_eq!(roles(NOW + 2 * HIGH_RISK_DELAY_NS), vec![Role::Staff]);
        assert_eq!(staff_grant(&s).valid_to_ns, old.valid_to_ns);
    }

    /// 0048: nobody changes their own role or the owner's, or gives what they couldn't.
    #[test]
    fn role_changes_keep_the_usual_limits() {
        let s = sample();
        assert!(change(&s, STAFF, Role::LocationManager, None, NOW + 1).is_err());
        // A location manager can't make someone Admin.
        assert!(change(&s, MANAGER, Role::Admin, Some(s.root), NOW + 1).is_err());
        assert!(change(&s, OWNER, Role::Staff, None, NOW + 1)
            .is_err_and(|e| matches!(e, CoreError::Invalid(m) if m.contains("already"))));
        let owner = active_grants(&s.conn, OWNER, NOW).unwrap().remove(0);
        let r = change_role(
            &s.conn,
            &Ctx {
                actor: ADMIN.into(),
                now_ns: NOW + 1,
            },
            &RoleChange {
                grant_id: owner.id,
                role: Role::Admin,
                node_id: None,
                mode: Mode::Operate,
                custom_role_id: None,
            },
        );
        assert!(r.is_err());
        assert_eq!(staff_grant(&s).role, Role::Staff);
    }
}
