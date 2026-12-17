//! How every public method reaches the domain core.
//!
//! Each `#[query]` or `#[update]` in `lib.rs` goes through exactly one of these
//! wrappers, named after the method. The core's functions call the central guard
//! (`bos_core::access::authorize`) before touching data, deny by default. The
//! wrappers add the caller and time, run updates in one transaction, and record
//! denied updates in the audit trail. Tests check that every method in the Candid
//! file is listed in [`METHODS`] and uses a wrapper (see `tests` in lib.rs).
//!
//! `inspect_message` is a cost filter only: it runs on one replica and never for
//! queries, so it is not a security check (pre-production review P8).

use crate::api::{ApiError, ApiResult};
use crate::db;
use bos_core::{access, rusqlite::Connection, CoreResult, Ctx};
use candid::Principal;

/// How a method is protected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Anyone, no data: liveness only.
    Public,
    /// Canister controllers only (setup before any owner exists).
    Controller,
    /// Any signed-in caller; returns only the caller's own data.
    SignedIn,
    /// Any signed-in caller holding a one-time invite code (first owner sign-in).
    Invite,
    /// The core checks a capability at a place (central guard).
    Guarded,
    /// Anyone holding a private link code: a client viewing their invoice (#86,
    /// no sign-in) or someone downloading through a share link (#80, signed in).
    /// The 256-bit code is the credential.
    LinkHolder,
    /// Anyone, signed in or not, opening a client's invoice link: an update, so
    /// each view is recorded (#212). The 256-bit code is the credential.
    InvoiceLink,
    /// Only this organization's files canister (inter-canister calls; #79).
    FilesCanister,
    /// Only this install's `assistant` gateway canister (#522, decision 0085),
    /// forwarding a person's principal; the core then checks that person.
    AssistantGateway,
    /// Like `Guarded`, but the cost filter also lets through someone whose access
    /// starts later: a new hire doing onboarding before day one (#77). The core
    /// still checks who may do what.
    NewHire,
}

/// High-risk changes (#288): when the caller's role requires authenticator codes,
/// these need a code confirmed in the last 15 minutes (`bos_core::mfa`).
pub const HIGH_RISK: &[&str] = &[
    "grant_access",
    "revoke_access",
    "change_role",
    "set_role_permission",
    "reset_role",
    "create_custom_role",
    "delete_custom_role",
    "finish_access_review",
    "set_approval_limit",
    "set_freeze",
    "set_session_length",
    "set_export_key",
    "save_cycle_topup",
    "rotate_hr_key",
    "connect_integration",
    "disconnect_integration",
    "set_owner_alert_address",
    "approve_pay_period",
    "export_pay_period",
    "post_payroll_register",
    "set_code_requirement",
    "reset_codes",
    // Opens the app to the owner's own outside assistant (#522).
    "set_outside_assistant",
];

