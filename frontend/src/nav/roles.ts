import { AccessMode, NodeKindKey, RoleKey, type GrantView, type NodeView } from "../bindings/organization/organization";
import { pathToRoot } from "./scope";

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

/** The owner role is given for the whole organization, a location manager at a location (canister rule). */
export function fitsPlace(role: RoleKey, kind: NodeKindKey | undefined): boolean {
  if (role === RoleKey.Owner) return kind === NodeKindKey.Organization;
  if (role === RoleKey.LocationManager) return kind === NodeKindKey.Location;
  return true;
}

/** Roles this person can give at `node` that also fit that kind of place. */
export function grantableAt(grants: readonly GrantView[], nodes: readonly NodeView[], node: bigint): RoleKey[] {
  const kind = nodes.find((n) => n.id === node)?.kind;
  return assignableAt(grants, nodes, node).filter((r) => fitsPlace(r, kind));
}
