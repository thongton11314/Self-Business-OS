// Role names as people read them, and which roles a person may invite or grant
// (the same delegation rule the canister enforces; the canister has the last word).
import { AccessMode, NodeKindKey, RoleKey } from "../bindings/organization/enums";
import { getLang, translate, type MessageKey } from "../i18n";

/** A role's name in the current language. */
export function roleLabel(r: RoleKey): string {
  return translate(getLang(), `role.${r}` as MessageKey);
}

const ORDER: RoleKey[] = [RoleKey.Staff, RoleKey.LocationManager, RoleKey.Accountant, RoleKey.HrManager, RoleKey.FinanceController, RoleKey.Cpa, RoleKey.Admin, RoleKey.Owner];

/**
 * Roles someone holding `held` may invite people as: Owner any but Owner, Admin
 * all but Owner and Admin, Location manager Staff. Invitations adds Owner and
 * Global Admin by `inviteRoles` (decision 0095).
 */
export function assignableRoles(held: readonly RoleKey[]): RoleKey[] {
  return ORDER.filter(
    (r) =>
      r !== RoleKey.Owner &&
      held.some((h) => {
        if (h === RoleKey.Owner) return true;
        if (h === RoleKey.Admin) return r !== RoleKey.Admin;
        if (h === RoleKey.LocationManager) return r === RoleKey.Staff;
        return false;
      }),
  );
}

/**
 * Roles shown under Role on Invitations (decision 0095): Owner for owners and
 * Global Admins (it runs Add owner for someone new), Global Admin for a Global
 * Admin or, while there is none, an owner, and the rest by `assignableRoles`.
 * The canister checks the same.
 */
export function inviteRoles(held: readonly RoleKey[], adminsExist: boolean): RoleKey[] {
  const owner = held.includes(RoleKey.Owner);
  const admin = held.includes(RoleKey.Admin);
  const rest = assignableRoles(held);
  return ORDER.filter((r) => {
    if (r === RoleKey.Owner) return owner || admin;
    if (r === RoleKey.Admin) return admin || (owner && !adminsExist);
    return rest.includes(r);
  });
}

/** The mode a role is given in: finance controller and CPA oversee; the rest operate. */
export function modeFor(r: RoleKey): AccessMode {
  return r === RoleKey.FinanceController || r === RoleKey.Cpa ? AccessMode.Oversee : AccessMode.Operate;
}

/** Places Staff can be given at: an office or a location, never above (#673). */
export function isStaffPlace(kind: NodeKindKey | undefined): boolean {
  return kind === NodeKindKey.Location || kind === NodeKindKey.HeadOffice || kind === NodeKindKey.HoldingOffice;
}
