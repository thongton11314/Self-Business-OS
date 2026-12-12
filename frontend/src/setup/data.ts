// The guided setup checklist from the canister, and changes to it.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { SetupChange, SetupStepKey } from "../bindings/organization/organization";

export function useSetup(enabled: boolean) {
  const { api, principal } = useAuth();
  return useQuery({
    queryKey: ["setup", principal],
    enabled: !!api && enabled,
    queryFn: async () => ok(await api!.setup_progress()),
  });
}

export function useChangeStep() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({ step, change }: { step: SetupStepKey; change: SetupChange }) =>
      ok(await api!.change_setup_step(step, change)),
    onSettled: () => qc.invalidateQueries({ queryKey: ["setup", principal] }),
  });
}