/// Every public method and its protection. Must match the Candid file.
pub const METHODS: &[(&str, Access)] = &[
    ("health", Access::Public),
    ("time_zones", Access::Public),
    ("bootstrap_owner", Access::Controller),
    ("create_owner_invite", Access::Controller),
    ("redeem_owner_invite", Access::Invite),
    ("_internet_identity_sign_in_start", Access::Public),
    ("_internet_identity_sign_in_finish", Access::Invite),
    ("let_in_invite", Access::Guarded),
    ("person_identity_link", Access::Guarded),
    ("whoami", Access::SignedIn),
    ("list_nodes", Access::Guarded),
    ("create_legal_entity", Access::Guarded),
    ("create_unit", Access::Guarded),
    ("update_node", Access::Guarded),
    ("archive_node", Access::Guarded),
    ("restore_node", Access::Guarded),
    ("grant_access", Access::Guarded),
    ("revoke_access", Access::Guarded),
    ("change_role", Access::Guarded),
    ("list_grants", Access::Guarded),
    ("list_roles", Access::Guarded),
    ("set_role_permission", Access::Guarded),
    ("cancel_role_change", Access::Guarded),
    ("reset_role", Access::Guarded),
    ("create_custom_role", Access::Guarded),
    ("delete_custom_role", Access::Guarded),
    ("access_review", Access::Guarded),
    ("finish_access_review", Access::Guarded),
    ("budget_versions", Access::Guarded),
    ("budget", Access::Guarded),
    ("start_budget", Access::Guarded),
    ("save_budget_lines", Access::Guarded),
    ("fill_budget_from_last_year", Access::Guarded),
    ("submit_budget", Access::Guarded),
    ("decide_budget", Access::Guarded),
    ("waiting_budgets", Access::Guarded),
    ("company_budget", Access::Guarded),
    ("budget_vs_actual", Access::Guarded),
    ("set_budget_alert_settings", Access::Guarded),
    ("note_budget_overrun", Access::Guarded),
    ("cash_forecast", Access::Guarded),
    ("run_scenario", Access::Guarded),
    ("scenarios", Access::Guarded),
    ("save_scenario", Access::Guarded),
    ("delete_scenario", Access::Guarded),
    ("budget_from_scenario", Access::Guarded),
    ("groups", Access::Guarded),
    ("create_group", Access::Guarded),
    ("set_group_member", Access::Guarded),
    ("remove_group", Access::Guarded),
    ("compare_group", Access::Guarded),
    ("announcements", Access::Guarded),
    ("my_announcements", Access::Guarded),
    ("announcement_reach", Access::Guarded),
    ("save_announcement", Access::Guarded),
    ("send_announcement", Access::Guarded),
    ("remind_announcement", Access::Guarded),
    ("delete_announcement", Access::Guarded),
    ("read_announcement", Access::Guarded),
    ("training_programs", Access::Guarded),
    ("training_program", Access::Guarded),
    ("training_reach", Access::Guarded),
    ("training_publish_preview", Access::Guarded),
    ("training_templates", Access::Guarded),
    ("save_training_program", Access::Guarded),
    ("publish_training_program", Access::Guarded),
    ("archive_training_program", Access::Guarded),
    ("training_from_template", Access::Guarded),
    ("my_training", Access::Guarded),
    ("training_copy", Access::Guarded),
    ("training_step_done", Access::Guarded),
    ("sign_training_step", Access::Guarded),
    ("answer_training_quiz", Access::Guarded),
    ("training_places", Access::Guarded),
    ("training_progress", Access::Guarded),
    ("sign_off_training", Access::Guarded),
    ("training_not_yet", Access::Guarded),
    ("reset_training_quiz", Access::Guarded),
    ("remind_training", Access::Guarded),
    ("training_progress_csv", Access::Guarded),
    ("directives", Access::Guarded),
    ("directive_recipients", Access::Guarded),
    ("send_directive", Access::Guarded),
    ("answer_directive", Access::Guarded),
    ("close_directive", Access::Guarded),
    ("review_template", Access::Guarded),
    ("set_review_template", Access::Guarded),
    ("reviews", Access::Guarded),
    ("review", Access::Guarded),
    ("set_review_item", Access::Guarded),
    ("set_review_notes", Access::Guarded),
    ("sign_off_review", Access::Guarded),
    ("my_code_status", Access::Guarded),
    ("finish_code_setup", Access::Guarded),
    ("confirm_code", Access::Guarded),
    ("code_requirements", Access::Guarded),
    ("set_code_requirement", Access::Guarded),
    ("reset_codes", Access::Guarded),
    ("reset_codes_by_controller", Access::Controller),
    ("list_pending_grants", Access::Guarded),
    ("list_approval_limits", Access::Guarded),
    ("set_approval_limit", Access::Guarded),
    ("bookkeeping_checks", Access::Guarded),
    ("list_catalogs", Access::Guarded),
    ("save_job_title", Access::Guarded),
    ("save_business_line", Access::Guarded),
    ("save_program", Access::Guarded),
    ("archive_catalog_item", Access::Guarded),
    ("list_people", Access::Guarded),
    ("get_person", Access::Guarded),
    ("save_person", Access::Guarded),
    ("save_job", Access::Guarded),
    ("my_profile", Access::NewHire),
    ("update_my_profile", Access::NewHire),
    ("join_directory", Access::Guarded),
    ("set_my_picture", Access::Guarded),
    ("my_pins", Access::Guarded),
    ("set_pins", Access::Guarded),
    ("request_hire", Access::Guarded),
    ("hire_requests", Access::Guarded),
    ("approve_hire", Access::Guarded),
    ("reject_hire", Access::Guarded),
    ("move_hire_start", Access::Guarded),
    ("record_last_day", Access::Guarded),
    ("preview_move", Access::Guarded),
    ("move_person", Access::Guarded),
    ("cancel_move", Access::Guarded),
    ("person_moves", Access::Guarded),
    ("hr_checklists", Access::Guarded),
    ("joining_leaving", Access::Guarded),
    ("hr_template", Access::Guarded),
    ("save_hr_template", Access::Guarded),
    ("review_hr_task", Access::Guarded),
    ("skip_hr_task", Access::Guarded),
    ("end_access_now", Access::Guarded),
    ("held_items", Access::Guarded),
    ("save_held_item", Access::Guarded),
    ("give_held_item", Access::Guarded),
    ("close_holding", Access::Guarded),
    ("confirm_holding", Access::Guarded),
    ("person_holdings", Access::Guarded),
    ("my_holdings", Access::Guarded),
    ("license_types", Access::Guarded),
    ("save_license_type", Access::Guarded),
    ("licenses", Access::Guarded),
    ("save_license", Access::Guarded),
    ("check_license", Access::Guarded),
    ("merge_license_types", Access::Guarded),
    ("my_licenses", Access::Guarded),
    ("job_change_band", Access::Guarded),
    ("request_job_change", Access::Guarded),
    ("decide_job_change", Access::Guarded),
    ("cancel_job_change", Access::Guarded),
    ("waiting_job_changes", Access::Guarded),
    ("person_job_changes", Access::Guarded),
    ("person_history", Access::Guarded),
    ("hr_docs", Access::Guarded),
    ("save_hr_doc", Access::Guarded),
    ("publish_hr_doc", Access::Guarded),
    ("person_hr_docs", Access::Guarded),
    ("add_hr_doc_upload", Access::Guarded),
    ("review_hr_doc_upload", Access::Guarded),
    // A new hire reads and signs their own documents before day one (#588).
    ("my_hr_docs", Access::NewHire),
    ("sign_hr_doc", Access::NewHire),
    ("signed_hr_doc_pdf", Access::NewHire),
    ("set_hr_task", Access::NewHire),
    ("my_onboarding", Access::NewHire),
    ("my_time", Access::Guarded),
    ("clock_in", Access::Guarded),
    ("clock_in_checked", Access::Guarded),
    ("clock_check_challenge", Access::Guarded),
    ("add_clock_face_id", Access::Guarded),
    ("clock_check_settings", Access::Guarded),
    ("set_clock_check", Access::Guarded),
    ("clock_photo", Access::Guarded),
    ("clock_rules", Access::Guarded),
    ("set_clock_rules", Access::Guarded),
    ("undo_punch", Access::Guarded),
    ("request_time_fix", Access::Guarded),
    ("my_time_fixes", Access::Guarded),
    ("schedule_week", Access::Guarded),
    ("save_shift", Access::Guarded),
    ("remove_shift", Access::Guarded),
    ("copy_last_week", Access::Guarded),
    ("publish_schedule", Access::Guarded),
    ("my_schedule", Access::Guarded),
    ("ask_for_shift", Access::Guarded),
    ("my_shift_requests", Access::Guarded),
    ("shift_requests_to_approve", Access::Guarded),
    ("decide_shift_request", Access::Guarded),
    ("cancel_shift_request", Access::Guarded),
    ("remind_shift_request", Access::Guarded),
    ("post_open_shift", Access::Guarded),
    ("remove_open_shift", Access::Guarded),
    ("open_shifts_at", Access::Guarded),
    ("my_open_shifts", Access::Guarded),
    ("ask_shift_swap", Access::Guarded),
    ("answer_shift_swap", Access::Guarded),
    ("decide_shift_swap", Access::Guarded),
    ("cancel_shift_swap", Access::Guarded),
    ("remind_shift_swap", Access::Guarded),
    ("my_shift_swaps", Access::Guarded),
    ("shift_swaps_to_approve", Access::Guarded),
    ("shift_swap_options", Access::Guarded),
    ("check_shifts", Access::Guarded),
    ("add_shifts", Access::Guarded),
    ("confirm_my_week", Access::Guarded),
    ("schedule_confirmations", Access::Guarded),
    ("remind_to_confirm", Access::Guarded),
    ("schedule_rules", Access::Guarded),
    ("set_schedule_rules", Access::Guarded),
    ("my_availability", Access::Guarded),
    ("ask_availability_change", Access::Guarded),
    ("set_availability", Access::Guarded),
    ("availability_to_approve", Access::Guarded),
    ("decide_availability", Access::Guarded),
    ("cancel_availability", Access::Guarded),
    ("remind_availability", Access::Guarded),
    ("availability_at", Access::Guarded),
    ("push_key", Access::Guarded),
    ("push_subscribe", Access::Guarded),
    ("push_unsubscribe", Access::Guarded),
    ("remove_push_device", Access::Guarded),
    ("my_push_devices", Access::Guarded),
    ("test_push", Access::Guarded),
    ("time_fixes_to_approve", Access::Guarded),
    ("decide_time_fix", Access::Guarded),
    ("cancel_time_fix", Access::Guarded),
    ("tag_time", Access::Guarded),
    ("clock_out", Access::Guarded),
    ("clocked_in", Access::Guarded),
    ("place_time", Access::Guarded),
    ("time_timeline", Access::Guarded),
    ("time_timeline_csv", Access::Guarded),
    ("time_team_hours", Access::Guarded),
    ("time_team_hours_csv", Access::Guarded),
    ("time_labor_share", Access::Guarded),
    ("perf_review_areas", Access::Guarded),
    ("set_perf_review_areas", Access::Guarded),
    ("start_perf_review_cycle", Access::Guarded),
    ("perf_review_cycles", Access::Guarded),
    ("perf_review_team", Access::Guarded),
    ("my_perf_reviews", Access::Guarded),
    ("perf_review", Access::Guarded),
    ("save_perf_self_review", Access::Guarded),
    ("save_perf_manager_review", Access::Guarded),
    ("acknowledge_perf_review", Access::Guarded),
    ("fix_time_entry", Access::Guarded),
    ("time_tag_rules", Access::Guarded),
    ("set_time_tag_rule", Access::Guarded),
    ("request_file_upload", Access::Guarded),
    ("request_file_download", Access::Guarded),
    ("my_files", Access::Guarded),
    ("claim_categories", Access::Guarded),
    ("save_claim", Access::Guarded),
    ("submit_claim", Access::Guarded),
    ("delete_claim_draft", Access::Guarded),
    ("get_claim", Access::Guarded),
    ("my_claims", Access::Guarded),
    ("claims_to_review", Access::Guarded),
    ("send_back_claim", Access::Guarded),
    ("approve_claim", Access::Guarded),
    ("home", Access::Guarded),
    ("home_view", Access::Guarded),
    ("set_home_target", Access::Guarded),
    ("home_targets", Access::Guarded),
    ("tasks", Access::Guarded),
    ("task_inbox", Access::Guarded),
    ("add_reminder", Access::Guarded),
    ("decide_task", Access::Guarded),
    ("finish_task", Access::Guarded),
    ("dashboard_widgets", Access::Guarded),
    ("dashboards", Access::Guarded),
    ("dashboard", Access::Guarded),
    ("saved_views", Access::Guarded),
    ("open_saved_view", Access::Guarded),
    ("save_view", Access::Guarded),
    ("delete_saved_view", Access::Guarded),
    ("save_dashboard", Access::Guarded),
    ("archive_dashboard", Access::Guarded),
    ("save_my_dashboard", Access::Guarded),
    ("digest_settings", Access::Guarded),
    ("set_digest_settings", Access::Guarded),
    ("locations_map", Access::Guarded),
    ("set_map_pin", Access::Guarded),
    ("confirm_place_owner", Access::Guarded),
    ("place_today", Access::Guarded),
    ("set_map_provider", Access::Guarded),
    ("work_style", Access::Guarded),
    ("set_work_style", Access::Guarded),
    ("team_by_state", Access::Guarded),
    ("save_client_site", Access::Guarded),
    ("set_client_site_pin", Access::Guarded),
    ("archive_client_site", Access::Guarded),
    ("client_sites", Access::Guarded),
    ("audit_search", Access::Guarded),
    ("search_everything", Access::Guarded),
    ("comments", Access::Guarded),
    ("add_comment", Access::Guarded),
    ("set_freeze", Access::Guarded),
    ("freeze_by_controller", Access::Controller),
    ("set_call_limits", Access::Controller),
    ("metrics", Access::Guarded),
    ("invariants", Access::Controller),
    ("retention", Access::Guarded),
    ("set_retention", Access::Guarded),
    ("session_lengths", Access::Guarded),
    ("set_session_length", Access::Guarded),
    ("hosting_health", Access::Guarded),
    ("cycle_topup", Access::Guarded),
    ("save_cycle_topup", Access::Guarded),
    ("backups", Access::Guarded),
    ("set_export_key", Access::Guarded),
    ("start_export", Access::Guarded),
    ("export_chunk", Access::Guarded),
    ("finish_export", Access::Guarded),
    // The owner's nightly export script (decision 0029 #3, #227).
    ("start_export_by_controller", Access::Controller),
    ("export_chunk_by_controller", Access::Controller),
    ("finish_export_by_controller", Access::Controller),
    ("sensitive_public_key", Access::SignedIn),
    ("sensitive_key", Access::Guarded),
    ("person_sensitive", Access::Guarded),
    ("save_person_sensitive", Access::Guarded),
    ("rotate_hr_key", Access::Guarded),
    ("stale_sensitive", Access::Guarded),
    ("hr_key_version", Access::Guarded),
    ("reseal_person_sensitive", Access::Guarded),
    ("list_vendors", Access::Guarded),
    ("save_vendor", Access::Guarded),
    ("create_bill", Access::Guarded),
    ("update_bill", Access::Guarded),
    ("submit_bill", Access::Guarded),
    ("void_bill", Access::Guarded),
    ("approve_bill", Access::Guarded),
    ("record_bill_payment", Access::Guarded),
    ("get_bill", Access::Guarded),
    ("list_bills", Access::Guarded),
    ("save_bill_repeat", Access::Guarded),
    ("list_bill_repeats", Access::Guarded),
    ("set_bill_repeat_state", Access::Guarded),
    ("bill_aging", Access::Guarded),
    ("redeem_file_ticket", Access::FilesCanister),
    ("file_stored", Access::FilesCanister),
    ("gateway_call", Access::AssistantGateway),
    ("gateway_doc", Access::Public),
    ("outside_assistant", Access::Guarded),
    ("set_outside_assistant", Access::Guarded),
    ("my_timesheet_week", Access::Guarded),
    ("submit_timesheet", Access::Guarded),
    ("timesheets_to_approve", Access::Guarded),
    ("place_timesheets", Access::Guarded),
    ("decide_timesheet", Access::Guarded),
    ("request_time_off", Access::Guarded),
    ("my_time_off_requests", Access::Guarded),
    ("cancel_time_off_request", Access::Guarded),
    ("time_off_requests_to_decide", Access::Guarded),
    ("decide_time_off_request", Access::Guarded),
    ("reopen_timesheet", Access::Guarded),
    ("list_loans", Access::Guarded),
    ("save_loan", Access::Guarded),
    ("set_loan_terms", Access::Guarded),
    ("archive_loan", Access::Guarded),
    ("past_years_summary", Access::Guarded),
    ("replace_past_years", Access::Guarded),
    ("setup_progress", Access::Guarded),
    ("change_setup_step", Access::Guarded),
    ("list_accounts", Access::Guarded),
    ("create_account", Access::Guarded),
    ("set_bank_ledger_account", Access::Guarded),
    ("archive_account", Access::Guarded),
    ("restore_account", Access::Guarded),
    ("create_journal", Access::Guarded),
    ("create_intercompany", Access::Guarded),
    ("submit_journal", Access::Guarded),
    ("journal_for_review", Access::Guarded),
    ("approve_journal", Access::Guarded),
    ("reject_journal", Access::Guarded),
    ("reverse_journal", Access::Guarded),
    ("get_journal", Access::Guarded),
    ("list_journals", Access::Guarded),
    ("trial_balance", Access::Guarded),
    ("general_ledger", Access::Guarded),
    ("rename_account", Access::Guarded),
    ("report_scopes", Access::Guarded),
    ("statement", Access::Guarded),
    ("insights", Access::Guarded),
    ("list_clients", Access::Guarded),
    ("save_client", Access::Guarded),
    ("set_client_retainer", Access::Guarded),
    ("client_retainer", Access::Guarded),
    ("set_client_retainer_state", Access::Guarded),
    ("list_invoices", Access::Guarded),
    ("get_invoice", Access::Guarded),
    ("create_invoice", Access::Guarded),
    ("draft_invoice_from_time", Access::Guarded),
    ("update_invoice_draft", Access::Guarded),
    ("void_invoice_draft", Access::Guarded),
    ("send_invoice", Access::Guarded),
    ("record_invoice_payment", Access::Guarded),
    ("credit_invoice", Access::Guarded),
    ("decide_invoice_credit", Access::Guarded),
    ("send_invoice_reminder", Access::Guarded),
    ("invoice_aging", Access::Guarded),
    ("view_shared_invoice", Access::LinkHolder),
    ("open_shared_invoice", Access::InvoiceLink),
    ("replace_invoice_link", Access::Guarded),
    ("revoke_invoice_link", Access::Guarded),
    ("attach_file", Access::Guarded),
    ("detach_file", Access::Guarded),
    ("list_attachments", Access::Guarded),
    ("company_files", Access::Guarded),
    ("create_share_link", Access::Guarded),
    ("revoke_share_link", Access::Guarded),
    ("list_share_links", Access::Guarded),
    ("share_link_log", Access::Guarded),
    ("list_report_versions", Access::Guarded),
    ("get_report_version", Access::Guarded),
    ("sales_tax_report", Access::Guarded),
    ("cpa_package", Access::Guarded),
    ("view_shared_files", Access::LinkHolder),
    ("download_shared_file", Access::LinkHolder),
    ("list_periods", Access::Guarded),
    ("close_checklist", Access::Guarded),
    ("set_close_check", Access::Guarded),
    ("soft_close_period", Access::Guarded),
    ("undo_soft_close", Access::Guarded),
    ("hard_close_period", Access::Guarded),
    ("request_period_reopen", Access::Guarded),
    ("decide_period_reopen", Access::Guarded),
    ("cancel_period_reopen", Access::Guarded),
    ("enter_opening_balances", Access::Guarded),
    ("list_integrations", Access::Guarded),
    ("connect_integration", Access::Guarded),
    ("test_integration", Access::Guarded),
    ("disconnect_integration", Access::Guarded),
    ("set_owner_alert_address", Access::Guarded),
    ("create_invite", Access::Guarded),
    ("approve_invite", Access::Guarded),
    ("revoke_invite", Access::Guarded),
    ("check_bulk_invites", Access::Guarded),
    ("send_bulk_invites", Access::Guarded),
    ("list_invites", Access::Guarded),
    ("ownership_handover", Access::Guarded),
    ("handover_candidates", Access::Guarded),
    ("start_ownership_handover", Access::Guarded),
    ("accept_ownership_handover", Access::Guarded),
    ("cancel_ownership_handover", Access::Guarded),
    ("offer_co_ownership", Access::Guarded),
    ("owners_overview", Access::Guarded),
    ("start_owner_removal", Access::Guarded),
    ("cancel_owner_removal", Access::Guarded),
    ("object_to_owner_removal", Access::Guarded),
    ("start_admin_removal", Access::Guarded),
    ("step_down_admin", Access::Guarded),
    // A new hire confirms their email before day one (#592, board 92).
    ("my_email_status", Access::NewHire),
    ("send_email_confirmation", Access::NewHire),
    ("confirm_email", Access::NewHire),
    ("start_sign_in_move", Access::Guarded),
    ("redeem_sign_in_move", Access::Invite),
    ("held_sign_in_moves", Access::Guarded),
    ("let_in_sign_in_move", Access::Guarded),
    ("redeem_invite", Access::Invite),
    ("list_bank_accounts", Access::Guarded),
    ("save_bank_account", Access::Guarded),
    ("assign_bank_account_unit", Access::Guarded),
    ("archive_bank_account", Access::Guarded),
    ("save_bank_mapping", Access::Guarded),
    ("start_bank_import", Access::Guarded),
    ("import_bank_batch", Access::Guarded),
    ("list_bank_lines", Access::Guarded),
    ("list_pos_connections", Access::Guarded),
    ("save_pos_connection", Access::Guarded),
    ("remove_pos_connection", Access::Guarded),
    ("list_square_locations", Access::Guarded),
    ("list_pos_items", Access::Guarded),
    ("set_pos_item_line", Access::Guarded),
    ("list_sales_days", Access::Guarded),
    ("list_sales_range", Access::Guarded),
    ("import_pos_file", Access::Guarded),
    ("list_bank_feeds", Access::Guarded),
    ("list_simplefin_accounts", Access::Guarded),
    ("list_feed_accounts", Access::Guarded),
    ("assign_feed_account", Access::Guarded),
    ("list_plaid_accounts", Access::Guarded),
    ("list_plaid_banks", Access::Guarded),
    ("plaid_link_token", Access::Guarded),
    ("connect_plaid_bank", Access::Guarded),
    ("remove_plaid_bank", Access::Guarded),
    ("link_bank_feed", Access::Guarded),
    ("unlink_bank_feed", Access::Guarded),
    ("bank_line_detail", Access::Guarded),
    ("match_bank_line", Access::Guarded),
    ("bank_reconcile_work", Access::Guarded),
    ("tick_bank_reconcile", Access::Guarded),
    ("preview_record_money", Access::Guarded),
    ("record_money", Access::Guarded),
    ("match_bank_line_with", Access::Guarded),
    ("bank_inbox_guesses", Access::Guarded),
    ("confirm_sure_bank_lines", Access::Guarded),
    ("bank_done_by_itself", Access::Guarded),
    ("categorize_bank_line", Access::Guarded),
    ("exclude_bank_line", Access::Guarded),
    ("undo_bank_line", Access::Guarded),
    ("bank_transfer_candidates", Access::Guarded),
    ("match_bank_transfer", Access::Guarded),
    ("file_bank_line_in_transit", Access::Guarded),
    ("record_bank_check", Access::Guarded),
    ("list_bank_checks", Access::Guarded),
    ("void_bank_check", Access::Guarded),
    ("list_bank_rules", Access::Guarded),
    ("bank_rule_suggestions", Access::Guarded),
    ("accept_bank_rule_suggestion", Access::Guarded),
    ("dismiss_bank_rule_suggestion", Access::Guarded),
    ("save_bank_rule", Access::Guarded),
    ("approve_bank_rule", Access::Guarded),
    ("cancel_bank_ledger_change", Access::Guarded),
    ("bank_reconciliation", Access::Guarded),
    ("prepare_bank_reconciliation", Access::Guarded),
    ("sign_off_bank_reconciliation", Access::Guarded),
    ("pos_file_mapping", Access::Guarded),
    ("save_pos_file_mapping", Access::Guarded),
    ("list_cash_drawers", Access::Guarded),
    ("save_cash_drawer", Access::Guarded),
    ("cash_drawer_day", Access::Guarded),
    ("add_cash_paid_out", Access::Guarded),
    ("close_cash_drawer", Access::Guarded),
    ("cash_closes_to_review", Access::Guarded),
    ("review_cash_close", Access::Guarded),
    ("reopen_cash_close", Access::Guarded),
    ("list_petty_cash", Access::Guarded),
    ("open_petty_cash", Access::Guarded),
    ("petty_cash_fund", Access::Guarded),
    ("add_petty_cash_purchase", Access::Guarded),
    ("top_up_petty_cash", Access::Guarded),
    ("count_petty_cash", Access::Guarded),
    ("review_petty_cash_count", Access::Guarded),
    ("list_customers", Access::Guarded),
    ("get_customer", Access::Guarded),
    ("open_customer_contact", Access::Guarded),
    ("find_customers_by_contact", Access::Guarded),
    ("save_customer", Access::Guarded),
    ("export_customer", Access::Guarded),
    ("customer_loyalty", Access::Guarded),
    ("export_at_risk_customers", Access::Guarded),
    ("ask", Access::Guarded),
    ("ask_steps", Access::Guarded),
    ("rate_ask_answer", Access::Guarded),
    ("month_review_to_write", Access::Guarded),
    ("write_month_review", Access::Guarded),
    ("month_reviews", Access::Guarded),
    ("month_review_pdf", Access::Guarded),
    ("draft_claim_from_receipt", Access::Guarded),
    ("assistant_overview", Access::Guarded),
    ("set_assistant_settings", Access::Guarded),
    ("erase_customer", Access::Guarded),
    ("customer_consent_history", Access::Guarded),
    ("set_customer_consent", Access::Guarded),
    ("payroll_overview", Access::Guarded),
    ("payroll_dashboard", Access::Guarded),
    ("set_pay_schedule", Access::Guarded),
    ("approve_pay_period", Access::Guarded),
    ("payroll_export_people", Access::Guarded),
    ("set_payroll_provider_id", Access::Guarded),
    ("add_time_off", Access::Guarded),
    ("pay_methods", Access::Guarded),
    ("set_pay_method", Access::Guarded),
    ("cancel_pay_method", Access::Guarded),
    ("my_cash_receipts", Access::NewHire),
    ("cash_receipts", Access::Guarded),
    ("sign_cash_receipt", Access::NewHire),
    ("sign_cash_receipt_on_paper", Access::Guarded),
    ("payroll_pay_details", Access::Guarded),
    ("remove_time_off", Access::Guarded),
    ("export_pay_period", Access::Guarded),
    ("mark_pay_period_submitted", Access::Guarded),
    ("import_payroll_register", Access::Guarded),
    ("payroll_register_import", Access::Guarded),
    ("post_payroll_register", Access::Guarded),
    ("my_pay_stubs", Access::NewHire),
    ("person_pay_stubs", Access::Guarded),
];

