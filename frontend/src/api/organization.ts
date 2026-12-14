// The organization canister, with the signed-in person's identity.
import type { Identity } from "@icp-sdk/core/agent";
import type { ApiError, Organization } from "../bindings/organization/organization";
import { organizationCanisterId } from "../config";
import { watchMaintenance } from "../shell/maintenance";
import { E2E } from "../auth/e2e";
import { announceCodeNeed, codeNeed } from "../security/codeEvents";
import { getLang, translate, type MessageKey } from "../i18n";

export type Api = Pick<
  Organization,
  | "whoami"
  | "list_nodes"
  | "create_legal_entity"
  | "create_unit"
  | "update_node"
  | "archive_node"
  | "restore_node"
  | "setup_progress"
  | "change_setup_step"
  | "list_catalogs"
  | "save_job_title"
  | "ask"
  | "draft_claim_from_receipt"
  | "assistant_overview"
  | "set_assistant_settings"
  | "request_hire"
  | "hire_requests"
  | "approve_hire"
  | "reject_hire"
  | "move_hire_start"
  | "record_last_day"
  | "hr_checklists"
  | "set_hr_task"
  | "my_onboarding"
  | "list_petty_cash"
  | "open_petty_cash"
  | "petty_cash_fund"
  | "add_petty_cash_purchase"
  | "top_up_petty_cash"
  | "count_petty_cash"
  | "review_petty_cash_count"
  | "save_business_line"
  | "save_program"
  | "archive_catalog_item"
  | "list_loans"
  | "save_loan"
  | "set_loan_terms"
  | "archive_loan"
  | "past_years_summary"
  | "replace_past_years"
  | "time_zones"
  | "redeem_owner_invite"
  | "list_grants"
  | "list_roles"
  | "access_review"
  | "budget_versions"
  | "budget"
  | "start_budget"
  | "save_budget_lines"
  | "fill_budget_from_last_year"
  | "submit_budget"
  | "decide_budget"
  | "budget_vs_actual"
  | "note_budget_overrun"
  | "set_budget_alert_settings"
  | "cash_forecast"
  | "run_scenario"
  | "scenarios"
  | "save_scenario"
  | "delete_scenario"
  | "budget_from_scenario"
  | "groups"
  | "create_group"
  | "set_group_member"
  | "remove_group"
  | "compare_group"
  | "directives"
  | "directive_recipients"
  | "send_directive"
  | "answer_directive"
  | "close_directive"
  | "review_template"
  | "set_review_template"
  | "reviews"
  | "review"
  | "set_review_item"
  | "set_review_notes"
  | "sign_off_review"
  | "finish_access_review"
  | "my_code_status"
  | "finish_code_setup"
  | "confirm_code"
  | "code_requirements"
  | "set_code_requirement"
  | "reset_codes"
  | "set_role_permission"
  | "cancel_role_change"
  | "reset_role"
  | "create_custom_role"
  | "delete_custom_role"
  | "list_pending_grants"
  | "grant_access"
  | "revoke_access"
  | "list_approval_limits"
  | "set_approval_limit"
  | "list_integrations"
  | "connect_integration"
  | "test_integration"
  | "disconnect_integration"
  | "set_owner_alert_address"
  | "create_invite"
  | "approve_invite"
  | "revoke_invite"
  | "ownership_handover"
  | "handover_candidates"
  | "start_ownership_handover"
  | "accept_ownership_handover"
  | "cancel_ownership_handover"
  | "my_email_status"
  | "send_email_confirmation"
  | "confirm_email"
  | "start_sign_in_move"
  | "redeem_sign_in_move"
  | "check_bulk_invites"
  | "send_bulk_invites"
  | "list_invites"
  | "redeem_invite"
  | "let_in_invite"
  | "person_identity_link"
  | "_internet_identity_sign_in_finish"
  | "list_people"
  | "get_person"
  | "save_person"
  | "save_job"
  | "my_profile"
  | "update_my_profile"
  | "my_time"
  | "clock_in"
  | "tag_time"
  | "clock_out"
  | "clocked_in"
  | "place_time"
  | "fix_time_entry"
  | "time_tag_rules"
  | "set_time_tag_rule"
  | "request_file_upload"
  | "request_file_download"
  | "my_files"
  | "claim_categories"
  | "save_claim"
  | "submit_claim"
  | "delete_claim_draft"
  | "get_claim"
  | "my_claims"
  | "claims_to_review"
  | "send_back_claim"
  | "approve_claim"
  | "home"
  | "set_home_target"
  | "home_targets"
  | "tasks"
  | "add_reminder"
  | "finish_task"
  | "dashboard_widgets"
  | "dashboards"
  | "dashboard"
  | "saved_views"
  | "open_saved_view"
  | "save_view"
  | "delete_saved_view"
  | "save_dashboard"
  | "archive_dashboard"
  | "save_my_dashboard"
  | "digest_settings"
  | "set_digest_settings"
  | "locations_map"
  | "set_map_pin"
  | "set_client_site_pin"
  | "save_client_site"
  | "archive_client_site"
  | "client_sites"
  | "set_map_provider"
  | "audit_search"
  | "search_everything"
  | "comments"
  | "add_comment"
  | "set_freeze"
  | "retention"
  | "set_retention"
  | "session_lengths"
  | "set_session_length"
  | "hosting_health"
  | "cycle_topup"
  | "save_cycle_topup"
  | "backups"
  | "set_export_key"
  | "start_export"
  | "export_chunk"
  | "finish_export"
  | "sensitive_public_key"
  | "sensitive_key"
  | "person_sensitive"
  | "save_person_sensitive"
  | "hr_key_version"
  | "rotate_hr_key"
  | "stale_sensitive"
  | "reseal_person_sensitive"
  | "my_timesheet_week"
  | "submit_timesheet"
  | "timesheets_to_approve"
  | "place_timesheets"
  | "decide_timesheet"
  | "request_time_off"
  | "my_time_off_requests"
  | "cancel_time_off_request"
  | "time_off_requests_to_decide"
  | "decide_time_off_request"
  | "reopen_timesheet"
  | "list_accounts"
  | "list_bank_accounts"
  | "list_bank_feeds"
  | "list_simplefin_accounts"
  | "list_feed_accounts"
  | "assign_feed_account"
  | "list_plaid_accounts"
  | "list_plaid_banks"
  | "plaid_link_token"
  | "connect_plaid_bank"
  | "remove_plaid_bank"
  | "link_bank_feed"
  | "unlink_bank_feed"
  | "save_bank_account"
  | "assign_bank_account_unit"
  | "archive_bank_account"
  | "save_bank_mapping"
  | "cancel_bank_ledger_change"
  | "start_bank_import"
  | "import_bank_batch"
  | "list_bank_lines"
  | "bank_line_detail"
  | "match_bank_line"
  | "categorize_bank_line"
  | "exclude_bank_line"
  | "undo_bank_line"
  | "bank_transfer_candidates"
  | "match_bank_transfer"
  | "file_bank_line_in_transit"
  | "bank_rule_suggestions"
  | "accept_bank_rule_suggestion"
  | "dismiss_bank_rule_suggestion"
  | "record_bank_check"
  | "list_bank_checks"
  | "void_bank_check"
  | "list_bank_rules"
  | "save_bank_rule"
  | "approve_bank_rule"
  | "bank_reconciliation"
  | "prepare_bank_reconciliation"
  | "sign_off_bank_reconciliation"
  | "create_account"
  | "set_bank_ledger_account"
  | "rename_account"
  | "archive_account"
  | "restore_account"
  | "create_journal"
  | "create_intercompany"
  | "submit_journal"
  | "journal_for_review"
  | "approve_journal"
  | "reject_journal"
  | "reverse_journal"
  | "list_journals"
  | "trial_balance"
  | "general_ledger"
  | "list_periods"
  | "close_checklist"
  | "set_close_check"
  | "soft_close_period"
  | "undo_soft_close"
  | "hard_close_period"
  | "request_period_reopen"
  | "decide_period_reopen"
  | "cancel_period_reopen"
  | "enter_opening_balances"
  | "list_pos_connections"
  | "save_pos_connection"
  | "remove_pos_connection"
  | "list_square_locations"
  | "list_pos_items"
  | "set_pos_item_line"
  | "list_sales_days"
  | "import_pos_file"
  | "pos_file_mapping"
  | "save_pos_file_mapping"
  | "list_cash_drawers"
  | "save_cash_drawer"
  | "cash_drawer_day"
  | "add_cash_paid_out"
  | "close_cash_drawer"
  | "cash_closes_to_review"
  | "review_cash_close"
  | "reopen_cash_close"
  | "list_customers"
  | "get_customer"
  | "open_customer_contact"
  | "find_customers_by_contact"
  | "save_customer"
  | "export_customer"
  | "erase_customer"
  | "customer_consent_history"
  | "set_customer_consent"
  | "payroll_overview"
  | "payroll_dashboard"
  | "set_pay_schedule"
  | "approve_pay_period"
  | "payroll_export_people"
  | "set_payroll_provider_id"
  | "export_pay_period"
  | "mark_pay_period_submitted"
  | "import_payroll_register"
  | "payroll_register_import"
  | "post_payroll_register"
  | "my_pay_stubs"
  | "add_time_off"
  | "pay_methods"
  | "set_pay_method"
  | "cancel_pay_method"
  | "my_cash_receipts"
  | "cash_receipts"
  | "sign_cash_receipt"
  | "sign_cash_receipt_on_paper"
  | "payroll_pay_details"
  | "remove_time_off"
  | "person_pay_stubs"
  | "report_scopes"
  | "statement"
  | "list_clients"
  | "save_client"
  | "set_client_retainer"
  | "client_retainer"
  | "set_client_retainer_state"
  | "list_invoices"
  | "get_invoice"
  | "create_invoice"
  | "draft_invoice_from_time"
  | "attach_file"
  | "detach_file"
  | "list_attachments"
  | "company_files"
  | "create_share_link"
  | "revoke_share_link"
  | "list_share_links"
  | "list_report_versions"
  | "get_report_version"
  | "sales_tax_report"
  | "cpa_package"
  | "insights"
  | "customer_loyalty"
  | "export_at_risk_customers"
  | "share_link_log"
  | "view_shared_files"
  | "download_shared_file"
  | "update_invoice_draft"
  | "void_invoice_draft"
  | "send_invoice"
  | "record_invoice_payment"
  | "credit_invoice"
  | "decide_invoice_credit"
  | "send_invoice_reminder"
  | "replace_invoice_link"
  | "revoke_invoice_link"
  | "invoice_aging"
  | "list_vendors"
  | "save_vendor"
  | "create_bill"
  | "update_bill"
  | "submit_bill"
  | "void_bill"
  | "approve_bill"
  | "record_bill_payment"
  | "get_bill"
  | "list_bills"
  | "save_bill_repeat"
  | "list_bill_repeats"
  | "set_bill_repeat_state"
  | "bill_aging"
