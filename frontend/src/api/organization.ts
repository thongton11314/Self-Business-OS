// The organization canister, with the signed-in person's identity.
import type { Identity } from "@icp-sdk/core/agent";
import { createActor, type ApiError, type Organization } from "../bindings/organization/organization";
import { organizationCanisterId } from "../config";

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
  | "list_invites"
  | "redeem_invite"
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
  | "save_dashboard"
  | "archive_dashboard"
  | "save_my_dashboard"
  | "digest_settings"
  | "set_digest_settings"
  | "locations_map"
  | "set_map_pin"
  | "set_map_provider"
  | "audit_search"
  | "search_everything"
  | "comments"
  | "add_comment"
  | "my_timesheet_week"
  | "submit_timesheet"
  | "timesheets_to_approve"
  | "place_timesheets"
  | "decide_timesheet"
  | "reopen_timesheet"
  | "list_accounts"
  | "list_bank_accounts"
  | "list_bank_feeds"
  | "list_simplefin_accounts"
  | "link_bank_feed"
  | "unlink_bank_feed"
  | "save_bank_account"
  | "assign_bank_account_unit"
  | "archive_bank_account"
  | "save_bank_mapping"
  | "start_bank_import"
  | "import_bank_batch"
  | "list_bank_lines"
  | "bank_line_detail"
  | "match_bank_line"
  | "categorize_bank_line"
  | "exclude_bank_line"
  | "undo_bank_line"
  | "list_bank_rules"
  | "save_bank_rule"
  | "bank_reconciliation"
  | "prepare_bank_reconciliation"
  | "sign_off_bank_reconciliation"
  | "create_account"
  | "rename_account"
  | "archive_account"
  | "restore_account"
  | "create_journal"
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
  | "report_scopes"
  | "statement"
  | "list_clients"
  | "save_client"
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
  | "bill_aging"
>;

/** What a client holding an invoice's private link may call, without signing in. */
export type PublicApi = Pick<Organization, "view_shared_invoice">;

export function organizationApi(identity: Identity): Api {
  const id = organizationCanisterId();
  if (!id) throw new Error("The organization canister id is not configured.");
  return createActor(id, { agentOptions: { identity } });
}

/** An anonymous connection, for pages opened from a private link (#86). */
export function publicApi(): PublicApi {
  const id = organizationCanisterId();
  if (!id) throw new Error("The organization canister id is not configured.");
  return createActor(id);
}

type Res<T> = { __kind__: "Ok"; Ok: T } | { __kind__: "Err"; Err: ApiError };

/** Readable text for an API error. */
export function errorText(e: ApiError): string {
  switch (e.__kind__) {
    case "Denied":
      return `Not allowed: ${e.Denied}`;
    case "NotFound":
      return `Not found: ${e.NotFound}`;
    case "Invalid":
      return e.Invalid;
    default:
      return "Something went wrong. Please try again.";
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
  throw new ApiFailure(r.Err);
}