/// Benchmark methods (the `bench` feature only; never in a release build).
#[cfg(feature = "bench")]
pub const BENCH_METHODS: &[(&str, Access)] = &[
    ("bench_seed_steps", Access::Public),
    ("bench_seed", Access::Controller),
    ("bench_run", Access::Controller),
];
#[cfg(not(feature = "bench"))]
pub const BENCH_METHODS: &[(&str, Access)] = &[];

/// Staging-only methods (the `staging-tools` feature, decision 0087; never in a
/// release, and not in the Candid file).
#[cfg(feature = "staging-tools")]
pub const STAGING_METHODS: &[(&str, Access)] = &[
    ("staging_make_owner", Access::Controller),
    ("staging_create_assistant", Access::Controller),
];
#[cfg(not(feature = "staging-tools"))]
pub const STAGING_METHODS: &[(&str, Access)] = &[];

/// Query methods (#454). Called as an update by anyone but a controller,
/// one is dropped in `inspect_message`: the reply is the same, the canister
/// would pay for it. Must match the Candid file (test in lib.rs).
pub const QUERIES: &[&str] = &[
    "held_sign_in_moves",
    "my_shift_swaps",
    "shift_swaps_to_approve",
    "shift_swap_options",
    "check_shifts",
    "schedule_confirmations",
    "schedule_rules",
    "my_availability",
    "availability_to_approve",
    "availability_at",
    "gateway_doc",
    "outside_assistant",
    "my_shift_requests",
    "shift_requests_to_approve",
    "open_shifts_at",
    "my_open_shifts",
    "access_review",
    "announcement_reach",
    "announcements",
    "ask_steps",
    "assistant_overview",
    "audit_search",
    "backups",
    "bank_line_detail",
    "bank_reconcile_work",
    "preview_record_money",
    "bank_inbox_guesses",
    "bank_done_by_itself",
    "bank_reconciliation",
    "bank_rule_suggestions",
    "bank_transfer_candidates",
    "bill_aging",
    "bookkeeping_checks",
    "budget",
    "budget_versions",
    "budget_vs_actual",
    "cash_closes_to_review",
    "cash_drawer_day",
    "cash_forecast",
    "cash_receipts",
    "claim_categories",
    "client_retainer",
    "client_sites",
    "clock_check_settings",
    "clock_rules",
    "clocked_in",
    "close_checklist",
    "code_requirements",
    "comments",
    "company_budget",
    "company_files",
    "compare_group",
    "customer_consent_history",
    "customer_loyalty",
    "cycle_topup",
    "dashboard",
    "dashboard_widgets",
    "dashboards",
    "digest_settings",
    "directive_recipients",
    "directives",
    "export_chunk",
    "export_chunk_by_controller",
    "general_ledger",
    "get_bill",
    "get_claim",
    "get_customer",
    "get_invoice",
    "get_journal",
    "get_person",
    "get_report_version",
    "groups",
    "handover_candidates",
    "health",
    "held_items",
    "hire_requests",
    "home_targets",
    "home_view",
    "hosting_health",
    "hr_checklists",
    "hr_docs",
    "hr_key_version",
    "hr_template",
    "insights",
    "invariants",
    "invoice_aging",
    "job_change_band",
    "joining_leaving",
    "license_types",
    "licenses",
    "list_accounts",
    "list_approval_limits",
    "list_attachments",
    "list_bank_accounts",
    "list_bank_checks",
    "list_bank_feeds",
    "list_bank_lines",
    "list_bank_rules",
    "list_bill_repeats",
    "list_cash_drawers",
    "list_catalogs",
    "list_clients",
    "list_customers",
    "list_grants",
    "list_integrations",
    "list_invites",
    "list_invoices",
    "list_journals",
    "list_loans",
    "list_nodes",
    "list_pending_grants",
    "list_people",
    "list_periods",
    "list_petty_cash",
    "list_plaid_accounts",
    "list_plaid_banks",
    "list_pos_connections",
    "list_pos_items",
    "list_report_versions",
    "list_roles",
    "list_sales_days",
    "list_sales_range",
    "list_share_links",
    "list_vendors",
    "locations_map",
    "metrics",
    "month_review_to_write",
    "month_reviews",
    "my_announcements",
    "my_cash_receipts",
    "my_claims",
    "my_code_status",
    "my_email_status",
    "my_files",
    "my_holdings",
    "my_hr_docs",
    "my_licenses",
    "my_onboarding",
    "my_pay_stubs",
    "my_perf_reviews",
    "my_pins",
    "my_profile",
    "my_push_devices",
    "my_schedule",
    "my_time",
    "my_time_fixes",
    "my_time_off_requests",
    "my_timesheet_week",
    "my_training",
    "open_saved_view",
    "owners_overview",
    "ownership_handover",
    "past_years_summary",
    "pay_methods",
    "payroll_dashboard",
    "payroll_export_people",
    "payroll_overview",
    "payroll_register_import",
    "perf_review_areas",
    "perf_review_cycles",
    "perf_review_team",
    "person_history",
    "person_holdings",
    "person_hr_docs",
    "person_identity_link",
    "person_job_changes",
    "person_moves",
    "petty_cash_fund",
    "place_time",
    "place_timesheets",
    "place_today",
    "pos_file_mapping",
    "preview_move",
    "report_scopes",
    "retention",
    "review",
    "review_template",
    "reviews",
    "run_scenario",
    "sales_tax_report",
    "saved_views",
    "scenarios",
    "schedule_week",
    "search_everything",
    "session_lengths",
    "setup_progress",
    "share_link_log",
    "stale_sensitive",
    "statement",
    "task_inbox",
    "team_by_state",
    "time_fixes_to_approve",
    "time_labor_share",
    "time_off_requests_to_decide",
    "time_tag_rules",
    "time_team_hours",
    "time_timeline",
    "time_zones",
    "training_copy",
    "training_places",
    "training_program",
    "training_programs",
    "training_progress",
    "training_publish_preview",
    "training_reach",
    "training_templates",
    "trial_balance",
    "view_shared_files",
    "view_shared_invoice",
    "waiting_budgets",
    "waiting_job_changes",
    "whoami",
    "work_style",
];

