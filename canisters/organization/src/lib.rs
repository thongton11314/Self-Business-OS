//! Organization canister: one per organization, holding its books in SQLite on stable memory.
//!
//! Product features are added in later pull requests (see docs/release-1-plan.md).

use candid::{CandidType, Principal};
use serde::Deserialize;

pub mod api;
pub mod attributes;
pub mod bank_sync;
pub mod metrics_api;
mod stats;

pub mod announcements_api;
pub mod assistant_api;
pub mod availability_api;
#[cfg(feature = "bench")]
mod bench;
pub mod bills_api;
pub mod books_api;
pub mod budgets_api;
pub mod bulk_invites_api;
pub mod call_limits;
pub mod cash_api;
pub mod claims_api;
pub mod customers_api;
pub mod dashboards_api;
pub mod db;
pub mod digest_api;
pub mod directives_api;
pub mod files_api;
pub mod groups_api;
pub mod guard;
pub mod handover_api;
pub mod hiring_api;
pub mod holdings_api;
pub mod home_api;
#[cfg(test)]
mod hostile_candid;
pub mod hr_docs_api;
pub mod insights_api;
pub mod invoices_api;
pub mod job_changes_api;
pub mod licenses_api;
pub mod loyalty_api;
pub mod mailer;
pub mod map_api;
pub mod money_in;
pub mod moves_api;
pub mod ops_api;
pub mod outcall;
pub mod payroll_api;
pub mod people_api;
pub mod perf_reviews_api;
pub mod petty_cash_api;
pub mod plaid_sync;
pub mod pos_sync;
pub mod push_api;
pub mod report_versions_api;
pub mod reviews_api;
pub mod roles_api;
pub mod scenarios_api;
pub mod schedule_api;
pub mod search_api;
pub mod sensitive_api;
pub mod shares_api;
pub mod shift_requests_api;
pub mod shift_swaps_api;
#[cfg(feature = "staging-tools")]
mod staging_tools;
pub mod tasks_api;
pub mod time_api;
pub mod topup_api;
pub mod training_api;
pub mod work_style_api;

use announcements_api::*;
use api::*;
use assistant_api::{
    AskReply, AskRequest, AssistantOverview, AssistantSettings, ReceiptDraft, ReceiptRequest,
};
use availability_api::*;
use bills_api::*;
use books_api::*;
use bos_core::access::{self, GrantInput};
use bos_core::ledger::{self, AccountInput, JournalInput};
use bos_core::org::{self, EntityInput, NodeUpdate, UnitInput};
use bos_core::period;
use budgets_api::*;
use bulk_invites_api::*;
use claims_api::*;
use dashboards_api::*;
use digest_api::*;
use directives_api::*;
use files_api::*;
use groups_api::*;
use handover_api::*;
use home_api::*;
use insights_api::*;
use invoices_api::*;
use loyalty_api::*;
use map_api::*;
use ops_api::*;
use payroll_api::*;
use people_api::*;
use perf_reviews_api::*;
use report_versions_api::*;
use reviews_api::*;
use scenarios_api::*;
use schedule_api::*;
use search_api::*;
use sensitive_api::*;
use shares_api::*;
use shift_requests_api::*;
use shift_swaps_api::*;
use tasks_api::*;
use time_api::*;
use training_api::*;
use work_style_api::*;

/// Name reported by `health`, used by smoke tests after each deploy.
pub const CANISTER_NAME: &str = "organization";

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Storage {
    /// SQLite library version, proving the database engine is linked in.
    pub sqlite: String,
    /// Upgrades this database has survived.
    pub upgrades: u64,
    /// Schema version (number of migrations applied).
    pub schema: u32,
    /// Audit events stored.
    pub audit_events: u64,
}

#[derive(CandidType, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Health {
    pub canister: String,
    pub version: String,
    pub storage: Option<Storage>,
    /// Wasm heap in use, in bytes (#40); absent outside a canister.
    pub heap_bytes: Option<u64>,
}

/// Builds the health report without touching the IC system API, so it can be unit tested.
pub fn health_report() -> Health {
    let storage = db::with_conn(|c| {
        let (sqlite, upgrades) = db::storage_info(c).ok()?;
        Some(Storage {
            sqlite,
            upgrades,
            schema: bos_core::migrate::current(c).ok()?,
            audit_events: bos_core::audit::count(c).ok()?,
        })
    });
    Health {
        canister: CANISTER_NAME.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        storage,
        heap_bytes: heap_bytes(),
    }
}

/// Wasm heap in use, in bytes (#40): the cycles monitor compares it with the
/// canister's Wasm memory limit. None outside a canister.
pub fn heap_bytes() -> Option<u64> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(core::arch::wasm32::memory_size(0) as u64 * 65_536)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// Current time in nanoseconds (0 in native unit tests).
/// The owner froze changes (#73): timer jobs pause until it is lifted.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn frozen() -> bool {
    db::with_conn(|c| bos_core::ops::is_frozen(c))
}

pub(crate) fn now_ns() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        ic_cdk::api::time()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        0
    }
}

#[ic_cdk::init]
fn init() {
    db::configure();
    db::with_conn(|c| db::ensure_meta(c)).expect("create storage tables");
    db::migrate(now_ns());
    // Only feeds the burn figure on Operations: never fail an upgrade over it.
    let _ = db::with_conn(|c| bos_core::ops::record_upgrade(c, now_ns()));
    stats::mark_started(now_ns());
    bos_core::invitations::set_app_origins_source(guard::app_origins);
    pos_sync::arm();
    home_api::arm();
    tasks_api::arm();
    digest_api::arm();
    schedule_api::arm();
    bank_sync::arm();
    topup_api::arm();
    mailer::kick();
    push_api::kick();
}

#[ic_cdk::post_upgrade]
fn post_upgrade() {
    db::configure();
    db::with_conn(|c| db::record_upgrade(c)).expect("record upgrade");
    db::migrate(now_ns());
    // Only feeds the burn figure on Operations: never fail an upgrade over it.
    let _ = db::with_conn(|c| bos_core::ops::record_upgrade(c, now_ns()));
    stats::mark_started(now_ns());
    bos_core::invitations::set_app_origins_source(guard::app_origins);
    pos_sync::arm();
    home_api::arm();
    tasks_api::arm();
    digest_api::arm();
    schedule_api::arm();
    bank_sync::arm();
    topup_api::arm();
    mailer::kick();
    push_api::kick();
}

/// Liveness check used by the deploy pipeline's smoke test.
#[ic_cdk::query]
fn health() -> Health {
    health_report()
}

/// Cost filter for update calls; see `guard::accept_message`. Not a security check.
#[ic_cdk::inspect_message]
fn inspect_message() {
    let method = ic_cdk::api::msg_method_name();
    let caller = ic_cdk::api::msg_caller();
    // A client's invoice link: only a code that opens a live invoice gets in
    // (#454); the lookup reads only.
    if method == "open_shared_invoice" {
        let live = candid::decode_one::<String>(&ic_cdk::api::msg_arg_data())
            .map(|code| db::with_conn(|c| bos_core::invoices::link_is_live(c, &code, now_ns())))
            .unwrap_or(false);
        if !live {
            return;
        }
    }
    if guard::accept_message(
        &method,
        &caller.to_text(),
        ic_cdk::api::is_controller(&caller),
        now_ns(),
    ) {
        ic_cdk::api::accept_message();
    }
}

/// Makes `owner` the owner of this organization and creates it. Controllers only,
/// and only while the organization has no owner (first-time setup).
#[ic_cdk::update]
fn bootstrap_owner(req: BootstrapRequest) -> ApiResult<u64> {
    guard::controller("bootstrap_owner", |c, ctx| {
        access::bootstrap_owner(
            c,
            ctx,
            &req.owner.to_text(),
            &req.organization_name,
            &req.time_zone,
        )
        .map(|id| id as u64)
    })
}

/// Time zones a company or location can use.
#[ic_cdk::query]
fn time_zones() -> Vec<String> {
    guard::public("time_zones", || {
        org::TIME_ZONES.iter().map(|z| z.to_string()).collect()
    })
}

/// Creates a one-time owner invite, valid for 24 hours; an earlier unused one stops
/// working. Controllers only, and only while the organization has no owner.
#[ic_cdk::update]
async fn create_owner_invite() -> ApiResult<OwnerInvite> {
    guard::require_controller("create_owner_invite")?;
    let random = random_code("create_owner_invite").await?;
    guard::controller("create_owner_invite", |c, ctx| {
        bos_core::invite::create(c, ctx, random).map(Into::into)
    })
}

/// Accepts an owner invite: you become the owner of a new organization.
#[ic_cdk::update]
fn redeem_owner_invite(req: RedeemInvite) -> ApiResult<u64> {
    guard::invite("redeem_owner_invite", |c, ctx| {
        bos_core::invite::redeem(c, ctx, &req.code, &req.organization_name, &req.time_zone)
            .map(|id| id as u64)
    })
}

/// 32 bytes of randomness from the management canister (unpredictable to any
/// single replica).
#[cfg(target_arch = "wasm32")]
async fn random_bytes() -> ApiResult<[u8; bos_core::invite::CODE_BYTES]> {
    let fail =
        |what: &str| ApiError::Invalid(format!("could not get randomness ({what}); try again"));
    let reply = ic_cdk::call::Call::bounded_wait(Principal::management_canister(), "raw_rand")
        .await
        .map_err(|_| fail("call"))?;
    let bytes: Vec<u8> = reply.candid().map_err(|_| fail("decode"))?;
    bytes.try_into().map_err(|_| fail("length"))
}

#[cfg(not(target_arch = "wasm32"))]
async fn random_bytes() -> ApiResult<[u8; bos_core::invite::CODE_BYTES]> {
    Ok([0; bos_core::invite::CODE_BYTES])
}

/// Randomness for `method`, only once the caller passes its cost filter, so a
/// caller who will be refused costs no management-canister call (#200).
async fn random_code(method: &str) -> ApiResult<[u8; bos_core::invite::CODE_BYTES]> {
    guard::before_cost(method)?;
    random_bytes().await
}

/// Who you are and the access you have now.
#[ic_cdk::query]
fn whoami() -> ApiResult<Me> {
    guard::signed_in("whoami", |c, ctx| {
        let freeze = bos_core::ops::freeze_state(c)?;
        Ok(Me {
            principal: Principal::from_text(&ctx.actor).unwrap_or(Principal::anonymous()),
            grants: access::active_grants(c, &ctx.actor, ctx.now_ns)?
                .into_iter()
                .map(Into::into)
                .collect(),
            session_hours: bos_core::ops::my_session_hours(c, &ctx.actor, ctx.now_ns)?,
            frozen: freeze.frozen,
            frozen_reason: freeze.reason,
        })
    })
}

