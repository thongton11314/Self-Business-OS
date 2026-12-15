//! Business setup catalogs (#74; design doc "Insights and growth tools", decision
//! 0013, mockup board 17): job titles, business lines and programs. Owner and
//! admins manage them (`org.manage` at the organization); anyone who can see the
//! organization reads them. Items are archived, never deleted, so old records
//! keep their names. Every change is audited with the values before and after.

use crate::access::{self, cap, Role};
use crate::{audit, ledger, org, CoreError, CoreResult, Ctx};
use rusqlite::{Connection, OptionalExtension};

pub const MAX_NAME_LEN: usize = 80;
pub const MAX_TEXT_LEN: usize = 200;
/// Largest amount a catalog holds: $10 million.
pub const MAX_CENTS: i64 = 1_000_000_000;
/// Percentages in basis points, -100% to +1000%.
pub const BP_RANGE: std::ops::RangeInclusive<i32> = -10_000..=100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayType {
    Hourly,
    Salary,
}

impl PayType {
    pub fn key(self) -> &'static str {
        match self {
            PayType::Hourly => "hourly",
            PayType::Salary => "salary",
        }
    }
    pub fn from_key(k: &str) -> PayType {
        if k == "salary" {
            PayType::Salary
        } else {
            PayType::Hourly
        }
    }
}

/// What someone is called and paid. Their app role is set separately; this
/// is only the role suggested when inviting someone with this title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobTitle {
    pub id: Option<i64>,
    pub name: String,
    pub pay_type: PayType,
    /// Per hour for hourly titles, per year for salaried ones.
    pub pay_min_cents: Option<i64>,
    pub pay_max_cents: Option<i64>,
    pub billable: bool,
    pub bill_rate_cents: Option<i64>,
    pub cost_rate_cents: Option<i64>,
    pub default_role: Role,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessLine {
    pub id: Option<i64>,
    pub name: String,
    /// YYYY-MM-DD; for a planned line, the planned start.
    pub started_on: Option<String>,
    pub manager: Option<String>,
    pub planned: bool,
    pub target_margin_bp: Option<i32>,
    /// Planning settings; `None` means "from the last 12 months of actuals".
    pub growth_bp: Option<i32>,
    pub plan_margin_bp: Option<i32>,
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramKind {
    Promotion,
    Campaign,
    Launch,
    NewLocation,
    HiringPush,
    Loyalty,
    Membership,
}

impl ProgramKind {
    pub const ALL: [ProgramKind; 7] = [
        ProgramKind::Promotion,
        ProgramKind::Campaign,
        ProgramKind::Launch,
        ProgramKind::NewLocation,
        ProgramKind::HiringPush,
        ProgramKind::Loyalty,
        ProgramKind::Membership,
    ];
    pub fn key(self) -> &'static str {
        match self {
            ProgramKind::Promotion => "promotion",
            ProgramKind::Campaign => "campaign",
            ProgramKind::Launch => "launch",
            ProgramKind::NewLocation => "new_location",
            ProgramKind::HiringPush => "hiring_push",
            ProgramKind::Loyalty => "loyalty",
            ProgramKind::Membership => "membership",
        }
    }
    pub fn from_key(k: &str) -> Option<ProgramKind> {
        Self::ALL.into_iter().find(|p| p.key() == k)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub id: Option<i64>,
    pub name: String,
    pub kind: ProgramKind,
    pub starts_on: Option<String>,
    /// `None`: open-ended or ongoing.
    pub ends_on: Option<String>,
    pub budget_cents: Option<i64>,
    /// Who or what it applies to, in plain words, until scopes get pickers.
    pub applies_to: String,
    pub owner_name: Option<String>,
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Catalog {
    JobTitle,
    BusinessLine,
    Program,
}

impl Catalog {
    fn table(self) -> &'static str {
        match self {
            Catalog::JobTitle => "job_title",
            Catalog::BusinessLine => "business_line",
            Catalog::Program => "program",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalogs {
    pub job_titles: Vec<JobTitle>,
    pub business_lines: Vec<BusinessLine>,
    pub programs: Vec<Program>,
}

fn root_with(conn: &Connection, ctx: &Ctx, c: access::Cap) -> CoreResult<i64> {
    let root = org::root(conn)?.ok_or_else(|| CoreError::NotFound("organization".into()))?;
    access::authorize(conn, ctx, c, root)?;
    Ok(root)
}

fn name(n: &str) -> CoreResult<String> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_LEN || n.chars().any(char::is_control) {
        return Err(CoreError::Invalid(format!(
            "a name of 1 to {MAX_NAME_LEN} characters is required"
        )));
    }
    Ok(n.to_string())
}

fn text(t: &Option<String>, what: &str) -> CoreResult<Option<String>> {
    match t.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) if v.chars().count() <= MAX_TEXT_LEN && !v.chars().any(char::is_control) => {
            Ok(Some(v.to_string()))
        }
        Some(_) => Err(CoreError::Invalid(format!(
            "{what} is up to {MAX_TEXT_LEN} characters"
        ))),
    }
}

fn cents(c: Option<i64>, what: &str) -> CoreResult<Option<i64>> {
    match c {
        Some(v) if !(0..=MAX_CENTS).contains(&v) => {
            Err(CoreError::Invalid(format!("{what} is $0 to $10,000,000")))
        }
        _ => Ok(c),
    }
}

fn bp(v: Option<i32>, what: &str) -> CoreResult<Option<i32>> {
    match v {
        Some(x) if !BP_RANGE.contains(&x) => {
            Err(CoreError::Invalid(format!("{what} is -100% to 1000%")))
        }
        _ => Ok(v),
    }
}

fn date(d: &Option<String>) -> CoreResult<Option<String>> {
    match d.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) => {
            ledger::period_of(v)?;
            Ok(Some(v.to_string()))
        }
    }
}