pub fn access_of(method: &str) -> Option<Access> {
    METHODS
        .iter()
        .chain(BENCH_METHODS)
        .chain(STAGING_METHODS)
        .find(|(m, _)| *m == method)
        .map(|(_, a)| *a)
}

/// The caller and the time.
pub fn ctx() -> Ctx {
    #[cfg(target_arch = "wasm32")]
    {
        // The app addresses (#193) are read only when a link is checked
        // (`set_app_origins_source` in init and post_upgrade), not on every call.
        Ctx {
            actor: ic_cdk::api::msg_caller().to_text(),
            now_ns: ic_cdk::api::time(),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ctx {
            actor: access::ANONYMOUS.to_string(),
            now_ns: 0,
        }
    }
}

fn reject_anonymous(method: &str, ctx: &Ctx) -> ApiResult<()> {
    if !is_person(&ctx.actor) {
        return Err(ApiError::Denied(format!("{method} needs a signed-in user")));
    }
    Ok(())
}

/// Counts a person's update against their limits (#453); refuses it past
/// them. Queries, controllers and non-person callers are not counted.
fn count_call(ctx: &Ctx) -> ApiResult<()> {
    if !is_update_call() || !is_person(&ctx.actor) {
        return Ok(());
    }
    #[cfg(target_arch = "wasm32")]
    if ic_cdk::api::is_controller(&ic_cdk::api::msg_caller()) {
        return Ok(());
    }
    crate::call_limits::count(&ctx.actor, ctx.now_ns)
}

/// Counts an update by a caller who isn't signed in against the shared cap for
/// `method` (#454). People are counted by [`count_call`] instead.
pub fn count_open_call(method: &str, ctx: &Ctx) -> ApiResult<()> {
    if !is_update_call() || is_person(&ctx.actor) {
        return Ok(());
    }
    crate::call_limits::count_open(method, ctx.now_ns)
}

/// True for a principal a person signs in with (self-authenticating: Internet
/// Identity and other key-based sign-ins). The anonymous principal, canisters
/// and other kinds are refused on user methods before any work or audit row
/// (#200). Outside Wasm, unit tests run as the anonymous principal.
pub fn is_person(principal: &str) -> bool {
    match Principal::from_text(principal) {
        Ok(p) => {
            let b = p.as_slice();
            b.len() == 29 && b[28] == 0x02
        }
        Err(_) => false,
    }
}

/// Runs the cost filter's checks inside the call, so randomness and other
/// paid calls come only after them (#200): `inspect_message` covers only calls
/// from outside the IC.
pub fn before_cost(method: &str) -> ApiResult<()> {
    #[cfg(target_arch = "wasm32")]
    {
        let caller = ic_cdk::api::msg_caller();
        let text = caller.to_text();
        if !accept_message(
            method,
            &text,
            ic_cdk::api::is_controller(&caller),
            ic_cdk::api::time(),
        ) {
            return Err(ApiError::Denied(format!("{method} is not open to you")));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = method;
    Ok(())
}

/// Update methods that only read (or hand out a download), so they keep
/// working while the owner has frozen the app (#73), plus the switches that
/// lift the freeze. Every other update is refused.
pub const RUNS_WHILE_FROZEN: &[&str] = &[
    "set_freeze",
    "freeze_by_controller",
    "home",
    "tasks",
    "timesheets_to_approve",
    "claims_to_review",
    "list_bills",
    "journal_for_review",
    "request_file_download",
    "redeem_file_ticket",
    "download_shared_file",
    "cpa_package",
    "list_square_locations",
    "open_customer_contact",
    "find_customers_by_contact",
    "export_customer",
    "start_export",
    "finish_export",
    "start_export_by_controller",
    "finish_export_by_controller",
    "sensitive_public_key",
    "sensitive_key",
    "person_sensitive",
];

/// Refuses a change while the app is frozen. Queries never get here.
pub fn refuse_if_frozen(method: &str) -> ApiResult<()> {
    if RUNS_WHILE_FROZEN.contains(&method) {
        return Ok(());
    }
    if db::with_conn(|c| bos_core::ops::is_frozen(c)) {
        return Err(ApiError::Invalid(bos_core::ops::FROZEN.into()));
    }
    Ok(())
}

/// True in an update call (and in tests); false in a query.
fn is_update_call() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        ic_cdk::api::in_replicated_execution()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        true
    }
}

/// A guarded change: one transaction; a denial is rolled back, then audited.
pub fn update<R>(
    method: &str,
    node: Option<i64>,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert!(
        matches!(access_of(method), Some(Access::Guarded | Access::NewHire)),
        "{method}"
    );
    let ctx = ctx();
    reject_anonymous(method, &ctx)?;
    count_call(&ctx)?;
    refuse_if_frozen(method)?;
    let high_risk = HIGH_RISK.contains(&method);
    let r = db::with_conn(|c| {
        match bos_core::with_tx(c, |tx| {
            if high_risk {
                bos_core::mfa::check_step_up(tx, &ctx)?;
            }
            f(tx, &ctx)
        }) {
            Ok(r) => Ok(r),
            Err(e @ bos_core::CoreError::Denied(_)) => {
                access::audit_denied(c, &ctx, method, node);
                Err(e.into())
            }
            Err(e) => Err(e.into()),
        }
    });
    if is_update_call() {
        crate::stats::record(method, r.is_ok(), crate::stats::instructions());
    }
    r
}

/// A guarded change that is safe to retry (#456): with a request key, the same
/// person sending the same request again within 24 hours gets the first reply
/// and nothing is saved twice. `request` is the call's arguments as Candid, so
/// a different request under the same key is a new save. Without a key it is
/// [`update`].
pub fn update_once<R: candid::CandidType + serde::de::DeserializeOwned>(
    method: &str,
    node: Option<i64>,
    key: Option<&str>,
    request: &[u8],
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    use sha2::Digest;
    let Some(key) = key else {
        return update(method, node, f);
    };
    let digest = sha2::Sha256::digest(request).to_vec();
    let lost = |_| bos_core::CoreError::Invalid("the saved reply could not be read".into());
    update(method, node, |tx, ctx| {
        let keys = bos_core::request_keys::replay(tx, ctx, key, method, &digest)?;
        if let Some(reply) = keys {
            return candid::decode_one(&reply).map_err(lost);
        }
        let r = f(tx, ctx)?;
        let reply = candid::encode_one(&r).map_err(lost)?;
        bos_core::request_keys::remember(tx, ctx, key, method, &digest, &reply)?;
        Ok(r)
    })
}

/// A guarded read. Queries can't store anything, so denied reads are refused but
/// not audited; reads that must be logged (contact details, salaries) are updates.
pub fn query<R>(method: &str, f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>) -> ApiResult<R> {
    debug_assert!(
        matches!(access_of(method), Some(Access::Guarded | Access::NewHire)),
        "{method}"
    );
    let ctx = ctx();
    reject_anonymous(method, &ctx)?;
    db::with_conn(|c| f(c, &ctx).map_err(Into::into))
}

/// A read of the caller's own data.
pub fn signed_in<R>(
    method: &str,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::SignedIn), "{method}");
    let ctx = ctx();
    reject_anonymous(method, &ctx)?;
    count_call(&ctx)?;
    if is_update_call() {
        refuse_if_frozen(method)?;
    }
    db::with_conn(|c| f(c, &ctx).map_err(Into::into))
}

