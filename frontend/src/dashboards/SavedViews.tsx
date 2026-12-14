// Saved views and shared links (#327; board 39, decision 0038). A view keeps
// the dashboard and its filters under a name, never numbers. A shared link
// opens the same filters for whoever follows it, and the canister computes
// every widget with that person's own access.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { DashboardFilterView, SavedViewView, WhichView } from "../bindings/organization/organization";
import { useT } from "../i18n";

export type ViewsApi = Pick<Api, "saved_views" | "save_view" | "delete_saved_view">;

/** The link that opens a saved view. */
export function viewLink(id: bigint, origin = window.location.origin): string {
  return `${origin}/dashboards?view=${id}`;
}

/** The `view` id in the page address, if any. */
export function viewParam(search = window.location.search): bigint | undefined {
  const v = new URLSearchParams(search).get("view");
  return v && /^\d{1,19}$/.test(v) ? BigInt(v) : undefined;
}

/** Puts the open view's id in the address (or takes it out), without a reload. */
export function setViewParam(id: bigint | undefined) {
  const url = new URL(window.location.href);
  if (id === undefined) url.searchParams.delete("view");
  else url.searchParams.set("view", String(id));
  window.history.replaceState(window.history.state, "", url);
}

export function SavedViews({ api, which, filter, openId, onOpen }: { api: ViewsApi; which: WhichView; filter: DashboardFilterView; openId?: bigint; onOpen: (v: SavedViewView) => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const views = useQuery({ queryKey: ["saved-views", which], queryFn: async () => ok(await api.saved_views(which)), retry: false });
  const [name, setName] = useState("");
  const [shared, setShared] = useState(false);
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string>();
  const refresh = () => qc.invalidateQueries({ queryKey: ["saved-views"] });
  const save = useMutation({
    mutationFn: async () => ok(await api.save_view({ which, name, filter, shared })),
    onMutate: () => setError(undefined),
    onSuccess: async (id) => {
      setName("");
      await refresh();
      setViewParam(id);
    },
    onError: (e) => setError(e instanceof Error ? e.message : String(e)),
  });
  const remove = useMutation({
    mutationFn: async (id: bigint) => ok(await api.delete_saved_view(id)),
    onSuccess: async (_, id) => {
      if (id === openId) setViewParam(undefined);
      await refresh();
    },
    onError: (e) => setError(e instanceof Error ? e.message : String(e)),
  });
  const open = (views.data ?? []).find((v) => v.id === openId);
  const copy = async () => {
    if (!open) return;
    await navigator.clipboard?.writeText(viewLink(open.id));
    setCopied(true);
  };
  return (
    <aside className="space-y-3">
      <div className="rounded-lg border border-slate-200 p-4 dark:border-slate-800">
        <div className="flex items-center justify-between gap-2">
          <h2 className="font-semibold">{t("views.title")}</h2>
          <button
            type="button"
            disabled={!open?.shared}
            title={open?.shared ? undefined : t("views.copyHint")}
            className="rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold disabled:opacity-50 dark:border-slate-700"
            onClick={() => void copy()}
          >
            {copied ? t("views.copied") : t("views.copy")}
          </button>
        </div>
        <ul className="mt-2 space-y-1">
          {(views.data ?? []).map((v) => (
            <li key={String(v.id)} className="flex items-center gap-2">
              <button
                type="button"
                aria-pressed={v.id === openId}
                className={`flex flex-1 justify-between gap-2 rounded-md px-2 py-2 text-left text-sm ${v.id === openId ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`}
                onClick={() => {
                  setCopied(false);
                  setViewParam(v.id);
                  onOpen(v);
                }}
              >
                <span>{v.name}</span>
                <span className="text-xs font-normal text-slate-500">{v.mine ? (v.shared ? t("views.shared") : t("views.onlyMe")) : t("views.sharedBy", { name: v.owner_name })}</span>
              </button>
              {v.mine && (
                <button type="button" aria-label={t("views.delete", { name: v.name })} className="px-2 text-sm text-slate-500 underline" onClick={() => remove.mutate(v.id)}>
                  {t("views.deleteShort")}
                </button>
              )}
            </li>
          ))}
          {views.data?.length === 0 && <li className="text-sm text-slate-500">{t("views.none")}</li>}
        </ul>
      </div>
      <form
        className="space-y-2 rounded-lg border border-slate-200 p-4 dark:border-slate-800"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) save.mutate();
        }}
      >
        <h2 className="font-semibold">{t("views.save")}</h2>
        <label className="block text-sm">
          {t("views.name")}
          <input
            value={name}
            maxLength={80}
            onChange={(e) => setName(e.target.value)}
            className="mt-1 block w-full rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
          />
        </label>
        <label className="block text-sm">
          {t("views.who")}
          <select
            value={shared ? "link" : "me"}
            onChange={(e) => setShared(e.target.value === "link")}
            className="mt-1 block w-full rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
          >
            <option value="me">{t("views.onlyMe")}</option>
            <option value="link">{t("views.everyone")}</option>
          </select>
        </label>
        <button type="submit" disabled={!name.trim() || save.isPending} className="rounded-md bg-teal-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50">
          {t("views.saveButton")}
        </button>
        <p className="text-xs text-slate-500">{t("views.help")}</p>
        {error && (
          <p role="alert" className="text-sm text-amber-800 dark:text-amber-300">
            {error}
          </p>
        )}
      </form>
    </aside>
  );
}
