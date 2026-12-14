// Role names as people read them, and which roles a person may invite or grant
// (the same delegation rule the canister enforces; the canister has the last word).
import { AccessMode, RoleKey } from "../bindings/organization/organization";
import { getLang, translate, type MessageKey } from "../i18n";

/** A role's name in the current language. */
export function roleLabel(r: RoleKey): string {
  return translate(getLang(), `role.${r}` as MessageKey);
}

const ORDER: RoleKey[] = [RoleKey.Staff, RoleKey.LocationManager, RoleKey.Accountant, RoleKey.HrManager, RoleKey.FinanceController, RoleKey.Cpa, RoleKey.Admin, RoleKey.Owner];

/** Roles someone holding `held` may hand out: Owner any, Admin all but Owner and Admin, Location manager Staff. */
export function assignableRoles(held: readonly RoleKey[]): RoleKey[] {
  return ORDER.filter((r) =>
    held.some((h) => {
      if (h === RoleKey.Owner) return true;
      if (h === RoleKey.Admin) return r !== RoleKey.Owner && r !== RoleKey.Admin;
      if (h === RoleKey.LocationManager) return r === RoleKey.Staff;
      return false;
    }),
  );
}

/** The mode a role is given in: finance controller and CPA oversee; the rest operate. */
export function modeFor(r: RoleKey): AccessMode {
  return r === RoleKey.FinanceController || r === RoleKey.Cpa ? AccessMode.Oversee : AccessMode.Operate;
}
