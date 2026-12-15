// The signed-in person's access and the places they can see.
import { useQuery } from "@tanstack/react-query";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { RoleKey } from "../bindings/organization/enums";

export function useMe() {
  const { api, principal } = useAuth();
  return useQuery({
    queryKey: ["whoami", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.whoami()),
  });
}

export function useNodes(enabled: boolean) {
  const { api, principal } = useAuth();
  return useQuery({
    queryKey: ["nodes", principal],
    enabled: !!api && enabled,
    queryFn: async () => ok(await api!.list_nodes()),
  });
}

/**
 * Owners, admins and waiting removals (decisions 0050, 0051), for owners and
 * admins only. Shared by the menus and Admin, Owner.
 */
export function useOwners(enabled: boolean) {
  const { api, principal } = useAuth();
  return useQuery({
    queryKey: ["owners", principal],
    enabled: !!api && enabled,
    queryFn: async () => ok(await api!.owners_overview()),
    retry: false,
  });
}

/**
 * Admins sit above owners for setup (0051): while the organization has an
 * Admin, an owner who isn't one doesn't see the technical settings. With no
 * Admin, owners see them so the business is never stuck.
 */
export function settingsHiddenFor(roles: readonly RoleKey[], adminCount: number | undefined): boolean {
  return roles.includes(RoleKey.Owner) && !roles.includes(RoleKey.Admin) && (adminCount ?? 0) > 0;
}
