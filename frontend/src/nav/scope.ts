// The scope switcher: which part of the organization the screens show.
import type { GrantView, NodeKindKey, NodeView, RoleKey } from "../bindings/organization/organization";

/** Ids from `id` up to the organization, `id` first. */
export function pathToRoot(nodes: readonly NodeView[], id: bigint): bigint[] {
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const out: bigint[] = [];
  let cur = byId.get(id);
  while (cur && !out.includes(cur.id)) {
    out.push(cur.id);
    cur = cur.parent_id === undefined ? undefined : byId.get(cur.parent_id);
  }
  return out;
}

/**
 * Roles that apply when looking at `scope`: grants at the scope or above it
 * (they cover it), and grants below it (the person works somewhere inside it).
 * With no scope picked yet, every grant counts.
 */
export function rolesAt(grants: readonly GrantView[], nodes: readonly NodeView[], scope: bigint | undefined): RoleKey[] {
  const roles = new Set<RoleKey>();
  for (const g of grants) {
    if (scope === undefined || pathToRoot(nodes, scope).includes(g.node_id) || pathToRoot(nodes, g.node_id).includes(scope)) {
      roles.add(g.role);
    }
  }
  return [...roles];
}

/** One entry in the scope switcher: its name, what kind of place it is, and how deep it sits. */
export interface ScopeOption {
  id: bigint;
  label: string;
  name: string;
  kind: NodeKindKey;
  depth: number;
}

/** The scopes to offer: visible, not archived, organization first, then by tree order. */
export function scopeOptions(nodes: readonly NodeView[]): ScopeOption[] {
  const live = nodes.filter((n) => !n.archived);
  const children = new Map<bigint | undefined, NodeView[]>();
  for (const n of live) {
    const parent = live.some((p) => p.id === n.parent_id) ? n.parent_id : undefined;
    children.set(parent, [...(children.get(parent) ?? []), n]);
  }
  const out: ScopeOption[] = [];
  const walk = (parent: bigint | undefined, depth: number) => {
    for (const n of children.get(parent) ?? []) {
      out.push({ id: n.id, label: `${"  ".repeat(depth)}${n.name}`, name: n.name, kind: n.kind, depth });
      walk(n.id, depth + 1);
    }
  };
  walk(undefined, 0);
  return out;
}
