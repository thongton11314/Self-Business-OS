// The organization canister, with the signed-in person's identity.
import type { Identity } from "@icp-sdk/core/agent";
import {
  createActor,
  type ApiError,
  type Organization,
} from "../bindings/organization/organization";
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
  | "list_accounts"
  | "list_bank_accounts"
  | "save_bank_account"
  | "assign_bank_account_unit"
  | "archive_bank_account"
  | "save_bank_mapping"
  | "start_bank_import"
  | "import_bank_batch"
  | "list_bank_lines"
>;

export function organizationApi(identity: Identity): Api {
  const id = organizationCanisterId();
  if (!id) throw new Error("The organization canister id is not configured.");
  return createActor(id, { agentOptions: { identity } });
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