/// Data anyone may read: fixed lists, no organization data.
pub fn public<R>(method: &str, f: impl FnOnce() -> R) -> R {
    debug_assert_eq!(access_of(method), Some(Access::Public), "{method}");
    f()
}

/// A read for whoever holds a private link (anonymous callers included). The core
/// finds the record by the code's hash; a wrong code reads like a missing one.
pub fn link_holder<R>(method: &str, f: impl FnOnce(&Connection) -> CoreResult<R>) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::LinkHolder), "{method}");
    db::with_conn(|c| f(c).map_err(Into::into))
}

/// Opening a client's invoice link (#212): anyone, signed in or not, one
/// transaction, so the view is recorded with the read.
pub fn invoice_link<R>(
    method: &str,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::InvoiceLink), "{method}");
    let ctx = ctx();
    count_call(&ctx)?;
    count_open_call(method, &ctx)?;
    refuse_if_frozen(method)?;
    db::with_conn(|c| bos_core::with_tx(c, |tx| f(tx, &ctx)).map_err(Into::into))
}

/// A change for whoever holds a private link, signed in (any Internet Identity,
/// no grant needed): one transaction. Used for share-link downloads (#80).
pub fn link_holder_update<R>(
    method: &str,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::LinkHolder), "{method}");
    let ctx = ctx();
    reject_anonymous(method, &ctx)?;
    count_call(&ctx)?;
    refuse_if_frozen(method)?;
    db::with_conn(|c| bos_core::with_tx(c, |tx| f(tx, &ctx)).map_err(Into::into))
}