fn unique(e: rusqlite::Error, what: &str) -> CoreError {
    match &e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            CoreError::Invalid(format!("there is already an active {what} with that name"))
        }
        _ => e.into(),
    }
}

/// Everything in the three catalogs, archived items included (marked).
pub fn list(conn: &Connection, ctx: &Ctx) -> CoreResult<Catalogs> {
    root_with(conn, ctx, cap::ORG_READ)?;
    Ok(Catalogs {
        job_titles: titles(conn, None)?,
        business_lines: lines(conn, None)?,
        programs: programs(conn, None)?,
    })
}

fn titles(conn: &Connection, id: Option<i64>) -> CoreResult<Vec<JobTitle>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, pay_type, pay_min_cents, pay_max_cents, billable, bill_rate_cents,
                cost_rate_cents, default_role, archived
         FROM job_title WHERE ?1 IS NULL OR id = ?1 ORDER BY archived, lower(name)",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(JobTitle {
            id: Some(r.get(0)?),
            name: r.get(1)?,
            pay_type: PayType::from_key(&r.get::<_, String>(2)?),
            pay_min_cents: r.get(3)?,
            pay_max_cents: r.get(4)?,
            billable: r.get(5)?,
            bill_rate_cents: r.get(6)?,
            cost_rate_cents: r.get(7)?,
            default_role: Role::from_key(&r.get::<_, String>(8)?).unwrap_or(Role::Staff),
            archived: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn lines(conn: &Connection, id: Option<i64>) -> CoreResult<Vec<BusinessLine>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, started_on, manager, planned, target_margin_bp, growth_bp,
                plan_margin_bp, archived
         FROM business_line WHERE ?1 IS NULL OR id = ?1 ORDER BY archived, lower(name)",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(BusinessLine {
            id: Some(r.get(0)?),
            name: r.get(1)?,
            started_on: r.get(2)?,
            manager: r.get(3)?,
            planned: r.get(4)?,
            target_margin_bp: r.get(5)?,
            growth_bp: r.get(6)?,
            plan_margin_bp: r.get(7)?,
            archived: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn programs(conn: &Connection, id: Option<i64>) -> CoreResult<Vec<Program>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, kind, starts_on, ends_on, budget_cents, applies_to, owner_name, archived
         FROM program WHERE ?1 IS NULL OR id = ?1
         ORDER BY archived, starts_on IS NULL, starts_on DESC, lower(name)",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(Program {
            id: Some(r.get(0)?),
            name: r.get(1)?,
            kind: ProgramKind::from_key(&r.get::<_, String>(2)?).unwrap_or(ProgramKind::Campaign),
            starts_on: r.get(3)?,
            ends_on: r.get(4)?,
            budget_cents: r.get(5)?,
            applies_to: r.get(6)?,
            owner_name: r.get(7)?,
            archived: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn record(
    conn: &Connection,
    ctx: &Ctx,
    root: i64,
    action: &str,
    rec: String,
    before: Option<String>,
    after: String,
) -> CoreResult<()> {
    let mut e = audit::Event::ok(action)
        .node(root)
        .record(&rec)
        .after(after.as_bytes());
    if let Some(b) = &before {
        e = e.before(b.as_bytes());
    }
    audit::record(conn, ctx, &e).map(|_| ())
}

