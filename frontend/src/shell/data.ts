// The signed-in person's access and the places they can see.
import { useQuery } from "@tanstack/react-query";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";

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
