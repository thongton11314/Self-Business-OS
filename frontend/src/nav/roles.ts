import { RoleKey } from "../bindings/organization/organization";

export const ROLE_LABEL: Record<RoleKey, string> = {
  [RoleKey.Owner]: "Owner",
  [RoleKey.Admin]: "Admin",
  [RoleKey.FinanceController]: "Finance controller",
  [RoleKey.Accountant]: "Accountant",
  [RoleKey.HrManager]: "HR manager",
  [RoleKey.LocationManager]: "Location manager",
  [RoleKey.Staff]: "Staff",
  [RoleKey.Cpa]: "CPA",
};

/**
 * Roles a person may hand out (mirrors the canister's delegation rule, which is
 * what actually decides): the owner any role, an admin any but Owner and Admin,
 * a location manager Staff only.
 */
export function assignableRoles(mine: readonly RoleKey[]): RoleKey[] {
  const out = new Set<RoleKey>();
  for (const r of mine) {
    if (r === RoleKey.Owner) Object.values(RoleKey).forEach((x) => out.add(x));
    if (r === RoleKey.Admin)
      Object.values(RoleKey)
        .filter((x) => x !== RoleKey.Owner && x !== RoleKey.Admin)
        .forEach((x) => out.add(x));
    if (r === RoleKey.LocationManager) out.add(RoleKey.Staff);
  }
  return Object.values(RoleKey).filter((r) => out.has(r));
}

/** Oversee-only roles; the owner may use either mode; the rest operate. */
export function modesFor(role: RoleKey): ("Operate" | "Oversee")[] {
  if (role === RoleKey.FinanceController || role === RoleKey.Cpa) return ["Oversee"];
  if (role === RoleKey.Owner) return ["Operate", "Oversee"];
  return ["Operate"];
}

/** Admin and Owner grants wait 24 hours before they start (0003 #9). */
export function isDelayed(role: RoleKey): boolean {
  return role === RoleKey.Owner || role === RoleKey.Admin;
}