fn exists(conn: &Connection, c: Catalog, id: i64) -> CoreResult<()> {
    let found: Option<i64> = conn
        .query_row(
            &format!("SELECT id FROM {} WHERE id = ?1", c.table()),
            [id],
            |r| r.get(0),
        )
        .optional()?;
    found
        .map(|_| ())
        .ok_or_else(|| CoreError::NotFound(format!("{} {id}", c.table())))
}

/// Adds a job title (`id: None`) or changes one. Returns its id.
pub fn save_job_title(conn: &Connection, ctx: &Ctx, t: &JobTitle) -> CoreResult<i64> {
    let root = root_with(conn, ctx, cap::ORG_MANAGE)?;
    let n = name(&t.name)?;
    let (min, max) = (
        cents(t.pay_min_cents, "pay")?,
        cents(t.pay_max_cents, "pay")?,
    );
    if let (Some(a), Some(b)) = (min, max) {
        if a > b {
            return Err(CoreError::Invalid(
                "the bottom of the pay band is above the top".into(),
            ));
        }
    }
    let bill = cents(t.bill_rate_cents, "the price per hour")?;
    let cost = cents(t.cost_rate_cents, "the cost rate")?;
    if access::is_delayed(t.default_role) {
        return Err(CoreError::Invalid(
            "Owner and Global Admin are given one person at a time, never by title".into(),
        ));
    }
    let before = match t.id {
        Some(id) => {
            exists(conn, Catalog::JobTitle, id)?;
            Some(format!("{:?}", titles(conn, Some(id))?))
        }
        None => None,
    };
    let args = (
        &n,
        t.pay_type.key(),
        min,
        max,
        t.billable,
        bill,
        cost,
        t.default_role.key(),
        &ctx.actor,
        ctx.now_ns as i64,
    );
    let id = match t.id {
        None => {
            conn.execute(
                "INSERT INTO job_title (name, pay_type, pay_min_cents, pay_max_cents, billable,
                     bill_rate_cents, cost_rate_cents, default_role, updated_by, updated_at_ns)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                args,
            )
            .map_err(|e| unique(e, "job title"))?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            conn.execute(
                "UPDATE job_title SET name = ?1, pay_type = ?2, pay_min_cents = ?3,
                     pay_max_cents = ?4, billable = ?5, bill_rate_cents = ?6, cost_rate_cents = ?7,
                     default_role = ?8, updated_by = ?9, updated_at_ns = ?10
                 WHERE id = ?11",
                rusqlite::params![
                    args.0, args.1, args.2, args.3, args.4, args.5, args.6, args.7, args.8, args.9,
                    id
                ],
            )
            .map_err(|e| unique(e, "job title"))?;
            id
        }
    };
    let after = format!("{:?}", titles(conn, Some(id))?);
    record(
        conn,
        ctx,
        root,
        "catalog.job_title.save",
        format!("job_title:{id}"),
        before,
        after,
    )?;
    Ok(id)
}

/// Adds a business line (`id: None`) or changes one. Returns its id.
pub fn save_business_line(conn: &Connection, ctx: &Ctx, l: &BusinessLine) -> CoreResult<i64> {
    let root = root_with(conn, ctx, cap::ORG_MANAGE)?;
    let n = name(&l.name)?;
    let started = date(&l.started_on)?;
    let manager = text(&l.manager, "the manager")?;
    let target = bp(l.target_margin_bp, "the target margin")?;
    let growth = bp(l.growth_bp, "growth for planning")?;
    let margin = bp(l.plan_margin_bp, "margin for planning")?;
    let before = match l.id {
        Some(id) => {
            exists(conn, Catalog::BusinessLine, id)?;
            Some(format!("{:?}", lines(conn, Some(id))?))
        }
        None => None,
    };
    let p = rusqlite::params![
        &n,
        started,
        manager,
        l.planned,
        target,
        growth,
        margin,
        &ctx.actor,
        ctx.now_ns as i64,
        l.id
    ];
    let id = match l.id {
        None => {
            conn.execute(
                "INSERT INTO business_line (name, started_on, manager, planned, target_margin_bp,
                     growth_bp, plan_margin_bp, updated_by, updated_at_ns)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9 WHERE ?10 IS NULL",
                p,
            )
            .map_err(|e| unique(e, "business line"))?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            conn.execute(
                "UPDATE business_line SET name = ?1, started_on = ?2, manager = ?3, planned = ?4,
                     target_margin_bp = ?5, growth_bp = ?6, plan_margin_bp = ?7, updated_by = ?8,
                     updated_at_ns = ?9
                 WHERE id = ?10",
                p,
            )
            .map_err(|e| unique(e, "business line"))?;
            id
        }
    };
    let after = format!("{:?}", lines(conn, Some(id))?);
    record(
        conn,
        ctx,
        root,
        "catalog.business_line.save",
        format!("business_line:{id}"),
        before,
        after,
    )?;
    Ok(id)
}

