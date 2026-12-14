// Operations: which roles need authenticator codes for high-risk changes
// (#288). On applies at once; off waits 24 hours and the owner is emailed.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { RoleKey } from "../bindings/organization/enums";
import type { CodeRequirementsView } from "../bindings/organization/organization";
import { ROLE_LABEL } from "../nav/roles";
import { useT } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const ROLES: RoleKey[] = [RoleKey.Owner, RoleKey.Admin, RoleKey.FinanceController, RoleKey.Accountant, RoleKey.HrManager, RoleKey.LocationManager, RoleKey.Cpa, RoleKey.Staff];

export function CodeRequirementsCard({ api, isOwner }: { api: Pick<Api, "code_requirements" | "set_code_requirement">; isOwner: boolean }) {
  const q = useQuery({ queryKey: ["code_requirements"], queryFn: async () => ok(await api.code_requirements()), retry: false });
  if (!q.data) return null;
  return <CodeRequirementsScreen api={api} view={q.data} isOwner={isOwner} />;
}

export function CodeRequirementsScreen({ api, view, isOwner }: { api: Pick<Api, "set_code_requirement">; view: CodeRequirementsView; isOwner: boolean }) {
  const { t } = useT();
  const qc = useQueryClient();
  const change = useMutation({
    mutationFn: async ({ role, on }: { role: RoleKey; on: boolean }) => ok(await api.set_code_requirement(role, on)),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["code_requirements"] }),
  });
  const pending = new Map(view.pending_off.map((p) => [p.role, p.effective_from_ns]));
  return (
    <section aria-labelledby="code-req" className={card}>
      <h2 id="code-req" className="text-lg font-semibold">
        {t("codes.requirements")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("codes.requirementsHelp")}</p>
      <ul className="mt-3 divide-y divide-slate-100 dark:divide-slate-800">
        {ROLES.map((role) => {
          const on = view.required.includes(role);
          const off = pending.get(role);
          const locked = role === RoleKey.Owner && !isOwner;
          return (
            <li key={role} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <div>
                <p className="font-medium">{ROLE_LABEL[role]}</p>
                {off !== undefined && <p className="text-xs text-amber-700 dark:text-amber-300">{t("codes.offAt", { when: new Date(Number(off / 1_000_000n)).toLocaleString() })}</p>}
              </div>
              <label className="flex items-center gap-2 text-sm">
                <input type="checkbox" checked={on} disabled={locked || change.isPending} onChange={(e) => change.mutate({ role, on: e.target.checked })} />
                {t("codes.require")}
              </label>
            </li>
          );
        })}
      </ul>
      {change.isError && <p className="mt-2 text-sm text-red-700">{change.error.message}</p>}
    </section>
  );
}