/// Redeems an invite: any signed-in caller, one transaction. The code is the
/// credential, so a wrong code is refused by the core like any invalid request.
pub fn invite<R>(method: &str, f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::Invite), "{method}");
    let ctx = ctx();
    reject_anonymous(method, &ctx)?;
    count_call(&ctx)?;
    refuse_if_frozen(method)?;
    db::with_conn(|c| bos_core::with_tx(c, |tx| f(tx, &ctx)).map_err(Into::into))
}

/// Counts a failed invite redemption for the caller, after the failed
/// transaction rolled back (rate limit, #71).
pub fn invite_failed() {
    let ctx = ctx();
    db::with_conn(|c| {
        let _ = bos_core::invitations::record_failure(c, &ctx.actor, ctx.now_ns);
    });
}

/// Audits a refused redemption by the wrong account (#394), after the refused
/// call rolled back.
pub fn invite_refused(code: &str) {
    let ctx = ctx();
    db::with_conn(|c| {
        let _ = bos_core::invitations::record_refusal(c, &ctx, code);
    });
}

/// The attribute bundle attached to this call (#394), if Internet Identity
/// signed it. A bundle from any other signer is refused.
pub fn attribute_bundle() -> ApiResult<Option<Vec<u8>>> {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(signer) = ic_cdk::api::msg_caller_info_signer() else {
            return Ok(None);
        };
        if signer.to_text() != crate::attributes::INTERNET_IDENTITY {
            return Err(ApiError::Denied(
                "sign-in details from an unknown signer".into(),
            ));
        }
        Ok(Some(ic_cdk::api::msg_caller_info_data()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(None)
    }
}

/// Refuses a caller who isn't a controller, before an async method does any work
/// (such as asking for randomness). The method still runs its change through
/// [`controller`], which checks again.
pub fn require_controller(method: &str) -> ApiResult<()> {
    debug_assert_eq!(access_of(method), Some(Access::Controller), "{method}");
    #[cfg(target_arch = "wasm32")]
    if !ic_cdk::api::is_controller(&ic_cdk::api::msg_caller()) {
        let ctx = ctx();
        db::with_conn(|c| access::audit_denied(c, &ctx, method, None));
        return Err(ApiError::Denied(format!(
            "{method} is for canister controllers"
        )));
    }
    Ok(())
}

/// A read only canister controllers may make. A query can't keep an audit
/// entry, so a refusal is only returned.
pub fn controller_query<R>(
    method: &str,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::Controller), "{method}");
    #[cfg(target_arch = "wasm32")]
    if !ic_cdk::api::is_controller(&ic_cdk::api::msg_caller()) {
        return Err(ApiError::Denied(format!(
            "{method} is for canister controllers"
        )));
    }
    let ctx = ctx();
    db::with_conn(|c| f(c, &ctx).map_err(Into::into))
}

