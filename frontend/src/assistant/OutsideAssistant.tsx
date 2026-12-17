// Admin › Integrations: Outside assistants (#522, decision 0085). The owner's own
// Claude or ChatGPT reads Business OS through DFINITY's ICP connector and this
// install's assistant gateway, as the owner, read-only. Off until the owner
// turns it on; nobody else changes it.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import type { OutsideAssistantStatus } from "../bindings/organization/organization";
import { useT } from "../i18n";

/** DFINITY's connector, added to Claude or ChatGPT as a custom connector. */
export const CONNECTOR_URL = "https://mcp.internetcomputer.org/mcp";

export function OutsideAssistantCard({ api, principal }: { api: Pick<Api, "outside_assistant" | "set_outside_assistant">; principal: string }) {
  const qc = useQueryClient();
  const key = ["outside-assistant", principal];
  const page = useQuery({ queryKey: key, queryFn: async () => ok(await api.outside_assistant()) });
  const save = useMutation({
    mutationFn: async (on: boolean) => ok(await api.set_outside_assistant(on)),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
  });
  if (page.isPending || page.isError) return null;
  return <OutsideAssistantForm status={page.data} saving={save.isPending} error={save.error?.message} onChange={(on) => save.mutate(on)} />;
}

export function OutsideAssistantForm({
  status,
  saving,
  error,
  onChange,
}: {
  status: OutsideAssistantStatus;
  saving: boolean;
  error?: string;
  onChange: (on: boolean) => void;
}) {
  const { t } = useT();
  return (
    <article className="mt-6 rounded-lg border border-slate-200 p-4 text-sm dark:border-slate-800" aria-label={t("outside.title")}>
      <h2 className="font-medium">{t("outside.title")}</h2>
      <p className="mt-1">{t("outside.what")}</p>
      <label className="mt-3 flex items-center gap-2">
        <input type="checkbox" checked={status.enabled} disabled={!status.can_change || saving} onChange={(e) => onChange(e.target.checked)} />
        {t("outside.on")}
      </label>
      {!status.can_change && <p className="mt-1 text-xs text-slate-500">{t("outside.ownerOnly")}</p>}
      {status.enabled && (
        <div className="mt-3 space-y-1" data-testid="outside-how">
          {status.gateway ? (
            <p>{t("outside.how", { url: CONNECTOR_URL })}</p>
          ) : (
            <p className="text-amber-700 dark:text-amber-400">{t("outside.notYet")}</p>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="mt-2 text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </article>
  );
}