/// Adds a program (`id: None`) or changes one. Returns its id.
pub fn save_program(conn: &Connection, ctx: &Ctx, p: &Program) -> CoreResult<i64> {
    let root = root_with(conn, ctx, cap::ORG_MANAGE)?;
    let n = name(&p.name)?;
    let starts = date(&p.starts_on)?;
    let ends = date(&p.ends_on)?;
    if let (Some(a), Some(b)) = (&starts, &ends) {
        if a > b {
            return Err(CoreError::Invalid(
                "a program can't end before it starts".into(),
            ));
        }
    }
    let budget = cents(p.budget_cents, "the budget")?;
    let applies = text(&Some(p.applies_to.clone()), "who it applies to")?.unwrap_or_default();
    let owner = text(&p.owner_name, "the owner")?;
    let before = match p.id {
        Some(id) => {
            exists(conn, Catalog::Program, id)?;
            Some(format!("{:?}", programs(conn, Some(id))?))
        }
        None => None,
    };
    let args = rusqlite::params![
        &n,
        p.kind.key(),
        starts,
        ends,
        budget,
        applies,
        owner,
        &ctx.actor,
        ctx.now_ns as i64,
        p.id
    ];
    let id = match p.id {
        None => {
            conn.execute(
                "INSERT INTO program (name, kind, starts_on, ends_on, budget_cents, applies_to,
                     owner_name, updated_by, updated_at_ns)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9 WHERE ?10 IS NULL",
                args,
            )?;
            conn.last_insert_rowid()
        }
        Some(id) => {
            conn.execute(
                "UPDATE program SET name = ?1, kind = ?2, starts_on = ?3, ends_on = ?4,
                     budget_cents = ?5, applies_to = ?6, owner_name = ?7, updated_by = ?8,
                     updated_at_ns = ?9
                 WHERE id = ?10",
                args,
            )?;
            id
        }
    };
    let after = format!("{:?}", programs(conn, Some(id))?);
    record(
        conn,
        ctx,
        root,
        "catalog.program.save",
        format!("program:{id}"),
        before,
        after,
    )?;
    Ok(id)
}