/// A change only canister controllers may make.
pub fn controller<R>(
    method: &str,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::Controller), "{method}");
    let ctx = ctx();
    #[cfg(target_arch = "wasm32")]
    if !ic_cdk::api::is_controller(&ic_cdk::api::msg_caller()) {
        // inspect_message doesn't run for calls from other canisters, so this
        // can be reached: record it like any denied change.
        db::with_conn(|c| access::audit_denied(c, &ctx, method, None));
        return Err(ApiError::Denied(format!(
            "{method} is for canister controllers"
        )));
    }
    // A controller read (a query) is never refused for the freeze.
    if is_update_call() {
        refuse_if_frozen(method)?;
    }
    db::with_conn(|c| bos_core::with_tx(c, |tx| f(tx, &ctx)).map_err(Into::into))
}

/// The files canister of this organization, from the canister environment
/// variable icp-cli sets on every canister it deploys.
pub fn files_canister() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let name = "PUBLIC_CANISTER_ID:files";
        ic_cdk::api::env_var_name_exists(name).then(|| ic_cdk::api::env_var_value(name))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// This install's own app addresses, from the frontend canister's id that
/// icp-cli sets on every canister it deploys (#193). Emailed links may point only
/// here. Empty when no frontend is known (a local replica).
pub fn app_origins() -> Vec<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let name = "PUBLIC_CANISTER_ID:frontend";
        if ic_cdk::api::env_var_name_exists(name) {
            let id = ic_cdk::api::env_var_value(name);
            return vec![
                format!("https://{id}.icp0.io"),
                format!("https://{id}.ic0.app"),
            ];
        }
        Vec::new()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Vec::new()
    }
}

/// Where Face ID for clock-in may be set up and used (#444): this install's app
/// addresses, plus `BOS_TEST_ORIGIN` when set. Only the local browser tests set
/// it (`e2e_replica`, `http://localhost:4173`); real installs never do.
pub fn passkey_origins() -> Vec<String> {
    #[allow(unused_mut)]
    let mut origins = app_origins();
    #[cfg(target_arch = "wasm32")]
    {
        let name = "BOS_TEST_ORIGIN";
        if ic_cdk::api::env_var_name_exists(name) {
            origins.push(ic_cdk::api::env_var_value(name));
        }
    }
    origins
}

/// A change only this organization's files canister may make (#79).
pub fn files<R>(method: &str, f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>) -> ApiResult<R> {
    debug_assert_eq!(access_of(method), Some(Access::FilesCanister), "{method}");
    let ctx = ctx();
    if files_canister().as_deref() != Some(ctx.actor.as_str()) {
        db::with_conn(|c| access::audit_denied(c, &ctx, method, None));
        return Err(ApiError::Denied(format!(
            "{method} is for this organization's files canister"
        )));
    }
    refuse_if_frozen(method)?;
    db::with_conn(|c| bos_core::with_tx(c, |tx| f(tx, &ctx)).map_err(Into::into))
}

/// This install's `assistant` gateway canister (#522), from the id icp-cli sets
/// on every canister it deploys. None until the gateway exists on a network, so
/// `gateway_call` refuses everyone there.
pub fn assistant_gateway() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let name = "PUBLIC_CANISTER_ID:assistant";
        ic_cdk::api::env_var_name_exists(name).then(|| ic_cdk::api::env_var_value(name))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// A call the gateway forwards for `person` (#522). Only the gateway may make it;