/// The organization, companies and locations you can see.
#[ic_cdk::query]
fn list_nodes() -> ApiResult<Vec<NodeView>> {
    guard::query("list_nodes", |c, ctx| {
        Ok(org::list_nodes(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a company or holding company.
#[ic_cdk::update]
fn create_legal_entity(input: NewLegalEntity) -> ApiResult<u64> {
    guard::update("create_legal_entity", None, |c, ctx| {
        org::create_legal_entity(
            c,
            ctx,
            &EntityInput {
                name: input.name,
                entity_type: input.entity_type.into(),
                tax_id: input.tax_id,
                fiscal_year_start_month: input.fiscal_year_start_month,
                basis: input.basis.into(),
                time_zone: input.time_zone,
            },
        )
        .map(|id| id as u64)
    })
}

/// Adds a location, head office or holding office to a company.
#[ic_cdk::update]
fn create_unit(input: NewUnit) -> ApiResult<u64> {
    let entity = id(input.legal_entity_id)?;
    guard::update("create_unit", Some(entity), |c, ctx| {
        org::create_unit(
            c,
            ctx,
            &UnitInput {
                legal_entity_id: entity,
                kind: input.kind.into(),
                name: input.name,
                time_zone: input.time_zone,
                address: input.address,
            },
        )
        .map(|id| id as u64)
    })
}

/// Changes a company's or location's name, time zone, tax id, fiscal year or basis.
#[ic_cdk::update]
fn update_node(node_id: u64, changes: NodeChanges) -> ApiResult<()> {
    let node = id(node_id)?;
    guard::update("update_node", Some(node), |c, ctx| {
        org::update_node(
            c,
            ctx,
            node,
            &NodeUpdate {
                name: changes.name,
                time_zone: changes.time_zone,
                tax_id: changes.tax_id,
                fiscal_year_start_month: changes.fiscal_year_start_month,
                basis: changes.basis.map(Into::into),
                address: changes.address,
            },
        )
    })
}

/// Archives a company or location; everything is kept and can be restored.
#[ic_cdk::update]
fn archive_node(node_id: u64) -> ApiResult<()> {
    let node = id(node_id)?;
    guard::update("archive_node", Some(node), |c, ctx| {
        org::set_archived(c, ctx, node, true)
    })
}

/// Restores an archived company or location.
#[ic_cdk::update]
fn restore_node(node_id: u64) -> ApiResult<()> {
    let node = id(node_id)?;
    guard::update("restore_node", Some(node), |c, ctx| {
        org::set_archived(c, ctx, node, false)
    })
}

/// Gives a person a role at a place, operate or oversee, with optional dates.
#[ic_cdk::update]
fn grant_access(req: GrantRequest) -> ApiResult<u64> {
    let node = id(req.node_id)?;
    let custom_role_id = req.custom_role_id.map(id).transpose()?;
    let grant_id = guard::update("grant_access", Some(node), |c, ctx| {
        access::grant_direct(
            c,
            ctx,
            &GrantInput {
                principal: req.principal.to_text(),
                role: req.role.into(),
                node_id: node,
                mode: req.mode.into(),
                valid_from_ns: req.valid_from_ns,
                valid_to_ns: req.valid_to_ns,
                custom_role_id,
            },
        )
        .map(|id| id as u64)
    })?;
    // An Admin or Owner grant queues an email to the owner.
    mailer::kick();
    Ok(grant_id)
}

/// Changes someone's role (0048): the new role ends the old grant when it
/// starts. Admin and HR changes wait 24 hours; cancel with revoke_access.
#[ic_cdk::update]
fn change_role(req: ChangeRoleRequest) -> ApiResult<u64> {
    let grant = id(req.grant_id)?;
    let node = req.node_id.map(id).transpose()?;
    let custom_role_id = req.custom_role_id.map(id).transpose()?;
    let new_id = guard::update("change_role", node, |c, ctx| {
        access::change_role(
            c,
            ctx,
            &access::RoleChange {
                grant_id: grant,
                role: req.role.into(),
                node_id: node,
                mode: req.mode.into(),
                custom_role_id,
            },
        )
    })?;
    // The owner hears about every role change by email.
    mailer::kick();
    Ok(new_id as u64)
}

/// Ends a grant now; the person's next call is denied.
#[ic_cdk::update]
fn revoke_access(grant_id: u64) -> ApiResult<()> {
    let grant = id(grant_id)?;
    guard::update("revoke_access", None, |c, ctx| {
        access::revoke(c, ctx, grant)
    })
}

/// Every role with its permissions, for the Roles screen (#242).
#[ic_cdk::query]
fn list_roles() -> ApiResult<RolesPage> {
    guard::query("list_roles", |c, ctx| {
        Ok(roles_page(bos_core::roles::list(c, ctx)?))
    })
}

/// Switches one permission on or off for a role. Everyday permissions: admins
/// and the owner, at once. Owner-only ones: the owner; giving one waits 24 hours.
#[ic_cdk::update]
fn set_role_permission(req: SetRolePermissionRequest) -> ApiResult<RoleChangeView> {
    let role = req.role.try_into()?;
    let out = guard::update("set_role_permission", None, |c, ctx| {
        bos_core::roles::set_permission(c, ctx, role, &req.permission, req.allowed).map(Into::into)
    })?;
    mailer::kick();
    Ok(out)
}

/// Cancels an owner-only role change still waiting its 24 hours.
#[ic_cdk::update]
fn cancel_role_change(change_id: u64) -> ApiResult<()> {
    let change = id(change_id)?;
    guard::update("cancel_role_change", None, |c, ctx| {
        bos_core::roles::cancel_change(c, ctx, change)
    })
}

/// Puts a role back to its defaults; returns how many permissions changed.
#[ic_cdk::update]
fn reset_role(role: RoleRefArg) -> ApiResult<u32> {
    let role = role.try_into()?;
    let out = guard::update("reset_role", None, |c, ctx| {
        bos_core::roles::reset(c, ctx, role)
    })?;
    mailer::kick();
    Ok(out)
}

/// Copies a built-in role (not Owner or Admin) into a new custom role.
#[ic_cdk::update]
fn create_custom_role(req: CreateCustomRoleRequest) -> ApiResult<u64> {
    let out = guard::update("create_custom_role", None, |c, ctx| {
        bos_core::roles::create_custom(c, ctx, &req.name, req.base.into()).map(|i| i as u64)
    })?;
    mailer::kick();
    Ok(out)
}

/// Deletes a custom role nobody holds.
#[ic_cdk::update]
fn delete_custom_role(role_id: u64) -> ApiResult<()> {
    let role = id(role_id)?;
    guard::update("delete_custom_role", None, |c, ctx| {
        bos_core::roles::delete_custom(c, ctx, role)
    })
}

/// The quarterly access review (#289): every grant in force. The owner only.
#[ic_cdk::query]
fn access_review() -> ApiResult<roles_api::AccessReviewView> {
    guard::query("access_review", |c, ctx| {
        bos_core::access_review::page(c, ctx).map(Into::into)
    })
}

/// Finishes the access review: ends the listed grants and keeps the rest.
#[ic_cdk::update]
fn finish_access_review(remove: Vec<u64>) -> ApiResult<roles_api::AccessReviewRecordView> {
    let ids = remove.into_iter().map(id).collect::<Result<Vec<_>, _>>()?;
    guard::update("finish_access_review", None, |c, ctx| {
        bos_core::access_review::finish(c, ctx, &ids).map(Into::into)
    })
}

/// The caller's authenticator codes: set up, required, confirmed (#288).
#[ic_cdk::query]
fn my_code_status() -> ApiResult<roles_api::CodeStatusView> {
    guard::query("my_code_status", |c, ctx| {
        bos_core::mfa::status(c, ctx).map(Into::into)
    })
}

/// Sets up the caller's authenticator app: the 20-byte secret the browser made
/// and the first code the app shows. The secret is never returned.
#[ic_cdk::update]
fn finish_code_setup(secret: Vec<u8>, code: String) -> ApiResult<()> {
    guard::update("finish_code_setup", None, |c, ctx| {
        bos_core::mfa::enroll(c, ctx, &secret, &code)
    })
}

/// Confirms a code; a right one covers high-risk changes for 15 minutes.
/// Returns false for a wrong code.
#[ic_cdk::update]
fn confirm_code(code: String) -> ApiResult<bool> {
    guard::update("confirm_code", None, |c, ctx| {
        bos_core::mfa::confirm(c, ctx, &code)
    })
}

/// Which roles require authenticator codes (the owner and admins).
#[ic_cdk::query]
fn code_requirements() -> ApiResult<roles_api::CodeRequirementsView> {
    guard::query("code_requirements", |c, ctx| {
        bos_core::mfa::requirements(c, ctx).map(Into::into)
    })
}

/// Requires codes for a role at once, or stops requiring them after 24 hours.
#[ic_cdk::update]
fn set_code_requirement(role: RoleKey, required: bool) -> ApiResult<u64> {
    guard::update("set_code_requirement", None, |c, ctx| {
        bos_core::mfa::set_requirement(c, ctx, role.into(), required)
    })
}

/// The same reset with the controller key, for a sole owner who lost their
/// phone (hosting runbook).
#[ic_cdk::update]
fn reset_codes_by_controller(principal: String) -> ApiResult<()> {
    guard::controller("reset_codes_by_controller", |c, ctx| {
        bos_core::mfa::reset_by_controller(c, ctx, &principal)
    })
}

/// Clears someone's authenticator after a lost phone (the owner only).
#[ic_cdk::update]
fn reset_codes(principal: String) -> ApiResult<()> {
    guard::update("reset_codes", None, |c, ctx| {
        bos_core::mfa::reset(c, ctx, &principal)
    })
}

/// Grants in force at a place and everything under it.
#[ic_cdk::query]
fn list_grants(node_id: u64) -> ApiResult<Vec<GrantView>> {
    let node = id(node_id)?;
    guard::query("list_grants", |c, ctx| {
        Ok(access::list_grants(c, ctx, node)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Grants made but not started yet at a place and under it: Admin and Owner
/// grants wait 24 hours, and the owner can cancel them with revoke_access.
#[ic_cdk::query]
fn list_pending_grants(node_id: u64) -> ApiResult<Vec<GrantView>> {
    let node = id(node_id)?;
    guard::query("list_pending_grants", |c, ctx| {
        Ok(access::list_pending_grants(c, ctx, node)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A company's approval limits per role, journals and expenses.
#[ic_cdk::query]
fn list_approval_limits(legal_entity_id: u64) -> ApiResult<Vec<ApprovalLimitView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_approval_limits", |c, ctx| {
        Ok(bos_core::limits::list(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Who checks each company's bookkeeping entries (decision 0083, owner only): a
/// second person while two or more people can work the books, else the one
/// person approves their own, marked as self-approved.
#[ic_cdk::query]
fn bookkeeping_checks() -> ApiResult<Vec<BookkeepingChecksView>> {
    guard::query("bookkeeping_checks", |c, ctx| {
        Ok(bos_core::self_approval::overview(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Changes one role's approval limit at a company (owner only). No limit_cents
/// means no limit.
#[ic_cdk::update]
fn set_approval_limit(req: SetApprovalLimit) -> ApiResult<()> {
    let entity = id(req.legal_entity_id)?;
    let cents = req
        .limit_cents
        .map(|c| {
            i64::try_from(c).map_err(|_| ApiError::Invalid("that limit is out of range".into()))
        })
        .transpose()?;
    guard::update("set_approval_limit", Some(entity), |c, ctx| {
        bos_core::limits::set(c, ctx, entity, req.kind.into(), req.role.into(), cents)
    })
}

/// Job titles, business lines and programs, archived ones included.
#[ic_cdk::query]
fn list_catalogs() -> ApiResult<CatalogsView> {
    guard::query("list_catalogs", |c, ctx| {
        Ok(bos_core::catalogs::list(c, ctx)?.into())
    })
}

/// Adds a job title (no id) or changes one; returns its id. Owner and admins.
#[ic_cdk::update]
fn save_job_title(t: JobTitleView) -> ApiResult<u64> {
    let core = t.to_core()?;
    guard::update("save_job_title", None, |c, ctx| {
        bos_core::catalogs::save_job_title(c, ctx, &core).map(|id| id as u64)
    })
}

/// Adds a business line (no id) or changes one; returns its id. Owner and admins.
#[ic_cdk::update]
fn save_business_line(l: BusinessLineView) -> ApiResult<u64> {
    let core = l.to_core()?;
    guard::update("save_business_line", None, |c, ctx| {
        bos_core::catalogs::save_business_line(c, ctx, &core).map(|id| id as u64)
    })
}

/// Adds a program (no id) or changes one; returns its id. Owner and admins.
#[ic_cdk::update]
fn save_program(p: ProgramView) -> ApiResult<u64> {
    let core = p.to_core()?;
    guard::update("save_program", None, |c, ctx| {
        bos_core::catalogs::save_program(c, ctx, &core).map(|id| id as u64)
    })
}

/// Archives or restores a catalog item; nothing is deleted.
#[ic_cdk::update]
fn archive_catalog_item(catalog: CatalogKey, item_id: u64, archived: bool) -> ApiResult<()> {
    let item = id(item_id)?;
    guard::update("archive_catalog_item", None, |c, ctx| {
        bos_core::catalogs::set_archived(c, ctx, catalog.into(), item, archived)
    })
}

/// The team directory: people with a job at the places the caller reaches,
/// optionally only at one place. Former staff are included (jobs not current).
#[ic_cdk::query]
fn list_people(place_id: Option<u64>) -> ApiResult<Vec<PersonView>> {
    let place = place_id.map(id).transpose()?;
    guard::query("list_people", |c, ctx| {
        Ok(bos_core::people::directory(c, ctx, place)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One person; personal fields for HR and the person only.
#[ic_cdk::query]
fn get_person(person_id: u64) -> ApiResult<PersonView> {
    let pid = id(person_id)?;
    guard::query("get_person", |c, ctx| {
        Ok(bos_core::people::get_person(c, ctx, pid)?.into())
    })
}

/// Adds a person with their first job (no id), or changes their work details.
/// Returns the person's id. HR, per company.
#[ic_cdk::update]
fn save_person(p: PersonInputView) -> ApiResult<u64> {
    let (person, job) = p.to_core()?;
    guard::update("save_person", None, |c, ctx| {
        bos_core::people::save_person(c, ctx, &person, job.as_ref()).map(|id| id as u64)
    })
}

/// Adds or changes a job (end it with a last day). Returns its id. HR, per company.
#[ic_cdk::update]
fn save_job(j: JobInputView) -> ApiResult<u64> {
    let job = j.to_core()?;
    guard::update("save_job", None, |c, ctx| {
        bos_core::people::save_job(c, ctx, &job).map(|id| id as u64)
    })
}

/// The caller's own profile and settings ("Me").
#[ic_cdk::query]
fn my_profile() -> ApiResult<MyProfileView> {
    guard::query("my_profile", |c, ctx| {
        Ok(bos_core::people::my_profile(c, ctx)?.into())
    })
}

/// The caller changes their own profile fields and settings.
#[ic_cdk::update]
fn update_my_profile(u: MyProfileUpdate) -> ApiResult<()> {
    let core = u.into();
    guard::update("update_my_profile", None, |c, ctx| {
        bos_core::people::update_my_profile(c, ctx, &core)
    })
}

/// Someone with access but no directory record (the owner, say) adds
/// themselves with a name and work phone (#389).
#[ic_cdk::update]
fn join_directory(name: String, work_phone: Option<String>) -> ApiResult<u64> {
    if name.len() > 1_000 || work_phone.as_ref().is_some_and(|p| p.len() > 1_000) {
        return Err(ApiError::Invalid("too long".into()));
    }
    guard::update("join_directory", None, |c, ctx| {
        bos_core::people::join_directory(c, ctx, &name, &work_phone).map(|id| id as u64)
    })
}

/// The caller sets their profile picture to an image they uploaded, or
/// removes it (#389).
#[ic_cdk::update]
fn set_my_picture(file_id: Option<u64>) -> ApiResult<()> {
    guard::update("set_my_picture", None, |c, ctx| {
        bos_core::people::set_my_picture(c, ctx, file_id.map(|f| f as i64))
    })
}

/// The caller's pinned screens (#391), in their order.
#[ic_cdk::query]
fn my_pins() -> ApiResult<Vec<PinView>> {
    guard::query("my_pins", |c, ctx| {
        Ok(bos_core::pins::my_pins(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Replaces the caller's pinned screens (up to 12).
#[ic_cdk::update]
fn set_pins(pins: Vec<PinView>) -> ApiResult<()> {
    if pins.len() > bos_core::pins::MAX_PINS
        || pins
            .iter()
            .any(|p| p.path.len() > 1_000 || p.title.len() > 1_000)
    {
        return Err(ApiError::Invalid("too many or too long".into()));
    }
    let pins: Vec<bos_core::pins::Pin> = pins.into_iter().map(Into::into).collect();
    guard::update("set_pins", None, |c, ctx| {
        bos_core::pins::set_pins(c, ctx, &pins)
    })
}

/// The caller's clock: where they can clock in, whether they are clocked in,
/// and their entries that started in the period (up to 62 days).
#[ic_cdk::query]
fn my_time(from_ns: u64, to_ns: u64) -> ApiResult<MyTimeView> {
    guard::query("my_time", |c, ctx| {
        Ok(bos_core::time::my_time(c, ctx, from_ns, to_ns)?.into())
    })
}

/// Clocks the caller in for one of their jobs; returns the entry id. An offline
/// phone sends its own clock, which is kept and flagged.
#[ic_cdk::update]
fn clock_in(job_id: u64, device_time_ns: Option<u64>) -> ApiResult<u64> {
    let job = id(job_id)?;
    guard::update("clock_in", None, |c, ctx| {
        bos_core::time::clock_in(c, ctx, job, device_time_ns).map(|v| v as u64)
    })
}

/// Clocks the caller in with the place's check (#444): a Face ID answer, a photo
/// or the reason it was skipped. A missed check never blocks; it is recorded.
#[ic_cdk::update]
fn clock_in_checked(req: ClockInRequest) -> ApiResult<u64> {
    let job = id(req.job_id)?;
    let proof = req.proof.as_ref().map(ClockProof::to_core);
    let origins = guard::passkey_origins();
    guard::update("clock_in_checked", None, |c, ctx| {
        bos_core::time::clock_in_checked(c, ctx, job, req.device_time_ns, proof.as_ref(), &origins)
            .map(|v| v as u64)
    })
}

/// A one-time challenge for Face ID (#444): to set it up on this phone
/// (`setup`) or to clock in. Good for five minutes.
#[ic_cdk::update]
async fn clock_check_challenge(setup: bool) -> ApiResult<Vec<u8>> {
    let random = random_code("clock_check_challenge").await?;
    guard::update("clock_check_challenge", None, |c, ctx| {
        bos_core::clock_check::challenge(c, ctx, setup, random)
    })
}

/// Keeps the Face ID passkey the caller just set up on their phone (#444).
#[ic_cdk::update]
fn add_clock_face_id(key: NewFaceId) -> ApiResult<()> {
    let core = key.to_core();
    let origins = guard::passkey_origins();
    guard::update("add_clock_face_id", None, |c, ctx| {
        bos_core::clock_check::register_mine(c, ctx, &core, &origins)
    })
}

/// Places that check clock-ins, with what they ask for (#444).
#[ic_cdk::query]
fn clock_check_settings() -> ApiResult<Vec<ClockCheckSetting>> {
    guard::query("clock_check_settings", |c, ctx| {
        Ok(bos_core::clock_check::settings(c, ctx)?
            .into_iter()
            .map(|(p, m)| ClockCheckSetting {
                place_id: p as u64,
                mode: m.into(),
            })
            .collect())
    })
}

/// Turns the clock-in check on or off at a place (owner or admin).
#[ic_cdk::update]
fn set_clock_check(place_id: u64, mode: ClockCheckMode) -> ApiResult<()> {
    let place = id(place_id)?;
    guard::update("set_clock_check", None, |c, ctx| {
        bos_core::clock_check::set_mode(c, ctx, place, mode.into())
    })
}

/// Every place's own clock rules (#459, #460).
#[ic_cdk::query]
fn clock_rules() -> ApiResult<Vec<ClockRulesView>> {
    guard::query("clock_rules", |c, ctx| {
        Ok(bos_core::time_fix::rule_settings(c, ctx)?
            .into_iter()
            .map(|(n, s)| ClockRulesView::from_core(n, s))
            .collect())
    })
}

/// Sets a place's clock rules (Owner or Global Admin there).
#[ic_cdk::update]
fn set_clock_rules(rules: ClockRulesView) -> ApiResult<()> {
    let node = id(rules.node_id)?;
    guard::update("set_clock_rules", None, |c, ctx| {
        bos_core::time_fix::set_rules(c, ctx, node, &rules.to_core())
    })
}

/// Takes back the caller's clock-in or clock-out from the last minute (#459).
#[ic_cdk::update]
fn undo_punch() -> ApiResult<UndoneKind> {
    guard::update("undo_punch", None, |c, ctx| {
        bos_core::time_fix::undo(c, ctx).map(Into::into)
    })
}

/// Asks the caller's manager to fix their time (#459).
#[ic_cdk::update]
fn request_time_fix(input: TimeFixInput) -> ApiResult<u64> {
    let core = input.to_core()?;
    guard::update("request_time_fix", None, |c, ctx| {
        bos_core::time_fix::request(c, ctx, &core).map(|v| v as u64)
    })
}

/// A place's week of shifts, Monday first, for planning (#461).
#[ic_cdk::query]
fn schedule_week(place_id: u64, date: String) -> ApiResult<ScheduleWeekView> {
    let place = id(place_id)?;
    guard::query("schedule_week", |c, ctx| {
        Ok(bos_core::schedule::week(c, ctx, place, &date)?.into())
    })
}

/// Adds or changes a shift; it stays a draft until the week is published.
#[ic_cdk::update]
fn save_shift(input: ShiftInputView) -> ApiResult<u64> {
    let core = input.to_core()?;
    let confirm = input.confirm_license.unwrap_or(false);
    guard::update("save_shift", None, |c, ctx| {
        bos_core::schedule::save_checked(c, ctx, &core, confirm).map(|v| v as u64)
    })
}

/// Takes a shift off the schedule.
#[ic_cdk::update]
fn remove_shift(shift_id: u64) -> ApiResult<()> {
    let shift = id(shift_id)?;
    guard::update("remove_shift", None, |c, ctx| {
        bos_core::schedule::remove(c, ctx, shift)
    })
}

/// Copies last week's shifts into the week of `date` as drafts.
#[ic_cdk::update]
fn copy_last_week(place_id: u64, date: String) -> ApiResult<u32> {
    let place = id(place_id)?;
    guard::update("copy_last_week", None, |c, ctx| {
        bos_core::schedule::copy_last_week(c, ctx, place, &date)
    })
}

/// Publishes the week's drafts and tells each person.
#[ic_cdk::update]
fn publish_schedule(place_id: u64, date: String) -> ApiResult<u32> {
    let place = id(place_id)?;
    guard::update("publish_schedule", None, |c, ctx| {
        bos_core::schedule::publish(c, ctx, place, &date)
    })
}

/// What adding shifts would do: the days, and warnings or refusals (#598).
#[ic_cdk::query]
fn check_shifts(input: AddShiftsInput) -> ApiResult<ShiftChecksView> {
    let core = input.to_core()?;
    guard::query("check_shifts", |c, ctx| {
        Ok(bos_core::schedule_plan::check(c, ctx, &core)?.into())
    })
}

/// Adds shifts on several days, repeating weekly, as drafts or open shifts;
/// `publish` publishes the weeks they fall in. All or nothing (#598).
#[ic_cdk::update]
fn add_shifts(input: AddShiftsInput, publish: bool) -> ApiResult<Vec<u64>> {
    let core = input.to_core()?;
    let ids = guard::update("add_shifts", None, |c, ctx| {
        bos_core::schedule_plan::add(c, ctx, &core, publish)
            .map(|v| v.into_iter().map(|i| i as u64).collect())
    })?;
    push_api::kick();
    Ok(ids)
}

/// The caller confirms their published week, or says what's wrong (#598).
#[ic_cdk::update]
fn confirm_my_week(date: String, ok: bool, note: Option<String>) -> ApiResult<u32> {
    let n = guard::update("confirm_my_week", None, |c, ctx| {
        bos_core::schedule_plan::confirm_week(c, ctx, &date, ok, note.as_deref())
    })?;
    push_api::kick();
    Ok(n)
}

/// Who confirmed their published shifts at a place that week (#598).
#[ic_cdk::query]
fn schedule_confirmations(place_id: u64, date: String) -> ApiResult<ScheduleConfirmationsView> {
    let place = id(place_id)?;
    guard::query("schedule_confirmations", |c, ctx| {
        Ok(bos_core::schedule_plan::confirmations(c, ctx, place, &date)?.into())
    })
}

/// Reminds one person to confirm their week, at most every 12 hours (#598).
#[ic_cdk::update]
fn remind_to_confirm(place_id: u64, date: String, person_id: u64) -> ApiResult<()> {
    let place = id(place_id)?;
    let person = id(person_id)?;
    guard::update("remind_to_confirm", None, |c, ctx| {
        bos_core::schedule_plan::remind_to_confirm(c, ctx, place, &date, person)
    })?;
    push_api::kick();
    Ok(())
}

/// A place's scheduling rules and closed days (#598).
#[ic_cdk::query]
fn schedule_rules(place_id: u64) -> ApiResult<ScheduleRulesView> {
    let place = id(place_id)?;
    guard::query("schedule_rules", |c, ctx| {
        Ok(bos_core::schedule_plan::rules(c, ctx, place)?.into())
    })
}

/// Sets a place's scheduling rules and closed days (Owners and Global Admins).
#[ic_cdk::update]
fn set_schedule_rules(place_id: u64, input: ScheduleRulesInput) -> ApiResult<()> {
    let place = id(place_id)?;
    let (rules, closed) = input.to_core()?;
    guard::update("set_schedule_rules", None, |c, ctx| {
        bos_core::schedule_plan::set_rules(c, ctx, place, &rules, &closed)
    })
}

/// The caller's published shifts ahead.
#[ic_cdk::query]
fn my_schedule() -> ApiResult<MyScheduleView> {
    guard::query("my_schedule", |c, ctx| {
        Ok(bos_core::schedule::mine(c, ctx)?.into())
    })
}

/// The app's key for phone notifications (#487), made on first use. The browser
/// needs it to turn notifications on; the private half never leaves the canister.
#[ic_cdk::update]
async fn push_key() -> ApiResult<String> {
    if let Some(k) = guard::update("push_key", None, bos_core::push::public_key)? {
        return Ok(k);
    }
    let seed = random_code("push_key").await?;
    guard::update("push_key", None, |c, ctx| {
        bos_core::push::ensure_key(c, ctx, &seed)
    })
}

/// Turns phone notifications on for the caller's phone (or refreshes it).
#[ic_cdk::update]
fn push_subscribe(sub: push_api::PushSubscribeInput) -> ApiResult<u64> {
    if sub.endpoint.len() > 1_000
        || sub.p256dh.len() > 200
        || sub.auth.len() > 100
        || sub.label.len() > 400
    {
        return Err(ApiError::Invalid("too long".into()));
    }
    let sub = sub.into();
    guard::update("push_subscribe", None, |c, ctx| {
        bos_core::push::subscribe(c, ctx, &sub).map(|id| id as u64)
    })
}

/// Turns phone notifications off for the caller's phone with this address.
#[ic_cdk::update]
fn push_unsubscribe(endpoint: String) -> ApiResult<bool> {
    if endpoint.len() > 1_000 {
        return Err(ApiError::Invalid("too long".into()));
    }
    guard::update("push_unsubscribe", None, |c, ctx| {
        bos_core::push::unsubscribe(c, ctx, &endpoint)
    })
}

/// Removes one of the caller's phones from notifications.
#[ic_cdk::update]
fn remove_push_device(device_id: u64) -> ApiResult<bool> {
    let device = id(device_id)?;
    guard::update("remove_push_device", None, |c, ctx| {
        bos_core::push::remove_device(c, ctx, device)
    })
}

/// The caller's phones with notifications on.
#[ic_cdk::query]
fn my_push_devices() -> ApiResult<Vec<push_api::PushDeviceView>> {
    guard::query("my_push_devices", |c, ctx| {
        Ok(bos_core::push::devices(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sends a test notification to the caller's phones, so they can see it works.
#[ic_cdk::update]
fn test_push() -> ApiResult<u32> {
    let n = guard::update("test_push", None, bos_core::push::test)?;
    push_api::kick();
    Ok(n)
}

/// The caller's own time fixes from the last 30 days.
#[ic_cdk::query]
fn my_time_fixes() -> ApiResult<Vec<TimeFixView>> {
    guard::query("my_time_fixes", |c, ctx| {
        Ok(bos_core::time_fix::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Time fixes waiting on the caller.
#[ic_cdk::query]
fn time_fixes_to_approve() -> ApiResult<Vec<TimeFixView>> {
    guard::query("time_fixes_to_approve", |c, ctx| {
        Ok(bos_core::time_fix::to_approve(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Approves a time fix, or sends it back with a note.
#[ic_cdk::update]
fn decide_time_fix(fix_id: u64, approve: bool, note: Option<String>) -> ApiResult<()> {
    let fix = id(fix_id)?;
    guard::update("decide_time_fix", None, |c, ctx| {
        bos_core::time_fix::decide(c, ctx, fix, approve, note.as_deref())
    })
}

/// The person takes back a time fix that is still waiting.
#[ic_cdk::update]
fn cancel_time_fix(fix_id: u64) -> ApiResult<()> {
    let fix = id(fix_id)?;
    guard::update("cancel_time_fix", None, |c, ctx| {
        bos_core::time_fix::cancel(c, ctx, fix)
    })
}

/// Asks for a shift: an open shift, or any day and time at one of the caller's
/// places (#595). Each approver there gets a task.
#[ic_cdk::update]
fn ask_for_shift(input: ShiftAskInput) -> ApiResult<u64> {
    let core = input.to_core()?;
    guard::update("ask_for_shift", None, |c, ctx| {
        bos_core::shift_requests::ask(c, ctx, &core).map(|v| v as u64)
    })
}

/// The caller's shift requests: waiting ones and the last 30 days.
#[ic_cdk::query]
fn my_shift_requests() -> ApiResult<Vec<ShiftRequestView>> {
    guard::query("my_shift_requests", |c, ctx| {
        Ok(bos_core::shift_requests::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Shift requests waiting on the caller.
#[ic_cdk::query]
fn shift_requests_to_approve() -> ApiResult<Vec<ShiftRequestView>> {
    guard::query("shift_requests_to_approve", |c, ctx| {
        Ok(bos_core::shift_requests::to_approve(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Approves a shift request (the shift is published) or sends it back.
#[ic_cdk::update]
fn decide_shift_request(request_id: u64, approve: bool, note: Option<String>) -> ApiResult<()> {
    let req = id(request_id)?;
    if note.as_ref().is_some_and(|n| n.len() > 2_000) {
        return Err(ApiError::Invalid("too long".into()));
    }
    guard::update("decide_shift_request", None, |c, ctx| {
        bos_core::shift_requests::decide(c, ctx, req, approve, note.as_deref())
    })
}

/// The person takes back a shift request that is still waiting.
#[ic_cdk::update]
fn cancel_shift_request(request_id: u64) -> ApiResult<()> {
    let req = id(request_id)?;
    guard::update("cancel_shift_request", None, |c, ctx| {
        bos_core::shift_requests::cancel(c, ctx, req)
    })
}

/// The person reminds the approvers (once every 12 hours).
#[ic_cdk::update]
fn remind_shift_request(request_id: u64) -> ApiResult<u32> {
    let req = id(request_id)?;
    let n = guard::update("remind_shift_request", None, |c, ctx| {
        bos_core::shift_requests::remind(c, ctx, req)
    })?;
    push_api::kick();
    Ok(n)
}

/// Posts an open shift people at the place can ask for.
#[ic_cdk::update]
fn post_open_shift(input: ShiftSlotInput) -> ApiResult<u64> {
    let core = input.to_core()?;
    let id = guard::update("post_open_shift", None, |c, ctx| {
        bos_core::shift_requests::post_open(c, ctx, &core).map(|v| v as u64)
    })?;
    // Alerts to people it fits (#597).
    push_api::kick();
    Ok(id)
}

/// Takes an open shift down; waiting requests for it are closed.
#[ic_cdk::update]
fn remove_open_shift(open_shift_id: u64) -> ApiResult<()> {
    let open = id(open_shift_id)?;
    guard::update("remove_open_shift", None, |c, ctx| {
        bos_core::shift_requests::remove_open(c, ctx, open)
    })
}

/// Open shifts ahead at a place, for its planners.
#[ic_cdk::query]
fn open_shifts_at(place_id: u64) -> ApiResult<Vec<OpenShiftView>> {
    let place = id(place_id)?;
    guard::query("open_shifts_at", |c, ctx| {
        Ok(bos_core::shift_requests::open_at(c, ctx, place)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Open shifts the caller could ask for.
#[ic_cdk::query]
fn my_open_shifts() -> ApiResult<Vec<OpenShiftView>> {
    guard::query("my_open_shifts", |c, ctx| {
        Ok(bos_core::shift_requests::open_for_me(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Offers one of the caller's published shifts: a swap, a give-away to a
/// coworker (who accepts first) or to anyone at the place (#596).
#[ic_cdk::update]
fn ask_shift_swap(input: ShiftSwapInput) -> ApiResult<u64> {
    let core = input.to_core()?;
    let id = guard::update("ask_shift_swap", None, |c, ctx| {
        bos_core::shift_swaps::ask(c, ctx, &core).map(|v| v as u64)
    })?;
    push_api::kick();
    Ok(id)
}

/// The named coworker accepts or declines a swap.
#[ic_cdk::update]
fn answer_shift_swap(swap_id: u64, accept: bool) -> ApiResult<ShiftSwapOutcome> {
    let swap = id(swap_id)?;
    let out = guard::update("answer_shift_swap", None, |c, ctx| {
        bos_core::shift_swaps::answer(c, ctx, swap, accept)
    })?;
    push_api::kick();
    Ok(out.into())
}

/// An approver approves a swap (the shifts move), sends it back or offers the
/// shift to everyone at the place.
#[ic_cdk::update]
fn decide_shift_swap(swap_id: u64, decision: ShiftSwapDecision) -> ApiResult<ShiftSwapOutcome> {
    let swap = id(swap_id)?;
    let core = decision.to_core()?;
    let out = guard::update("decide_shift_swap", None, |c, ctx| {
        bos_core::shift_swaps::decide(c, ctx, swap, &core)
    })?;
    push_api::kick();
    Ok(out.into())
}

/// The person takes back a swap that is still waiting.
#[ic_cdk::update]
fn cancel_shift_swap(swap_id: u64) -> ApiResult<()> {
    let swap = id(swap_id)?;
    guard::update("cancel_shift_swap", None, |c, ctx| {
        bos_core::shift_swaps::cancel(c, ctx, swap)
    })
}

/// The person reminds the approvers (once every 12 hours).
#[ic_cdk::update]
fn remind_shift_swap(swap_id: u64) -> ApiResult<u32> {
    let swap = id(swap_id)?;
    let n = guard::update("remind_shift_swap", None, |c, ctx| {
        bos_core::shift_swaps::remind(c, ctx, swap)
    })?;
    push_api::kick();
    Ok(n)
}

/// The caller's swaps: asked by them and waiting on their answer.
#[ic_cdk::query]
fn my_shift_swaps() -> ApiResult<MyShiftSwapsView> {
    guard::query("my_shift_swaps", |c, ctx| {
        Ok(bos_core::shift_swaps::mine(c, ctx)?.into())
    })
}

/// Swaps waiting on the caller, with each side's week after it.
#[ic_cdk::query]
fn shift_swaps_to_approve() -> ApiResult<Vec<ShiftSwapView>> {
    guard::query("shift_swaps_to_approve", |c, ctx| {
        Ok(bos_core::shift_swaps::to_approve(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Coworkers the caller can offer a shift to, with their shifts that week.
#[ic_cdk::query]
fn shift_swap_options(shift_id: u64) -> ApiResult<Vec<SwapCoworkerView>> {
    let shift = id(shift_id)?;
    guard::query("shift_swap_options", |c, ctx| {
        Ok(bos_core::shift_swaps::options(c, ctx, shift)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The caller's own availability: in force, approved changes to come, the
/// change waiting and the last one sent back (#597).
#[ic_cdk::query]
fn my_availability() -> ApiResult<MyAvailabilityView> {
    guard::query("my_availability", |c, ctx| {
        Ok(bos_core::availability::mine(c, ctx)?.into())
    })
}

/// Asks to change when the caller can work, from a date; their managers
/// approve it (#597).
#[ic_cdk::update]
fn ask_availability_change(input: AvailabilityInput) -> ApiResult<u64> {
    let core = input.to_core()?;
    let id = guard::update("ask_availability_change", None, |c, ctx| {
        bos_core::availability::ask(c, ctx, &core).map(|v| v as u64)
    })?;
    push_api::kick();
    Ok(id)
}

/// Sets someone's availability directly, for a manager at their place (#597).
#[ic_cdk::update]
fn set_availability(person_id: u64, input: AvailabilityInput) -> ApiResult<u64> {
    let person = id(person_id)?;
    let core = input.to_core()?;
    let id = guard::update("set_availability", None, |c, ctx| {
        bos_core::availability::set_for(c, ctx, person, &core).map(|v| v as u64)
    })?;
    push_api::kick();
    Ok(id)
}

/// Availability changes waiting on the caller (#597).
#[ic_cdk::query]
fn availability_to_approve() -> ApiResult<Vec<AvailabilityView>> {
    guard::query("availability_to_approve", |c, ctx| {
        Ok(bos_core::availability::to_approve(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Approves a waiting availability change, or sends it back with a note.
#[ic_cdk::update]
fn decide_availability(availability_id: u64, approve: bool, note: Option<String>) -> ApiResult<()> {
    let aid = id(availability_id)?;
    if note.as_ref().is_some_and(|n| n.len() > 2_000) {
        return Err(ApiError::Invalid("too long".into()));
    }
    guard::update("decide_availability", None, |c, ctx| {
        bos_core::availability::decide(c, ctx, aid, approve, note.as_deref())
    })?;
    push_api::kick();
    Ok(())
}

/// Withdraws the caller's waiting availability change.
#[ic_cdk::update]
fn cancel_availability(availability_id: u64) -> ApiResult<()> {
    let aid = id(availability_id)?;
    guard::update("cancel_availability", None, |c, ctx| {
        bos_core::availability::cancel(c, ctx, aid)
    })
}

/// Reminds the approvers of the caller's waiting change, every 12 hours.
#[ic_cdk::update]
fn remind_availability(availability_id: u64) -> ApiResult<u32> {
    let aid = id(availability_id)?;
    let n = guard::update("remind_availability", None, |c, ctx| {
        bos_core::availability::remind(c, ctx, aid)
    })?;
    push_api::kick();
    Ok(n)
}

/// Availability of the people at a place for the week holding `date`, for the
/// planner (#597).
#[ic_cdk::query]
fn availability_at(place_id: u64, date: String) -> ApiResult<Vec<PersonAvailabilityView>> {
    let place = id(place_id)?;
    if date.len() > 10 {
        return Err(ApiError::Invalid("too long".into()));
    }
    guard::query("availability_at", |c, ctx| {
        Ok(bos_core::availability::at_place(c, ctx, place, &date)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A clock-in photo, for the person or the managers of its place, HR and the
/// owner. An update, so every view is audited.
#[ic_cdk::update]
fn clock_photo(entry_id: u64) -> ApiResult<Vec<u8>> {
    let entry = id(entry_id)?;
    guard::update("clock_photo", None, |c, ctx| {
        bos_core::clock_check::photo(c, ctx, entry)
    })
}

/// Tags the caller's open entry to a client or project.
#[ic_cdk::update]
fn tag_time(tag: TimeTag) -> ApiResult<()> {
    let core = tag.to_core()?;
    guard::update("tag_time", None, |c, ctx| {
        bos_core::time::tag(c, ctx, &core)
    })
}

/// Clocks the caller out, with a tag where required and cash tips.
#[ic_cdk::update]
fn clock_out(req: ClockOutRequest) -> ApiResult<()> {
    let core = req.to_core()?;
    guard::update("clock_out", None, |c, ctx| {
        bos_core::time::clock_out(c, ctx, &core)
    })
}

/// Who is clocked in now at the caller's places; forgotten clock-outs flagged.
#[ic_cdk::query]
fn clocked_in() -> ApiResult<Vec<TimeEntryView>> {
    guard::query("clocked_in", |c, ctx| {
        Ok(bos_core::time::clocked_in(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Entries at a place and below that started in the period (up to 62 days).
#[ic_cdk::query]
fn place_time(place_id: u64, from_ns: u64, to_ns: u64) -> ApiResult<Vec<TimeEntryView>> {
    let place = id(place_id)?;
    guard::query("place_time", |c, ctx| {
        Ok(
            bos_core::time::place_entries(c, ctx, place, from_ns, to_ns)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    })
}

/// Who worked when (#390): each person's clock-in to clock-out bars at a place
/// and below (or everywhere the caller reaches), up to 31 days. Without
/// `time.read`, only the caller's own row.
#[ic_cdk::query]
fn time_timeline(place_id: Option<u64>, from_ns: u64, to_ns: u64) -> ApiResult<TimelineView> {
    let place = place_id.map(id).transpose()?;
    guard::query("time_timeline", |c, ctx| {
        Ok(bos_core::timeline::timeline(c, ctx, place, from_ns, to_ns)?.into())
    })
}

/// The timeline as a CSV file, cells guarded against formulas. Audited.
#[ic_cdk::update]
fn time_timeline_csv(place_id: Option<u64>, from_ns: u64, to_ns: u64) -> ApiResult<String> {
    let place = place_id.map(id).transpose()?;
    guard::update("time_timeline_csv", None, |c, ctx| {
        bos_core::timeline::timeline_csv(c, ctx, place, from_ns, to_ns)
    })
}

/// Team hours (#535): each person's worked and scheduled hours, on-time rate,
/// no-shows, overtime and days off at a place and below (or everywhere the
/// caller reaches), up to a year. Without `time.read`, only the caller's own row.
#[ic_cdk::query]
fn time_team_hours(place_id: Option<u64>, from_ns: u64, to_ns: u64) -> ApiResult<TeamHoursView> {
    let place = place_id.map(id).transpose()?;
    guard::query("time_team_hours", |c, ctx| {
        Ok(bos_core::team_hours::team_hours(c, ctx, place, from_ns, to_ns)?.into())
    })
}

/// Labor cost as a share of posted sales, per place and in total (#547).
/// Owner and finance roles only (`ledger.read`).
#[ic_cdk::query]
fn time_labor_share(place_id: Option<u64>, from_ns: u64, to_ns: u64) -> ApiResult<LaborSharesView> {
    let place = place_id.map(id).transpose()?;
    guard::query("time_labor_share", |c, ctx| {
        let (places, total) = bos_core::team_hours::labor_share(c, ctx, place, from_ns, to_ns)?;
        Ok(LaborSharesView {
            places: places.into_iter().map(Into::into).collect(),
            total: total.into(),
        })
    })
}

/// Team hours as a CSV file, cells guarded against formulas. Audited.
#[ic_cdk::update]
fn time_team_hours_csv(place_id: Option<u64>, from_ns: u64, to_ns: u64) -> ApiResult<String> {
    let place = place_id.map(id).transpose()?;
    guard::update("time_team_hours_csv", None, |c, ctx| {
        bos_core::team_hours::team_hours_csv(c, ctx, place, from_ns, to_ns)
    })
}

/// Areas a review rates, in order.
#[ic_cdk::query]
fn perf_review_areas() -> ApiResult<Vec<PerfAreaView>> {
    guard::query("perf_review_areas", |c, ctx| {
        Ok(bos_core::perf_reviews::areas(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Replaces the list of areas a review rates (people.manage). Audited.
#[ic_cdk::update]
fn set_perf_review_areas(areas: Vec<PerfAreaInput>) -> ApiResult<()> {
    let list = areas
        .into_iter()
        .map(|a| Ok((a.id.map(id).transpose()?, a.name)))
        .collect::<Result<Vec<_>, ApiError>>()?;
    guard::update("set_perf_review_areas", None, |c, ctx| {
        bos_core::perf_reviews::set_areas(c, ctx, &list)
    })
}

/// Starts a review cycle for the companies the caller manages people at.
#[ic_cdk::update]
fn start_perf_review_cycle(input: PerfCycleInput) -> ApiResult<PerfCycleStarted> {
    let input = input.into();
    guard::update("start_perf_review_cycle", None, |c, ctx| {
        let (cycle, reviews) = bos_core::perf_reviews::start_cycle(c, ctx, &input)?;
        Ok(PerfCycleStarted {
            cycle_id: cycle as u64,
            reviews,
        })
    })
}

/// Review cycles, newest first.
#[ic_cdk::query]
fn perf_review_cycles() -> ApiResult<Vec<PerfCycleView>> {
    guard::query("perf_review_cycles", |c, ctx| {
        Ok(bos_core::perf_reviews::cycles(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The team view of one cycle: the reviews the caller writes or may see.
#[ic_cdk::query]
fn perf_review_team(cycle_id: u64) -> ApiResult<Vec<PerfReviewSummaryView>> {
    let cycle = id(cycle_id)?;
    guard::query("perf_review_team", |c, ctx| {
        Ok(bos_core::perf_reviews::team(c, ctx, cycle)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The caller's own reviews.
#[ic_cdk::query]
fn my_perf_reviews() -> ApiResult<Vec<PerfReviewSummaryView>> {
    guard::query("my_perf_reviews", |c, ctx| {
        Ok(bos_core::perf_reviews::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One review with the sealed text the caller's key opens. An update, so
/// reading text is audited.
#[ic_cdk::update]
fn perf_review(review_id: u64) -> ApiResult<PerfReviewView> {
    let review = id(review_id)?;
    guard::update("perf_review", None, |c, ctx| {
        Ok(bos_core::perf_reviews::get(c, ctx, review)?.into())
    })
}

/// The person sends their self review while the review is open.
#[ic_cdk::update]
fn save_perf_self_review(review_id: u64, hr_version: u32, text: PerfSealed) -> ApiResult<()> {
    let review = id(review_id)?;
    let text = text.into();
    guard::update("save_perf_self_review", None, |c, ctx| {
        bos_core::perf_reviews::save_self(c, ctx, review, hr_version, &text)
    })
}

/// The reviewer saves a draft or signs off; a change after sign-off needs a reason.
#[ic_cdk::update]
fn save_perf_manager_review(review_id: u64, input: PerfManagerInput) -> ApiResult<()> {
    let review = id(review_id)?;
    let ratings = input
        .ratings
        .iter()
        .map(|r| Ok((id(r.area_id)?, r.rating)))
        .collect::<Result<Vec<_>, ApiError>>()?;
    let input = bos_core::perf_reviews::ManagerInput {
        hr_version: input.hr_version,
        ratings,
        text: input.text.into(),
        sign: input.sign,
        reason: input.reason,
    };
    guard::update("save_perf_manager_review", None, |c, ctx| {
        bos_core::perf_reviews::save_manager(c, ctx, review, &input)
    })
}

/// The person acknowledges a signed review, with an optional sealed reply.
#[ic_cdk::update]
fn acknowledge_perf_review(
    review_id: u64,
    hr_version: u32,
    reply: Option<PerfSealed>,
) -> ApiResult<()> {
    let review = id(review_id)?;
    let reply: Option<bos_core::perf_reviews::Sealed3> = reply.map(Into::into);
    guard::update("acknowledge_perf_review", None, |c, ctx| {
        bos_core::perf_reviews::acknowledge(c, ctx, review, hr_version, reply.as_ref())
    })
}

/// A manager fixes someone's clock times, with a reason. Never their own.
#[ic_cdk::update]
fn fix_time_entry(
    entry_id: u64,
    started_at_ns: u64,
    ended_at_ns: Option<u64>,
    reason: String,
) -> ApiResult<()> {
    let entry = id(entry_id)?;
    guard::update("fix_time_entry", None, |c, ctx| {
        bos_core::time::fix_entry(c, ctx, entry, started_at_ns, ended_at_ns, &reason)
    })
}

/// Where a tag is required at clock-out.
#[ic_cdk::query]
fn time_tag_rules() -> ApiResult<Vec<TagRuleView>> {
    guard::query("time_tag_rules", |c, ctx| {
        Ok(bos_core::time::tag_rules(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Requires a tag at a place or for a job title, or stops requiring it.
#[ic_cdk::update]
fn set_time_tag_rule(rule: TagRuleView, required: bool) -> ApiResult<()> {
    let core = rule.to_core()?;
    guard::update("set_time_tag_rule", None, |c, ctx| {
        bos_core::time::set_tag_rule(c, ctx, &core, required)
    })
}

/// The caller's week (Monday, YYYY-MM-DD): entries, totals and submitted sheets.
#[ic_cdk::query]
fn my_timesheet_week(week_start: String) -> ApiResult<TimesheetWeekView> {
    guard::query("my_timesheet_week", |c, ctx| {
        Ok(bos_core::timesheet::my_week(c, ctx, &week_start)?.into())
    })
}

/// Submits the caller's week: one sheet per place worked. Returns the sheet ids.
#[ic_cdk::update]
fn submit_timesheet(week_start: String) -> ApiResult<Vec<u64>> {
    guard::update("submit_timesheet", None, |c, ctx| {
        Ok(bos_core::timesheet::submit_week(c, ctx, &week_start)?
            .into_iter()
            .map(|v| v as u64)
            .collect())
    })
}

/// Sheets waiting for the caller's approval, with their entries. An update call
/// so the hours shown come back certified.
#[ic_cdk::update]
fn timesheets_to_approve() -> ApiResult<Vec<TimesheetDetailView>> {
    guard::update("timesheets_to_approve", None, |c, ctx| {
        Ok(bos_core::timesheet::to_approve(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Every sheet at a place and below for a week.
#[ic_cdk::query]
fn place_timesheets(place_id: u64, week_start: String) -> ApiResult<Vec<TimesheetView>> {
    let place = id(place_id)?;
    guard::query("place_timesheets", |c, ctx| {
        Ok(
            bos_core::timesheet::place_sheets(c, ctx, place, &week_start)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    })
}

/// Approves a submitted sheet, or sends it back with a note. Never one's own.
#[ic_cdk::update]
fn decide_timesheet(timesheet_id: u64, approve: bool, note: String) -> ApiResult<()> {
    let sheet = id(timesheet_id)?;
    guard::update("decide_timesheet", None, |c, ctx| {
        bos_core::timesheet::decide(c, ctx, sheet, approve, &note)
    })
}

/// Asks for time off (#396): the caller's own request, to their manager.
#[ic_cdk::update]
fn request_time_off(input: TimeOffRequestInput) -> ApiResult<u64> {
    let out = guard::update("request_time_off", None, |c, ctx| {
        bos_core::time_off::request(c, ctx, &input.into())
    })?;
    Ok(out as u64)
}

/// The caller's own time-off requests from the last year on (#396).
#[ic_cdk::query]
fn my_time_off_requests() -> ApiResult<Vec<TimeOffRequestView>> {
    guard::query("my_time_off_requests", |c, ctx| {
        Ok(bos_core::time_off::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Cancels one of the caller's waiting time-off requests (#396).
#[ic_cdk::update]
fn cancel_time_off_request(request_id: u64) -> ApiResult<()> {
    let rid = id(request_id)?;
    guard::update("cancel_time_off_request", None, |c, ctx| {
        bos_core::time_off::cancel(c, ctx, rid)
    })
}

/// Waiting time-off requests the caller may decide (#396). Never their own.
#[ic_cdk::query]
fn time_off_requests_to_decide() -> ApiResult<Vec<TimeOffRequestView>> {
    guard::query("time_off_requests_to_decide", |c, ctx| {
        Ok(bos_core::time_off::to_decide(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Approves a time-off request (paid kinds go into payroll time off), or sends
/// it back with a reason (#396).
#[ic_cdk::update]
fn decide_time_off_request(request_id: u64, approve: bool, reason: String) -> ApiResult<()> {
    let rid = id(request_id)?;
    guard::update("decide_time_off_request", None, |c, ctx| {
        bos_core::time_off::decide(c, ctx, rid, approve, &reason)
    })
}

/// Reopens an approved sheet so its times can be fixed; the reason is audited.
#[ic_cdk::update]
fn reopen_timesheet(timesheet_id: u64, reason: String) -> ApiResult<()> {
    let sheet = id(timesheet_id)?;
    guard::update("reopen_timesheet", None, |c, ctx| {
        bos_core::timesheet::reopen(c, ctx, sheet, &reason)
    })
}

/// Asks to upload a receipt or document at a place: returns a five-minute,
/// single-use ticket for the files canister. Photos are shrunk in the browser
/// first. The same file already stored comes back without a ticket.
#[ic_cdk::update]
async fn request_file_upload(req: FileUploadRequest) -> ApiResult<FileTicket> {
    let core = req.to_core()?;
    let random = random_code("request_file_upload").await?;
    guard::update("request_file_upload", Some(core.node_id), |c, ctx| {
        let t = bos_core::files::request_upload(c, ctx, &core, random)?;
        Ok(FileTicket::new(t, guard::files_canister()))
    })
}

/// Asks to download a file: only its uploader and people who read the books
/// at its place get a ticket.
#[ic_cdk::update]
async fn request_file_download(file_id: u64) -> ApiResult<FileTicket> {
    let file = id(file_id)?;
    let random = random_code("request_file_download").await?;
    guard::update("request_file_download", None, |c, ctx| {
        let t = bos_core::files::request_download(c, ctx, file, random)?;
        Ok(FileTicket::new(t, guard::files_canister()))
    })
}

/// The caller's own uploads, newest first.
#[ic_cdk::query]
fn my_files() -> ApiResult<Vec<FileView>> {
    guard::query("my_files", |c, ctx| {
        Ok(bos_core::files::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The files canister redeems a ticket a user handed it (used once).
#[ic_cdk::update]
fn redeem_file_ticket(
    ticket: Vec<u8>,
    user: Principal,
    purpose: FilePurpose,
) -> ApiResult<FileGrant> {
    if matches!(purpose, FilePurpose::Upload) {
        // No new uploads while frozen; downloads go on (#196).
        guard::refuse_if_frozen("redeem_file_ticket_upload")?;
    }
    guard::files("redeem_file_ticket", |c, ctx| {
        bos_core::files::redeem(c, ctx, &ticket, &user.to_text(), purpose.into()).map(Into::into)
    })
}

/// The files canister reports a file stored, its SHA-256 checked.
#[ic_cdk::update]
fn file_stored(file_id: u64, sha256: Vec<u8>) -> ApiResult<()> {
    let file = id(file_id)?;
    guard::files("file_stored", |c, ctx| {
        bos_core::files::stored(c, ctx, file, &sha256)
    })
}

/// Expense categories (expense accounts) for claims at a place the caller works.
#[ic_cdk::query]
fn claim_categories(location_id: u64) -> ApiResult<Vec<ClaimCategoryView>> {
    let location = id(location_id)?;
    guard::query("claim_categories", |c, ctx| {
        Ok(bos_core::claims::categories(c, ctx, location)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Saves the caller's expense claim draft (new or one sent back); returns its id.
#[ic_cdk::update]
fn save_claim(claim: ClaimInputView, request_key: Option<String>) -> ApiResult<u64> {
    let request = candid::encode_one(&claim).map_err(|_| ApiError::Internal)?;
    let core = claim.to_core()?;
    let key = request_key.as_deref();
    guard::update_once("save_claim", None, key, &request, |c, ctx| {
        bos_core::claims::save(c, ctx, &core).map(|v| v as u64)
    })
}

/// Submits the caller's claim. A receipt is required over $75.
#[ic_cdk::update]
fn submit_claim(claim_id: u64) -> ApiResult<ClaimView> {
    let claim = id(claim_id)?;
    guard::update("submit_claim", None, |c, ctx| {
        bos_core::claims::submit(c, ctx, claim).map(Into::into)
    })
}

/// Deletes the caller's draft claim.
#[ic_cdk::update]
fn delete_claim_draft(claim_id: u64) -> ApiResult<()> {
    let claim = id(claim_id)?;
    guard::update("delete_claim_draft", None, |c, ctx| {
        bos_core::claims::delete_draft(c, ctx, claim)
    })
}

/// One claim: the caller's own, or one they review.
#[ic_cdk::query]
fn get_claim(claim_id: u64) -> ApiResult<ClaimView> {
    let claim = id(claim_id)?;
    guard::query("get_claim", |c, ctx| {
        bos_core::claims::get(c, ctx, claim).map(Into::into)
    })
}

/// The caller's own claims, newest first.
#[ic_cdk::query]
fn my_claims() -> ApiResult<Vec<ClaimView>> {
    guard::query("my_claims", |c, ctx| {
        Ok(bos_core::claims::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Submitted claims the caller reviews (never their own). An update call, so the
/// amounts on the review cards come back certified.
#[ic_cdk::update]
fn claims_to_review() -> ApiResult<Vec<ClaimView>> {
    guard::update("claims_to_review", None, |c, ctx| {
        Ok(bos_core::claims::to_review(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A reviewer sends a submitted claim back with a note.
#[ic_cdk::update]
fn send_back_claim(claim_id: u64, note: String) -> ApiResult<()> {
    let claim = id(claim_id)?;
    guard::update("send_back_claim", None, |c, ctx| {
        bos_core::claims::send_back(c, ctx, claim, &note)
    })
}

/// A reviewer approves a submitted claim. Within their expense limit it is
/// approved and its reimbursement bill is posted; above it, it waits for a
/// higher limit. Never one's own.
#[ic_cdk::update]
fn approve_claim(claim_id: u64) -> ApiResult<ClaimView> {
    let claim = id(claim_id)?;
    guard::update("approve_claim", None, |c, ctx| {
        bos_core::claims::approve(c, ctx, claim).map(Into::into)
    })
}

/// A company's vendors (book readers and bill approvers).
#[ic_cdk::query]
fn list_vendors(legal_entity_id: u64) -> ApiResult<Vec<VendorView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_vendors", |c, ctx| {
        Ok(bos_core::bills::vendors(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds or changes a vendor with payment terms (accountants).
#[ic_cdk::update]
fn save_vendor(vendor: VendorView) -> ApiResult<u64> {
    let core = vendor.to_core()?;
    guard::update("save_vendor", Some(core.legal_entity_id), |c, ctx| {
        bos_core::bills::save_vendor(c, ctx, &core).map(|v| v as u64)
    })
}

/// Enters a draft bill or vendor credit note (accountants). The result flags a
/// repeated vendor invoice number.
#[ic_cdk::update]
fn create_bill(bill: BillInputView, request_key: Option<String>) -> ApiResult<BillView> {
    let request = candid::encode_one(&bill).map_err(|_| ApiError::Internal)?;
    let core = bill.to_core()?;
    let (node, key) = (Some(core.legal_entity_id), request_key.as_deref());
    guard::update_once("create_bill", node, key, &request, |c, ctx| {
        bos_core::bills::create(c, ctx, &core).map(Into::into)
    })
}

/// Changes a draft or submitted bill; it goes back to draft.
#[ic_cdk::update]
fn update_bill(bill_id: u64, bill: BillInputView) -> ApiResult<BillView> {
    let bill_id = id(bill_id)?;
    let core = bill.to_core()?;
    guard::update("update_bill", Some(core.legal_entity_id), |c, ctx| {
        bos_core::bills::update(c, ctx, bill_id, &core).map(Into::into)
    })
}

/// Sends a draft bill for approval.
#[ic_cdk::update]
fn submit_bill(bill_id: u64) -> ApiResult<()> {
    let bill_id = id(bill_id)?;
    guard::update("submit_bill", None, |c, ctx| {
        bos_core::bills::submit(c, ctx, bill_id)
    })
}

/// Voids a bill that isn't posted.
#[ic_cdk::update]
fn void_bill(bill_id: u64) -> ApiResult<()> {
    let bill_id = id(bill_id)?;
    guard::update("void_bill", None, |c, ctx| {
        bos_core::bills::void(c, ctx, bill_id)
    })
}

/// Approves a submitted bill within the caller's expense limit and posts it.
/// Never one's own. Returns the journal id.
#[ic_cdk::update]
fn approve_bill(bill_id: u64) -> ApiResult<u64> {
    let bill_id = id(bill_id)?;
    guard::update("approve_bill", None, |c, ctx| {
        bos_core::bills::approve(c, ctx, bill_id).map(|v| v as u64)
    })
}

/// Records a payment (or a refund of a credit note) and posts it.
#[ic_cdk::update]
fn record_bill_payment(
    bill_id: u64,
    paid_on: String,
    amount_cents: u64,
    account_id: u64,
    request_key: Option<String>,
) -> ApiResult<u64> {
    let request = candid::encode_args((&bill_id, &paid_on, &amount_cents, &account_id))
        .map_err(|_| ApiError::Internal)?;
    let bill_id = id(bill_id)?;
    let account = id(account_id)?;
    let amount = i64::try_from(amount_cents)
        .map_err(|_| ApiError::Invalid("the amount is too large".into()))?;
    let key = request_key.as_deref();
    guard::update_once("record_bill_payment", None, key, &request, |c, ctx| {
        bos_core::bills::record_payment(c, ctx, bill_id, &paid_on, amount, account)
            .map(|v| v as u64)
    })
}

/// One bill.
#[ic_cdk::query]
fn get_bill(bill_id: u64) -> ApiResult<BillView> {
    let bill_id = id(bill_id)?;
    guard::query("get_bill", |c, ctx| {
        bos_core::bills::get(c, ctx, bill_id).map(Into::into)
    })
}

/// A company's bills, or only those waiting for the caller's approval. An update
/// call, so amounts on approval cards come back certified.
#[ic_cdk::update]
fn list_bills(legal_entity_id: u64, waiting_for_me: bool) -> ApiResult<Vec<BillView>> {
    let entity = id(legal_entity_id)?;
    guard::update("list_bills", Some(entity), |c, ctx| {
        Ok(bos_core::bills::list(c, ctx, entity, waiting_for_me)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sets up a repeating bill (#299): entered on each date and sent for
/// approval, never posted on its own.
#[ic_cdk::update]
fn save_bill_repeat(input: NewBillRepeat) -> ApiResult<u64> {
    let input = input.to_core()?;
    guard::update("save_bill_repeat", Some(input.legal_entity_id), |c, ctx| {
        bos_core::bill_repeats::create(c, ctx, &input).map(|i| i as u64)
    })
}

/// A company's repeating bills.
#[ic_cdk::query]
fn list_bill_repeats(legal_entity_id: u64) -> ApiResult<Vec<BillRepeatView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_bill_repeats", |c, ctx| {
        bos_core::bill_repeats::list(c, ctx, entity)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Pauses, resumes (from the next date, no backfill) or stops a repeating bill.
#[ic_cdk::update]
fn set_bill_repeat_state(repeat_id: u64, action: RepeatAction) -> ApiResult<()> {
    let repeat = id(repeat_id)?;
    guard::update("set_bill_repeat_state", None, |c, ctx| {
        bos_core::bill_repeats::set_state(c, ctx, repeat, action.into())
    })
}

/// The caller's Home: cash, what needs them, alerts, location health and what
/// is coming up, shaped by their own grants. A free query (decision 0079):
/// nothing is approved from Home's numbers; approving goes through
/// `decide_task` or the record's own screen, which check the amount.
#[ic_cdk::query]
fn home_view() -> ApiResult<HomeView> {
    guard::query("home_view", |c, ctx| {
        bos_core::home::home(c, ctx).map(Into::into)
    })
}

/// Home as a paid update call, kept so the Candid interface stays backward
/// compatible; the app reads `home_view` (decision 0079).
#[ic_cdk::update]
fn home() -> ApiResult<HomeView> {
    guard::update("home", None, |c, ctx| {
        bos_core::home::home(c, ctx).map(Into::into)
    })
}

/// Sets a company's or place's margin target and a company's cash floor (owner).
#[ic_cdk::update]
fn set_home_target(target: HomeTargetView) -> ApiResult<()> {
    let t = target.to_core()?;
    guard::update("set_home_target", Some(t.node_id), |c, ctx| {
        bos_core::home::set_target(c, ctx, &t)
    })
}

/// Margin targets and cash floors at places the caller reads.
#[ic_cdk::query]
fn home_targets() -> ApiResult<Vec<HomeTargetView>> {
    guard::query("home_targets", |c, ctx| {
        Ok(bos_core::home::targets(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The caller's tasks: approvals waiting for them under their current grants,
/// their reminders and mentions. A free query (decision 0079); approving one
/// sends back the card's text and `decide_task` checks it.
#[ic_cdk::query]
fn task_inbox() -> ApiResult<Vec<TaskView>> {
    guard::query("task_inbox", |c, ctx| {
        Ok(bos_core::tasks::inbox(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Tasks as a paid update call, kept so the Candid interface stays backward
/// compatible; the app reads `task_inbox` (decision 0079).
#[ic_cdk::update]
fn tasks() -> ApiResult<Vec<TaskView>> {
    guard::update("tasks", None, |c, ctx| {
        Ok(bos_core::tasks::inbox(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a reminder for the caller. Returns its id.
#[ic_cdk::update]
fn add_reminder(reminder: ReminderView) -> ApiResult<u64> {
    let r = reminder.to_core();
    guard::update("add_reminder", None, |c, ctx| {
        bos_core::tasks::add_reminder(c, ctx, &r).map(|id| id as u64)
    })
}

/// Approves, or sends back with a note, an approval from the Tasks inbox by
/// its key, such as `claim:12` (#387). Same rules as each item's own screen.
/// An approval passes `shown`, the card's title as the person saw it (amount
/// included); it is refused if the canister's copy differs (decision 0079).
#[ic_cdk::update]
fn decide_task(key: String, approve: bool, note: String, shown: Option<String>) -> ApiResult<()> {
    if key.len() > 64 || note.len() > 1_000 || shown.as_ref().is_some_and(|t| t.len() > 1_000) {
        return Err(ApiError::Invalid("too long".into()));
    }
    guard::update("decide_task", None, |c, ctx| {
        bos_core::tasks::decide(c, ctx, &key, approve, &note, shown.as_deref())
    })
}

/// Marks one of the caller's reminders or mentions done.
#[ic_cdk::update]
fn finish_task(task_id: u64) -> ApiResult<()> {
    let id = tasks_api::task_id(task_id)?;
    guard::update("finish_task", None, |c, ctx| {
        bos_core::tasks::finish(c, ctx, id)
    })
}

/// The Release 1 widget library.
#[ic_cdk::query]
fn dashboard_widgets() -> ApiResult<Vec<WidgetInfoView>> {
    guard::query("dashboard_widgets", |_, _| Ok(dashboards_api::library()))
}

/// Dashboards the caller can open (builders see every one and the templates).
#[ic_cdk::query]
fn dashboards() -> ApiResult<Vec<DashboardView>> {
    guard::query("dashboards", |c, ctx| {
        Ok(bos_core::dashboards::list(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A dashboard with every widget computed for the caller's grants and filters.
#[ic_cdk::query]
fn dashboard(which: WhichView, filter: DashboardFilterView) -> ApiResult<DashboardDataView> {
    let w = which.to_core()?;
    let f = filter.to_core()?;
    guard::query("dashboard", |c, ctx| {
        bos_core::dashboards::view(c, ctx, &w, &f).map(Into::into)
    })
}

/// Your saved views of a dashboard, and views others shared on it.
#[ic_cdk::query]
fn saved_views(which: WhichView) -> ApiResult<Vec<SavedViewView>> {
    let w = which.to_core()?;
    guard::query("saved_views", |c, ctx| {
        Ok(bos_core::saved_views::list(c, ctx, &w)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Opens a saved view from its link. It shows only what your own access allows;
/// a place you can't read is left out of the filter.
#[ic_cdk::query]
fn open_saved_view(view_id: u64) -> ApiResult<OpenedViewView> {
    let view = id(view_id)?;
    guard::query("open_saved_view", |c, ctx| {
        bos_core::saved_views::open(c, ctx, view).map(Into::into)
    })
}

/// Saves the dashboard and its filters under a name, private or shared by link.
/// At most 50 per person. Returns its id.
#[ic_cdk::update]
fn save_view(req: NewSavedView) -> ApiResult<u64> {
    let w = req.which.to_core()?;
    let f = req.filter.to_core()?;
    guard::update("save_view", None, |c, ctx| {
        bos_core::saved_views::save(c, ctx, &w, &req.name, &f, req.shared).map(|v| v as u64)
    })
}

/// Deletes a saved view (the person who saved it, or the owner).
#[ic_cdk::update]
fn delete_saved_view(view_id: u64) -> ApiResult<()> {
    let view = id(view_id)?;
    guard::update("delete_saved_view", None, |c, ctx| {
        bos_core::saved_views::delete(c, ctx, view)
    })
}

/// Saves a dashboard (admins). Returns its id.
#[ic_cdk::update]
fn save_dashboard(dashboard: DashboardView) -> ApiResult<u64> {
    let d = dashboard.to_core()?;
    guard::update("save_dashboard", None, |c, ctx| {
        bos_core::dashboards::save(c, ctx, &d).map(|id| id as u64)
    })
}

/// Archives a dashboard (admins).
#[ic_cdk::update]
fn archive_dashboard(dashboard_id: u64) -> ApiResult<()> {
    let id = api::id(dashboard_id)?;
    guard::update("archive_dashboard", None, |c, ctx| {
        bos_core::dashboards::archive(c, ctx, id)
    })
}

/// Hides or adds widgets on the caller's own view of a dashboard.
#[ic_cdk::update]
fn save_my_dashboard(which: WhichView, hidden: Vec<String>, added: Vec<String>) -> ApiResult<()> {
    let w = which.to_core()?;
    guard::update("save_my_dashboard", None, |c, ctx| {
        bos_core::dashboards::save_personal(c, ctx, &w, &hidden, &added)
    })
}

/// When the weekly digest goes out (admins).
#[ic_cdk::query]
fn digest_settings() -> ApiResult<DigestSettingsView> {
    guard::query("digest_settings", |c, ctx| {
        bos_core::digest::get(c, ctx).map(Into::into)
    })
}

/// Sets when the weekly digest goes out (admins). `app_origin` is the app's
/// address, so links in the email open it.
#[ic_cdk::update]
fn set_digest_settings(settings: DigestSettingsView, app_origin: String) -> ApiResult<()> {
    guard::update("set_digest_settings", None, |c, ctx| {
        bos_core::digest::set(
            c,
            ctx,
            settings.enabled,
            settings.weekday,
            settings.hour,
            &app_origin,
        )
    })
}

/// The locations map: the caller's offices and locations with pins and health,
/// and the map key only when Google is chosen and connected.
#[ic_cdk::query]
fn locations_map() -> ApiResult<MapView> {
    guard::query("locations_map", |c, ctx| {
        bos_core::locations_map::view(c, ctx).map(Into::into)
    })
}

/// Today at one office or location for the map's hover card: sales against a
/// usual day, who is working, labor so far (#549). Each part only where the
/// caller's grants reach it.
#[ic_cdk::query]
fn place_today(node_id: u64) -> ApiResult<map_api::PlaceTodayView> {
    let id = api::id(node_id)?;
    guard::query("place_today", |c, ctx| {
        bos_core::place_today::today(c, ctx, id).map(Into::into)
    })
}

/// Places or moves an office's or location's pin (admins and the owner).
#[ic_cdk::update]
fn set_map_pin(node_id: u64, lat_e6: i64, lng_e6: i64, from_search: bool) -> ApiResult<()> {
    let id = api::id(node_id)?;
    guard::update("set_map_pin", Some(id), |c, ctx| {
        bos_core::locations_map::set_pin(c, ctx, id, lat_e6, lng_e6, from_search)
    })
}

/// Records that the caller owns or runs the business Google lists for this
/// office or location (#544, decision 0073). Admins and the owner; audited.
#[ic_cdk::update]
fn confirm_place_owner(node_id: u64, google_place_id: String) -> ApiResult<()> {
    let id = api::id(node_id)?;
    guard::update("confirm_place_owner", Some(id), |c, ctx| {
        bos_core::locations_map::confirm_owner(c, ctx, id, &google_place_id)
    })
}

/// Adds (id 0) or changes a client job site (#330).
#[ic_cdk::update]
fn save_client_site(site: JobSiteInput) -> ApiResult<u64> {
    let core = site.to_core()?;
    guard::update("save_client_site", None, |c, ctx| {
        bos_core::client_sites::save(c, ctx, &core).map(|id| id as u64)
    })
}

/// Places or moves a job site's pin, from the address search or by hand.
#[ic_cdk::update]
fn set_client_site_pin(site_id: u64, lat_e6: i64, lng_e6: i64, from_search: bool) -> ApiResult<()> {
    let site = api::id(site_id)?;
    guard::update("set_client_site_pin", None, |c, ctx| {
        bos_core::client_sites::set_pin(c, ctx, site, lat_e6, lng_e6, from_search)
    })
}

/// Archives a job site: it leaves the map and the client's list.
#[ic_cdk::update]
fn archive_client_site(site_id: u64) -> ApiResult<()> {
    let site = api::id(site_id)?;
    guard::update("archive_client_site", None, |c, ctx| {
        bos_core::client_sites::archive(c, ctx, site)
    })
}

/// One client's job sites.
#[ic_cdk::query]
fn client_sites(client_id: u64) -> ApiResult<Vec<JobSiteView>> {
    let client = api::id(client_id)?;
    guard::query("client_sites", |c, ctx| {
        bos_core::client_sites::list(c, ctx, client)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Chooses the map: Google, the open map, or off (admins and the owner).
#[ic_cdk::update]
fn set_map_provider(provider: MapProviderKey) -> ApiResult<()> {
    guard::update("set_map_provider", None, |c, ctx| {
        bos_core::locations_map::set_provider(c, ctx, provider.into())
    })
}

/// How the business works (0056): at its places, remote, or a mix. None until
/// the owner or an admin picks, which behaves as at its places.
#[ic_cdk::query]
fn work_style() -> ApiResult<Option<WorkStyleKey>> {
    guard::query("work_style", |c, ctx| {
        Ok(bos_core::work_style::get(c, ctx)?.map(Into::into))
    })
}

/// Picks how the business works (owner and admins). Audited.
#[ic_cdk::update]
fn set_work_style(style: WorkStyleKey) -> ApiResult<()> {
    guard::update("set_work_style", None, |c, ctx| {
        bos_core::work_style::set(c, ctx, style.into())
    })
}

/// The team the caller can see, by the state remote people work from and by
/// place for everyone else, with how many are clocked in. Counts only.
#[ic_cdk::query]
fn team_by_state() -> ApiResult<TeamView> {
    guard::query("team_by_state", |c, ctx| {
        Ok(bos_core::work_style::team_by_state(c, ctx)?.into())
    })
}

/// Audit events the caller may read (`audit.read` at their places), newest
/// first, a page at a time.
#[ic_cdk::query]
fn audit_search(q: AuditSearch) -> ApiResult<AuditPageView> {
    let q = q.into_core()?;
    guard::query("audit_search", |c, ctx| {
        bos_core::search::audit(c, ctx, &q).map(Into::into)
    })
}

/// One search across people, customers, vendors, clients, bills, invoices,
/// claims and files, limited to what the caller may read.
#[ic_cdk::query]
fn search_everything(text: String) -> ApiResult<Vec<SearchHit>> {
    guard::query("search_everything", |c, ctx| {
        Ok(bos_core::search::everything(c, ctx, &text)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Comments on a record, like `bill:12`, oldest first.
#[ic_cdk::query]
fn comments(record: String) -> ApiResult<Vec<CommentView>> {
    guard::query("comments", |c, ctx| {
        Ok(bos_core::comments::list(c, ctx, &record)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a comment; each person named (People ids) who can read the record
/// gets a task.
#[ic_cdk::update]
fn add_comment(record: String, body: String, mentions: Vec<u64>) -> ApiResult<CommentAdded> {
    let mentions = mentions
        .into_iter()
        .map(id)
        .collect::<Result<Vec<_>, _>>()?;
    guard::update("add_comment", None, |c, ctx| {
        let (comment, told) = bos_core::comments::add(c, ctx, &record, &body, &mentions)?;
        Ok(CommentAdded {
            comment: comment.into(),
            told,
        })
    })
}

/// Turns the read-only freeze on or off (the owner only). While frozen every
/// change is refused and reads keep working.
#[ic_cdk::update]
fn set_freeze(on: bool, reason: Option<String>) -> ApiResult<FreezeView> {
    let r = guard::update("set_freeze", None, |c, ctx| {
        bos_core::ops::set_freeze(c, ctx, on, reason.as_deref()).map(Into::into)
    });
    if matches!(r, Ok(FreezeView { frozen: false, .. })) {
        mailer::kick();
        pos_sync::kick();
        push_api::kick();
    }
    r
}

/// The canister's health numbers: cycles, memory, update calls by method,
/// table sizes, balanced books, feeds and email. Owner, admins and controllers;
/// aggregates only (#42).
#[ic_cdk::query]
fn metrics() -> ApiResult<MetricsView> {
    #[cfg(target_arch = "wasm32")]
    let controller = ic_cdk::api::is_controller(&ic_cdk::api::msg_caller());
    #[cfg(not(target_arch = "wasm32"))]
    let controller = false;
    guard::query("metrics", |c, ctx| {
        let runtime = metrics_api::runtime(c);
        bos_core::metrics::metrics(c, ctx, controller, runtime).map(Into::into)
    })
}

/// What the smoke test checks after a deploy: every company's books balance,
/// and the table sizes to compare with the counts taken before it (#42).
#[ic_cdk::query]
fn invariants() -> ApiResult<InvariantsView> {
    guard::controller("invariants", |c, _| {
        bos_core::metrics::invariants(c).map(Into::into)
    })
}

/// How often one person can act (#453): updates a minute and a day. Controllers
/// only; tests and the scenario runner raise them. An upgrade puts back the
/// defaults.
#[ic_cdk::update]
fn set_call_limits(limits: call_limits::CallLimits) -> ApiResult<call_limits::CallLimits> {
    guard::controller("set_call_limits", |_, _| Ok(()))?;
    call_limits::set_limits(limits)
}

/// The same switch with the controller key (incident response, step 1).
#[ic_cdk::update]
fn freeze_by_controller(on: bool, reason: Option<String>) -> ApiResult<FreezeView> {
    let r = guard::controller("freeze_by_controller", |c, ctx| {
        bos_core::ops::set_freeze_by_controller(c, ctx, on, reason.as_deref()).map(Into::into)
    });
    if matches!(r, Ok(FreezeView { frozen: false, .. })) {
        mailer::kick();
        pos_sync::kick();
        push_api::kick();
    }
    r
}

/// How long each kind of record is kept (admins and the owner).
#[ic_cdk::query]
fn retention() -> ApiResult<Vec<RetentionView>> {
    guard::query("retention", |c, ctx| {
        Ok(bos_core::ops::retention(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sets how many years a kind of record is kept, at or above its floor.
#[ic_cdk::update]
fn set_retention(record_type: RecordTypeKey, years: u32) -> ApiResult<()> {
    guard::update("set_retention", None, |c, ctx| {
        bos_core::ops::set_retention(c, ctx, record_type.into(), years)
    })
}

/// Session length for every role (admins and the owner).
#[ic_cdk::query]
fn session_lengths() -> ApiResult<Vec<SessionLengthView>> {
    guard::query("session_lengths", |c, ctx| {
        Ok(bos_core::ops::sessions(c, ctx)?
            .into_iter()
            .map(|(r, hours)| SessionLengthView {
                role: r.into(),
                hours,
            })
            .collect())
    })
}

/// Sets a role's session length, 1 to 24 hours.
#[ic_cdk::update]
fn set_session_length(role: RoleKey, hours: u32) -> ApiResult<()> {
    guard::update("set_session_length", None, |c, ctx| {
        bos_core::ops::set_session(c, ctx, role.into(), hours)
    })
}

/// Cycles, burn, days left and storage (admins and the owner).
#[ic_cdk::query]
fn hosting_health() -> ApiResult<HostingView> {
    guard::query("hosting_health", |c, ctx| {
        bos_core::ops::hosting(c, ctx, ops_api::measure(c)).map(Into::into)
    })
}

/// Automatic cycle top-up (#331): settings, this month's spend and history,
/// with the account the owner funds. The owner only.
#[ic_cdk::query]
fn cycle_topup() -> ApiResult<topup_api::TopUpView> {
    guard::query("cycle_topup", |c, ctx| {
        bos_core::cycle_topup::overview(c, ctx).map(|o| topup_api::view(o, self_id()))
    })
}

/// Saves the top-up settings: the owner only, with an authenticator code
/// confirmed in the last 15 minutes; audited and emailed to the owner.
#[ic_cdk::update]
fn save_cycle_topup(settings: topup_api::TopUpSettings) -> ApiResult<()> {
    let s = settings.into();
    guard::update("save_cycle_topup", None, |c, ctx| {
        bos_core::cycle_topup::save(c, ctx, &s)
    })
}

fn self_id() -> Principal {
    #[cfg(target_arch = "wasm32")]
    {
        ic_cdk::api::canister_self()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Principal::anonymous()
    }
}

/// Export status: the owner's export key and the latest encrypted exports.
#[ic_cdk::query]
fn backups() -> ApiResult<BackupsView> {
    guard::query("backups", |c, ctx| {
        bos_core::backup::status(c, ctx).map(Into::into)
    })
}

/// Sets the age public key exports are encrypted to (the owner only).
#[ic_cdk::update]
fn set_export_key(recipient: String) -> ApiResult<()> {
    guard::update("set_export_key", None, |c, ctx| {
        bos_core::backup::set_recipient(c, ctx, &recipient)
    })
}

/// Starts an encrypted export: copies the database to a snapshot and returns
/// the file's first bytes. Download the rest with `export_chunk`.
#[ic_cdk::update]
async fn start_export() -> ApiResult<ExportStarted> {
    // Check first, so a refused caller costs no randomness or copy.
    guard::update("start_export", None, |c, ctx| {
        bos_core::backup::check_start(c, ctx).map(|_| ())
    })?;
    let random = random_code("start_export").await?;
    let size = db::take_snapshot().map_err(|_| ApiError::Internal)?;
    guard::update("start_export", None, |c, ctx| {
        let run = bos_core::backup::start(c, ctx, &random, size)?;
        let header = bos_core::backup::header(c, ctx, run.id)?;
        Ok(ExportStarted {
            run: run.into(),
            header,
        })
    })
}

/// Encrypted chunk `index` (1 MiB of the database) of an open export.
#[ic_cdk::query]
fn export_chunk(export_id: u64, index: u32) -> ApiResult<Vec<u8>> {
    let export = id(export_id)?;
    guard::query("export_chunk", |c, ctx| {
        bos_core::backup::chunk(c, ctx, export, index, |o, l| {
            db::read_snapshot(o, l).map_err(bos_core::CoreError::Db)
        })
    })
}

/// Ends an export: its key and snapshot are deleted.
#[ic_cdk::update]
fn finish_export(export_id: u64) -> ApiResult<()> {
    let export = id(export_id)?;
    let r = guard::update("finish_export", None, |c, ctx| {
        bos_core::backup::finish(c, ctx, export)
    });
    if r.is_ok() {
        db::drop_snapshot();
    }
    r
}

/// The same encrypted export for a canister controller: the owner's nightly
/// script (decision 0029 #3, #227). Same file, same key, same audit entries.
#[ic_cdk::update]
async fn start_export_by_controller() -> ApiResult<ExportStarted> {
    use bos_core::backup::By;
    guard::controller("start_export_by_controller", |c, ctx| {
        bos_core::backup::check_start_by(c, ctx, By::Controller).map(|_| ())
    })?;
    let random = random_code("start_export_by_controller").await?;
    let size = db::take_snapshot().map_err(|_| ApiError::Internal)?;
    guard::controller("start_export_by_controller", |c, ctx| {
        let run = bos_core::backup::start_by(c, ctx, By::Controller, &random, size)?;
        let header = bos_core::backup::header_by(c, ctx, By::Controller, run.id)?;
        Ok(ExportStarted {
            run: run.into(),
            header,
        })
    })
}

/// Encrypted chunk `index` of an open export, for a canister controller.
#[ic_cdk::query]
fn export_chunk_by_controller(export_id: u64, index: u32) -> ApiResult<Vec<u8>> {
    let export = id(export_id)?;
    guard::controller_query("export_chunk_by_controller", |c, ctx| {
        bos_core::backup::chunk_by(
            c,
            ctx,
            bos_core::backup::By::Controller,
            export,
            index,
            |o, l| db::read_snapshot(o, l).map_err(bos_core::CoreError::Db),
        )
    })
}

/// Ends a controller's export: its key and snapshot are deleted.
#[ic_cdk::update]
fn finish_export_by_controller(export_id: u64) -> ApiResult<()> {
    let export = id(export_id)?;
    let r = guard::controller("finish_export_by_controller", |c, ctx| {
        bos_core::backup::finish_by(c, ctx, bos_core::backup::By::Controller, export)
    });
    if r.is_ok() {
        db::drop_snapshot();
    }
    r
}

/// The public key the browser encrypts salary, date of birth and home address
/// to (with the identities from `sensitive_key`).
#[ic_cdk::update]
async fn sensitive_public_key() -> ApiResult<SensitivePublicKey> {
    guard::signed_in("sensitive_public_key", |_, _| Ok(()))?;
    Ok(SensitivePublicKey {
        public_key: sensitive_api::public_key().await?,
    })
}

/// A vetKey for a company's HR fields (HR and the owner) or your own, encrypted
/// to a one-time key from your browser. Every release is audited.
#[ic_cdk::update]
async fn sensitive_key(
    target: SensitiveKeyFor,
    transport_public_key: Vec<u8>,
) -> ApiResult<SensitiveKey> {
    if transport_public_key.len() > 256 {
        return Err(ApiError::Invalid("that transport key is too long".into()));
    }
    let want = match target {
        SensitiveKeyFor::Company {
            company_id,
            version,
        } => bos_core::sensitive::KeyFor::Company(id(company_id)?, version),
        SensitiveKeyFor::Me => bos_core::sensitive::KeyFor::Me,
    };
    let grant = guard::update("sensitive_key", None, |c, ctx| {
        bos_core::sensitive::key(c, ctx, want)
    })?;
    let encrypted_key = sensitive_api::derive(grant.identity.clone(), transport_public_key).await?;
    Ok(SensitiveKey {
        encrypted_key,
        identity: grant.identity,
        version: grant.version,
    })
}

/// A person's sealed sensitive fields. HR and the person reading is a logged
/// view; anyone else who sees them in the directory gets ciphertext only.
#[ic_cdk::update]
fn person_sensitive(person_id: u64) -> ApiResult<Vec<SealedView>> {
    let person = id(person_id)?;
    guard::update("person_sensitive", None, |c, ctx| {
        Ok(bos_core::sensitive::read(c, ctx, person)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Saves a person's sealed fields at a company (HR there).
#[ic_cdk::update]
fn save_person_sensitive(req: SaveSensitive) -> ApiResult<()> {
    let (person, company) = (id(req.person_id)?, id(req.company_id)?);
    guard::update("save_person_sensitive", Some(company), |c, ctx| {
        bos_core::sensitive::save(
            c,
            ctx,
            person,
            company,
            req.hr_version,
            &req.hr_ciphertext,
            &req.self_ciphertext,
        )
    })
}

/// Starts a new HR key version for a company (HR or the owner).
#[ic_cdk::update]
fn rotate_hr_key(company_id: u64) -> ApiResult<u32> {
    let company = id(company_id)?;
    guard::update("rotate_hr_key", Some(company), |c, ctx| {
        bos_core::sensitive::rotate(c, ctx, company)
    })
}

/// A company's current HR key version, to seal new records to (HR).
#[ic_cdk::query]
fn hr_key_version(company_id: u64) -> ApiResult<u32> {
    let company = id(company_id)?;
    guard::query("hr_key_version", |c, ctx| {
        bos_core::sensitive::current_version(c, ctx, company)
    })
}

/// Records at a company still sealed to an older HR key.
#[ic_cdk::query]
fn stale_sensitive(company_id: u64) -> ApiResult<Vec<SealedView>> {
    let company = id(company_id)?;
    guard::query("stale_sensitive", |c, ctx| {
        Ok(bos_core::sensitive::stale(c, ctx, company)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Re-seals one record's HR copy to the current key version.
#[ic_cdk::update]
fn reseal_person_sensitive(
    person_id: u64,
    company_id: u64,
    hr_version: u32,
    hr_ciphertext: Vec<u8>,
) -> ApiResult<()> {
    let (person, company) = (id(person_id)?, id(company_id)?);
    guard::update("reseal_person_sensitive", Some(company), |c, ctx| {
        bos_core::sensitive::reseal(c, ctx, person, company, hr_version, &hr_ciphertext)
    })
}

/// What is still owed to each vendor, by days past due.
#[ic_cdk::query]
fn bill_aging(legal_entity_id: u64, today: String) -> ApiResult<Vec<BillAgingRow>> {
    let entity = id(legal_entity_id)?;
    guard::query("bill_aging", |c, ctx| {
        Ok(bos_core::bills::aging(c, ctx, entity, &today)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Every loan with its dated terms (owner only).
#[ic_cdk::query]
fn list_loans() -> ApiResult<Vec<LoanView>> {
    guard::query("list_loans", |c, ctx| {
        Ok(bos_core::loans::list(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a loan (no id, with its first terms) or changes its details (owner only).
#[ic_cdk::update]
fn save_loan(loan: LoanView) -> ApiResult<u64> {
    let core = loan.to_core()?;
    guard::update("save_loan", None, |c, ctx| {
        bos_core::loans::save(c, ctx, &core).map(|id| id as u64)
    })
}

/// Sets a loan's rate and payment from a date on (owner only).
#[ic_cdk::update]
fn set_loan_terms(loan_id: u64, terms: LoanTermsView) -> ApiResult<()> {
    let loan = id(loan_id)?;
    let t = terms.to_core();
    guard::update("set_loan_terms", None, |c, ctx| {
        bos_core::loans::set_terms(c, ctx, loan, &t)
    })
}

/// Archives (paid off) or restores a loan (owner only).
#[ic_cdk::update]
fn archive_loan(loan_id: u64, archived: bool) -> ApiResult<()> {
    let loan = id(loan_id)?;
    guard::update("archive_loan", None, |c, ctx| {
        bos_core::loans::set_archived(c, ctx, loan, archived)
    })
}

/// Saved past-year months and totals per year (owner only).
#[ic_cdk::query]
fn past_years_summary() -> ApiResult<PastYearsSummary> {
    guard::query("past_years_summary", |c, ctx| {
        Ok(bos_core::past_years::summary(c, ctx)?.into())
    })
}

/// Replaces every saved past-year month (owner only). An empty list deletes
/// them. Never posts to the books.
#[ic_cdk::update]
fn replace_past_years(rows: Vec<PastMonthRow>) -> ApiResult<PastYearsSummary> {
    let core = rows
        .iter()
        .map(PastMonthRow::to_core)
        .collect::<Result<Vec<_>, _>>()?;
    guard::update("replace_past_years", None, |c, ctx| {
        Ok(bos_core::past_years::replace(c, ctx, &core)?.into())
    })
}

/// The guided setup checklist, for people who manage the organization.
#[ic_cdk::query]
fn setup_progress() -> ApiResult<Vec<SetupStepView>> {
    guard::query("setup_progress", |c, ctx| {
        Ok(bos_core::setup::progress(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Skips a guided setup step, marks it done by hand, or reopens it.
#[ic_cdk::update]
fn change_setup_step(step: SetupStepKey, change: SetupChange) -> ApiResult<()> {
    guard::update("change_setup_step", None, |c, ctx| {
        bos_core::setup::change(c, ctx, step.into(), change.into())
    })
}

/// A company's chart of accounts.
#[ic_cdk::query]
fn list_accounts(legal_entity_id: u64) -> ApiResult<Vec<AccountView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_accounts", |c, ctx| {
        Ok(ledger::list_accounts(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds an account to a company's chart.
#[ic_cdk::update]
fn create_account(input: NewAccount) -> ApiResult<u64> {
    let entity = id(input.legal_entity_id)?;
    guard::update("create_account", Some(entity), |c, ctx| {
        ledger::create_account(
            c,
            ctx,
            &AccountInput {
                legal_entity_id: entity,
                code: input.code,
                name: input.name,
                account_type: input.account_type.into(),
                bank: input.bank.unwrap_or(false),
            },
        )
        .map(|id| id as u64)
    })
}

/// Marks an existing account as a bank or card account, or not. Owner only (#211).
#[ic_cdk::update]
fn set_bank_ledger_account(account_id: u64, bank: bool) -> ApiResult<()> {
    let account = id(account_id)?;
    guard::update("set_bank_ledger_account", None, |c, ctx| {
        ledger::set_bank_flag(c, ctx, account, bank)
    })
}

/// Archives an account: no new lines; history and balances stay.
#[ic_cdk::update]
fn archive_account(account_id: u64) -> ApiResult<()> {
    let account = id(account_id)?;
    guard::update("archive_account", None, |c, ctx| {
        ledger::set_account_archived(c, ctx, account, true)
    })
}

/// Restores an archived account.
#[ic_cdk::update]
fn restore_account(account_id: u64) -> ApiResult<()> {
    let account = id(account_id)?;
    guard::update("restore_account", None, |c, ctx| {
        ledger::set_account_archived(c, ctx, account, false)
    })
}

/// Creates a journal entry, as a draft or submitted for approval.
#[ic_cdk::update]
fn create_journal(input: NewJournal, request_key: Option<String>) -> ApiResult<u64> {
    let request = candid::encode_one(&input).map_err(|_| ApiError::Internal)?;
    let entity = id(input.legal_entity_id)?;
    let lines = input
        .lines
        .into_iter()
        .map(line_in)
        .collect::<Result<Vec<_>, _>>()?;
    let key = request_key.as_deref();
    guard::update_once("create_journal", Some(entity), key, &request, |c, ctx| {
        ledger::create_journal(
            c,
            ctx,
            &JournalInput {
                legal_entity_id: entity,
                entry_date: input.entry_date,
                memo: input.memo,
                lines,
                submit: input.submit,
            },
        )
        .map(|id| id as u64)
    })
}

/// Creates an entry between two of your companies (#297): one journal in each,
/// submitted for approval together. Needs journal drafting in both companies.
#[ic_cdk::update]
fn create_intercompany(input: NewIntercompany) -> ApiResult<IntercompanyIds> {
    let half = |h: IntercompanyHalf| -> ApiResult<bos_core::intercompany::Half> {
        Ok(bos_core::intercompany::Half {
            legal_entity_id: id(h.legal_entity_id)?,
            lines: h.lines.into_iter().map(line_in).collect::<Result<_, _>>()?,
        })
    };
    let a = half(input.a)?;
    let b = half(input.b)?;
    let node = Some(a.legal_entity_id);
    let input = bos_core::intercompany::IntercompanyInput {
        entry_date: input.entry_date,
        memo: input.memo,
        a,
        b,
    };
    guard::update("create_intercompany", node, |c, ctx| {
        bos_core::intercompany::create(c, ctx, &input).map(|(a, b)| IntercompanyIds {
            a: a as u64,
            b: b as u64,
        })
    })
}

/// Submits your draft journal for approval.
#[ic_cdk::update]
fn submit_journal(journal_id: u64) -> ApiResult<()> {
    let journal = id(journal_id)?;
    guard::update("submit_journal", None, |c, ctx| {
        ledger::submit_journal(c, ctx, journal)
    })
}

/// A journal read through consensus, for approval cards: the amount shown is
/// verified (decision 0003 #13). Pass its total to approve_journal.
#[ic_cdk::update]
fn journal_for_review(journal_id: u64) -> ApiResult<JournalView> {
    let journal = id(journal_id)?;
    guard::update("journal_for_review", None, |c, ctx| {
        ledger::get_journal(c, ctx, journal).map(Into::into)
    })
}

/// Approves a journal you didn't make, if its total is still the one you saw.
/// Within your limit it posts; over it, it goes to the next level.
#[ic_cdk::update]
fn approve_journal(
    journal_id: u64,
    expected_total_cents: u64,
    note: String,
) -> ApiResult<Approval> {
    let journal = id(journal_id)?;
    let expected = i64::try_from(expected_total_cents)
        .map_err(|_| ApiError::Invalid("amount too large".into()))?;
    guard::update("approve_journal", None, |c, ctx| {
        ledger::approve_journal_checked(c, ctx, journal, Some(expected), &note).map(|o| match o {
            ledger::ApprovalOutcome::Posted => Approval::Posted,
            ledger::ApprovalOutcome::Escalated => Approval::Escalated,
        })
    })
}

/// Sends a journal back to its maker with a note.
#[ic_cdk::update]
fn reject_journal(journal_id: u64, note: String) -> ApiResult<()> {
    let journal = id(journal_id)?;
    guard::update("reject_journal", None, |c, ctx| {
        ledger::reject_journal(c, ctx, journal, &note)
    })
}

/// Starts a reversal of a posted journal; it posts through normal approval.
#[ic_cdk::update]
fn reverse_journal(journal_id: u64, entry_date: String, memo: String) -> ApiResult<u64> {
    let journal = id(journal_id)?;
    guard::update("reverse_journal", None, |c, ctx| {
        ledger::reverse_journal(c, ctx, journal, &entry_date, &memo).map(|id| id as u64)
    })
}

/// One journal with its lines.
#[ic_cdk::query]
fn get_journal(journal_id: u64) -> ApiResult<JournalView> {
    let journal = id(journal_id)?;
    guard::query("get_journal", |c, ctx| {
        ledger::get_journal(c, ctx, journal).map(Into::into)
    })
}

/// A company's journals, newest first. Pass the last id you saw to get the next page.
#[ic_cdk::query]
fn list_journals(
    legal_entity_id: u64,
    status: Option<JournalStatus>,
    before_id: Option<u64>,
    limit: u32,
) -> ApiResult<Vec<JournalView>> {
    let entity = id(legal_entity_id)?;
    let before = before_id.map(id).transpose()?;
    guard::query("list_journals", |c, ctx| {
        Ok(
            ledger::list_journals(c, ctx, entity, status.map(Into::into), before, limit)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    })
}

/// Account totals for a company or one of its locations, periods YYYYMM to YYYYMM.
#[ic_cdk::query]
fn trial_balance(
    legal_entity_id: u64,
    unit_id: Option<u64>,
    from_period: u32,
    to_period: u32,
) -> ApiResult<Vec<TrialBalanceRow>> {
    let entity = id(legal_entity_id)?;
    let unit = unit_id.map(id).transpose()?;
    guard::query("trial_balance", |c, ctx| {
        Ok(
            ledger::trial_balance(c, ctx, entity, unit, from_period, to_period)?
                .into_iter()
                .map(|r| TrialBalanceRow {
                    account_id: r.account_id as u64,
                    debit_cents: r.debit_cents as u64,
                    credit_cents: r.credit_cents as u64,
                })
                .collect(),
        )
    })
}

/// Posted lines of a company or location, newest first; pass the last line id
/// you saw to get the next page.
#[ic_cdk::query]
fn general_ledger(q: LedgerQueryView) -> ApiResult<Vec<LedgerLineView>> {
    let q = q.to_core()?;
    guard::query("general_ledger", |c, ctx| {
        Ok(ledger::general_ledger(c, ctx, &q)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Renames an account. Accountant.
#[ic_cdk::update]
fn rename_account(account_id: u64, name: String) -> ApiResult<()> {
    let account = id(account_id)?;
    guard::update("rename_account", None, |c, ctx| {
        ledger::rename_account(c, ctx, account, &name)
    })
}

/// The places you can report on: the whole organization, companies, locations.
#[ic_cdk::query]
fn report_scopes() -> ApiResult<Vec<ReportScopeView>> {
    guard::query("report_scopes", |c, ctx| {
        Ok(bos_core::reports::scopes(c, ctx)?
            .into_iter()
            .map(|s| ReportScopeView {
                scope: s.scope.into(),
                name: s.name,
            })
            .collect())
    })
}

/// Insights for a place: monthly trends over 3 years and the year before,
/// year-over-year totals, run-rate figures, growth and ROI by location and
/// business line. `to_period` (YYYYMM) is the current month.
#[ic_cdk::query]
fn insights(scope: ReportScopeKey, to_period: u32) -> ApiResult<InsightsView> {
    let scope = scope.to_core()?;
    guard::query("insights", |c, ctx| {
        bos_core::insights::insights(c, ctx, scope, to_period).map(Into::into)
    })
}

/// A P&L, balance sheet or cash flow for a location, a company or the whole
/// organization, from the running balances. Each line lists its accounts for
/// drill-down.
#[ic_cdk::query]
fn statement(req: StatementRequest) -> ApiResult<StatementView> {
    let scope = req.scope.to_core()?;
    guard::query("statement", |c, ctx| {
        bos_core::reports::statement(
            c,
            ctx,
            scope,
            req.kind(),
            req.basis(),
            req.from_period,
            req.to_period,
        )
        .map(Into::into)
    })
}

/// A company's business clients, by name.
#[ic_cdk::query]
fn list_clients(legal_entity_id: u64) -> ApiResult<Vec<ClientView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_clients", |c, ctx| {
        Ok(bos_core::invoices::list_clients(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds (`id` 0) or changes a business client. Returns its id.
#[ic_cdk::update]
fn save_client(client: ClientView) -> ApiResult<u64> {
    let core = client.to_core()?;
    guard::update("save_client", Some(core.legal_entity_id), |c, ctx| {
        bos_core::invoices::save_client(c, ctx, &core).map(|id| id as u64)
    })
}

/// Sets or changes a retainer client's monthly draft invoice (#301). Drafts
/// are prepared on the day and never sent without a person.
#[ic_cdk::update]
fn set_client_retainer(client_id: u64, input: RetainerInput) -> ApiResult<()> {
    let client = id(client_id)?;
    let input = input.to_core()?;
    guard::update("set_client_retainer", None, |c, ctx| {
        bos_core::retainers::set(c, ctx, client, &input)
    })
}

/// A client's retainer and its recent drafts, if it has one.
#[ic_cdk::query]
fn client_retainer(client_id: u64) -> ApiResult<Option<RetainerView>> {
    let client = id(client_id)?;
    guard::query("client_retainer", |c, ctx| {
        bos_core::retainers::get(c, ctx, client).map(|r| r.map(Into::into))
    })
}

/// Pauses or resumes a retainer; resuming starts at the next date.
#[ic_cdk::update]
fn set_client_retainer_state(client_id: u64, action: RetainerAction) -> ApiResult<()> {
    let client = id(client_id)?;
    guard::update("set_client_retainer_state", None, |c, ctx| {
        bos_core::retainers::set_state(
            c,
            ctx,
            client,
            match action {
                RetainerAction::Pause => bos_core::retainers::Action::Pause,
                RetainerAction::Resume => bos_core::retainers::Action::Resume,
            },
        )
    })
}

/// A company's invoices, newest first, a page at a time.
#[ic_cdk::query]
fn list_invoices(req: InvoiceListRequest) -> ApiResult<Vec<InvoiceView>> {
    let entity = id(req.legal_entity_id)?;
    let before = req.before_id.map(id).transpose()?;
    guard::query("list_invoices", |c, ctx| {
        Ok(bos_core::invoices::list_invoices(
            c,
            ctx,
            entity,
            req.status.map(Into::into),
            before,
            req.limit,
        )?
        .into_iter()
        .map(Into::into)
        .collect())
    })
}

/// One invoice with its lines, payments and credits.
#[ic_cdk::query]
fn get_invoice(invoice_id: u64) -> ApiResult<InvoiceView> {
    let invoice = id(invoice_id)?;
    guard::query("get_invoice", |c, ctx| {
        bos_core::invoices::get_invoice(c, ctx, invoice).map(Into::into)
    })
}

/// Starts a draft invoice for a client. Returns its id.
#[ic_cdk::update]
fn create_invoice(draft: InvoiceDraft) -> ApiResult<u64> {
    let core = draft.to_core()?;
    guard::update("create_invoice", None, |c, ctx| {
        bos_core::invoices::create_invoice(c, ctx, &core).map(|id| id as u64)
    })
}

/// Starts a draft for a client from their approved, unbilled time between two
/// local dates, and marks that time billed. Returns the draft's id.
#[ic_cdk::update]
fn draft_invoice_from_time(client_id: u64, from: String, to: String) -> ApiResult<u64> {
    let client = id(client_id)?;
    guard::update("draft_invoice_from_time", None, |c, ctx| {
        bos_core::invoices::draft_from_time(c, ctx, client, &from, &to).map(|id| id as u64)
    })
}

/// Replaces a draft's memo and lines.
#[ic_cdk::update]
fn update_invoice_draft(invoice_id: u64, draft: InvoiceDraft) -> ApiResult<()> {
    let invoice = id(invoice_id)?;
    let core = draft.to_core()?;
    guard::update("update_invoice_draft", None, |c, ctx| {
        bos_core::invoices::update_draft(c, ctx, invoice, &core)
    })
}

/// Voids a draft that was never sent.
#[ic_cdk::update]
fn void_invoice_draft(invoice_id: u64) -> ApiResult<()> {
    let invoice = id(invoice_id)?;
    guard::update("void_invoice_draft", None, |c, ctx| {
        bos_core::invoices::void_draft(c, ctx, invoice)
    })
}

/// Sends a draft: numbers it, posts it to the books, emails the client when they
/// have an email, and returns the private link once.
#[ic_cdk::update]
async fn send_invoice(req: SendInvoiceRequest) -> ApiResult<SentInvoice> {
    let invoice = id(req.invoice_id)?;
    let code = random_code("send_invoice").await?;
    let out = guard::update("send_invoice", None, |c, ctx| {
        let sent = bos_core::invoices::send_invoice(
            c,
            ctx,
            invoice,
            &req.issue_date,
            &code,
            &req.app_origin,
        )?;
        Ok(SentInvoice {
            number: sent.number as u64,
            journal_id: sent.journal_id as u64,
            emailed: sent.emailed,
            link: bos_core::invoices::link_url(&req.app_origin, &code),
        })
    });
    mailer::kick();
    out
}

/// Records a client payment (partial is fine) and posts it.
#[ic_cdk::update]
fn record_invoice_payment(
    req: InvoicePaymentRequest,
    request_key: Option<String>,
) -> ApiResult<u64> {
    let request = candid::encode_one(&req).map_err(|_| ApiError::Internal)?;
    let invoice = id(req.invoice_id)?;
    let amount = req.amount()?;
    let deposit = req.deposit()?;
    let key = request_key.as_deref();
    guard::update_once("record_invoice_payment", None, key, &request, |c, ctx| {
        bos_core::invoices::record_payment(c, ctx, invoice, &req.paid_on, amount, deposit)
            .map(|id| id as u64)
    })
}

/// Credits or writes off part of an invoice. Over $500 it waits for the owner.
#[ic_cdk::update]
fn credit_invoice(req: InvoiceCreditRequest) -> ApiResult<CreditOutcome> {
    let invoice = id(req.invoice_id)?;
    let amount = req.amount()?;
    let out = guard::update("credit_invoice", None, |c, ctx| {
        bos_core::invoices::credit_invoice(c, ctx, invoice, amount, &req.reason, &req.date)
            .map(Into::into)
    });
    mailer::kick();
    out
}

/// The owner approves or declines a credit over the accountant's limit.
#[ic_cdk::update]
fn decide_invoice_credit(req: CreditDecision) -> ApiResult<()> {
    let credit = id(req.credit_id)?;
    guard::update("decide_invoice_credit", None, |c, ctx| {
        bos_core::invoices::decide_credit(c, ctx, credit, req.approve, &req.date)
    })
}

/// Emails an overdue invoice's client a reminder.
#[ic_cdk::update]
fn send_invoice_reminder(invoice_id: u64, today: String, app_origin: String) -> ApiResult<()> {
    let invoice = id(invoice_id)?;
    let out = guard::update("send_invoice_reminder", None, |c, ctx| {
        bos_core::invoices::send_reminder(c, ctx, invoice, &today, &app_origin)
    });
    mailer::kick();
    out
}

/// What clients owe on `today`, by how late it is.
#[ic_cdk::query]
fn invoice_aging(legal_entity_id: u64, today: String) -> ApiResult<Vec<AgingRowView>> {
    let entity = id(legal_entity_id)?;
    guard::query("invoice_aging", |c, ctx| {
        Ok(bos_core::invoices::aging(c, ctx, entity, &today)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Replaced by `open_shared_invoice`, which records each view (#212). Kept so
/// a page loaded before the change gets a clear answer instead of a missing method.
#[ic_cdk::query]
fn view_shared_invoice(_code: String) -> ApiResult<PublicInvoiceView> {
    guard::link_holder("view_shared_invoice", |_| {
        Err(bos_core::CoreError::NotFound(
            "reload this page to open the invoice".into(),
        ))
    })
}

/// An invoice for the client holding its private link; no sign-in needed. An
/// update, so each view is recorded (time only). A replaced, revoked or expired
/// link reads like an unknown one (#212).
#[ic_cdk::update]
fn open_shared_invoice(code: String) -> ApiResult<PublicInvoiceView> {
    guard::invoice_link("open_shared_invoice", |c, ctx| {
        bos_core::invoices::open_by_link(c, ctx, &code).map(Into::into)
    })
}

/// A new private link for a sent invoice; the old one stops working. Returns
/// the new link once.
#[ic_cdk::update]
async fn replace_invoice_link(invoice_id: u64, app_origin: String) -> ApiResult<String> {
    let invoice = id(invoice_id)?;
    let code = random_code("replace_invoice_link").await?;
    guard::update("replace_invoice_link", None, |c, ctx| {
        bos_core::invoices::replace_link(c, ctx, invoice, &code, &app_origin)
    })
}

/// Turns off a sent invoice's private link.
#[ic_cdk::update]
fn revoke_invoice_link(invoice_id: u64) -> ApiResult<()> {
    let invoice = id(invoice_id)?;
    guard::update("revoke_invoice_link", None, |c, ctx| {
        bos_core::invoices::revoke_link(c, ctx, invoice)
    })
}

/// Attaches a stored file of the record's company to a journal or invoice.
#[ic_cdk::update]
fn attach_file(file_id: u64, kind: RecordKind, record_id: u64) -> ApiResult<u64> {
    let (file, record) = (id(file_id)?, id(record_id)?);
    guard::update("attach_file", None, |c, ctx| {
        bos_core::shares::attach(c, ctx, file, kind.into(), record).map(|id| id as u64)
    })
}

/// Removes an attachment (kept in the history).
#[ic_cdk::update]
fn detach_file(attachment_id: u64) -> ApiResult<()> {
    let a = id(attachment_id)?;
    guard::update("detach_file", None, |c, ctx| {
        bos_core::shares::detach(c, ctx, a)
    })
}

/// A journal's or invoice's attachments.
#[ic_cdk::query]
fn list_attachments(kind: RecordKind, record_id: u64) -> ApiResult<Vec<AttachmentView>> {
    let record = id(record_id)?;
    guard::query("list_attachments", |c, ctx| {
        Ok(bos_core::shares::attachments(c, ctx, kind.into(), record)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A company's stored files, newest first, a page at a time.
#[ic_cdk::query]
fn company_files(
    legal_entity_id: u64,
    before_id: Option<u64>,
    limit: u32,
) -> ApiResult<Vec<FileView>> {
    let entity = id(legal_entity_id)?;
    let before = before_id.map(id).transpose()?;
    guard::query("company_files", |c, ctx| {
        Ok(
            bos_core::shares::company_files(c, ctx, entity, before, limit)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    })
}

/// A link to some of a company's files for 1 to 7 days. The link is shown once.
#[ic_cdk::update]
async fn create_share_link(req: NewShareLink) -> ApiResult<ShareLinkCreated> {
    let entity = id(req.legal_entity_id)?;
    let file_ids = req
        .file_ids
        .iter()
        .map(|f| id(*f))
        .collect::<Result<Vec<_>, _>>()?;
    let code = random_code("create_share_link").await?;
    guard::update("create_share_link", Some(entity), |c, ctx| {
        let link = bos_core::shares::create_link(
            c,
            ctx,
            &bos_core::shares::NewLink {
                legal_entity_id: entity,
                label: req.label.clone(),
                file_ids,
                days: req.days,
            },
            &code,
            &req.app_origin,
        )?;
        Ok(ShareLinkCreated {
            id: link as u64,
            link: bos_core::shares::link_url(&req.app_origin, &code),
        })
    })
}

/// Turns a share link off at once.
#[ic_cdk::update]
fn revoke_share_link(link_id: u64) -> ApiResult<()> {
    let link = id(link_id)?;
    guard::update("revoke_share_link", None, |c, ctx| {
        bos_core::shares::revoke_link(c, ctx, link)
    })
}

/// A company's share links with their state and download counts.
#[ic_cdk::query]
fn list_share_links(legal_entity_id: u64) -> ApiResult<Vec<ShareLinkView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_share_links", |c, ctx| {
        Ok(bos_core::shares::list_links(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Every attempt through a share link, allowed or refused.
#[ic_cdk::query]
fn share_link_log(link_id: u64) -> ApiResult<Vec<ShareAccessView>> {
    let link = id(link_id)?;
    guard::query("share_link_log", |c, ctx| {
        Ok(bos_core::shares::link_log(c, ctx, link)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The files behind a share link, for whoever holds it.
#[ic_cdk::query]
fn view_shared_files(code: String) -> ApiResult<SharedFilesView> {
    guard::link_holder("view_shared_files", |c| {
        bos_core::shares::view(c, &code, guard::ctx().now_ns).map(Into::into)
    })
}

/// A download ticket for one file of a share link, for the signed-in holder.
/// Every attempt is logged, refused ones too.
#[ic_cdk::update]
async fn download_shared_file(code: String, file_id: u64) -> ApiResult<FileTicket> {
    let file = id(file_id)?;
    let random = random_code("download_shared_file").await?;
    let out = guard::link_holder_update("download_shared_file", |c, ctx| {
        bos_core::shares::download(c, ctx, &code, file, random)
    })?;
    out.map(|t| FileTicket::new(t, guard::files_canister()))
        .map_err(ApiError::Invalid)
}

/// A company's frozen month-end versions, newest first. Taken at each sign-off
/// (hard close); a reopened and re-closed month has more than one.
#[ic_cdk::query]
fn list_report_versions(legal_entity_id: u64) -> ApiResult<Vec<ReportVersionSummary>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_report_versions", |c, ctx| {
        Ok(bos_core::report_versions::list(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One frozen version with its statements and sales tax.
#[ic_cdk::query]
fn get_report_version(version_id: u64) -> ApiResult<ReportVersionView> {
    let v = id(version_id)?;
    guard::query("get_report_version", |c, ctx| {
        bos_core::report_versions::get(c, ctx, v).map(Into::into)
    })
}

/// Sales tax collected by state and location in a company's month, from
/// point-of-sale data.
#[ic_cdk::query]
fn sales_tax_report(legal_entity_id: u64, period: u32) -> ApiResult<Vec<SalesTaxRow>> {
    let entity = id(legal_entity_id)?;
    guard::query("sales_tax_report", |c, ctx| {
        Ok(
            bos_core::report_versions::sales_tax(c, ctx, entity, period)?
                .into_iter()
                .map(Into::into)
                .collect(),
        )
    })
}

/// One part of a version's CPA package (PDF or Excel). An update so the
/// download is audited; larger packages come in several parts.
#[ic_cdk::update]
fn cpa_package(version_id: u64, format: PackageFormat, chunk: u32) -> ApiResult<PackageChunk> {
    let v = id(version_id)?;
    guard::update("cpa_package", None, |c, ctx| {
        bos_core::report_versions::package(c, ctx, v, format.into(), chunk).map(Into::into)
    })
}

/// A company's months, newest first, with their close status and checklist
/// progress. `current_period` (YYYYMM) is always listed.
#[ic_cdk::query]
fn list_periods(legal_entity_id: u64, current_period: u32) -> ApiResult<Vec<PeriodView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_periods", |c, ctx| {
        Ok(period::list_periods(c, ctx, entity, current_period)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A month's close checklist: each office and location, each item.
#[ic_cdk::query]
fn close_checklist(legal_entity_id: u64, period: u32) -> ApiResult<Vec<CloseCheckView>> {
    let entity = id(legal_entity_id)?;
    guard::query("close_checklist", |c, ctx| {
        Ok(period::checklist(c, ctx, entity, period)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Ticks or clears a close checklist item for a location. Accountant.
#[ic_cdk::update]
fn set_close_check(req: SetCloseCheck) -> ApiResult<()> {
    let entity = id(req.legal_entity_id)?;
    let unit = id(req.unit_id)?;
    guard::update("set_close_check", Some(entity), |c, ctx| {
        period::set_check(
            c,
            ctx,
            entity,
            req.period,
            &period::CheckInput {
                unit_id: unit,
                item: req.item.into(),
                state: req.state.map(Into::into),
                note: req.note,
            },
        )
    })
}

/// Soft closes a month once the checklist is done: only manual entries go in. Accountant.
#[ic_cdk::update]
fn soft_close_period(legal_entity_id: u64, period: u32) -> ApiResult<()> {
    let entity = id(legal_entity_id)?;
    guard::update("soft_close_period", Some(entity), |c, ctx| {
        period::soft_close(c, ctx, entity, period)
    })
}

/// Takes back a soft close. Accountant.
#[ic_cdk::update]
fn undo_soft_close(legal_entity_id: u64, period: u32) -> ApiResult<()> {
    let entity = id(legal_entity_id)?;
    guard::update("undo_soft_close", Some(entity), |c, ctx| {
        period::undo_soft_close(c, ctx, entity, period)
    })
}

/// Hard closes a soft-closed month: nothing posts into it. A controller or the
/// owner, not the person who soft closed it.
#[ic_cdk::update]
fn hard_close_period(legal_entity_id: u64, period: u32) -> ApiResult<()> {
    let entity = id(legal_entity_id)?;
    guard::update("hard_close_period", Some(entity), |c, ctx| {
        period::hard_close(c, ctx, entity, period)
    })
}

/// Asks the owner to reopen a closed month. Approved reopens take effect 24 hours later.
#[ic_cdk::update]
fn request_period_reopen(legal_entity_id: u64, period: u32, reason: String) -> ApiResult<u64> {
    let entity = id(legal_entity_id)?;
    guard::update("request_period_reopen", Some(entity), |c, ctx| {
        period::request_reopen(c, ctx, entity, period, &reason).map(|id| id as u64)
    })
}

/// The owner approves or declines a reopen request.
#[ic_cdk::update]
fn decide_period_reopen(reopen_id: u64, approve: bool) -> ApiResult<()> {
    let reopen = id(reopen_id)?;
    guard::update("decide_period_reopen", None, |c, ctx| {
        period::decide_reopen(c, ctx, reopen, approve)
    })
}

/// Cancels a reopen before it takes effect.
#[ic_cdk::update]
fn cancel_period_reopen(reopen_id: u64) -> ApiResult<()> {
    let reopen = id(reopen_id)?;
    guard::update("cancel_period_reopen", None, |c, ctx| {
        period::cancel_reopen(c, ctx, reopen)
    })
}

/// Enters a company's opening balances as one balanced journal for approval.
#[ic_cdk::update]
fn enter_opening_balances(input: NewOpeningBalances) -> ApiResult<u64> {
    let entity = id(input.legal_entity_id)?;
    let date = input.as_of_date.clone();
    let lines = input.lines()?;
    guard::update("enter_opening_balances", Some(entity), |c, ctx| {
        period::enter_opening_balances(c, ctx, entity, &date, lines).map(|id| id as u64)
    })
}

/// The Integrations page: a card per service (never the key) and email delivery
/// facts. Owner and admins.
#[ic_cdk::query]
fn list_integrations() -> ApiResult<IntegrationsView> {
    guard::query("list_integrations", |c, ctx| {
        let cards = bos_core::integrations::list(c, ctx)?;
        let email = bos_core::integrations::email_summary(c, ctx)?;
        Ok(IntegrationsView {
            cards: cards.into_iter().map(Into::into).collect(),
            owner_alert_address: email.owner_alert_address,
            emails_queued: email.queued,
            emails_failed: email.failed,
        })
    })
}

/// Saves a service's key (replacing an earlier one). The key is never shown
/// again; the owner is emailed. Owner and admins.
/// SimpleFIN's one-time setup token is traded for its access address at once.
#[ic_cdk::update]
async fn connect_integration(req: ConnectIntegration) -> ApiResult<IntegrationCard> {
    let out = guard::update("connect_integration", None, |c, ctx| {
        bos_core::integrations::connect(c, ctx, &req.service, &req.key, req.sender.as_deref())
            .map(Into::into)
    });
    mailer::kick();
    pos_sync::kick();
    if out.is_ok() && req.service == bos_core::integrations::SIMPLEFIN.key {
        // A failed claim shows on the card; the token can't be claimed twice.
        let _ = bank_sync::claim().await;
        return guard::query("connect_integration", |c, ctx| {
            bos_core::integrations::list(c, ctx)?
                .into_iter()
                .find(|card| card.service == bos_core::integrations::SIMPLEFIN.key)
                .map(Into::into)
                .ok_or_else(|| bos_core::CoreError::NotFound("SimpleFIN".into()))
        });
    }
    out
}

/// Tests a connection with a real call (for email: a message to Resend's test
/// inbox) and shows the result on the card. Owner and admins.
#[ic_cdk::update]
async fn test_integration(service: String) -> ApiResult<IntegrationCard> {
    let (key, sender, model) = guard::update("test_integration", None, |c, ctx| {
        let (key, sender) = bos_core::integrations::begin_test(c, ctx, &service)?;
        Ok((key, sender, bos_core::assistant::settings(c)?.model))
    })?;
    let ok_detail = match service.as_str() {
        "resend" => {
            let Some(from) = sender else {
                return Err(ApiError::Invalid("add a sender address first".into()));
            };
            let test = bos_core::email::OutboxEmail {
                id: 0,
                to: bos_core::email::TEST_INBOX.into(),
                subject: "Business OS connection test".into(),
                text: "This is a test from Business OS. Nobody receives it.".into(),
                html: None,
                attempts: 0,
            };
            let idem = format!("{}-{}", mailer::idempotency_key(0), now_ns());
            match mailer::deliver(&key, &from, &idem, &test).await {
                bos_core::email::resend::Outcome::Sent(_) => {
                    Ok("Test email accepted by Resend.".to_string())
                }
                bos_core::email::resend::Outcome::KeyRejected(m)
                | bos_core::email::resend::Outcome::DomainNotVerified(m)
                | bos_core::email::resend::Outcome::Permanent(m)
                | bos_core::email::resend::Outcome::Retry(m) => Err(m),
            }
        }
        "anthropic" => assistant_api::test_key(&key, &model).await,
        "square" | "square-sandbox" => {
            match pos_sync::locations(&key, service == "square-sandbox").await {
                Ok(l) => Ok(format!(
                    "Square accepted the token and shows {} location{}.",
                    l.len(),
                    if l.len() == 1 { "" } else { "s" }
                )),
                Err(m) => Err(m),
            }
        }
        "simplefin" => match bank_sync::refresh_accounts().await {
            Ok(a) => Ok(format!(
                "SimpleFIN accepted the connection and shows {} account{}.",
                a.len(),
                if a.len() == 1 { "" } else { "s" }
            )),
            Err(m) => Err(m),
        },
        "plaid" | "plaid-sandbox" => match bos_core::plaid::Keys::parse(&key) {
            Some(k) => match outcall::send(&plaid_sync::link_token_request(&service, &k)).await {
                Ok((resp, _)) => bos_core::plaid::parse_link_token(resp.status, &resp.body)
                    .map(|_| "Plaid accepted the keys. Connect a bank below.".to_string()),
                Err(m) => Err(m),
            },
            None => Err("paste Plaid's client id and secret as client_id:secret".to_string()),
        },
        // Google checks a browser key in the browser, against the app's address.
        "google-maps" => Ok("Saved. Open Locations to see the map load with this key.".to_string()),
        _ => Err("this service has no test yet".to_string()),
    };
    let out = guard::update("test_integration", None, |c, ctx| {
        let (ok, detail) = match &ok_detail {
            Ok(d) => (true, d.as_str()),
            Err(d) => (false, d.as_str()),
        };
        bos_core::integrations::record_status(c, ctx, &service, ok, detail).map(Into::into)
    });
    mailer::kick();
    out
}

/// Removes a connection and its key (also cancels one still waiting its 24
/// hours). The owner is emailed. Owner and admins.
#[ic_cdk::update]
fn disconnect_integration(service: String) -> ApiResult<()> {
    let out = guard::update("disconnect_integration", None, |c, ctx| {
        bos_core::integrations::disconnect(c, ctx, &service)
    });
    mailer::kick();
    out
}

/// Sets where the owner's alerts go; the old and new addresses are both told.
/// Owner only.
#[ic_cdk::update]
fn set_owner_alert_address(address: String) -> ApiResult<()> {
    let out = guard::update("set_owner_alert_address", None, |c, ctx| {
        bos_core::integrations::set_owner_alert_address(c, ctx, &address)
    });
    mailer::kick();
    out
}

/// Invites someone with a role at a place, by email link or QR code. You can only
/// invite into what you could grant. Returns the code and link once.
#[ic_cdk::update]
async fn create_invite(req: NewInvite) -> ApiResult<InviteIssued> {
    let node = id(req.node_id)?;
    let random = random_code("create_invite").await?;
    let out = guard::update("create_invite", Some(node), |c, ctx| {
        bos_core::invitations::create(
            c,
            ctx,
            &bos_core::invitations::InviteInput {
                email: req.email,
                role: req.role.into(),
                node_id: node,
                mode: req.mode.into(),
                grant_valid_to_ns: req.grant_valid_to_ns,
                needs_approval: req.needs_approval,
                app_origin: req.app_origin,
                language: match req.language {
                    Some(LanguageKey::Vietnamese) => bos_core::mail_text::Lang::Vi,
                    _ => bos_core::mail_text::Lang::En,
                },
            },
            random,
        )
        .map(Into::into)
    });
    mailer::kick();
    out
}

/// Approves an invite that asked for approval (not your own). Returns the code
/// and link once, and emails the invitee if there is an address.
#[ic_cdk::update]
async fn approve_invite(invite_id: u64, app_origin: String) -> ApiResult<InviteIssued> {
    let invite = id(invite_id)?;
    let random = random_code("approve_invite").await?;
    let out = guard::update("approve_invite", None, |c, ctx| {
        bos_core::invitations::approve(c, ctx, invite, random, &app_origin).map(Into::into)
    });
    mailer::kick();
    out
}

/// Checks every row of a spreadsheet of invites without sending or keeping
/// anything: each row says it is ready or what is wrong. At most 200 rows.
#[ic_cdk::update]
fn check_bulk_invites(
    rows: Vec<BulkInviteRow>,
    app_origin: String,
) -> ApiResult<Vec<BulkInviteResult>> {
    guard::update("check_bulk_invites", None, |c, ctx| {
        let rows: Vec<_> = rows.into_iter().map(Into::into).collect();
        bos_core::bulk_invites::check(c, ctx, &rows, &app_origin)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Sends an ordinary invite for every row that passes, with the same rules as
/// one sent by hand; the other rows say why not. Admin and Owner can't be bulk
/// invited. The owner is emailed a summary.
#[ic_cdk::update]
async fn send_bulk_invites(req: BulkInviteRequest) -> ApiResult<Vec<BulkInviteResult>> {
    let seed = random_code("send_bulk_invites").await?;
    let out = guard::update("send_bulk_invites", None, |c, ctx| {
        let rows: Vec<_> = req.rows.into_iter().map(Into::into).collect();
        bos_core::bulk_invites::send(c, ctx, &rows, req.needs_approval, &req.app_origin, seed)
            .map(|v| v.into_iter().map(Into::into).collect())
    });
    mailer::kick();
    out
}

/// Cancels an invite before it is used.
#[ic_cdk::update]
fn revoke_invite(invite_id: u64) -> ApiResult<()> {
    let invite = id(invite_id)?;
    guard::update("revoke_invite", None, |c, ctx| {
        bos_core::invitations::revoke(c, ctx, invite)
    })
}

/// The ownership handover you are part of: the open one, or else how the last
/// one ended. The owner also sees an open one.
#[ic_cdk::query]
fn ownership_handover() -> ApiResult<Option<HandoverView>> {
    guard::query("ownership_handover", |c, ctx| {
        Ok(bos_core::handover::current(c, ctx)?.map(Into::into))
    })
}

/// People the owner can hand the organization to: anyone else with access now.
/// Owner only.
#[ic_cdk::query]
fn handover_candidates() -> ApiResult<Vec<HandoverCandidate>> {
    guard::query("handover_candidates", |c, ctx| {
        Ok(bos_core::handover::candidates(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A full handover. Refused since decision 0094 (hand over by adding the new
/// owner, then stepping down); kept so the interface doesn't break.
#[ic_cdk::update]
fn start_ownership_handover(to: Principal, keep_as: HandoverKeepAs) -> ApiResult<HandoverView> {
    let out = guard::update("start_ownership_handover", None, |c, ctx| {
        bos_core::handover::start(c, ctx, &to.to_text(), keep_as.into()).map(Into::into)
    });
    mailer::kick();
    out
}

/// The named new owner accepts, with a freshly confirmed authenticator code.
/// A new owner is an owner at once (0094); a full handover opened before 0094
/// still moves the Owner role 72 hours later.
#[ic_cdk::update]
fn accept_ownership_handover(handover_id: u64) -> ApiResult<HandoverView> {
    let handover = id(handover_id)?;
    let out = guard::update("accept_ownership_handover", None, |c, ctx| {
        bos_core::handover::accept(c, ctx, handover).map(Into::into)
    });
    mailer::kick();
    out
}

/// Either person ends an open handover: the new owner declines, or either
/// cancels before the wait ends. Nothing changes.
#[ic_cdk::update]
fn cancel_ownership_handover(handover_id: u64) -> ApiResult<HandoverView> {
    let handover = id(handover_id)?;
    let out = guard::update("cancel_ownership_handover", None, |c, ctx| {
        bos_core::handover::cancel(c, ctx, handover).map(Into::into)
    });
    mailer::kick();
    out
}

/// Add owner (decision 0094): any owner or Global Admin offers ownership to
/// someone with access; they are an owner as soon as they accept with their
/// authenticator code. Both need confirmed emails; everyone is emailed.
#[ic_cdk::update]
fn offer_co_ownership(to: Principal) -> ApiResult<HandoverView> {
    let out = guard::update("offer_co_ownership", None, |c, ctx| {
        bos_core::handover::start(c, ctx, &to.to_text(), bos_core::handover::KeepAs::Owner)
            .map(Into::into)
    });
    mailer::kick();
    out
}

/// Owners, admins and waiting owner removals (decision 0050). Owners and admins.
#[ic_cdk::query]
fn owners_overview() -> ApiResult<OwnersView> {
    guard::query("owners_overview", |c, ctx| {
        bos_core::owners::overview(c, ctx).map(Into::into)
    })
}

/// An owner or Global Admin removes an owner, or an owner steps down, after 24
/// hours (0094).
/// Needs a freshly confirmed authenticator code; another owner must remain.
#[ic_cdk::update]
fn start_owner_removal(
    target: Principal,
    then_role: HandoverKeepAs,
) -> ApiResult<OwnerRemovalView> {
    let out = guard::update("start_owner_removal", None, |c, ctx| {
        bos_core::owners::start_removal(c, ctx, &target.to_text(), then_role.into()).map(Into::into)
    });
    mailer::kick();
    out
}

/// An Admin removes another Admin after 24 hours (decision 0051). Needs a
/// freshly confirmed authenticator code; another Admin must remain.
#[ic_cdk::update]
fn start_admin_removal(target: Principal) -> ApiResult<OwnerRemovalView> {
    let out = guard::update("start_admin_removal", None, |c, ctx| {
        bos_core::owners::start_admin_removal(c, ctx, &target.to_text()).map(Into::into)
    });
    mailer::kick();
    out
}

/// Cancels a waiting removal: anyone else who may remove that role, or whoever
/// started it.
#[ic_cdk::update]
fn cancel_owner_removal(removal_id: u64) -> ApiResult<OwnerRemovalView> {
    let removal = id(removal_id)?;
    let out = guard::update("cancel_owner_removal", None, |c, ctx| {
        bos_core::owners::cancel_removal(c, ctx, removal).map(Into::into)
    });
    mailer::kick();
    out
}

/// The owner being removed objects (decision 0094): every owner and Global
/// Admin is emailed; the removal still goes ahead unless someone cancels it.
#[ic_cdk::update]
fn object_to_owner_removal(removal_id: u64) -> ApiResult<OwnerRemovalView> {
    let removal = id(removal_id)?;
    let out = guard::update("object_to_owner_removal", None, |c, ctx| {
        bos_core::owners::object(c, ctx, removal).map(Into::into)
    });
    mailer::kick();
    out
}

/// An Admin gives up Admin at once, as long as another Admin remains (0050).
#[ic_cdk::update]
fn step_down_admin() -> ApiResult<u32> {
    let out = guard::update("step_down_admin", None, |c, ctx| {
        bos_core::owners::step_down_admin(c, ctx)
    });
    mailer::kick();
    out
}

/// The caller's confirmed email and any link waiting (#369). Owners and anyone
/// taking over ownership need a confirmed email (decision 0042).
#[ic_cdk::query]
fn my_email_status() -> ApiResult<MyEmailView> {
    guard::query("my_email_status", |c, ctx| {
        bos_core::email_confirm::status(c, ctx).map(Into::into)
    })
}

/// Emails the caller a one-time link to confirm `address` as theirs. The code
/// only travels by email. Returns when the link stops working (24 hours).
#[ic_cdk::update]
async fn send_email_confirmation(address: String, app_origin: String) -> ApiResult<u64> {
    let random = random_code("send_email_confirmation").await?;
    let out = guard::update("send_email_confirmation", None, |c, ctx| {
        bos_core::email_confirm::send_link(c, ctx, &app_origin, &address, random)
    });
    mailer::kick();
    out
}

/// Confirms the caller's email with the code from the link. Returns the
/// address. Wrong codes are counted and slowed down, like invite links.
#[ic_cdk::update]
fn confirm_email(code: String) -> ApiResult<String> {
    let out = guard::update("confirm_email", None, |c, ctx| {
        bos_core::email_confirm::confirm(c, ctx, &code)
    });
    if matches!(out, Err(ApiError::Invalid(_))) {
        guard::invite_failed();
    }
    out
}

/// The owner starts moving someone's access to the new sign-in they made on a
/// new device (#376). Needs a fresh authenticator code. Emails the person a
/// one-time link and returns it to text or show as a QR code.
#[ic_cdk::update]
async fn start_sign_in_move(
    principal: Principal,
    app_origin: String,
) -> ApiResult<SignInMoveStarted> {
    let random = random_code("start_sign_in_move").await?;
    let out = guard::update("start_sign_in_move", None, |c, ctx| {
        bos_core::signin_move::start(c, ctx, &principal.to_text(), &app_origin, random)
            .map(Into::into)
    });
    mailer::kick();
    out
}

/// Opens a move link signed in on the new device: the person's access and
/// directory record move here, and the old sign-in loses all access. Works
/// once; wrong codes are counted and slowed down.
#[ic_cdk::update]
fn redeem_sign_in_move(code: String) -> ApiResult<SignInMoved> {
    let out = guard::invite("redeem_sign_in_move", |c, ctx| {
        bos_core::signin_move::redeem(c, ctx, &code).map(Into::into)
    });
    if matches!(out, Err(ApiError::Invalid(_))) {
        guard::invite_failed();
    }
    mailer::kick();
    out
}

/// Moves waiting for someone to let the new sign-in in (decision 0099).
/// Owners and Global Admins.
#[ic_cdk::query]
fn held_sign_in_moves() -> ApiResult<Vec<HeldSignInMove>> {
    guard::query("held_sign_in_moves", |c, ctx| {
        Ok(bos_core::signin_move::held(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Lets in the new sign-in a held move waits on, with a fresh authenticator
/// code; the person's access and directory record then move (decision 0099).
#[ic_cdk::update]
fn let_in_sign_in_move(move_id: u64) -> ApiResult<SignInMoved> {
    let move_id = id(move_id)?;
    let out = guard::update("let_in_sign_in_move", None, |c, ctx| {
        bos_core::signin_move::let_in(c, ctx, move_id).map(Into::into)
    });
    mailer::kick();
    out
}

/// Invites at a place and everything under it, newest first.
#[ic_cdk::query]
fn list_invites(node_id: u64) -> ApiResult<Vec<InviteView>> {
    let node = id(node_id)?;
    guard::query("list_invites", |c, ctx| {
        Ok(bos_core::invitations::list(c, ctx, node)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Accepts an invite with its code: your sign-in gets the role and place it
/// offers. Works once; wrong codes are counted and slowed down.
#[ic_cdk::update]
fn redeem_invite(code: String) -> ApiResult<JoinedTeam> {
    let out = guard::invite("redeem_invite", |c, ctx| {
        bos_core::invitations::redeem(c, ctx, &code).map(Into::into)
    });
    match &out {
        Err(ApiError::Invalid(_)) => guard::invite_failed(),
        // The wrong account for an emailed invite: audited, not counted as a guess (#394).
        Err(ApiError::Denied(m))
            if m.starts_with(bos_core::invitations::WRONG_ACCOUNT)
                || m.starts_with(bos_core::invitations::ON_TEAM) =>
        {
            guard::invite_refused(&code)
        }
        _ => {}
    }
    out
}

/// Lets in the person who opened an invite link with no email (#394): they
/// get the role and place it offers. Not for the person themselves.
#[ic_cdk::update]
fn let_in_invite(invite_id: u64) -> ApiResult<JoinedTeam> {
    let invite = id(invite_id)?;
    guard::update("let_in_invite", None, |c, ctx| {
        bos_core::invitations::let_in(c, ctx, invite).map(Into::into)
    })
}

/// How a person in the directory signs in (#394): the provider and its
/// verified email, with earlier ones. The person, HR or the owner.
#[ic_cdk::query]
fn person_identity_link(person_id: u64) -> ApiResult<Option<IdentityLinkView>> {
    let person = id(person_id)?;
    guard::query("person_identity_link", |c, ctx| {
        Ok(bos_core::identity_link::for_person(c, ctx, person)?.map(Into::into))
    })
}

thread_local! {
    /// Signed nonces for Internet Identity attribute requests; an upgrade
    /// clears the key and the used ones.
    static NONCES: std::cell::RefCell<attributes::Nonces> = std::cell::RefCell::default();
}

/// Starts a provider sign-in that shares its verified email (#394): a
/// single-use nonce for the attribute request. Called before sign-in, so anyone.
#[ic_cdk::update(name = "_internet_identity_sign_in_start")]
async fn internet_identity_sign_in_start() -> ApiResult<Vec<u8>> {
    guard::before_cost("_internet_identity_sign_in_start")?;
    guard::count_open_call("_internet_identity_sign_in_start", &guard::ctx())?;
    // The signing key is made once per upgrade; every later start is free of
    // management-canister calls and keeps nothing (#454).
    if !NONCES.with_borrow(|n| n.has_key()) {
        let key = random_bytes().await?;
        NONCES.with_borrow_mut(|n| n.set_key(key));
    }
    let now = guard::ctx().now_ns;
    NONCES
        .with_borrow_mut(|n| n.issue(now))
        .ok_or(ApiError::Internal)
}

/// Finishes it: checks the bundle Internet Identity signed and attached to
/// this call, and keeps the provider and verified email beside the caller's
/// sign-in. Never changes what the caller may do.
#[ic_cdk::update(name = "_internet_identity_sign_in_finish")]
fn internet_identity_sign_in_finish() -> ApiResult<IdentityLinkView> {
    let bundle = guard::attribute_bundle()?;
    let now = guard::ctx().now_ns;
    let origins = guard::app_origins();
    let (provider, email) = NONCES
        .with_borrow_mut(|n| attributes::verify(bundle.as_deref(), &origins, now, n))
        .map_err(|r| ApiError::Invalid(r.message()))?;
    guard::invite("_internet_identity_sign_in_finish", |c, ctx| {
        bos_core::identity_link::record(c, ctx, provider, &email)?;
        Ok(IdentityLinkView {
            provider: provider.key().into(),
            email: email.clone(),
            verified_at_ns: ctx.now_ns,
            history: Vec::new(),
        })
    })
}

// ---- Bank accounts and the bank inbox (#87) ----

/// A company's bank and card accounts with their saved file mapping and the
/// number of lines waiting in the inbox (accountant, controller, owner, CPA).
#[ic_cdk::query]
fn list_bank_accounts(legal_entity_id: u64) -> ApiResult<Vec<BankAccountView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_bank_accounts", |c, ctx| {
        Ok(bos_core::bank::list_accounts(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a bank or card account (with its location) or changes its details.
#[ic_cdk::update]
fn save_bank_account(input: SaveBankAccount) -> ApiResult<u64> {
    let core = input.to_core()?;
    guard::update("save_bank_account", Some(core.legal_entity_id), |c, ctx| {
        bos_core::bank::save_account(c, ctx, &core).map(|id| id as u64)
    })
}

/// Moves a bank account to another location or office from a date on.
#[ic_cdk::update]
fn assign_bank_account_unit(bank_account_id: u64, unit: BankUnitFrom) -> ApiResult<()> {
    let account = id(bank_account_id)?;
    let u = unit.to_core()?;
    guard::update("assign_bank_account_unit", None, |c, ctx| {
        bos_core::bank::assign_unit(c, ctx, account, &u)
    })
}

/// Archives (closed at the bank) or restores a bank account. Its lines stay.
#[ic_cdk::update]
fn archive_bank_account(bank_account_id: u64, archived: bool) -> ApiResult<()> {
    let account = id(bank_account_id)?;
    guard::update("archive_bank_account", None, |c, ctx| {
        bos_core::bank::set_archived(c, ctx, account, archived)
    })
}

/// Saves how this bank's files read, for the next import.
#[ic_cdk::update]
fn save_bank_mapping(bank_account_id: u64, mapping: BankMappingView) -> ApiResult<()> {
    let account = id(bank_account_id)?;
    let m = mapping.to_core();
    guard::update("save_bank_mapping", None, |c, ctx| {
        bos_core::bank::save_mapping(c, ctx, account, &m)
    })
}

/// Starts a file import, or returns the unfinished import of the same file so
/// only the missing batches are sent.
#[ic_cdk::update]
fn start_bank_import(req: StartBankImport) -> ApiResult<BankImportProgress> {
    let account = id(req.bank_account_id)?;
    guard::update("start_bank_import", None, |c, ctx| {
        bos_core::bank::start_import(
            c,
            ctx,
            account,
            &req.file_name,
            &req.file_digest,
            req.total_batches,
        )
        .map(Into::into)
    })
}

/// Stores one batch of a file import; lines already in the account are skipped.
#[ic_cdk::update]
fn import_bank_batch(
    import_id: u64,
    batch_index: u32,
    rows: Vec<BankImportRow>,
) -> ApiResult<BankImportProgress> {
    let import = id(import_id)?;
    let rows: Vec<_> = rows.iter().map(BankImportRow::to_core).collect();
    guard::update("import_bank_batch", None, |c, ctx| {
        let p = bos_core::bank::import_batch(c, ctx, import, batch_index, &rows)?;
        // Rules file the new lines they fit (#89).
        bos_core::matching::apply_rules_for_import(c, &bos_core::Ctx::system(ctx.now_ns), import)?;
        Ok(p.into())
    })
}

/// A bank line with how it was matched and, while new, what it could match.
#[ic_cdk::query]
fn bank_line_detail(line_id: u64) -> ApiResult<BankLineDetailView> {
    let line = id(line_id)?;
    guard::query("bank_line_detail", |c, ctx| {
        bos_core::matching::detail(c, ctx, line).map(Into::into)
    })
}

/// The inbox's best guess for each new line asked about: what it probably is
/// and why (#638). Up to one page of lines.
#[ic_cdk::query]
fn bank_inbox_guesses(line_ids: Vec<u64>) -> ApiResult<Vec<BankGuessView>> {
    let ids = line_ids
        .iter()
        .map(|i| id(*i))
        .collect::<Result<Vec<_>, _>>()?;
    guard::query("bank_inbox_guesses", |c, ctx| {
        Ok(bos_core::inbox::guesses(c, ctx, &ids)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Matches each line that has exactly one exact candidate, one by one, through
/// the normal match (#638). The rest stay in the inbox.
#[ic_cdk::update]
fn confirm_sure_bank_lines(line_ids: Vec<u64>) -> ApiResult<BankSureView> {
    let ids = line_ids
        .iter()
        .map(|i| id(*i))
        .collect::<Result<Vec<_>, _>>()?;
    guard::update("confirm_sure_bank_lines", None, |c, ctx| {
        bos_core::inbox::confirm_sure(c, ctx, &ids).map(Into::into)
    })
}

/// Lines the system filed by itself (rules), newest first (#638).
#[ic_cdk::query]
fn bank_done_by_itself(legal_entity_id: u64, limit: u32) -> ApiResult<BankDoneView> {
    let entity = id(legal_entity_id)?;
    guard::query("bank_done_by_itself", |c, ctx| {
        bos_core::inbox::done_by_itself(c, ctx, entity, limit).map(Into::into)
    })
}

/// Matches a new line to bills, invoices, a card deposit or a journal; the
/// parts add up to the line (accountants).
#[ic_cdk::update]
fn match_bank_line(line_id: u64, parts: Vec<BankMatchPart>) -> ApiResult<()> {
    let line = id(line_id)?;
    let parts = parts
        .iter()
        .map(|p| {
            Ok(bos_core::matching::Part {
                target: p.target.to_core()?,
                amount_cents: p.amount_cents,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    guard::update("match_bank_line", None, |c, ctx| {
        bos_core::matching::match_line(c, ctx, line, &parts)
    })
}

/// Matches a line within the close range of what it pays and books the
/// difference (a card fee, a wire charge) in the same step (#639).
#[ic_cdk::update]
fn match_bank_line_with(
    line_id: u64,
    parts: Vec<BankMatchPart>,
    difference: BankDifference,
) -> ApiResult<()> {
    let line = id(line_id)?;
    let parts = parts
        .iter()
        .map(|p| {
            Ok(bos_core::matching::Part {
                target: p.target.to_core()?,
                amount_cents: p.amount_cents,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    let d = bos_core::matching::Difference {
        account_id: id(difference.account_id)?,
        unit_id: difference.unit_id.map(id).transpose()?,
        cents: difference.cents,
    };
    guard::update("match_bank_line_with", None, |c, ctx| {
        bos_core::matching::match_line_with(c, ctx, line, &parts, Some(&d))
    })
}

/// What a Record money entry would write, without saving (#640).
#[ic_cdk::query]
fn preview_record_money(input: RecordMoneyInput) -> ApiResult<Vec<RecordMoneyLine>> {
    let i = input.to_core()?;
    guard::query("preview_record_money", |c, ctx| {
        Ok(bos_core::record_money::preview(c, ctx, &i)?
            .into_iter()
            .map(|l| RecordMoneyLine {
                account_id: l.account_id as u64,
                label: l.label,
                cents: l.cents,
            })
            .collect())
    })
}

/// Records money out, money in or a move in plain words: one journal that
/// posts or waits for a second person (#640).
#[ic_cdk::update]
fn record_money(input: RecordMoneyInput) -> ApiResult<RecordedMoney> {
    let i = input.to_core()?;
    guard::update("record_money", None, |c, ctx| {
        let r = bos_core::record_money::record(c, ctx, &i)?;
        Ok(RecordedMoney {
            journal_id: r.journal_id.map(|j| j as u64),
            petty_cash_entry_id: r.petty_cash_entry_id.map(|e| e as u64),
            posted: r.posted,
        })
    })
}

/// The reconcile screen for a month: tick list, reasons and changes (#641).
#[ic_cdk::query]
fn bank_reconcile_work(bank_account_id: u64, month: String) -> ApiResult<BankReconcileWorkView> {
    let acct = id(bank_account_id)?;
    guard::query("bank_reconcile_work", |c, ctx| {
        bos_core::reconcile::workbench(c, ctx, acct, &month).map(Into::into)
    })
}

/// Ticks a book entry as on the month's statement, or unticks it (#641).
#[ic_cdk::update]
fn tick_bank_reconcile(
    bank_account_id: u64,
    month: String,
    journal_id: u64,
    on: bool,
) -> ApiResult<BankReconcileWorkView> {
    let acct = id(bank_account_id)?;
    let j = id(journal_id)?;
    guard::update("tick_bank_reconcile", None, |c, ctx| {
        bos_core::reconcile::tick(c, ctx, acct, &month, j, on).map(Into::into)
    })
}

/// Files a new line to an account at a location; returns the journal.
#[ic_cdk::update]
fn categorize_bank_line(
    line_id: u64,
    account_id: u64,
    unit_id: Option<u64>,
    memo: String,
) -> ApiResult<u64> {
    let line = id(line_id)?;
    let account = id(account_id)?;
    let unit = unit_id.map(id).transpose()?;
    guard::update("categorize_bank_line", None, |c, ctx| {
        bos_core::matching::categorize(c, ctx, line, account, unit, &memo).map(|j| j as u64)
    })
}

/// Lines on your other accounts that look like the other side of a transfer:
/// the opposite amount within 5 days, closest first (#296).
#[ic_cdk::query]
fn bank_transfer_candidates(line_id: u64) -> ApiResult<Vec<TransferCandidateView>> {
    let line = id(line_id)?;
    guard::query("bank_transfer_candidates", |c, ctx| {
        bos_core::matching::transfer_candidates(c, ctx, line)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Matches two new lines as one transfer between your accounts (#296). Within
/// a company it posts one journal; between companies, Due from and Due to in
/// each. Undoing either line undoes both. Returns the journals posted.
#[ic_cdk::update]
fn match_bank_transfer(line_id: u64, other_line_id: u64) -> ApiResult<Vec<u64>> {
    let (a, b) = (id(line_id)?, id(other_line_id)?);
    guard::update("match_bank_transfer", None, |c, ctx| {
        bos_core::matching::match_transfer(c, ctx, a, b)
            .map(|v| v.into_iter().map(|j| j as u64).collect())
    })
}

/// Files a new line to 1095 Transfers in transit until its other side shows up.
#[ic_cdk::update]
fn file_bank_line_in_transit(line_id: u64) -> ApiResult<u64> {
    let line = id(line_id)?;
    guard::update("file_bank_line_in_transit", None, |c, ctx| {
        bos_core::matching::file_in_transit(c, ctx, line).map(|j| j as u64)
    })
}

/// Records a paper check written on a bank account (#302). Paying a bill
/// records the bill payment; otherwise it posts to the chosen account. The
/// bank line that clears it later matches without posting again.
#[ic_cdk::update]
fn record_bank_check(input: NewBankCheck) -> ApiResult<u64> {
    let input = input.into_core()?;
    guard::update("record_bank_check", None, |c, ctx| {
        bos_core::checks::record(c, ctx, &input).map(|i| i as u64)
    })
}

/// The check register of one bank account, newest number first.
#[ic_cdk::query]
fn list_bank_checks(bank_account_id: u64) -> ApiResult<Vec<BankCheckView>> {
    let acct = id(bank_account_id)?;
    guard::query("list_bank_checks", |c, ctx| {
        let today = bos_core::checks::today(c, ctx)?;
        bos_core::checks::list(c, ctx, acct, &today)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Voids an outstanding check on `void_on` (YYYY-MM-DD): reverses its payment
/// and reopens the bill it paid. Returns the reversing journal.
#[ic_cdk::update]
fn void_bank_check(check_id: u64, void_on: String) -> ApiResult<u64> {
    let check = id(check_id)?;
    guard::update("void_bank_check", None, |c, ctx| {
        bos_core::checks::void(c, ctx, check, &void_on).map(|j| j as u64)
    })
}

/// Leaves a new line out of the books.
#[ic_cdk::update]
fn exclude_bank_line(line_id: u64) -> ApiResult<()> {
    let line = id(line_id)?;
    guard::update("exclude_bank_line", None, |c, ctx| {
        bos_core::matching::exclude(c, ctx, line)
    })
}

/// Puts a line back in the inbox, reversing what its match posted.
#[ic_cdk::update]
fn undo_bank_line(line_id: u64) -> ApiResult<()> {
    let line = id(line_id)?;
    guard::update("undo_bank_line", None, |c, ctx| {
        bos_core::matching::undo(c, ctx, line)
    })
}

/// A bank account's month: the books' ending balance, lines to review and the
/// reconciliation if prepared.
#[ic_cdk::query]
fn bank_reconciliation(bank_account_id: u64, month: String) -> ApiResult<BankReconciliationView> {
    let account = id(bank_account_id)?;
    guard::query("bank_reconciliation", |c, ctx| {
        bos_core::reconcile::month(c, ctx, account, &month).map(Into::into)
    })
}

/// Agrees a month to the statement's ending balance, with the statement file.
#[ic_cdk::update]
fn prepare_bank_reconciliation(
    bank_account_id: u64,
    month: String,
    statement_end_cents: i64,
    statement_file_id: Option<u64>,
) -> ApiResult<BankReconciliationView> {
    let account = id(bank_account_id)?;
    let file = statement_file_id.map(id).transpose()?;
    guard::update("prepare_bank_reconciliation", None, |c, ctx| {
        bos_core::reconcile::prepare(c, ctx, account, &month, statement_end_cents, file)
            .map(Into::into)
    })
}

/// Signs off a prepared month (the finance controller or the owner, not the
/// preparer); its lines lock.
#[ic_cdk::update]
fn sign_off_bank_reconciliation(
    bank_account_id: u64,
    month: String,
) -> ApiResult<BankReconciliationView> {
    let account = id(bank_account_id)?;
    guard::update("sign_off_bank_reconciliation", None, |c, ctx| {
        bos_core::reconcile::sign_off(c, ctx, account, &month).map(Into::into)
    })
}

/// Rules offered because lines were filed the same way 3 times in 90 days (#303).
#[ic_cdk::query]
fn bank_rule_suggestions(legal_entity_id: u64) -> ApiResult<Vec<BankRuleSuggestionView>> {
    let entity = id(legal_entity_id)?;
    guard::query("bank_rule_suggestions", |c, ctx| {
        bos_core::rule_suggestions::list(c, ctx, entity)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Saves a suggested rule as if typed; it waits for approval like any rule.
#[ic_cdk::update]
fn accept_bank_rule_suggestion(s: BankRuleSuggestionView) -> ApiResult<u64> {
    let s = s.to_core()?;
    let entity = Some(s.legal_entity_id);
    guard::update("accept_bank_rule_suggestion", entity, |c, ctx| {
        bos_core::rule_suggestions::accept(c, ctx, &s).map(|i| i as u64)
    })
}

/// Hides a suggested rule for good.
#[ic_cdk::update]
fn dismiss_bank_rule_suggestion(s: BankRuleSuggestionView) -> ApiResult<()> {
    let s = s.to_core()?;
    let entity = Some(s.legal_entity_id);
    guard::update("dismiss_bank_rule_suggestion", entity, |c, ctx| {
        bos_core::rule_suggestions::dismiss(c, ctx, &s)
    })
}

/// A company's bank rules.
#[ic_cdk::query]
fn list_bank_rules(legal_entity_id: u64) -> ApiResult<Vec<BankRuleView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_bank_rules", |c, ctx| {
        Ok(bos_core::matching::rules(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds or changes a rule, then files the new lines it fits.
#[ic_cdk::update]
fn save_bank_rule(rule: BankRuleView) -> ApiResult<u64> {
    let r = rule.to_core()?;
    guard::update("save_bank_rule", Some(r.legal_entity_id), |c, ctx| {
        let id = bos_core::matching::save_rule(c, ctx, &r)?;
        bos_core::matching::apply_rules_for_company(
            c,
            &bos_core::Ctx::system(ctx.now_ns),
            r.legal_entity_id,
        )?;
        Ok(id as u64)
    })
}

/// Approves a bank rule so it also files lines from imported files. Not by
/// whoever changed it last (#211).
#[ic_cdk::update]
fn approve_bank_rule(rule_id: u64) -> ApiResult<()> {
    let rule = id(rule_id)?;
    guard::update("approve_bank_rule", None, |c, ctx| {
        let entity = bos_core::matching::approve_rule(c, ctx, rule)?;
        bos_core::matching::apply_rules_for_company(c, &bos_core::Ctx::system(ctx.now_ns), entity)?;
        Ok(())
    })
}

/// Cancels a bank account's waiting change of books account (#211).
#[ic_cdk::update]
fn cancel_bank_ledger_change(bank_account_id: u64) -> ApiResult<()> {
    let account = id(bank_account_id)?;
    guard::update("cancel_bank_ledger_change", None, |c, ctx| {
        bos_core::bank::cancel_ledger_change(c, ctx, account)
    })
}

/// A company's bank feeds and how reads are going (anyone who sees its bank accounts).
#[ic_cdk::query]
fn list_bank_feeds(legal_entity_id: u64) -> ApiResult<BankFeedsView> {
    let entity = id(legal_entity_id)?;
    guard::query("list_bank_feeds", |c, ctx| {
        let feeds = bos_core::feeds::list(c, ctx, entity)?;
        let state = bos_core::feeds::state(c, bos_core::feeds::Provider::SimpleFin)?;
        let mut notes = state.notes;
        if feeds
            .iter()
            .any(|f| f.provider == bos_core::feeds::Provider::Plaid)
        {
            notes.extend(bos_core::plaid::notes(c)?);
        }
        let plaid_read = bos_core::plaid::last_read_ns(c)?;
        Ok(BankFeedsView {
            feeds: feeds.into_iter().map(Into::into).collect(),
            last_read_ns: state.last_run_ns.max(plaid_read),
            last_error: state.last_error,
            notes,
        })
    })
}

/// The company's SimpleFIN accounts, with balances, to pick one for a bank
/// account (accountants and the owner; unassigned ones for the owner and admins
/// only). Answers from the cached list; asks SimpleFIN only when the list is
/// over 12 hours old and today's requests allow (#195).
#[ic_cdk::update]
async fn list_simplefin_accounts(legal_entity_id: u64) -> ApiResult<Vec<FeedAccountView>> {
    let entity = id(legal_entity_id)?;
    guard::update("list_simplefin_accounts", Some(entity), |c, ctx| {
        access::authorize(c, ctx, access::cap::BANK_OPERATE, entity)
    })?;
    bank_sync::refresh_if_stale()
        .await
        .map_err(ApiError::Invalid)?;
    guard::update("list_simplefin_accounts", Some(entity), |c, ctx| {
        Ok(bos_core::feed_accounts::simplefin_picker(c, ctx, entity)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Every bank feed account SimpleFIN and Plaid see, with the company each
/// belongs to (owner and admins, #195). Asks SimpleFIN for its list when the
/// cached one is over 12 hours old and today's requests allow.
#[ic_cdk::update]
async fn list_feed_accounts() -> ApiResult<Vec<FeedAccountCompanyView>> {
    guard::update("list_feed_accounts", None, |c, ctx| {
        bos_core::integrations::guard(c, ctx).map(|_| ())
    })?;
    // Not connected, still waiting, or out of requests: the cached list stands.
    let _ = bank_sync::refresh_if_stale().await;
    guard::update("list_feed_accounts", None, |c, ctx| {
        Ok(bos_core::feed_accounts::all(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Gives a bank feed account to a company, or takes it back (owner and admins,
/// #195). Refused while it fills another company's bank account.
#[ic_cdk::update]
fn assign_feed_account(req: AssignFeedAccount) -> ApiResult<()> {
    let provider = req.provider()?;
    let entity = req.entity()?;
    guard::update("assign_feed_account", None, |c, ctx| {
        bos_core::feed_accounts::assign(c, ctx, provider, &req.provider_account_id, entity)
    })
}

/// The accounts of the banks connected through Plaid, to pick one for a bank
/// account (accountants and the owner). No call to Plaid.
#[ic_cdk::query]
fn list_plaid_accounts(legal_entity_id: u64) -> ApiResult<Vec<FeedAccountView>> {
    let entity = id(legal_entity_id)?;
    guard::query("list_plaid_accounts", |c, ctx| {
        Ok(bos_core::plaid::picker_accounts(c, ctx, entity)?
            .into_iter()
            .map(|(inst, a)| FeedAccountView::plaid(inst, a))
            .collect())
    })
}

/// Banks signed in through Plaid Link (owner and admins).
#[ic_cdk::query]
fn list_plaid_banks() -> ApiResult<Vec<PlaidBankView>> {
    guard::query("list_plaid_banks", |c, ctx| {
        Ok(bos_core::plaid::items(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A link token for Plaid Link (owner and admins). One call to Plaid.
#[ic_cdk::update]
async fn plaid_link_token() -> ApiResult<String> {
    let (service, keys) = guard::update("plaid_link_token", None, |c, ctx| {
        bos_core::plaid::begin_connect(c, ctx)
    })?;
    plaid_sync::link_token(service, &keys).await
}

/// Saves a bank just signed in through Plaid Link: its public token is traded for
/// the access token, which is never shown. A live bank reads after 24 hours; the
/// owner is emailed (owner and admins).
#[ic_cdk::update]
async fn connect_plaid_bank(public_token: String, institution: String) -> ApiResult<PlaidBankView> {
    let public_token = plaid_sync::check_public_token(&public_token)?;
    let (service, keys) = guard::update("connect_plaid_bank", None, |c, ctx| {
        bos_core::plaid::begin_connect(c, ctx)
    })?;
    let got = plaid_sync::exchange(service, &keys, &public_token).await?;
    let out = guard::update("connect_plaid_bank", None, |c, ctx| {
        bos_core::plaid::save_item(
            c,
            ctx,
            service,
            &got.item_id,
            &got.access_token,
            &institution,
            &got.accounts,
        )
    });
    mailer::kick();
    out.map(Into::into)
}

/// Removes a Plaid bank and its feeds; lines already in the inbox stay. Plaid is
/// told first, and the bank is removed here either way: the owner's email says
/// when Plaid couldn't be told (owner and admins).
#[ic_cdk::update]
async fn remove_plaid_bank(item_id: String) -> ApiResult<()> {
    let (service, token) = guard::update("remove_plaid_bank", None, |c, ctx| {
        bos_core::plaid::token_for_removal(c, ctx, &item_id)
    })?;
    let told = plaid_sync::tell_removed(&service, &token).await;
    let out = guard::update("remove_plaid_bank", None, |c, ctx| {
        bos_core::plaid::remove_item(c, ctx, &item_id, told)
    });
    mailer::kick();
    out
}

/// Links a SimpleFIN or Plaid account to a bank account; its last 30 days are
/// read soon.
#[ic_cdk::update]
fn link_bank_feed(req: LinkBankFeed) -> ApiResult<()> {
    let account = req.account()?;
    let provider = req.provider()?;
    let out = guard::update("link_bank_feed", None, |c, ctx| {
        bos_core::feeds::link(
            c,
            ctx,
            account,
            provider,
            &req.provider_account_id,
            &req.provider_name,
        )
    });
    bank_sync::kick();
    out
}

/// Stops a bank account's feed; lines already in the inbox stay.
#[ic_cdk::update]
fn unlink_bank_feed(bank_account_id: u64) -> ApiResult<()> {
    let account = id(bank_account_id)?;
    guard::update("unlink_bank_feed", None, |c, ctx| {
        bos_core::feeds::unlink(c, ctx, account)
    })
}

/// Bank inbox lines of a company, newest first.
#[ic_cdk::query]
fn list_bank_lines(legal_entity_id: u64, filter: BankLineFilter) -> ApiResult<Vec<BankLineView>> {
    let entity = id(legal_entity_id)?;
    let f = filter.to_core()?;
    guard::query("list_bank_lines", |c, ctx| {
        Ok(bos_core::bank::list_lines(c, ctx, entity, &f)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Point-of-sale connections the caller may see, and how the Square read is going.
#[ic_cdk::query]
fn list_pos_connections() -> ApiResult<PosConnectionsView> {
    guard::query("list_pos_connections", |c, ctx| {
        let connections: Vec<PosConnectionView> = bos_core::sales::list_connections(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect();
        let feed = if connections.is_empty() {
            None
        } else {
            bos_core::sync::status(c, ctx.now_ns, bos_core::sales::SQUARE_FEED)?
        };
        Ok(PosConnectionsView {
            connections,
            square_last_read_ns: feed.as_ref().and_then(|f| f.last_run_ns),
            square_error: feed.and_then(|f| f.last_error),
        })
    })
}

/// Picks a location's point of sale. Admins and the owner.
#[ic_cdk::update]
fn save_pos_connection(req: SavePosConnection) -> ApiResult<()> {
    let input = req.to_core()?;
    let out = guard::update("save_pos_connection", None, |c, ctx| {
        bos_core::sales::save_connection(c, ctx, &input)
    });
    if out.is_ok() {
        pos_sync::kick();
    }
    out
}

/// Stops reading a location's point of sale; stored sales stay.
#[ic_cdk::update]
fn remove_pos_connection(unit_id: u64) -> ApiResult<()> {
    let unit = id(unit_id)?;
    guard::update("remove_pos_connection", None, |c, ctx| {
        bos_core::sales::remove_connection(c, ctx, unit)
    })
}

/// The Square locations the connected token sees, for the connection picker.
#[ic_cdk::update]
async fn list_square_locations() -> ApiResult<Vec<SquareLocationView>> {
    let token = guard::update("list_square_locations", None, |c, ctx| {
        bos_core::sales::require_connect_anywhere(c, ctx)?;
        bos_core::sales::square_token(c, ctx.now_ns)
    })?;
    let Some((token, sandbox)) = token else {
        return Err(ApiError::Invalid(
            "connect Square in Integrations first".into(),
        ));
    };
    let found = pos_sync::locations(&token, sandbox)
        .await
        .map_err(ApiError::Invalid)?;
    Ok(found
        .into_iter()
        .map(|l| SquareLocationView {
            id: l.id,
            name: l.name,
        })
        .collect())
}

/// Menu items seen on the point of sale, untagged first.
#[ic_cdk::query]
fn list_pos_items() -> ApiResult<Vec<PosItemView>> {
    guard::query("list_pos_items", |c, ctx| {
        Ok(bos_core::sales::list_items(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Tags a menu item with a business line; its sales carry it from now on.
#[ic_cdk::update]
fn set_pos_item_line(item_key: String, business_line_id: Option<u64>) -> ApiResult<()> {
    let line = business_line_id.map(id).transpose()?;
    guard::update("set_pos_item_line", None, |c, ctx| {
        bos_core::sales::set_item_line(c, ctx, &item_key, line)
    })
}

/// Sales for a day (YYYY-MM-DD) at every location the caller may read, or one.
#[ic_cdk::query]
fn list_sales_days(day: String, unit_id: Option<u64>) -> ApiResult<Vec<SalesDayView>> {
    let unit = unit_id.map(id).transpose()?;
    guard::query("list_sales_days", |c, ctx| {
        Ok(bos_core::sales::day_summaries(c, ctx, &day, unit)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sales from `from` to `to` (both included, at most 92 days) at every location
/// the caller may read, or one: each place's days added up (decision 0072).
#[ic_cdk::query]
fn list_sales_range(
    from: String,
    to: String,
    unit_id: Option<u64>,
) -> ApiResult<Vec<SalesDayView>> {
    let unit = unit_id.map(id).transpose()?;
    guard::query("list_sales_range", |c, ctx| {
        Ok(bos_core::sales::range_summaries(c, ctx, &from, &to, unit)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Customers the caller may see, most recent visit first: first name, last
/// initial and visits.
#[ic_cdk::query]
fn list_customers(filter: CustomerFilter) -> ApiResult<Vec<CustomerSummaryView>> {
    let f = filter.to_core()?;
    guard::query("list_customers", |c, ctx| {
        Ok(bos_core::customers::list(c, ctx, &f)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One customer as staff see it, with their visits.
#[ic_cdk::query]
fn get_customer(customer_id: u64) -> ApiResult<CustomerView> {
    let cid = id(customer_id)?;
    guard::query("get_customer", |c, ctx| {
        let (s, v) = bos_core::customers::get(c, ctx, cid)?;
        Ok(CustomerView {
            summary: s.into(),
            visits: v.into_iter().map(Into::into).collect(),
        })
    })
}

/// Opens a customer's contact details. An update so the view is logged.
#[ic_cdk::update]
fn open_customer_contact(customer_id: u64) -> ApiResult<CustomerContactView> {
    let cid = id(customer_id)?;
    guard::update("open_customer_contact", None, |c, ctx| {
        bos_core::customers::contact(c, ctx, cid).map(Into::into)
    })
}

/// Finds customers by phone or email. An update so the search is logged.
#[ic_cdk::update]
fn find_customers_by_contact(text: String) -> ApiResult<Vec<CustomerSummaryView>> {
    guard::update("find_customers_by_contact", None, |c, ctx| {
        Ok(bos_core::customers::find_by_contact(c, ctx, &text)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds or changes a customer by hand. Managers and the owner.
#[ic_cdk::update]
async fn save_customer(req: SaveCustomer) -> ApiResult<u64> {
    let input = req.to_core()?;
    let has_key = db::with_conn(|c| bos_core::customers::index_key(c))
        .map_err(ApiError::from)?
        .is_some();
    if !has_key {
        let key = random_code("save_customer").await?;
        db::with_conn(|c| bos_core::customers::set_index_key(c, &key)).map_err(ApiError::from)?;
    }
    guard::update("save_customer", None, |c, ctx| {
        bos_core::customers::save(c, ctx, &input).map(|i| i as u64)
    })
}

/// Everything kept about a customer, for a request to see their data.
#[ic_cdk::update]
fn export_customer(customer_id: u64) -> ApiResult<CustomerExport> {
    let cid = id(customer_id)?;
    guard::update("export_customer", None, |c, ctx| {
        bos_core::customers::export(c, ctx, cid).map(Into::into)
    })
}

/// Loyalty measures (repeat rate, visits, average sale, lifetime value, new
/// versus returning) and at-risk customers for the organization, a company or a
/// place, as of the timer's daily figures. Managers and the owner.
#[ic_cdk::query]
fn customer_loyalty(scope: ReportScopeKey) -> ApiResult<LoyaltyView> {
    let scope = scope.to_core()?;
    guard::query("customer_loyalty", |c, ctx| {
        bos_core::loyalty::measures(c, ctx, scope).map(Into::into)
    })
}

/// Every at-risk customer with contact details, for a manager to call.
/// Audited.
#[ic_cdk::update]
fn export_at_risk_customers(scope: ReportScopeKey) -> ApiResult<Vec<AtRiskContactView>> {
    let scope = scope.to_core()?;
    guard::update("export_at_risk_customers", None, |c, ctx| {
        Ok(bos_core::loyalty::export_at_risk(c, ctx, scope)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A customer's consent history, newest first (#186). Managers and the owner.
#[ic_cdk::query]
fn customer_consent_history(customer_id: u64) -> ApiResult<Vec<ConsentEventView>> {
    let cid = id(customer_id)?;
    guard::query("customer_consent_history", |c, ctx| {
        Ok(bos_core::customers::consent_history(c, ctx, cid)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Gives or withdraws one consent on the customer's card; logged with its date
/// and who recorded it (#186). Managers and the owner.
#[ic_cdk::update]
fn set_customer_consent(req: SetConsentRequest) -> ApiResult<()> {
    let cid = id(req.customer_id)?;
    guard::update("set_customer_consent", None, |c, ctx| {
        bos_core::customers::set_consent(c, ctx, cid, req.kind.into(), req.given)
    })
}

/// The pay schedule and approved pay periods (#259). The owner and HR managers.
#[ic_cdk::query]
fn payroll_overview(company_id: u64) -> ApiResult<PayrollOverviewView> {
    let cid = id(company_id)?;
    guard::query("payroll_overview", |c, ctx| {
        Ok(bos_core::payroll::overview(c, ctx, cid)?.into())
    })
}

/// One pay period: approved hours, overtime and tips per person and place,
/// carried-forward changes and what still waits (#259). The owner and HR managers.
#[ic_cdk::query]
fn payroll_dashboard(company_id: u64, start: String) -> ApiResult<PayrollDashboardView> {
    let cid = id(company_id)?;
    guard::query("payroll_dashboard", |c, ctx| {
        Ok(bos_core::payroll::dashboard(c, ctx, cid, &start)?.into())
    })
}

/// Sets how often a company pays (#259). The owner.
#[ic_cdk::update]
fn set_pay_schedule(req: SetPayScheduleRequest) -> ApiResult<()> {
    let cid = id(req.company_id)?;
    guard::update("set_pay_schedule", Some(cid), |c, ctx| {
        bos_core::payroll::set_schedule(c, ctx, cid, &req.schedule.into())
    })
}

/// Approves a finished pay period and keeps what it pays (#259). The owner.
#[ic_cdk::update]
fn approve_pay_period(req: ApprovePayPeriodRequest) -> ApiResult<u64> {
    let cid = id(req.company_id)?;
    let leave_out = req
        .leave_out
        .iter()
        .map(|p| id(*p))
        .collect::<Result<Vec<_>, _>>()?;
    let out = guard::update("approve_pay_period", Some(cid), |c, ctx| {
        bos_core::payroll::approve(c, ctx, cid, &req.start, &leave_out)
    })?;
    Ok(out as u64)
}

/// People paid in an approved period, with their payroll provider employee IDs
/// (#260). The owner and HR managers.
#[ic_cdk::query]
fn payroll_export_people(
    company_id: u64,
    start: String,
) -> ApiResult<Vec<PayrollExportPersonView>> {
    let cid = id(company_id)?;
    guard::query("payroll_export_people", |c, ctx| {
        Ok(bos_core::payroll::export_people(c, ctx, cid, &start)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sets or clears a person's employee ID at the payroll provider (#260). HR
/// managers and the owner.
#[ic_cdk::update]
fn set_payroll_provider_id(req: SetPayrollProviderIdRequest) -> ApiResult<()> {
    let cid = id(req.company_id)?;
    let pid = id(req.person_id)?;
    guard::update("set_payroll_provider_id", Some(cid), |c, ctx| {
        bos_core::payroll::set_provider_id(c, ctx, cid, pid, req.provider_id.as_deref())
    })
}

/// Pay changes and sealed pay for the people in a period (#276, #277): the
/// owner and HR. Ciphertext only, opened in the browser; an update so each
/// view is recorded.
#[ic_cdk::update]
fn payroll_pay_details(company_id: u64, start: String) -> ApiResult<PayDetailsView> {
    let cid = id(company_id)?;
    let out = guard::update("payroll_pay_details", Some(cid), |c, ctx| {
        bos_core::payroll::pay_details(c, ctx, cid, &start)
    })?;
    Ok(out.into())
}

/// How everyone at a company is paid (#278): deposit, cash or split, with any
/// change still waiting. The owner and HR.
#[ic_cdk::query]
fn pay_methods(company_id: u64) -> ApiResult<Vec<PersonPayMethodView>> {
    let cid = id(company_id)?;
    guard::query("pay_methods", |c, ctx| {
        Ok(bos_core::pay_method::list(c, ctx, cid)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Changes how a person is paid (#278); it applies after 24 hours and the
/// person is told. The owner or HR. Returns when it applies.
#[ic_cdk::update]
fn set_pay_method(req: SetPayMethodRequest) -> ApiResult<u64> {
    let cid = id(req.company_id)?;
    let pid = id(req.person_id)?;
    let cash =
        i64::try_from(req.cash_cents).map_err(|_| ApiError::Invalid("too much cash".into()))?;
    guard::update("set_pay_method", Some(cid), |c, ctx| {
        bos_core::pay_method::set(c, ctx, cid, pid, req.method.into(), cash)
    })
}

/// Cancels a pay method change that is still waiting (#278).
#[ic_cdk::update]
fn cancel_pay_method(company_id: u64, person_id: u64) -> ApiResult<()> {
    let cid = id(company_id)?;
    let pid = id(person_id)?;
    guard::update("cancel_pay_method", Some(cid), |c, ctx| {
        bos_core::pay_method::cancel(c, ctx, cid, pid)
    })
}

/// The caller's cash pay receipts (#278).
#[ic_cdk::query]
fn my_cash_receipts() -> ApiResult<Vec<CashReceiptView>> {
    guard::query("my_cash_receipts", |c, ctx| {
        Ok(bos_core::pay_method::my_receipts(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A period's cash pay receipts (#278). The owner and HR.
#[ic_cdk::query]
fn cash_receipts(company_id: u64, start: String) -> ApiResult<Vec<CashReceiptView>> {
    let cid = id(company_id)?;
    guard::query("cash_receipts", |c, ctx| {
        Ok(bos_core::pay_method::period_receipts(c, ctx, cid, &start)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// The person signs that they received their cash pay (#278).
#[ic_cdk::update]
fn sign_cash_receipt(receipt_id: u64) -> ApiResult<()> {
    let rid = id(receipt_id)?;
    guard::update("sign_cash_receipt", None, |c, ctx| {
        bos_core::pay_method::sign(c, ctx, rid)
    })
}

/// The owner records a paper signature for a cash receipt (#278).
#[ic_cdk::update]
fn sign_cash_receipt_on_paper(receipt_id: u64) -> ApiResult<()> {
    let rid = id(receipt_id)?;
    guard::update("sign_cash_receipt_on_paper", None, |c, ctx| {
        bos_core::pay_method::sign_on_paper(c, ctx, rid)
    })
}

/// Adds paid time off to an open pay period (#275). The owner or HR.
#[ic_cdk::update]
fn add_time_off(req: AddTimeOffRequest) -> ApiResult<u64> {
    let cid = id(req.company_id)?;
    let pid = id(req.person_id)?;
    let out = guard::update("add_time_off", Some(cid), |c, ctx| {
        bos_core::payroll::add_time_off(
            c,
            ctx,
            cid,
            &req.start,
            pid,
            req.kind.into(),
            i64::from(req.minutes),
            &req.note,
        )
    })?;
    Ok(out as u64)
}

/// Removes time off from an open pay period (#275). The owner or HR.
#[ic_cdk::update]
fn remove_time_off(company_id: u64, time_off_id: u64) -> ApiResult<()> {
    let cid = id(company_id)?;
    let tid = id(time_off_id)?;
    guard::update("remove_time_off", Some(cid), |c, ctx| {
        bos_core::payroll::remove_time_off(c, ctx, cid, tid)
    })
}

/// The approved period as a CSV for the payroll provider, Gusto's layout or a
/// neutral one (#260). The owner; each download is audited.
#[ic_cdk::update]
fn export_pay_period(req: PayrollExportRequest) -> ApiResult<PayrollFileView> {
    let cid = id(req.company_id)?;
    let out = guard::update("export_pay_period", Some(cid), |c, ctx| {
        bos_core::payroll::export(c, ctx, cid, &req.start, req.layout.into())
    })?;
    Ok(out.into())
}

/// "I've submitted payroll": marks an approved period as sent (#260). The owner.
#[ic_cdk::update]
fn mark_pay_period_submitted(company_id: u64, start: String) -> ApiResult<()> {
    let cid = id(company_id)?;
    guard::update("mark_pay_period_submitted", Some(cid), |c, ctx| {
        bos_core::payroll::mark_submitted(c, ctx, cid, &start)
    })
}

/// Imports the provider's payroll register for an exported period as a draft,
/// checked against what was approved (#261). The owner.
#[ic_cdk::update]
fn import_payroll_register(req: ImportPayrollRegisterRequest) -> ApiResult<PayrollImportView> {
    let cid = id(req.company_id)?;
    let rows: Vec<bos_core::payroll_register::RegisterRow> =
        req.rows.into_iter().map(Into::into).collect();
    let out = guard::update("import_payroll_register", Some(cid), |c, ctx| {
        bos_core::payroll_register::import(
            c,
            ctx,
            cid,
            &req.start,
            &req.file_name,
            &req.file_sha256,
            &rows,
        )
    })?;
    Ok(out.into())
}

/// The period's latest register import, with the differences from the
/// approved period (#261). The owner and HR managers.
#[ic_cdk::query]
fn payroll_register_import(company_id: u64, start: String) -> ApiResult<Option<PayrollImportView>> {
    let cid = id(company_id)?;
    guard::query("payroll_register_import", |c, ctx| {
        Ok(bos_core::payroll_register::latest(c, ctx, cid, &start)?.map(Into::into))
    })
}

/// Posts the imported register to the books; a posted one is reversed first
/// (#261). The owner. Returns the journal id.
#[ic_cdk::update]
fn post_payroll_register(req: PostPayrollRegisterRequest) -> ApiResult<u64> {
    let cid = id(req.company_id)?;
    let out = guard::update("post_payroll_register", Some(cid), |c, ctx| {
        bos_core::payroll_register::post(c, ctx, cid, &req.start, &req.pay_date)
    })?;
    Ok(out as u64)
}

/// The caller's own pay stubs, newest first (#262).
#[ic_cdk::query]
fn my_pay_stubs() -> ApiResult<Vec<PayStubView>> {
    guard::query("my_pay_stubs", |c, ctx| {
        Ok(bos_core::payroll_register::my_stubs(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A person's pay stubs at a company (#262). The owner and HR managers; an
/// update so each view of someone else's pay is recorded.
#[ic_cdk::update]
fn person_pay_stubs(company_id: u64, person_id: u64) -> ApiResult<Vec<PayStubView>> {
    let (cid, pid) = (id(company_id)?, id(person_id)?);
    guard::update("person_pay_stubs", Some(cid), |c, ctx| {
        Ok(bos_core::payroll_register::person_stubs(c, ctx, cid, pid)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Deletes a customer on request: name and contact wiped, visits kept.
#[ic_cdk::update]
fn erase_customer(customer_id: u64) -> ApiResult<()> {
    let cid = id(customer_id)?;
    guard::update("erase_customer", None, |c, ctx| {
        bos_core::customers::erase(c, ctx, cid)
    })
}

/// Imports point-of-sale file lines for a place without Square. The same lines
/// twice add nothing. Lines that name a customer link the sale to a customer
/// record as a visit (#675). Location managers and accountants.
#[ic_cdk::update]
async fn import_pos_file(unit_id: u64, rows: Vec<PosFileRow>) -> ApiResult<PosFileResult> {
    let unit = id(unit_id)?;
    let rows: Vec<bos_core::sales::FileRow> = rows.iter().map(Into::into).collect();
    // Customer matching needs its key; the first file with customers makes it.
    if rows.iter().any(|r| r.customer.is_some())
        && db::with_conn(|c| bos_core::customers::index_key(c))
            .map_err(ApiError::from)?
            .is_none()
    {
        let key = random_code("import_pos_file").await?;
        db::with_conn(|c| bos_core::customers::set_index_key(c, &key)).map_err(ApiError::from)?;
    }
    guard::update("import_pos_file", None, |c, ctx| {
        bos_core::sales::import_file_rows(c, ctx, unit, &rows).map(|r| PosFileResult {
            sales_new: r.sales_new,
            sales_seen: r.sales_seen,
            customers_matched: r.customers_matched,
            customers_added: r.customers_added,
        })
    })
}

/// The saved column mapping for a place's point-of-sale files (JSON).
#[ic_cdk::query]
fn pos_file_mapping(unit_id: u64) -> ApiResult<Option<String>> {
    let unit = id(unit_id)?;
    guard::query("pos_file_mapping", |c, ctx| {
        bos_core::sales::file_mapping(c, ctx, unit)
    })
}

/// Saves the column mapping for a place's point-of-sale files.
#[ic_cdk::update]
fn save_pos_file_mapping(unit_id: u64, mapping: String) -> ApiResult<()> {
    let unit = id(unit_id)?;
    guard::update("save_pos_file_mapping", None, |c, ctx| {
        bos_core::sales::save_file_mapping(c, ctx, unit, &mapping)
    })
}

// ---- cash drawers (#92) ----

/// Cash drawers at a location, or at every location the caller may see.
#[ic_cdk::query]
fn list_cash_drawers(unit_id: Option<u64>) -> ApiResult<Vec<CashDrawerView>> {
    let unit = unit_id.map(id).transpose()?;
    guard::query("list_cash_drawers", |c, ctx| {
        Ok(bos_core::cash::drawers(c, ctx, unit)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a location's drawer, or changes its name and float.
#[ic_cdk::update]
fn save_cash_drawer(input: CashDrawerInput) -> ApiResult<u64> {
    let d = input.to_core()?;
    guard::update("save_cash_drawer", Some(d.unit_id), |c, ctx| {
        bos_core::cash::save_drawer(c, ctx, &d).map(|i| i as u64)
    })
}

/// A drawer's business day (today at the location when no day is given).
#[ic_cdk::query]
fn cash_drawer_day(drawer_id: u64, day: Option<String>) -> ApiResult<CashDayView> {
    let drawer = id(drawer_id)?;
    guard::query("cash_drawer_day", |c, ctx| {
        bos_core::cash::day(c, ctx, drawer, day.as_deref()).map(Into::into)
    })
}

/// Takes cash out of today's drawer for an expense, with a receipt photo.
#[ic_cdk::update]
fn add_cash_paid_out(input: CashPaidOutInput, request_key: Option<String>) -> ApiResult<u64> {
    let request = candid::encode_one(&input).map_err(|_| ApiError::Internal)?;
    let p = input.to_core()?;
    let key = request_key.as_deref();
    guard::update_once("add_cash_paid_out", None, key, &request, |c, ctx| {
        bos_core::cash::add_paid_out(c, ctx, &p).map(|i| i as u64)
    })
}

/// Closes a drawer's day with the blind count; returns what was expected.
#[ic_cdk::update]
fn close_cash_drawer(
    drawer_id: u64,
    day: String,
    counted_cents: i64,
    note: String,
) -> ApiResult<CashCloseView> {
    let drawer = id(drawer_id)?;
    guard::update("close_cash_drawer", None, |c, ctx| {
        bos_core::cash::close(c, ctx, drawer, &day, counted_cents, &note).map(Into::into)
    })
}

/// Closes more than $10 off that wait for the caller's review.
#[ic_cdk::query]
fn cash_closes_to_review() -> ApiResult<Vec<CashCloseView>> {
    guard::query("cash_closes_to_review", |c, ctx| {
        Ok(bos_core::cash::to_review(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Accepts a close more than $10 off and posts it to cash over and short.
#[ic_cdk::update]
fn review_cash_close(close_id: u64, note: String) -> ApiResult<CashCloseView> {
    let close = id(close_id)?;
    guard::update("review_cash_close", None, |c, ctx| {
        bos_core::cash::review(c, ctx, close, &note).map(Into::into)
    })
}

/// Reopens a close so the day can be counted again.
#[ic_cdk::update]
fn reopen_cash_close(close_id: u64) -> ApiResult<()> {
    let close = id(close_id)?;
    guard::update("reopen_cash_close", None, |c, ctx| {
        bos_core::cash::reopen(c, ctx, close)
    })
}

// ---- petty cash (#145) ----

/// Petty cash funds at a location, or every one the caller may see.
#[ic_cdk::query]
fn list_petty_cash(unit_id: Option<u64>) -> ApiResult<Vec<PettyCashFundView>> {
    let unit = unit_id.map(id).transpose()?;
    guard::query("list_petty_cash", |c, ctx| {
        Ok(bos_core::petty_cash::funds(c, ctx, unit)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sets up a location's petty cash fund (accountants and the owner).
#[ic_cdk::update]
fn open_petty_cash(unit_id: u64, name: String) -> ApiResult<u64> {
    let unit = id(unit_id)?;
    guard::update("open_petty_cash", Some(unit), |c, ctx| {
        bos_core::petty_cash::open_fund(c, ctx, unit, &name).map(|i| i as u64)
    })
}

/// A fund with its balance, latest entries and what the caller may do.
#[ic_cdk::query]
fn petty_cash_fund(fund_id: u64) -> ApiResult<PettyCashDetailView> {
    let fund = id(fund_id)?;
    guard::query("petty_cash_fund", |c, ctx| {
        bos_core::petty_cash::fund(c, ctx, fund).map(Into::into)
    })
}

/// Records a cash purchase with its receipt, within the caller's expense limit.
#[ic_cdk::update]
fn add_petty_cash_purchase(input: PettyCashPurchaseInput) -> ApiResult<u64> {
    let p = input.to_core()?;
    guard::update("add_petty_cash_purchase", None, |c, ctx| {
        bos_core::petty_cash::purchase(c, ctx, &p).map(|i| i as u64)
    })
}

/// Records cash taken from a bank account into the fund.
#[ic_cdk::update]
fn top_up_petty_cash(input: PettyCashTopUpInput) -> ApiResult<u64> {
    let t = input.to_core()?;
    guard::update("top_up_petty_cash", None, |c, ctx| {
        bos_core::petty_cash::top_up(c, ctx, &t).map(|i| i as u64)
    })
}

/// Records a count; a difference up to $10 posts to cash over and short, more
/// waits for someone else's review (#199).
#[ic_cdk::update]
fn count_petty_cash(fund_id: u64, counted_cents: i64) -> ApiResult<u64> {
    let fund = id(fund_id)?;
    guard::update("count_petty_cash", None, |c, ctx| {
        bos_core::petty_cash::count(c, ctx, fund, counted_cents).map(|i| i as u64)
    })
}

/// Accepts a petty cash count that was more than $10 off (`cash.review`, never
/// one's own count): the difference posts to cash over and short (#199).
#[ic_cdk::update]
fn review_petty_cash_count(entry_id: u64) -> ApiResult<()> {
    let entry = id(entry_id)?;
    guard::update("review_petty_cash_count", None, |c, ctx| {
        bos_core::petty_cash::review_count(c, ctx, entry)
    })
}

/// Ask Business OS: answers a question in plain English with the caller's own
/// access, with "Open this" links. Personal details are replaced before the
/// question leaves Business OS and put back in the browser. Audited (no words).
#[ic_cdk::update]
async fn ask(req: AskRequest) -> ApiResult<AskReply> {
    let mut question = assistant_api::check_question(&req.question)?;
    if let Some(f) = req.follow_up {
        question = assistant_api::with_follow_up(&question, f)?;
    }
    if let Some(screen) = req.screen {
        question = bos_core::assistant::with_screen(&question, &screen).map_err(ApiError::from)?;
    }
    let begin = guard::update("ask", None, bos_core::assistant::begin)?;
    assistant_api::answer(question, begin).await
}

/// The tools Ask has run so far for the caller's own question in progress
/// (#672), shown while they wait. Empty when nothing is being answered.
#[ic_cdk::query]
fn ask_steps() -> ApiResult<Vec<assistant_api::AskStep>> {
    guard::query("ask_steps", |_, ctx| {
        Ok(assistant_api::steps_of(&ctx.actor))
    })
}

/// Counts a thumbs up or down on one of the caller's answers today (#672;
/// decision 0090: counts only, no words, at most one per question asked).
#[ic_cdk::update]
fn rate_ask_answer(up: bool) -> ApiResult<()> {
    guard::update("rate_ask_answer", None, |c, ctx| {
        bos_core::assistant::rate_answer(c, ctx, up)
    })
}

/// Reads a receipt photo or PDF (at most 1 MB) into the fields of an expense
/// claim at `location_id` (#106). Nothing is saved: the form shows the fields and
/// the person saves the claim. Counts as one Ask question; audited as a draft.
#[ic_cdk::update]
async fn draft_claim_from_receipt(req: ReceiptRequest) -> ApiResult<ReceiptDraft> {
    assistant_api::check_receipt(&req)?;
    let location = api::id(req.location_id)?;
    let (begin, categories) = guard::update("draft_claim_from_receipt", None, |c, ctx| {
        let categories = bos_core::claims::categories(c, ctx, location)?;
        let begin = bos_core::assistant::begin(c, ctx)?;
        if matches!(begin, bos_core::assistant::Begin::Ready { .. }) {
            bos_core::assistant::record_receipt_draft(c, ctx, location)?;
        }
        Ok((begin, categories))
    })?;
    assistant_api::read_receipt(req, begin, categories).await
}

/// The signed-off month whose review is still to be written, among the
/// caller's companies (#392); none when nothing waits.
#[ic_cdk::query]
fn month_review_to_write() -> ApiResult<Option<u64>> {
    guard::query("month_review_to_write", |c, ctx| {
        Ok(bos_core::month_review::next_to_write(c, ctx)?.map(|v| v as u64))
    })
}

/// Writes the Month in review for a signed-off version, once, within the
/// owner's Ask limits. A note instead when Ask can't go ahead.
#[ic_cdk::update]
async fn write_month_review(version_id: u64) -> ApiResult<assistant_api::MonthReviewOutcome> {
    let version = id(version_id)?;
    let start = guard::update("write_month_review", None, |c, ctx| {
        bos_core::month_review::start(c, ctx, version)
    })?;
    assistant_api::write_month_review(version, start).await
}

/// The newest Month in review of each company whose books the caller reads.
#[ic_cdk::query]
fn month_reviews() -> ApiResult<Vec<assistant_api::MonthReviewView>> {
    guard::query("month_reviews", |c, ctx| {
        Ok(bos_core::month_review::latest(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A Month in review as a one-page PDF. Audited.
#[ic_cdk::update]
fn month_review_pdf(review_id: u64) -> ApiResult<Vec<u8>> {
    let review = id(review_id)?;
    guard::update("month_review_pdf", None, |c, ctx| {
        bos_core::month_review::pdf(c, ctx, review)
    })
}

/// Ask's settings and this month's use, for Admin. Owner and admins.
#[ic_cdk::query]
fn assistant_overview() -> ApiResult<AssistantOverview> {
    guard::query("assistant_overview", |c, ctx| {
        bos_core::assistant::overview(c, ctx).map(Into::into)
    })
}

/// Changes Ask's settings. Owner and admins; only owners change the monthly
/// spend limit or the model. Audited.
#[ic_cdk::update]
fn set_assistant_settings(settings: AssistantSettings) -> ApiResult<()> {
    guard::update("set_assistant_settings", None, |c, ctx| {
        bos_core::assistant::set_settings(c, ctx, &settings.to_core())
    })
}

// ------------------------------------------------- outside assistants (#522)

/// A tool call forwarded by this install's `assistant` gateway canister for
/// the person who called it (decision 0085). Only the gateway may call this;
/// the tool runs with that person's access. Audited.
#[ic_cdk::update]
fn gateway_call(call: assistant_api::GatewayCall) -> ApiResult<assistant_api::GatewayReply> {
    guard::gateway("gateway_call", call.person, |c, ctx| {
        bos_core::outside_assistant::call(c, ctx, call.version, &call.tool, &call.input)
            .map(Into::into)
    })
}

/// The guide the gateway's `get_api_doc` shows assistants, built from Ask's
/// tool definitions. Holds no data.
#[ic_cdk::query]
fn gateway_doc() -> String {
    guard::public("gateway_doc", bos_core::outside_assistant::api_doc)
}

/// Whether outside assistants are on, and whether the caller may change it.
#[ic_cdk::query]
fn outside_assistant() -> ApiResult<assistant_api::OutsideAssistantStatus> {
    guard::query("outside_assistant", |c, ctx| {
        let s = bos_core::outside_assistant::status(c, ctx)?;
        Ok(assistant_api::OutsideAssistantStatus {
            enabled: s.enabled,
            can_change: s.can_change,
            gateway: guard::assistant_gateway().and_then(|t| Principal::from_text(t).ok()),
        })
    })
}

/// Turns outside assistants on or off. Owner only; audited.
#[ic_cdk::update]
fn set_outside_assistant(enabled: bool) -> ApiResult<()> {
    guard::update("set_outside_assistant", None, |c, ctx| {
        bos_core::outside_assistant::set_enabled(c, ctx, enabled)
    })
}

// ---------------------------------------------------------------- hiring (#77)

/// Opens a hire request at a location (managers) or company (HR). The pay is
/// compared with the job title's range and not stored.
#[ic_cdk::update]
fn request_hire(req: hiring_api::HireRequestInput) -> ApiResult<u64> {
    let input = req.to_core()?;
    let id = guard::update("request_hire", None, |c, ctx| {
        bos_core::hiring::request_hire(c, ctx, &input)
    })?;
    Ok(id as u64)
}

/// A company's hire requests the caller can see, newest first.
#[ic_cdk::query]
fn hire_requests(company_id: u64) -> ApiResult<Vec<hiring_api::HireRequestView>> {
    let company = id(company_id)?;
    guard::query("hire_requests", |c, ctx| {
        Ok(bos_core::hiring::list(c, ctx, company)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Approves a hire: HR within the title's pay range, the owner otherwise. Adds
/// the person, issues the invite (access from the start date) and the
/// onboarding checklist. The code and link are shown this once.
#[ic_cdk::update]
async fn approve_hire(hire_id: u64, app_origin: String) -> ApiResult<hiring_api::HireApproved> {
    let hire = id(hire_id)?;
    let random = random_code("approve_hire").await?;
    let out = guard::update("approve_hire", None, |c, ctx| {
        bos_core::hiring::approve(c, ctx, hire, &app_origin, random)
    })?;
    mailer::kick();
    Ok(out.into())
}

/// Turns a hire request down, with a note for the requester.
#[ic_cdk::update]
fn reject_hire(hire_id: u64, note: String) -> ApiResult<()> {
    let hire = id(hire_id)?;
    guard::update("reject_hire", None, |c, ctx| {
        bos_core::hiring::reject(c, ctx, hire, &note)
    })
}

/// Moves an approved hire's start date before it arrives; access moves with it.
#[ic_cdk::update]
fn move_hire_start(hire_id: u64, start_date: String) -> ApiResult<u64> {
    let hire = id(hire_id)?;
    guard::update("move_hire_start", None, |c, ctx| {
        bos_core::hiring::move_start(c, ctx, hire, &start_date)
    })
}

/// Records someone's last day: every grant ends at local midnight after it,
/// their jobs end and the offboarding checklist opens. Records stay.
#[ic_cdk::update]
fn record_last_day(req: hiring_api::LastDayRequest) -> ApiResult<u64> {
    let person = id(req.person_id)?;
    guard::update("record_last_day", None, |c, ctx| {
        bos_core::hiring::record_last_day_as(
            c,
            ctx,
            person,
            &req.last_day,
            &req.reason,
            req.leave_type.map(|t| t.key()),
        )
    })
}

/// What moving a person to another place would do (#524), without saving.
#[ic_cdk::query]
fn preview_move(req: moves_api::MoveRequest) -> ApiResult<moves_api::MovePlanView> {
    let core = req.to_core()?;
    guard::query("preview_move", |c, ctx| {
        Ok(bos_core::moves::preview(c, ctx, &core)?.into())
    })
}

/// Moves a person to another place from a first day: the old job ends the day
/// before, a linked job starts, and access moves at local midnight (#524,
/// decision 0072). HR at both places or the owner. Returns the move's id.
#[ic_cdk::update]
fn move_person(req: moves_api::MoveRequest) -> ApiResult<u64> {
    let core = req.to_core()?;
    guard::update("move_person", None, |c, ctx| {
        bos_core::moves::move_person(c, ctx, &core).map(|id| id as u64)
    })
}

/// Cancels a move before its first day: the old job and access come back.
#[ic_cdk::update]
fn cancel_move(move_id: u64) -> ApiResult<()> {
    let mv = id(move_id)?;
    guard::update("cancel_move", None, |c, ctx| {
        bos_core::moves::cancel(c, ctx, mv)
    })
}

/// A person's moves, newest first.
#[ic_cdk::query]
fn person_moves(person_id: u64) -> ApiResult<Vec<moves_api::MoveView>> {
    let person = id(person_id)?;
    guard::query("person_moves", |c, ctx| {
        Ok(bos_core::moves::list(c, ctx, person)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A person's onboarding and offboarding checklists and last day.
#[ic_cdk::query]
fn hr_checklists(person_id: u64) -> ApiResult<hiring_api::HrChecklists> {
    let person = id(person_id)?;
    guard::query("hr_checklists", |c, ctx| {
        Ok(bos_core::hiring::checklists(c, ctx, person)?.into())
    })
}

/// Everyone joining or leaving whom the caller may see, with every step and
/// who it waits on (#590, board 89): in progress, and finished in the last 30
/// days. A place narrows it to that place and its locations.
#[ic_cdk::query]
fn joining_leaving(place_id: Option<u64>) -> ApiResult<Vec<hiring_api::JoinLeaveView>> {
    let place = place_id.map(id).transpose()?;
    guard::query("joining_leaving", |c, ctx| {
        Ok(bos_core::joining::progress(c, ctx, place)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Ticks or unticks a checklist item: HR and managers any item at the person's
/// places; a new hire their own items, even before their start date.
#[ic_cdk::update]
fn set_hr_task(task_id: u64, done: bool) -> ApiResult<()> {
    let task = id(task_id)?;
    guard::update("set_hr_task", None, |c, ctx| {
        bos_core::hiring::set_task(c, ctx, task, done)
    })
}

/// The checklist template a job title gets (or the company's default), with
/// where it came from (#591).
#[ic_cdk::query]
fn hr_template(
    company_id: u64,
    job_title_id: Option<u64>,
    kind: hiring_api::ChecklistKind,
) -> ApiResult<hiring_api::HrTemplateView> {
    let company = id(company_id)?;
    let title = job_title_id.map(id).transpose()?;
    guard::query("hr_template", |c, ctx| {
        Ok(
            bos_core::hr_checklist::template(c, ctx, company, title, hiring_api::kind_in(kind))?
                .into(),
        )
    })
}

/// Saves a checklist template: owners, due dates and reviews per item. HR or
/// the owner. Empty items remove it. Items already made stay.
#[ic_cdk::update]
fn save_hr_template(req: hiring_api::HrTemplateInput) -> ApiResult<()> {
    let company = id(req.company_id)?;
    let title = req.job_title_id.map(id).transpose()?;
    let items: Vec<_> = req.items.iter().map(|i| i.to_core()).collect();
    guard::update("save_hr_template", None, |c, ctx| {
        bos_core::hr_checklist::save_template(
            c,
            ctx,
            company,
            title,
            hiring_api::kind_in(req.kind),
            &items,
        )
    })
}

/// Approves a ticked item waiting for review (it counts as done), or sends it
/// back. Not whoever ticked it.
#[ic_cdk::update]
fn review_hr_task(task_id: u64, approve: bool) -> ApiResult<()> {
    let task = id(task_id)?;
    guard::update("review_hr_task", None, |c, ctx| {
        bos_core::hr_checklist::review(c, ctx, task, approve)
    })
}

/// A company's license types and what requires them (#587, board 94).
#[ic_cdk::query]
fn license_types(company_id: u64) -> ApiResult<Vec<licenses_api::LicenseTypeView>> {
    let company = id(company_id)?;
    guard::query("license_types", |c, ctx| {
        bos_core::licenses::types(c, ctx, company).map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Adds or changes a license type and which titles or places require it: HR
/// or the owner.
#[ic_cdk::update]
fn save_license_type(input: licenses_api::LicenseTypeInput) -> ApiResult<u64> {
    let input = input.to_core()?;
    guard::update("save_license_type", None, |c, ctx| {
        bos_core::licenses::save_type(c, ctx, &input).map(|v| v as u64)
    })
}

/// Current licenses the caller may read, soonest expiry first, and who lacks
/// a required one. `place_id` narrows to a place.
#[ic_cdk::query]
fn licenses(place_id: Option<u64>) -> ApiResult<licenses_api::LicensesView> {
    let place = place_id.map(id).transpose()?;
    guard::query("licenses", |c, ctx| {
        bos_core::licenses::list(c, ctx, place).map(Into::into)
    })
}

/// Adds a license: HR or the owner for anyone (checked at once), or a person
/// for themselves (counts once HR checks it). Keeps the number's last 4 only.
#[ic_cdk::update]
fn save_license(input: licenses_api::LicenseInput) -> ApiResult<u64> {
    let input = input.to_core()?;
    guard::update("save_license", None, |c, ctx| {
        bos_core::licenses::save(c, ctx, &input).map(|v| v as u64)
    })
}

/// Folds one license type into another (HR or the owner, #706): its licenses
/// and requirements move, and it is archived. Returns how many licenses moved.
#[ic_cdk::update]
fn merge_license_types(from_type_id: u64, into_type_id: u64) -> ApiResult<u32> {
    let from = id(from_type_id)?;
    let into = id(into_type_id)?;
    guard::update("merge_license_types", None, |c, ctx| {
        bos_core::licenses::merge_types(c, ctx, from, into)
    })
}

/// HR or the owner checked a license against the card.
#[ic_cdk::update]
fn check_license(license_id: u64) -> ApiResult<()> {
    let license = id(license_id)?;
    guard::update("check_license", None, |c, ctx| {
        bos_core::licenses::check(c, ctx, license)
    })
}

/// The caller's own licenses.
#[ic_cdk::query]
fn my_licenses() -> ApiResult<Vec<licenses_api::LicenseView>> {
    guard::query("my_licenses", |c, ctx| {
        bos_core::licenses::mine(c, ctx).map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Inside or outside the job title's range for new pay (#589, board 96): the
/// band only, never the range.
#[ic_cdk::query]
fn job_change_band(
    job_id: u64,
    new_title_id: Option<u64>,
    new_pay_type: Option<PayTypeKey>,
    cents: u64,
) -> ApiResult<job_changes_api::ChangeBand> {
    let job = id(job_id)?;
    let title = new_title_id.map(id).transpose()?;
    let cents = i64::try_from(cents).map_err(|_| ApiError::Invalid("enter the pay".into()))?;
    let pay_type = new_pay_type.map(|p| match p {
        PayTypeKey::Hourly => bos_core::catalogs::PayType::Hourly,
        PayTypeKey::Salary => bos_core::catalogs::PayType::Salary,
    });
    guard::query("job_change_band", |c, ctx| {
        bos_core::job_changes::band(c, ctx, job, title, pay_type, cents).map(Into::into)
    })
}

/// Asks for a pay or job change with a date it takes effect. HR approves
/// inside the range, the owner outside it or back-dated.
#[ic_cdk::update]
fn request_job_change(input: job_changes_api::JobChangeInput) -> ApiResult<u64> {
    let input = input.to_core()?;
    guard::update("request_job_change", None, |c, ctx| {
        bos_core::job_changes::request(c, ctx, &input).map(|v| v as u64)
    })
}

/// Approves (with the person's record sealed with the new pay, for a pay
/// change) or sends back with a note.
#[ic_cdk::update]
fn decide_job_change(
    change_id: u64,
    approve: bool,
    note: String,
    sealed: Option<job_changes_api::ApplySealedInput>,
) -> ApiResult<()> {
    let change = id(change_id)?;
    let sealed = sealed.map(bos_core::job_changes::ApplySealed::from);
    guard::update("decide_job_change", None, |c, ctx| {
        bos_core::job_changes::decide(c, ctx, change, approve, &note, sealed.as_ref())
    })
}

/// Cancels a change that hasn't applied: whoever asked, or HR and the owner.
#[ic_cdk::update]
fn cancel_job_change(change_id: u64) -> ApiResult<()> {
    let change = id(change_id)?;
    guard::update("cancel_job_change", None, |c, ctx| {
        bos_core::job_changes::cancel(c, ctx, change)
    })
}

/// Changes waiting for approval or for their date that the caller may see.
#[ic_cdk::query]
fn waiting_job_changes() -> ApiResult<Vec<job_changes_api::JobChangeRequestView>> {
    guard::query("waiting_job_changes", |c, ctx| {
        bos_core::job_changes::waiting(c, ctx).map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// A person's changes, newest first.
#[ic_cdk::query]
fn person_job_changes(person_id: u64) -> ApiResult<Vec<job_changes_api::JobChangeRequestView>> {
    let person = id(person_id)?;
    guard::query("person_job_changes", |c, ctx| {
        bos_core::job_changes::of_person(c, ctx, person)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// A person's dated history: hire, moves, changes, reviews, last day.
#[ic_cdk::query]
fn person_history(person_id: u64) -> ApiResult<Vec<job_changes_api::HistoryEventView>> {
    let person = id(person_id)?;
    guard::query("person_history", |c, ctx| {
        bos_core::job_changes::history(c, ctx, person)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// A company's onboarding documents with their latest version and how many
/// signed (#588, board 95): HR or the owner.
#[ic_cdk::query]
fn hr_docs(company_id: u64) -> ApiResult<Vec<hr_docs_api::HrDocView>> {
    let company = id(company_id)?;
    guard::query("hr_docs", |c, ctx| {
        bos_core::hr_docs::docs(c, ctx, company).map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Adds or changes a document: name, kind, job titles, archived. HR or the
/// owner.
#[ic_cdk::update]
fn save_hr_doc(input: hr_docs_api::HrDocInput) -> ApiResult<u64> {
    let input = input.to_core()?;
    guard::update("save_hr_doc", None, |c, ctx| {
        bos_core::hr_docs::save_doc(c, ctx, &input).map(|v| v as u64)
    })
}

/// Publishes a new version of a document's text; everyone who signed an
/// older one gets a task to sign it. Returns the version's id.
#[ic_cdk::update]
fn publish_hr_doc(doc_id: u64, body: String) -> ApiResult<u64> {
    let doc = id(doc_id)?;
    guard::update("publish_hr_doc", None, |c, ctx| {
        bos_core::hr_docs::publish(c, ctx, doc, &body).map(|v| v as u64)
    })
}

/// A person's documents, signed or not. Managers see the state only.
#[ic_cdk::query]
fn person_hr_docs(person_id: u64) -> ApiResult<Vec<hr_docs_api::PersonHrDocView>> {
    let person = id(person_id)?;
    guard::query("person_hr_docs", |c, ctx| {
        bos_core::hr_docs::of_person(c, ctx, person)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// The caller's own documents with the text to read; a new hire calls it
/// before day one.
#[ic_cdk::query]
fn my_hr_docs() -> ApiResult<Vec<hr_docs_api::PersonHrDocView>> {
    guard::query("my_hr_docs", |c, ctx| {
        bos_core::hr_docs::mine(c, ctx).map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Signs a version of one of the caller's own documents with their typed
/// name. Returns the signature's id.
#[ic_cdk::update]
fn sign_hr_doc(version_id: u64, typed_name: String) -> ApiResult<u64> {
    let version = id(version_id)?;
    guard::update("sign_hr_doc", None, |c, ctx| {
        bos_core::hr_docs::sign(c, ctx, version, &typed_name).map(|v| v as u64)
    })
}

/// Adds a stored file as a person's upload (photo ID, work permit) for HR to
/// review: the person, or HR or the owner for them.
#[ic_cdk::update]
fn add_hr_doc_upload(doc_id: u64, person_id: u64, file_id: u64) -> ApiResult<u64> {
    let (doc, person, file) = (id(doc_id)?, id(person_id)?, id(file_id)?);
    guard::update("add_hr_doc_upload", None, |c, ctx| {
        bos_core::hr_docs::add_upload(c, ctx, doc, person, file).map(|v| v as u64)
    })
}

/// HR or the owner marks an upload reviewed; only then does it count.
#[ic_cdk::update]
fn review_hr_doc_upload(upload_id: u64) -> ApiResult<()> {
    let upload = id(upload_id)?;
    guard::update("review_hr_doc_upload", None, |c, ctx| {
        bos_core::hr_docs::review(c, ctx, upload)
    })
}

/// The signed copy as a PDF, checked against its SHA-256: the person, HR or
/// the owner. Audited.
#[ic_cdk::update]
fn signed_hr_doc_pdf(signature_id: u64) -> ApiResult<Vec<u8>> {
    let signature = id(signature_id)?;
    guard::update("signed_hr_doc_pdf", None, |c, ctx| {
        bos_core::hr_docs::signed_pdf(c, ctx, signature)
    })
}

/// A place's keys, cards and equipment and who holds each (#586, board 93);
/// places under it too. `archived` adds written-off items.
#[ic_cdk::query]
fn held_items(place_id: u64, archived: bool) -> ApiResult<Vec<holdings_api::HeldItemView>> {
    let place = id(place_id)?;
    guard::query("held_items", |c, ctx| {
        bos_core::holdings::at_place(c, ctx, place, archived)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Adds or changes an item at a place: its manager, HR or the owner.
#[ic_cdk::update]
fn save_held_item(input: holdings_api::HeldItemInput) -> ApiResult<u64> {
    let input = input.to_core()?;
    guard::update("save_held_item", None, |c, ctx| {
        bos_core::holdings::save_item(c, ctx, &input).map(|v| v as u64)
    })
}

/// Hands an item to someone working for the item's company.
#[ic_cdk::update]
fn give_held_item(item_id: u64, person_id: u64) -> ApiResult<u64> {
    let (item, person) = (id(item_id)?, id(person_id)?);
    guard::update("give_held_item", None, |c, ctx| {
        bos_core::holdings::give(c, ctx, item, person).map(|v| v as u64)
    })
}

/// Closes a holding: returned, not returned or written off, with a note for
/// the last two.
#[ic_cdk::update]
fn close_holding(
    holding_id: u64,
    outcome: holdings_api::HandBack,
    note: Option<String>,
) -> ApiResult<()> {
    let holding = id(holding_id)?;
    guard::update("close_holding", None, |c, ctx| {
        bos_core::holdings::close(c, ctx, holding, outcome.to_core(), note.as_deref())
    })
}

/// The person says they have the item.
#[ic_cdk::update]
fn confirm_holding(holding_id: u64) -> ApiResult<()> {
    let holding = id(holding_id)?;
    guard::update("confirm_holding", None, |c, ctx| {
        bos_core::holdings::confirm(c, ctx, holding)
    })
}

/// Everything a person holds or held.
#[ic_cdk::query]
fn person_holdings(person_id: u64) -> ApiResult<Vec<holdings_api::HoldingView>> {
    let person = id(person_id)?;
    guard::query("person_holdings", |c, ctx| {
        bos_core::holdings::of_person(c, ctx, person)
            .map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// The caller's own items (Me).
#[ic_cdk::query]
fn my_holdings() -> ApiResult<Vec<holdings_api::HoldingView>> {
    guard::query("my_holdings", |c, ctx| {
        bos_core::holdings::mine(c, ctx).map(|v| v.into_iter().map(Into::into).collect())
    })
}

/// Skips a checklist item that isn't needed for this person, with a reason.
#[ic_cdk::update]
fn skip_hr_task(task_id: u64, reason: String) -> ApiResult<()> {
    let task = id(task_id)?;
    guard::update("skip_hr_task", None, |c, ctx| {
        bos_core::hr_checklist::skip(c, ctx, task, &reason)
    })
}

/// Ends a leaver's access now instead of at midnight after their last day:
/// HR or the owner, with a reason. Grants the caller couldn't have given go to
/// the owner; returns how many.
#[ic_cdk::update]
fn end_access_now(person_id: u64, reason: String) -> ApiResult<u32> {
    let person = id(person_id)?;
    guard::update("end_access_now", None, |c, ctx| {
        bos_core::hr_checklist::end_access_now(c, ctx, person, &reason)
    })
}

/// A new hire's start, place and onboarding items; none for everyone else.
#[ic_cdk::query]
fn my_onboarding() -> ApiResult<Option<hiring_api::MyOnboardingView>> {
    guard::query("my_onboarding", |c, ctx| {
        Ok(bos_core::hiring::my_onboarding(c, ctx)?.map(Into::into))
    })
}

// ---- budgets by month (#311) ----

/// Every version of an office or location's budget for a fiscal year.
#[ic_cdk::query]
fn budget_versions(unit_id: u64, year: u32) -> ApiResult<BudgetVersionsView> {
    let unit = id(unit_id)?;
    guard::query("budget_versions", |c, ctx| {
        bos_core::budgets::versions(c, ctx, unit, year).map(Into::into)
    })
}

/// One version with its lines and last year's actuals.
#[ic_cdk::query]
fn budget(budget_id: u64) -> ApiResult<BudgetView> {
    let b = id(budget_id)?;
    guard::query("budget", |c, ctx| {
        bos_core::budgets::get(c, ctx, b).map(Into::into)
    })
}

/// Opens the draft for a unit and year (the next version, copied from the newest).
#[ic_cdk::update]
fn start_budget(unit_id: u64, year: u32) -> ApiResult<u64> {
    let unit = id(unit_id)?;
    guard::update("start_budget", Some(unit), |c, ctx| {
        bos_core::budgets::start(c, ctx, unit, year).map(|i| i as u64)
    })
}

/// Saves amounts in a draft; a zero clears the cell.
#[ic_cdk::update]
fn save_budget_lines(budget_id: u64, cells: Vec<BudgetCellInput>) -> ApiResult<()> {
    let b = id(budget_id)?;
    let cells = cells
        .into_iter()
        .map(|c| {
            Ok(bos_core::budgets::Cell {
                account_id: id(c.account_id)?,
                period: c.period,
                amount_cents: c.amount_cents,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    guard::update("save_budget_lines", None, |c, ctx| {
        bos_core::budgets::save(c, ctx, b, &cells)
    })
}

/// Fills a draft from last year's actuals, changed by a percentage.
#[ic_cdk::update]
fn fill_budget_from_last_year(budget_id: u64, percent: i32) -> ApiResult<()> {
    let b = id(budget_id)?;
    guard::update("fill_budget_from_last_year", None, |c, ctx| {
        bos_core::budgets::fill_from_last_year(c, ctx, b, percent)
    })
}

/// Sends a draft to the owner for approval.
#[ic_cdk::update]
fn submit_budget(budget_id: u64) -> ApiResult<()> {
    let b = id(budget_id)?;
    guard::update("submit_budget", None, |c, ctx| {
        bos_core::budgets::submit(c, ctx, b)
    })
}

/// Approves a waiting version, or sends it back with a note.
#[ic_cdk::update]
fn decide_budget(budget_id: u64, approve: bool, note: String) -> ApiResult<()> {
    let b = id(budget_id)?;
    guard::update("decide_budget", None, |c, ctx| {
        bos_core::budgets::decide(c, ctx, b, approve, &note)
    })
}

/// Budgets waiting for the caller's approval.
#[ic_cdk::query]
fn waiting_budgets() -> ApiResult<Vec<WaitingBudgetView>> {
    guard::query("waiting_budgets", |c, ctx| {
        Ok(bos_core::budgets::waiting(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// A company's budget: each office and location's approved version by month.
#[ic_cdk::query]
fn company_budget(company_id: u64, year: u32) -> ApiResult<Vec<BudgetUnitTotalsView>> {
    let co = id(company_id)?;
    guard::query("company_budget", |c, ctx| {
        Ok(bos_core::budgets::company(c, ctx, co, year)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Budget versus actual for a company or one of its places, for a range of months.
#[ic_cdk::query]
fn budget_vs_actual(
    company_id: u64,
    unit_id: Option<u64>,
    from_period: u32,
    to_period: u32,
) -> ApiResult<BudgetComparisonView> {
    let co = id(company_id)?;
    let unit = unit_id.map(id).transpose()?;
    guard::query("budget_vs_actual", |c, ctx| {
        bos_core::budget_actual::compare(c, ctx, co, unit, from_period, to_period).map(Into::into)
    })
}

/// The owner's thresholds for over-budget alerts and location health.
#[ic_cdk::update]
fn set_budget_alert_settings(settings: BudgetAlertSettings) -> ApiResult<()> {
    guard::update("set_budget_alert_settings", None, |c, ctx| {
        bos_core::budget_actual::set_settings(c, ctx, settings.into())
    })
}

/// The location manager's note on an over-budget month.
#[ic_cdk::update]
fn note_budget_overrun(unit_id: u64, account_id: u64, period: u32, note: String) -> ApiResult<()> {
    let unit = id(unit_id)?;
    let account = id(account_id)?;
    guard::update("note_budget_overrun", Some(unit), |c, ctx| {
        bos_core::budget_actual::add_note(c, ctx, unit, account, period, &note)
    })
}

/// The 13-week cash forecast for a company, or every company the caller sees.
#[ic_cdk::query]
fn cash_forecast(company_id: Option<u64>) -> ApiResult<CashForecastView> {
    let co = company_id.map(id).transpose()?;
    guard::query("cash_forecast", |c, ctx| {
        bos_core::cash_forecast::forecast(c, ctx, co).map(Into::into)
    })
}

// ---- what-if scenarios (#314) ----

/// Runs levers on the current pace for a company or the whole organization, without saving.
#[ic_cdk::query]
fn run_scenario(scope_id: u64, levers: Vec<LeverView>) -> ApiResult<ScenarioOutcomeView> {
    let scope = id(scope_id)?;
    let levers: Vec<bos_core::scenarios::Lever> = levers.into_iter().map(Into::into).collect();
    guard::query("run_scenario", |c, ctx| {
        bos_core::scenarios::run(c, ctx, scope, &levers).map(Into::into)
    })
}

/// Saved scenarios for a scope, each with its outcome, to compare.
#[ic_cdk::query]
fn scenarios(scope_id: u64) -> ApiResult<Vec<SavedScenarioView>> {
    let scope = id(scope_id)?;
    guard::query("scenarios", |c, ctx| {
        Ok(bos_core::scenarios::list(c, ctx, scope)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Saves a new scenario, or replaces one.
#[ic_cdk::update]
fn save_scenario(
    scenario_id: Option<u64>,
    scope_id: u64,
    name: String,
    levers: Vec<LeverView>,
) -> ApiResult<u64> {
    let scope = id(scope_id)?;
    let sid = scenario_id.map(id).transpose()?;
    let levers: Vec<bos_core::scenarios::Lever> = levers.into_iter().map(Into::into).collect();
    guard::update("save_scenario", Some(scope), |c, ctx| {
        bos_core::scenarios::save(c, ctx, sid, scope, &name, &levers).map(|i| i as u64)
    })
}

#[ic_cdk::update]
fn delete_scenario(scenario_id: u64) -> ApiResult<()> {
    let sid = id(scenario_id)?;
    guard::update("delete_scenario", None, |c, ctx| {
        bos_core::scenarios::delete(c, ctx, sid)
    })
}

/// Starts a draft budget for a place and year from a scenario.
#[ic_cdk::update]
fn budget_from_scenario(scenario_id: u64, unit_id: u64, year: u32) -> ApiResult<u64> {
    let sid = id(scenario_id)?;
    let unit = id(unit_id)?;
    guard::update("budget_from_scenario", Some(unit), |c, ctx| {
        bos_core::scenarios::to_budget(c, ctx, sid, unit, year).map(|i| i as u64)
    })
}

// ---- regions and districts (#315) ----

/// Regions and districts the caller can see, each with its locations.
#[ic_cdk::query]
fn groups() -> ApiResult<Vec<GroupView>> {
    guard::query("groups", |c, ctx| {
        Ok(bos_core::groups::list(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Adds a region (no parent) or a district under a region.
#[ic_cdk::update]
fn create_group(kind: NodeKindKey, name: String, parent_id: Option<u64>) -> ApiResult<u64> {
    let parent = parent_id.map(id).transpose()?;
    guard::update("create_group", None, |c, ctx| {
        bos_core::groups::create(c, ctx, kind.into(), &name, parent).map(|i| i as u64)
    })
}

/// Puts a location in a region or district, or takes it out (None).
#[ic_cdk::update]
fn set_group_member(unit_id: u64, group_id: Option<u64>) -> ApiResult<()> {
    let unit = id(unit_id)?;
    let group = group_id.map(id).transpose()?;
    guard::update("set_group_member", Some(unit), |c, ctx| {
        bos_core::groups::set_member(c, ctx, unit, group)
    })
}

/// Removes an empty region or district.
#[ic_cdk::update]
fn remove_group(group_id: u64) -> ApiResult<()> {
    let group = id(group_id)?;
    guard::update("remove_group", Some(group), |c, ctx| {
        bos_core::groups::remove(c, ctx, group)
    })
}

/// This month's figures for each location in a group, or every location the
/// caller reads (None), side by side.
#[ic_cdk::query]
fn compare_group(group_id: Option<u64>) -> ApiResult<ComparisonView> {
    let group = group_id.map(id).transpose()?;
    guard::query("compare_group", |c, ctx| {
        bos_core::groups::compare(c, ctx, group).map(Into::into)
    })
}

// ---- announcements staff confirm they read (#628) ----

/// Announcements the caller may manage, drafts first, with read counts.
#[ic_cdk::query]
fn announcements() -> ApiResult<Vec<AnnouncementView>> {
    guard::query("announcements", |c, ctx| {
        Ok(bos_core::announcements::list(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sent announcements showing today for the caller (Today's card).
#[ic_cdk::query]
fn my_announcements() -> ApiResult<Vec<MyAnnouncementView>> {
    guard::query("my_announcements", |c, ctx| {
        Ok(bos_core::announcements::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// How many people an audience reaches today.
#[ic_cdk::query]
fn announcement_reach(audience: AudienceView) -> ApiResult<u32> {
    let a = audience.into();
    guard::query("announcement_reach", |c, ctx| {
        bos_core::announcements::preview(c, ctx, &a)
    })
}

/// Saves a draft, or edits a sent one without notifying again.
#[ic_cdk::update]
fn save_announcement(draft: AnnouncementDraft) -> ApiResult<u64> {
    let d = draft.into();
    guard::update("save_announcement", None, |c, ctx| {
        bos_core::announcements::save(c, ctx, &d).map(|i| i as u64)
    })
}

/// Sends a draft to everyone it reaches. Returns how many.
#[ic_cdk::update]
fn send_announcement(announcement_id: u64) -> ApiResult<u32> {
    let aid = id(announcement_id)?;
    guard::update("send_announcement", None, |c, ctx| {
        bos_core::announcements::send(c, ctx, aid)
    })
}

/// Reminds everyone who hasn't read it, at most once a day.
#[ic_cdk::update]
fn remind_announcement(announcement_id: u64) -> ApiResult<u32> {
    let aid = id(announcement_id)?;
    guard::update("remind_announcement", None, |c, ctx| {
        bos_core::announcements::remind(c, ctx, aid)
    })
}

/// Deletes a draft.
#[ic_cdk::update]
fn delete_announcement(announcement_id: u64) -> ApiResult<()> {
    let aid = id(announcement_id)?;
    guard::update("delete_announcement", None, |c, ctx| {
        bos_core::announcements::delete_draft(c, ctx, aid)
    })
}

/// The caller taps "I've read it".
#[ic_cdk::update]
fn read_announcement(announcement_id: u64) -> ApiResult<()> {
    let aid = id(announcement_id)?;
    guard::update("read_announcement", None, |c, ctx| {
        bos_core::announcements::mark_read(c, ctx, aid)
    })
}

// ---- training programs (#625, decision 0081, boards 107 to 109) ----

/// The Programs list: what the caller may see, with done and late counts.
#[ic_cdk::query]
fn training_programs() -> ApiResult<Vec<TrainingSummaryView>> {
    guard::query("training_programs", |c, ctx| {
        Ok(bos_core::training::list(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One program for the builder: the draft when there is one.
#[ic_cdk::query]
fn training_program(program_id: u64) -> ApiResult<TrainingProgramView> {
    let pid = id(program_id)?;
    guard::query("training_program", |c, ctx| {
        bos_core::training::get(c, ctx, pid).map(Into::into)
    })
}

/// How many people an audience reaches today, current and upcoming jobs.
#[ic_cdk::query]
fn training_reach(audience: AudienceView) -> ApiResult<u32> {
    let a = audience.into();
    guard::query("training_reach", |c, ctx| {
        bos_core::training::reach(c, ctx, &a)
    })
}

/// What publishing the draft would do: who it goes to and who keeps it.
#[ic_cdk::query]
fn training_publish_preview(program_id: u64) -> ApiResult<TrainingPublishPreview> {
    let pid = id(program_id)?;
    guard::query("training_publish_preview", |c, ctx| {
        bos_core::training::preview_publish(c, ctx, pid).map(Into::into)
    })
}

/// The starter templates.
#[ic_cdk::query]
fn training_templates() -> ApiResult<Vec<TrainingTemplateView>> {
    guard::query("training_templates", |_, _| {
        Ok(bos_core::training::TEMPLATES
            .iter()
            .map(|(k, t)| TrainingTemplateView {
                key: (*k).into(),
                title: (*t).into(),
            })
            .collect())
    })
}

/// Saves a new program (no id) or the draft of an existing one.
#[ic_cdk::update]
fn save_training_program(program_id: Option<u64>, plan: TrainingPlanView) -> ApiResult<u64> {
    let pid = program_id.map(id).transpose()?;
    let p = plan.into();
    guard::update("save_training_program", None, |c, ctx| {
        bos_core::training::save(c, ctx, pid, &p).map(|i| i as u64)
    })
}

/// Publishes the draft; `again` means everyone does it again. Returns how
/// many people have it to do.
#[ic_cdk::update]
fn publish_training_program(program_id: u64, again: bool, notify: bool) -> ApiResult<u32> {
    let pid = id(program_id)?;
    guard::update("publish_training_program", None, |c, ctx| {
        bos_core::training::publish(c, ctx, pid, again, notify)
    })
}

/// Archives a program: no new copies, records kept.
#[ic_cdk::update]
fn archive_training_program(program_id: u64) -> ApiResult<()> {
    let pid = id(program_id)?;
    guard::update("archive_training_program", None, |c, ctx| {
        bos_core::training::archive(c, ctx, pid)
    })
}

/// Starts a draft from a starter template.
#[ic_cdk::update]
fn training_from_template(key: String) -> ApiResult<u64> {
    guard::update("training_from_template", None, |c, ctx| {
        bos_core::training::from_template(c, ctx, &key).map(|i| i as u64)
    })
}

// ---- staff training (#626, boards 110 and 111) ----

/// The caller's training: open copies first, then finished ones.
#[ic_cdk::query]
fn my_training() -> ApiResult<Vec<MyTrainingView>> {
    guard::query("my_training", |c, ctx| {
        Ok(bos_core::training::doing::mine(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One of the caller's copies, step by step, without the right answers.
#[ic_cdk::query]
fn training_copy(copy_id: u64) -> ApiResult<TrainingCopyView> {
    let cid = id(copy_id)?;
    guard::query("training_copy", |c, ctx| {
        bos_core::training::doing::open(c, ctx, cid).map(Into::into)
    })
}

/// Marks a Read, Watch or Show a manager step done.
#[ic_cdk::update]
fn training_step_done(copy_id: u64, step: u32) -> ApiResult<TrainingCopyView> {
    let cid = id(copy_id)?;
    guard::update("training_step_done", None, |c, ctx| {
        bos_core::training::doing::step_done(c, ctx, cid, step).map(Into::into)
    })
}

/// Signs a Sign step's onboarding document: "I agree" and the typed name.
#[ic_cdk::update]
fn sign_training_step(copy_id: u64, step: u32, typed_name: String) -> ApiResult<TrainingCopyView> {
    let cid = id(copy_id)?;
    guard::update("sign_training_step", None, |c, ctx| {
        bos_core::training::doing::sign_step(c, ctx, cid, step, &typed_name).map(Into::into)
    })
}

/// Checks one quiz try.
#[ic_cdk::update]
fn answer_training_quiz(
    copy_id: u64,
    step: u32,
    answers: Vec<u32>,
) -> ApiResult<TrainingQuizResult> {
    let cid = id(copy_id)?;
    guard::update("answer_training_quiz", None, |c, ctx| {
        bos_core::training::doing::answer_quiz(c, ctx, cid, step, &answers).map(Into::into)
    })
}

// ---- training progress (#627, boards 112 and 113) ----

/// Places the caller can see training progress for.
#[ic_cdk::query]
fn training_places() -> ApiResult<Vec<u64>> {
    guard::query("training_places", |c, ctx| {
        Ok(bos_core::training::progress::places(c, ctx)?
            .into_iter()
            .map(|p| p as u64)
            .collect())
    })
}

/// Who has done what at a place.
#[ic_cdk::query]
fn training_progress(place_id: u64) -> ApiResult<TrainingGridView> {
    let pid = id(place_id)?;
    guard::query("training_progress", |c, ctx| {
        bos_core::training::progress::grid(c, ctx, pid).map(Into::into)
    })
}

/// Signs off a Show a manager step, with an optional note.
#[ic_cdk::update]
fn sign_off_training(copy_id: u64, step: u32, note: Option<String>) -> ApiResult<()> {
    let cid = id(copy_id)?;
    guard::update("sign_off_training", None, |c, ctx| {
        bos_core::training::progress::sign_off(c, ctx, cid, step, note.as_deref())
    })
}

/// Sends a Show a manager step back to the person to show again.
#[ic_cdk::update]
fn training_not_yet(copy_id: u64, step: u32) -> ApiResult<()> {
    let cid = id(copy_id)?;
    guard::update("training_not_yet", None, |c, ctx| {
        bos_core::training::progress::not_yet(c, ctx, cid, step)
    })
}

/// Lets the person try a locked quiz again.
#[ic_cdk::update]
fn reset_training_quiz(copy_id: u64, step: u32) -> ApiResult<()> {
    let cid = id(copy_id)?;
    guard::update("reset_training_quiz", None, |c, ctx| {
        bos_core::training::progress::reset_quiz(c, ctx, cid, step)
    })
}

/// Reminds the person about a copy they haven't finished, once a day.
#[ic_cdk::update]
fn remind_training(copy_id: u64) -> ApiResult<()> {
    let cid = id(copy_id)?;
    guard::update("remind_training", None, |c, ctx| {
        bos_core::training::progress::remind(c, ctx, cid)
    })
}

/// The progress grid as CSV, for an inspector. An update so the export is logged.
#[ic_cdk::update]
fn training_progress_csv(place_id: u64) -> ApiResult<String> {
    let pid = id(place_id)?;
    guard::update("training_progress_csv", None, |c, ctx| {
        bos_core::training::progress::csv(c, ctx, pid)
    })
}

// ---- directives and correction requests (#316) ----

/// Directives the caller sent, received or had escalated to them.
#[ic_cdk::query]
fn directives() -> ApiResult<Vec<DirectiveView>> {
    guard::query("directives", |c, ctx| {
        Ok(bos_core::directives::list(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// People the caller may send a directive to, by place.
#[ic_cdk::query]
fn directive_recipients() -> ApiResult<Vec<DirectiveRecipientView>> {
    guard::query("directive_recipients", |c, ctx| {
        Ok(bos_core::directives::recipients(c, ctx)?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// Sends a directive or correction request to someone under the caller.
#[ic_cdk::update]
fn send_directive(req: NewDirectiveRequest) -> ApiResult<u64> {
    let node = id(req.node_id)?;
    let d = req.into_core(node);
    guard::update("send_directive", Some(node), |c, ctx| {
        bos_core::directives::send(c, ctx, &d).map(|i| i as u64)
    })
}

/// The recipient answers or marks it done.
#[ic_cdk::update]
fn answer_directive(directive_id: u64, text: String) -> ApiResult<()> {
    let did = id(directive_id)?;
    guard::update("answer_directive", None, |c, ctx| {
        bos_core::directives::answer(c, ctx, did, &text)
    })
}

/// The sender (or the owner) closes it.
#[ic_cdk::update]
fn close_directive(directive_id: u64) -> ApiResult<()> {
    let did = id(directive_id)?;
    guard::update("close_directive", None, |c, ctx| {
        bos_core::directives::close(c, ctx, did)
    })
}

// ---- periodic location reviews (#317) ----

/// The review checklist and how often.
#[ic_cdk::query]
fn review_template() -> ApiResult<ReviewTemplateView> {
    guard::query("review_template", |c, _ctx| {
        bos_core::reviews::template(c).map(Into::into)
    })
}

/// The owner sets the checklist and how often; open reviews keep theirs.
#[ic_cdk::update]
fn set_review_template(t: ReviewTemplateView) -> ApiResult<()> {
    let t: bos_core::reviews::Template = t.into();
    guard::update("set_review_template", None, |c, ctx| {
        bos_core::reviews::set_template(c, ctx, &t)
    })
}

/// Reviews for a period (the current one when None) at locations the caller reads.
#[ic_cdk::query]
fn reviews(period: Option<String>) -> ApiResult<Vec<ReviewSummaryView>> {
    guard::query("reviews", |c, ctx| {
        Ok(bos_core::reviews::list(c, ctx, period.as_deref())?
            .into_iter()
            .map(Into::into)
            .collect())
    })
}

/// One review with its items.
#[ic_cdk::query]
fn review(review_id: u64) -> ApiResult<ReviewView> {
    let rid = id(review_id)?;
    guard::query("review", |c, ctx| {
        bos_core::reviews::get(c, ctx, rid).map(Into::into)
    })
}

/// The reviewer ticks or unticks one of their items.
#[ic_cdk::update]
fn set_review_item(review_id: u64, position: u32, done: bool, note: String) -> ApiResult<()> {
    let rid = id(review_id)?;
    guard::update("set_review_item", None, |c, ctx| {
        bos_core::reviews::set_item(c, ctx, rid, position, done, &note)
    })
}

#[ic_cdk::update]
fn set_review_notes(review_id: u64, notes: String) -> ApiResult<()> {
    let rid = id(review_id)?;
    guard::update("set_review_notes", None, |c, ctx| {
        bos_core::reviews::set_notes(c, ctx, rid, &notes)
    })
}

/// Signs off a review; it locks.
#[ic_cdk::update]
fn sign_off_review(review_id: u64) -> ApiResult<()> {
    let rid = id(review_id)?;
    guard::update("sign_off_review", None, |c, ctx| {
        bos_core::reviews::sign_off(c, ctx, rid)
    })
}

// The Candid service, for the test that keeps organization.did in step. Not in
// the Wasm: the deployed module carries the committed .did as `candid:service`
// metadata (icp.yaml), and the generated export grew past ICP's per-function
// complexity limit (1,000,000) with #591's endpoints, so the module wouldn't
// install.
#[cfg(not(target_arch = "wasm32"))]
ic_cdk::export_candid!();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_reports_name_version_and_storage() {
        init();
        let h = health_report();
        assert_eq!(h.canister, "organization");
        assert_eq!(h.version, env!("CARGO_PKG_VERSION"));
        let s = h.storage.expect("storage");
        assert_eq!(s.upgrades, 0);
        assert_eq!(s.schema, bos_core::migrate::latest());
        assert_eq!(s.audit_events, s.schema as u64);
    }

    /// Every method in the Candid file is listed in `guard::METHODS`, and every
    /// listed method exists: a new method can't ship without a declared guard.
    #[test]
    fn the_query_list_matches_the_candid_file() {
        let did = include_str!("../organization.did");
        let service = &did[did.find("service :").expect("service")..];
        let body: String = service
            .lines()
            .filter(|l| !l.trim().starts_with("//"))
            .collect::<Vec<_>>()
            .join(" ");
        let body = &body[body.find('{').expect("{") + 1..body.rfind('}').expect("}")];
        let mut queries: Vec<&str> = body
            .split(';')
            .map(str::trim)
            .filter(|d| d.ends_with("query"))
            .filter_map(|d| d.split_once(" : ").map(|(n, _)| n.trim()))
            .collect();
        queries.sort_unstable();
        let mut listed = guard::QUERIES.to_vec();
        listed.sort_unstable();
        assert_eq!(listed, queries, "update guard::QUERIES to match the .did");
    }

    #[test]
    fn every_candid_method_has_a_declared_guard() {
        let did = include_str!("../organization.did");
        let service = &did[did.find("service :").expect("service")..];
        let methods: Vec<&str> = service
            .lines()
            .filter_map(|l| l.trim().split_once(" : ").map(|(n, _)| n.trim()))
            .filter(|n| !n.starts_with("//") && !n.is_empty() && *n != "service")
            .collect();
        assert!(!methods.is_empty());
        for m in &methods {
            assert!(
                guard::access_of(m).is_some(),
                "{m} has no entry in guard::METHODS"
            );
        }
        for (m, _) in guard::METHODS {
            assert!(
                methods.contains(m),
                "{m} is listed in guard::METHODS but not exported"
            );
        }
    }

    /// Every exported function body goes through the guard wrapper for its own
    /// name (a lint that lists unguarded methods, issue #39).
    #[test]
    fn every_method_uses_its_guard_wrapper() {
        let src = include_str!("lib.rs");
        let mut found = 0;
        let mut rest = src;
        while let Some(i) = rest.find("#[ic_cdk::") {
            rest = &rest[i..];
            let attr_end = rest.find(']').unwrap();
            let attr = &rest[..attr_end];
            let is_endpoint = attr.contains("::query") || attr.contains("::update");
            // The next function after the attribute, sync or async.
            let fn_at = [rest.find("\nfn "), rest.find("\nasync fn ")]
                .into_iter()
                .flatten()
                .min()
                .map(|p| p + 1)
                .unwrap_or(rest.len());
            rest = &rest[fn_at.min(rest.len())..];
            if !is_endpoint || rest.is_empty() {
                continue;
            }
            let after_fn = rest.strip_prefix("async ").unwrap_or(rest);
            let fn_name = after_fn[3..].split('(').next().unwrap().trim();
            // `#[ic_cdk::update(name = "...")]` exports the method under that name.
            let name = attr
                .split_once("name = \"")
                .and_then(|(_, n)| n.split('"').next())
                .unwrap_or(fn_name);
            let body_end = rest.find("\n}\n").unwrap_or(rest.len());
            let body = &rest[..body_end];
            found += 1;
            let wrapped = match guard::access_of(name) {
                Some(guard::Access::Public) => {
                    body.contains("health_report()")
                        || body.contains(&format!("guard::public(\"{name}\""))
                        || body.contains(&format!("guard::before_cost(\"{name}\""))
                }
                Some(guard::Access::Invite) => body.contains(&format!("guard::invite(\"{name}\"")),
                Some(guard::Access::Controller) => {
                    body.contains(&format!("guard::controller(\"{name}\""))
                        || body.contains(&format!("guard::controller_query(\"{name}\""))
                }
                Some(guard::Access::SignedIn) => {
                    body.contains(&format!("guard::signed_in(\"{name}\""))
                }
                Some(guard::Access::LinkHolder) => {
                    body.contains(&format!("guard::link_holder(\"{name}\""))
                        || body.contains(&format!("guard::link_holder_update(\"{name}\""))
                }
                Some(guard::Access::Guarded | guard::Access::NewHire) => {
                    body.contains(&format!("guard::update(\"{name}\""))
                        || body.contains(&format!("guard::update_once(\"{name}\""))
                        || body.contains(&format!("guard::query(\"{name}\""))
                }
                Some(guard::Access::FilesCanister) => {
                    body.contains(&format!("guard::files(\"{name}\""))
                }
                Some(guard::Access::AssistantGateway) => {
                    body.contains(&format!("guard::gateway(\"{name}\""))
                }
                Some(guard::Access::InvoiceLink) => {
                    body.contains(&format!("guard::invoice_link(\"{name}\""))
                }
                None => false,
            };
            assert!(wrapped, "{name} does not go through its guard wrapper");
        }
        assert_eq!(
            found,
            guard::METHODS.len(),
            "every listed method was checked"
        );
    }

    /// While frozen every update is refused with the read-only message, the
    /// listed reads and the switch keep working, and queries are untouched (#73).
    #[test]
    fn freeze_refuses_changes_but_not_reads() {
        init();
        db::with_conn(|c| {
            c.execute(
                "INSERT INTO ops_freeze (id, frozen, by_principal, at_ns) VALUES (1, 1, 'test', 0)
                 ON CONFLICT (id) DO UPDATE SET frozen = 1",
                [],
            )
            .unwrap()
        });
        let e = guard::refuse_if_frozen("create_bill").unwrap_err();
        assert!(
            matches!(e, ApiError::Invalid(ref m) if m.contains("read-only")),
            "{e:?}"
        );
        assert!(guard::refuse_if_frozen("home").is_ok());
        assert!(guard::refuse_if_frozen("set_freeze").is_ok());
        // Every listed method exists and is an update or a controller switch.
        for m in guard::RUNS_WHILE_FROZEN {
            assert!(guard::access_of(m).is_some(), "{m} is not a method");
        }
        // Connection tests and new uploads stop too (#196).
        assert!(guard::refuse_if_frozen("test_integration").is_err());
        assert!(guard::refuse_if_frozen("redeem_file_ticket_upload").is_err());
        db::with_conn(|c| c.execute("UPDATE ops_freeze SET frozen = 0", []).unwrap());
        assert!(guard::refuse_if_frozen("create_bill").is_ok());
    }

    /// Every timer job checks the freeze before it works (#196).
    #[test]
    fn every_timer_job_pauses_while_frozen() {
        for (file, src) in [
            ("bank_sync.rs", include_str!("bank_sync.rs")),
            ("plaid_sync.rs", include_str!("plaid_sync.rs")),
            ("pos_sync.rs", include_str!("pos_sync.rs")),
            ("mailer.rs", include_str!("mailer.rs")),
            ("digest_api.rs", include_str!("digest_api.rs")),
            ("home_api.rs", include_str!("home_api.rs")),
            ("tasks_api.rs", include_str!("tasks_api.rs")),
        ] {
            assert!(
                src.contains("crate::frozen()"),
                "{file} has a timer job that ignores the freeze"
            );
        }
    }

    #[test]
    fn candid_interface_matches_committed_file() {
        let committed = include_str!("../organization.did");
        let generated = __export_service();
        if std::env::var_os("UPDATE_CANDID").is_some() {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/organization.did");
            std::fs::write(path, format!("{}\n", generated.trim())).expect("write .did");
            return;
        }
        assert_eq!(
            committed.trim(),
            generated.trim(),
            "organization.did is out of date: run scripts/update-candid.sh"
        );
    }
}