/// Archives (`true`) or restores an item. Nothing is ever deleted.
pub fn set_archived(
    conn: &Connection,
    ctx: &Ctx,
    c: Catalog,
    id: i64,
    archived: bool,
) -> CoreResult<()> {
    let root = root_with(conn, ctx, cap::ORG_MANAGE)?;
    exists(conn, c, id)?;
    conn.execute(
        &format!(
            "UPDATE {} SET archived = ?2, updated_by = ?3, updated_at_ns = ?4 WHERE id = ?1",
            c.table()
        ),
        (id, archived, &ctx.actor, ctx.now_ns as i64),
    )
    .map_err(|e| unique(e, "item"))?;
    record(
        conn,
        ctx,
        root,
        if archived {
            "catalog.archive"
        } else {
            "catalog.restore"
        },
        format!("{}:{id}", c.table()),
        None,
        archived.to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::*;

    fn title(name: &str) -> JobTitle {
        JobTitle {
            id: None,
            name: name.into(),
            pay_type: PayType::Hourly,
            pay_min_cents: Some(2_200),
            pay_max_cents: Some(3_200),
            billable: true,
            bill_rate_cents: Some(7_000),
            cost_rate_cents: Some(3_000),
            default_role: Role::Staff,
            archived: false,
        }
    }

    fn line(name: &str) -> BusinessLine {
        BusinessLine {
            id: None,
            name: name.into(),
            started_on: Some("2026-02-01".into()),
            manager: Some("Leo M.".into()),
            planned: false,
            target_margin_bp: Some(2_500),
            growth_bp: None,
            plan_margin_bp: None,
            archived: false,
        }
    }

    fn program(name: &str) -> Program {
        Program {
            id: None,
            name: name.into(),
            kind: ProgramKind::Promotion,
            starts_on: Some("2026-03-01".into()),
            ends_on: Some("2026-05-31".into()),
            budget_cents: Some(1_500_000),
            applies_to: "New customers referred by a customer".into(),
            owner_name: None,
            archived: false,
        }
    }

    #[test]
    fn admin_adds_and_changes_each_catalog_and_every_change_is_audited() {
        let s = sample();
        let a = ctx(ADMIN);
        let n = audit::count(&s.conn).unwrap();
        let t = save_job_title(&s.conn, &a, &title("Specialist")).unwrap();
        let l = save_business_line(&s.conn, &a, &line("Classes")).unwrap();
        let p = save_program(&s.conn, &a, &program("Spring referral")).unwrap();
        let mut changed = title("Senior specialist");
        changed.id = Some(t);
        changed.pay_type = PayType::Salary;
        save_job_title(&s.conn, &a, &changed).unwrap();
        assert_eq!(audit::count(&s.conn).unwrap(), n + 4);
        let all = list(&s.conn, &ctx(OWNER)).unwrap();
        assert_eq!(all.job_titles[0].name, "Senior specialist");
        assert_eq!(all.job_titles[0].pay_type, PayType::Salary);
        assert_eq!(all.business_lines[0].id, Some(l));
        assert_eq!(
            all.business_lines[0].growth_bp, None,
            "from actuals until overridden"
        );
        assert_eq!(all.programs[0].id, Some(p));
    }

    #[test]
    fn archived_items_stay_listed_and_free_their_name() {
        let s = sample();
        let a = ctx(ADMIN);
        let t = save_job_title(&s.conn, &a, &title("Assistant")).unwrap();
        assert!(matches!(
            save_job_title(&s.conn, &a, &title("assistant")),
            Err(CoreError::Invalid(_))
        ));
        set_archived(&s.conn, &a, Catalog::JobTitle, t, true).unwrap();
        save_job_title(&s.conn, &a, &title("Assistant")).unwrap();
        let all = list(&s.conn, &a).unwrap();
        assert_eq!(all.job_titles.len(), 2);
        assert!(all.job_titles.iter().any(|x| x.archived && x.id == Some(t)));
        // Restoring would clash with the new active one.
        assert!(matches!(
            set_archived(&s.conn, &a, Catalog::JobTitle, t, false),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn values_are_checked() {
        let s = sample();
        let a = ctx(ADMIN);
        let mut t = title("X");
        t.pay_min_cents = Some(5_000);
        t.pay_max_cents = Some(4_000);
        assert!(save_job_title(&s.conn, &a, &t).is_err());
        let mut t = title("X");
        t.default_role = Role::Admin;
        assert!(
            save_job_title(&s.conn, &a, &t).is_err(),
            "no Global Admin by title"
        );
        let mut l = line("Y");
        l.started_on = Some("2026-13-01".into());
        assert!(save_business_line(&s.conn, &a, &l).is_err());
        let mut l = line("Y");
        l.growth_bp = Some(200_000);
        assert!(save_business_line(&s.conn, &a, &l).is_err());
        let mut p = program("Z");
        p.ends_on = Some("2026-01-01".into());
        assert!(
            save_program(&s.conn, &a, &p).is_err(),
            "ends before it starts"
        );
        let mut p = program("Z");
        p.budget_cents = Some(-1);
        assert!(save_program(&s.conn, &a, &p).is_err());
        assert!(matches!(
            set_archived(&s.conn, &a, Catalog::Program, 999, true),
            Err(CoreError::NotFound(_))
        ));
    }

    #[test]
    fn only_owner_and_admin_change_catalogs() {
        let s = sample();
        for who in [ACCOUNTANT, MANAGER, STAFF, CONTROLLER, STRANGER] {
            assert!(
                matches!(
                    save_job_title(&s.conn, &ctx(who), &title("X")),
                    Err(CoreError::Denied(_))
                ),
                "{who}"
            );
        }
        save_job_title(&s.conn, &ctx(OWNER), &title("X")).unwrap();
    }
}