>;

/** What a client holding an invoice's private link may call, without signing in. */
export type PublicApi = Pick<Organization, "open_shared_invoice" | "_internet_identity_sign_in_start">;

// The generated client is most of the app's code, so it loads after sign-in,
// not with the sign-in page (#359).
const bindings = () => import("../bindings/organization/organization");

export async function organizationApi(identity: Identity): Promise<Api> {
  const id = organizationCanisterId();
  if (!id) throw new Error("The organization canister id is not configured.");
  const { createActor } = await bindings();
  // A local replica (browser tests, #51) has its own root key; mainnet uses the built-in one.
  return watchMaintenance(createActor(id, { agentOptions: { identity, shouldFetchRootKey: E2E } }));
}

/** An anonymous connection, for pages opened from a private link (#86). */
export async function publicApi(): Promise<PublicApi> {
  const id = organizationCanisterId();
  if (!id) throw new Error("The organization canister id is not configured.");
  const { createActor } = await bindings();
  return watchMaintenance(createActor(id));
}

type Res<T> = { __kind__: "Ok"; Ok: T } | { __kind__: "Err"; Err: ApiError };

/**
 * Canister messages with a catalog key (#274). The canister's English text is
 * the key's source; a message not listed here shows as the canister wrote it.
 */
const ERROR_KEYS: Record<string, MessageKey> = {
  "needs a signed-in user": "error.msg.signedIn",
  "you are not in the team directory yet; ask HR to add you": "error.msg.notInDirectory",
  "pick a company": "error.msg.pickCompany",
  "attach a receipt you uploaded": "error.msg.attachReceipt",
  "you are not clocked in": "error.msg.notClockedIn",
  "the note is too long": "error.msg.noteTooLong",
  "the memo is too long": "error.msg.memoTooLong",
  "that email doesn't look right": "error.msg.badEmail",
  "pick an office or location": "error.msg.pickPlace",
  "sign in to accept the invite": "error.msg.signInInvite",
  "you can't accept an invite you sent yourself": "error.msg.ownInvite",
  "no change is waiting": "error.msg.noChangeWaiting",
};

/** A canister message in the person's language, when it has a key. */
export function errorMessage(m: string): string {
  const key = ERROR_KEYS[m];
  return key ? translate(getLang(), key) : m;
}

/** Readable text for an API error, in the person's language where known. */
export function errorText(e: ApiError): string {
  const lang = getLang();
  switch (e.__kind__) {
    case "Denied":
      return translate(lang, "error.denied", { detail: errorMessage(e.Denied) });
    case "NotFound":
      return translate(lang, "error.notFound", { detail: errorMessage(e.NotFound) });
    case "Invalid":
      return errorMessage(e.Invalid);
    default:
      return translate(lang, "error.generic");
  }
}

export class ApiFailure extends Error {
  constructor(readonly error: ApiError) {
    super(errorText(error));
  }
}

/** The value of a canister result, or throws ApiFailure. */
export function ok<T>(r: Res<T>): T {
  if (r.__kind__ === "Ok") return r.Ok;
  if (r.Err.__kind__ === "Denied") {
    const need = codeNeed(r.Err.Denied);
    if (need) announceCodeNeed(need);
  }
  throw new ApiFailure(r.Err);
}