/// the core runs as `person`, so their grants decide. Denials are audited under
/// the person.
pub fn gateway<R>(
    method: &str,
    person: Principal,
    f: impl FnOnce(&Connection, &Ctx) -> CoreResult<R>,
) -> ApiResult<R> {
    debug_assert_eq!(
        access_of(method),
        Some(Access::AssistantGateway),
        "{method}"
    );
    let caller = ctx();
    if assistant_gateway().as_deref() != Some(caller.actor.as_str()) {
        db::with_conn(|c| access::audit_denied(c, &caller, method, None));
        return Err(ApiError::Denied(format!(
            "{method} is for this install's assistant gateway"
        )));
    }
    let ctx = Ctx {
        actor: person.to_text(),
        now_ns: caller.now_ns,
    };
    reject_anonymous(method, &ctx)?;
    count_call(&ctx)?;
    refuse_if_frozen(method)?;
    let r = db::with_conn(|c| match bos_core::with_tx(c, |tx| f(tx, &ctx)) {
        Ok(r) => Ok(r),
        Err(e @ bos_core::CoreError::Denied(_)) => {
            access::audit_denied(c, &ctx, method, None);
            Err(e.into())
        }
        Err(e) => Err(e.into()),
    });
    if is_update_call() {
        crate::stats::record(method, r.is_ok(), crate::stats::instructions());
    }
    r
}

/// Cost filter for update calls (not a security check): drop calls from the
/// anonymous principal and from principals with no grant before they cost cycles.
pub fn accept_message(method: &str, caller: &str, caller_is_controller: bool, now_ns: u64) -> bool {
    // Well past their limits (#453): dropped for free; just past them, the
    // call is let in and refused with a readable message.
    if !caller_is_controller && is_person(caller) && !crate::call_limits::admits(caller, now_ns) {
        return false;
    }
    // A query called as an update returns the same reply but the canister
    // pays for it (#454). `health` too since the scripts read it as a query
    // (#463); controllers may still call any of them as an update.
    if QUERIES.contains(&method) && !caller_is_controller {
        return false;
    }
    match access_of(method) {
        None => false,
        // The sign-in start is the one open update: callers not signed in
        // share a cap a minute (#454).
        Some(Access::Public) if method == "_internet_identity_sign_in_start" => {
            is_person(caller) || crate::call_limits::admits_open(method, now_ns)
        }
        Some(Access::Public) => true,
        // Link holders sign in for downloads (#80); queries never get here.
        Some(Access::LinkHolder) => is_person(caller),
        // The client has no account; the core reads a wrong code like a missing
        // one. Callers not signed in share a cap a minute (#454); `inspect_message`
        // also drops codes that open nothing.
        Some(Access::InvoiceLink) => {
            is_person(caller) || crate::call_limits::admits_open(method, now_ns)
        }
        Some(Access::Controller) => caller_is_controller,
        // Only while there is an invite to redeem.
        // Owner invite: only while one can be redeemed. Sign-in moves: while one
        // is open. Staff invites: once any
        // exists, so a used or expired link still gets its clear message (the
        // core rate-limits wrong codes per caller).
        Some(Access::Invite) => {
            is_person(caller)
                && db::with_conn(|c| {
                    if method == "redeem_invite" || method == "_internet_identity_sign_in_finish" {
                        bos_core::invitations::any(c).unwrap_or(false)
                    } else if method == "redeem_sign_in_move" {
                        bos_core::signin_move::any_open(c, now_ns).unwrap_or(false)
                    } else {
                        bos_core::invite::is_open(c, now_ns).unwrap_or(false)
                    }
                })
        }
        // Called by the files canister, never by a person.
        Some(Access::FilesCanister) => false,
        // Called by the gateway canister, never by a person.
        Some(Access::AssistantGateway) => false,
        Some(Access::NewHire) => {
            is_person(caller)
                && db::with_conn(|c| {
                    bos_core::hiring::has_current_or_future_grant(c, caller, now_ns)
                        .unwrap_or(false)
                })
        }
        Some(Access::SignedIn | Access::Guarded) => {
            is_person(caller)
                && db::with_conn(|c| {
                    access::active_grants(c, caller, now_ns)
                        .map(|g| !g.is_empty())
                        .unwrap_or(false)
                        || (OWNER_OFFER_STEPS.contains(&method)
                            && bos_core::handover::offered_to(c, caller, now_ns).unwrap_or(false))
                })
        }
    }
}

/// What someone invited as an owner (decision 0095) does before they hold any
/// access: set up an authenticator, then accept or decline the owner offer
/// that names them. The core still checks each step.
pub const OWNER_OFFER_STEPS: &[&str] = &[
    "finish_code_setup",
    "confirm_code",
    "accept_ownership_handover",
    "cancel_ownership_handover",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// 0095: someone invited as an owner holds no access yet, but may set up
    /// an authenticator and accept the offer that names them; nothing else.
    #[test]
    fn a_person_offered_ownership_reaches_only_the_offer_steps() {
        let now = 5_000_000_000_000u64;
        crate::db::migrate(now);
        let invited = Principal::self_authenticating(b"invited owner key").to_text();
        let other = Principal::self_authenticating(b"someone else key").to_text();
        crate::db::with_conn(|c| {
            c.execute(
                "INSERT INTO ownership_handover
                     (from_principal, to_principal, keep_as, status, started_at_ns, offer_ends_ns)
                 VALUES ('owner-principal', ?1, 'owner', 'offered', ?2, ?3)",
                (&invited, now as i64, (now + 1_000_000_000_000) as i64),
            )
            .unwrap();
        });
        for step in OWNER_OFFER_STEPS {
            assert_eq!(access_of(step), Some(Access::Guarded), "{step}");
            assert!(accept_message(step, &invited, false, now), "{step}");
            assert!(!accept_message(step, &other, false, now), "{step}");
        }
        assert!(!accept_message("save_bill", &invited, false, now));
        assert!(!accept_message("grant_access", &invited, false, now));
        // Once the offer ends, the steps close again.
        assert!(!accept_message(
            "confirm_code",
            &invited,
            false,
            now + 2_000_000_000_000
        ));
    }

    #[test]
    fn only_people_pass_the_user_checks() {
        let person = Principal::self_authenticating(b"someone's public key").to_text();
        assert!(is_person(&person));
        assert!(!is_person(access::ANONYMOUS));
        // A canister id, the management canister and junk are refused.
        assert!(!is_person("ryjl3-tyaaa-aaaaa-aaaba-cai"));
        assert!(!is_person("aaaaa-aa"));
        assert!(!is_person("not a principal"));
        assert!(!accept_message(
            "save_bill",
            "ryjl3-tyaaa-aaaaa-aaaba-cai",
            false,
            0
        ));
        assert!(matches!(
            reject_anonymous(
                "save_bill",
                &Ctx {
                    actor: "ryjl3-tyaaa-aaaaa-aaaba-cai".into(),
                    now_ns: 0
                }
            ),
            Err(ApiError::Denied(_))
        ));
    }

    #[test]
    fn high_risk_methods_are_guarded_updates() {
        for m in HIGH_RISK {
            assert_eq!(access_of(m), Some(Access::Guarded), "{m}");
        }
    }
}
