// Dashboard builder (#101): admins start from a template or blank, pick widgets
// from the Release 1 library, order and size them, lock a widget's period,
// assign the dashboard to roles and choose whether people may change their own
// view. The canister checks the builder's rights and the 24-widget limit.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { PeriodLockKey, RoleKey, type DashboardView, type SlotView, type WidgetInfoView } from "../bindings/organization/organization";
import { ROLE_LABEL } from "../nav/roles";
import { useT } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
export const MAX_WIDGETS = 24;

export function DashboardBuilderPage() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const list = useQuery({ queryKey: ["dashboards", principal], enabled: !!api, queryFn: async () => ok(await api!.dashboards()), retry: false });
  const library = useQuery({ queryKey: ["dashboard_widgets"], enabled: !!api, queryFn: async () => ok(await api!.dashboard_widgets()) });
  const [editing, setEditing] = useState<DashboardView>();
  return (
    <section className="max-w-3xl space-y-4">
      <h1 className="text-2xl font-semibold">{t("ask.buildDashboards")}</h1>
      {list.isError && <p className="text-slate-500">{t("ask.dashboardsCouldnTLoad")}</p>}
      {!editing && (
        <ul className={card + " divide-y divide-slate-200 dark:divide-slate-800"}>
          {(list.data ?? []).map((d) => (
            <li key={`${d.id}-${d.template ?? ""}`} className="flex items-center justify-between gap-2 py-2">
              <div>
                <p className="font-medium">
                  {d.name}
                  {d.id === 0n && <span className="ml-2 text-xs text-slate-500">template</span>}
                </p>
                <p className="text-xs text-slate-500">
                  {d.roles.map((r) => ROLE_LABEL[r]).join(", ") || t("dash.noRoles")} · {t("dash.widgetsN", { n: d.widgets.length })}
                </p>
              </div>
              <button
                type="button"
                className="rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700"
                onClick={() => setEditing(d.id === 0n ? { ...d, name: `${d.name} (copy)` } : d)}
              >
                {d.id === 0n ? t("dash.startFrom") : t("money.edit")}
              </button>
            </li>
          ))}
          <li className="py-2">
            <button type="button" className="text-sm underline" onClick={() => setEditing({ id: 0n, name: "", roles: [], allow_personal: true, widgets: [] })}>
              {t("ask.startABlankDashboard")}
            </button>
          </li>
        </ul>
      )}
      {editing && api && <Editor api={api} start={editing} library={library.data ?? []} onDone={() => setEditing(undefined)} />}
    </section>
  );
}

