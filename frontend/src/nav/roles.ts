import { AccessMode, NodeKindKey, RoleKey } from "../bindings/organization/enums";
import type { GrantView, NodeView } from "../bindings/organization/organization";
import { isStaffPlace } from "./roles-label";
import { pathToRoot } from "./scope";
import { getLang, translate, type MessageKey } from "../i18n";

/** Each role's name in the current language (read when shown, so it follows a
 * language change on the next render). */
export const ROLE_LABEL = Object.defineProperties(
  {} as Record<RoleKey, string>,
  Object.fromEntries(Object.values(RoleKey).map((r) => [r, { enumerable: true, get: () => translate(getLang(), `role.${r}` as MessageKey) }])),
);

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

/**
 * Roles this person may give or take at `node`: from operate-mode grants at the
 * node or above it (access is managed at a place and under it), like the
 * canister's delegation check.
 */
export function assignableAt(grants: readonly GrantView[], nodes: readonly NodeView[], node: bigint): RoleKey[] {
  const covering = pathToRoot(nodes, node);
  const roles = grants.filter((g) => g.mode === AccessMode.Operate && covering.includes(g.node_id)).map((g) => g.role);
  return assignableRoles(roles);
}

/**
 * The owner role is given for the whole organization, a location manager at a
 * location, Staff at an office or location (#673), and a region or district
 * takes oversee roles only (canister rules).
 */
export function fitsPlace(role: RoleKey, kind: NodeKindKey | undefined): boolean {
  if (kind === NodeKindKey.Region || kind === NodeKindKey.District) return role !== RoleKey.Owner && modesFor(role).every((m) => m === AccessMode.Oversee);
  if (role === RoleKey.Owner) return kind === NodeKindKey.Organization;
  if (role === RoleKey.LocationManager) return kind === NodeKindKey.Location;
  if (role === RoleKey.Staff) return isStaffPlace(kind);
  return true;
}

/**
 * Roles this person can give at `node` that also fit that kind of place. Never
 * Owner: a new owner comes in only by the ownership handover (decision 0042).
 */
export function grantableAt(grants: readonly GrantView[], nodes: readonly NodeView[], node: bigint): RoleKey[] {
  const kind = nodes.find((n) => n.id === node)?.kind;
  return assignableAt(grants, nodes, node).filter((r) => r !== RoleKey.Owner && fitsPlace(r, kind));
}