export function Editor({ api, start, library, onDone }: { api: Pick<Api, "save_dashboard" | "archive_dashboard">; start: DashboardView; library: readonly WidgetInfoView[]; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [d, setD] = useState<DashboardView>(start);
  const [msg, setMsg] = useState<string>();
  const done = () => {
    qc.invalidateQueries({ predicate: (q) => ["dashboards", "dashboard"].includes(q.queryKey[0] as string) });
    onDone();
  };
  const save = useMutation({ mutationFn: async () => ok(await api.save_dashboard(d)), onSuccess: done, onError: (e) => setMsg((e as Error).message) });
  const archive = useMutation({ mutationFn: async () => ok(await api.archive_dashboard(d.id)), onSuccess: done, onError: (e) => setMsg((e as Error).message) });
  const title = (k: string) => library.find((w) => w.key === k)?.title ?? k;
  const setSlot = (i: number, s: Partial<SlotView>) => setD({ ...d, widgets: d.widgets.map((w, j) => (j === i ? { ...w, ...s } : w)) });
  const move = (i: number, by: number) => {
    const w = [...d.widgets];
    const [x] = w.splice(i, 1);
    w.splice(Math.max(0, Math.min(w.length, i + by)), 0, x);
    setD({ ...d, widgets: w });
  };
  const free = library.filter((w) => !d.widgets.some((s) => s.widget === w.key));
  const full = d.widgets.length >= MAX_WIDGETS;
  const btn = "rounded border border-slate-300 px-2 py-0.5 text-xs dark:border-slate-700";
  return (
    <form
      className={card + " space-y-4"}
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <label className="block text-sm">
        {t("ask.name")}
        <input
          className="mt-1 block w-full rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
          value={d.name}
          maxLength={80}
          onChange={(e) => setD({ ...d, name: e.target.value })}
        />
      </label>
      <fieldset className="text-sm">
        <legend className="font-medium">{t("ask.shownTo")}</legend>
        <div className="mt-1 flex flex-wrap gap-3">
          {Object.values(RoleKey).map((r) => (
            <label key={r}>
              <input type="checkbox" className="mr-1" checked={d.roles.includes(r)} onChange={() => setD({ ...d, roles: d.roles.includes(r) ? d.roles.filter((x) => x !== r) : [...d.roles, r] })} />
              {ROLE_LABEL[r]}
            </label>
          ))}
        </div>
        <p className="mt-1 text-xs text-slate-500">{t("ask.eachPersonSeesOnly")}</p>
      </fieldset>
      <label className="block text-sm">
        <input type="checkbox" className="mr-2" checked={d.allow_personal} onChange={(e) => setD({ ...d, allow_personal: e.target.checked })} />
        {t("ask.peopleMayHideOr")}
      </label>
      <div>
        <h2 className="text-sm font-medium">{t("dash.widgetsOf", { n: d.widgets.length, max: MAX_WIDGETS })}</h2>
        <ol className="mt-1 divide-y divide-slate-200 text-sm dark:divide-slate-800">
          {d.widgets.map((w, i) => (
            <li key={w.widget} className="flex flex-wrap items-center justify-between gap-2 py-1.5" aria-label={title(w.widget)}>
              <span>{title(w.widget)}</span>
              <span className="flex flex-wrap items-center gap-2">
                <label className="text-xs">
                  <input type="checkbox" className="mr-1" checked={w.wide} onChange={(e) => setSlot(i, { wide: e.target.checked })} />
                  {t("ask.wide")}
                </label>
                <select
                  aria-label={t("dash.periodFor", { title: title(w.widget) })}
                  className="rounded border border-slate-300 text-xs dark:border-slate-700 dark:bg-slate-900"
                  value={w.period_lock ?? ""}
                  onChange={(e) => setSlot(i, { period_lock: (e.target.value || undefined) as PeriodLockKey | undefined })}
                >
                  <option value="">{t("ask.dashboardPeriod")}</option>
                  <option value={PeriodLockKey.ThisMonth}>{t("ask.alwaysThisMonth")}</option>
                  <option value={PeriodLockKey.LastMonth}>{t("ask.alwaysLastMonth")}</option>
                </select>
                <button type="button" className={btn} aria-label={`Move ${title(w.widget)} up`} disabled={i === 0} onClick={() => move(i, -1)}>
                  ↑
                </button>
                <button type="button" className={btn} aria-label={`Move ${title(w.widget)} down`} disabled={i === d.widgets.length - 1} onClick={() => move(i, 1)}>
                  ↓
                </button>
                <button type="button" className={btn} aria-label={`Remove ${title(w.widget)}`} onClick={() => setD({ ...d, widgets: d.widgets.filter((_, j) => j !== i) })}>
                  {t("ask.remove")}
                </button>
              </span>
            </li>
          ))}
        </ol>
        {free.length > 0 && (
          <label className="mt-2 block text-sm">
            {t("ask.addAWidget")}
            <select
              className="ml-2 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
              value=""
              disabled={full}
              onChange={(e) => e.target.value && setD({ ...d, widgets: [...d.widgets, { widget: e.target.value, wide: false }] })}
            >
              <option value="">{t("ask.choose")}</option>
              {free.map((w) => (
                <option key={w.key} value={w.key}>
                  {w.title}
                </option>
              ))}
            </select>
          </label>
        )}
        {full && <p className="mt-1 text-xs text-amber-700">{t("ask.thisDashboardIsFull")}</p>}
      </div>
      <div className="flex flex-wrap gap-2">
        <button type="submit" className="rounded bg-slate-900 px-3 py-1 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900" disabled={!d.name.trim() || save.isPending}>
          {t("ask.saveDashboard")}
        </button>
        <button type="button" className="rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700" onClick={onDone}>
          {t("ask.cancel")}
        </button>
        {d.id > 0n && (
          <button type="button" className="ml-auto rounded border border-red-300 px-3 py-1 text-sm text-red-700" disabled={archive.isPending} onClick={() => archive.mutate()}>
            {t("ask.removeDashboard")}
          </button>
        )}
      </div>
      {msg && <p className="text-sm text-red-700">{msg}</p>}
    </form>
  );
}
