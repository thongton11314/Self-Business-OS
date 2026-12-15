// Audit search (#72; design doc "Audit", mockup board 10). People with
// audit.read (owner, admins, the finance controller, the CPA) search the trail
// for the places they hold it; the canister limits every page. Export pages
// through the same search, so it holds no more than the screen would show.
import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { AuditRowView, AuditSearch } from "../bindings/organization/organization";
import { toCsv } from "./csv";
import { dateLocale, useT } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const input = "rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700";
/** Rows one export may hold. */
export const EXPORT_MAX = 10_000;

/** Steps the files canister records itself (it has no name in the directory), shown as "Files" (#482). */
const FILES_ACTIONS = new Set(["file.download", "file.upload_start", "file.stored"]);

export type Filters = { action: string; actor: string; record: string; from: string; to: string; deniedOnly: boolean };
const EMPTY: Filters = { action: "", actor: "", record: "", from: "", to: "", deniedOnly: false };

/** A YYYY-MM-DD date as nanoseconds at the start of that day in the viewer's time zone. */
export function dayNs(date: string, endOfDay = false): bigint | undefined {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) return undefined;
  const [y, m, d] = date.split("-").map(Number);
  const ms = new Date(y, m - 1, endOfDay ? d + 1 : d).getTime();
  return BigInt(ms) * 1_000_000n;
}

export function toQuery(f: Filters, before?: bigint, limit = 100): AuditSearch {
  const text = (v: string) => (v.trim() ? v.trim() : undefined);
  return {
    action: text(f.action),
    actor: text(f.actor),
    record: text(f.record),
    from_ns: dayNs(f.from),
    to_ns: dayNs(f.to, true),
    denied_only: f.deniedOnly,
    before_id: before,
    limit,
  };
}

export function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
}

const HEADER = ["When", "Who", "Principal", "Action", "Record", "Place", "Outcome", "Changed data"];
function cells(r: AuditRowView): string[] {
  return [new Date(Number(r.at_ns / 1_000_000n)).toISOString(), r.actor_name ?? "", r.actor, r.action, r.record ?? "", r.node_name ?? "", r.denied ? "denied" : "ok", r.changed ? "yes" : "no"];
}

/** Pages through the search and returns the CSV text and how many rows it holds. */
export async function exportCsv(api: Pick<Api, "audit_search">, f: Filters, max = EXPORT_MAX): Promise<{ csv: string; rows: number; capped: boolean }> {
  const rows: AuditRowView[] = [];
  let before: bigint | undefined;
  for (;;) {
    const page = ok(await api.audit_search(toQuery(f, before, 500)));
    rows.push(...page.rows);
    if (page.next === undefined || rows.length >= max) {
      const capped = page.next !== undefined;
      return { csv: toCsv(HEADER, rows.slice(0, max).map(cells)), rows: Math.min(rows.length, max), capped };
    }
    before = page.next;
  }
}

export function AuditPage() {
  const { api } = useAuth();
  const { t } = useT();
  return (
    <section className="max-w-5xl space-y-6">
      <h1 className="text-2xl font-semibold">{t("audit.title")}</h1>
      {api ? <AuditSearchView api={api} /> : <p className="text-slate-500">{t("audit.loading")}</p>}
    </section>
  );
}

export function AuditSearchView({ api }: { api: Pick<Api, "audit_search"> }) {
  const [draft, setDraft] = useState<Filters>(EMPTY);
  const [filters, setFilters] = useState<Filters>(EMPTY);
  const [exporting, setExporting] = useState<string>();
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  const q = useInfiniteQuery({
    queryKey: ["audit", filters],
    initialPageParam: undefined as bigint | undefined,
    queryFn: async ({ pageParam }) => ok(await api.audit_search(toQuery(filters, pageParam))),
    getNextPageParam: (last) => last.next,
    retry: false,
  });
  const rows = q.data?.pages.flatMap((p) => p.rows) ?? [];
  const set = (k: keyof Filters) => (e: React.ChangeEvent<HTMLInputElement>) => setDraft({ ...draft, [k]: k === "deniedOnly" ? e.target.checked : e.target.value });

  async function download() {
    setExporting(t("audit.exporting"));
    setBusy(true);
    try {
      const { csv, rows, capped } = await exportCsv(api, filters);
      const url = URL.createObjectURL(new Blob([csv], { type: "text/csv" }));
      const a = document.createElement("a");
      a.href = url;
      a.download = "audit-trail.csv";
      a.click();
      URL.revokeObjectURL(url);
      setExporting(capped ? t("audit.exportedCapped", { count: rows }) : t("audit.exported", { count: rows }));
    } catch (e) {
      setExporting(t("audit.exportFailed", { error: (e as Error).message }));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <form
        className={`${card} grid gap-3 sm:grid-cols-3`}
        onSubmit={(e) => {
          e.preventDefault();
          setFilters(draft);
        }}
      >
        <label className="text-sm">
          {t("audit.actionStarts")}
          <input className={`${input} block w-full`} value={draft.action} onChange={set("action")} placeholder="bill." />
        </label>
        <label className="text-sm">
          {t("audit.person")}
          <input className={`${input} block w-full`} value={draft.actor} onChange={set("actor")} />
        </label>
        <label className="text-sm">
          {t("audit.record")}
          <input className={`${input} block w-full`} value={draft.record} onChange={set("record")} placeholder="bill:12" />
        </label>
        <label className="text-sm">
          {t("audit.from")}
          <input type="date" className={`${input} block w-full`} value={draft.from} onChange={set("from")} />
        </label>
        <label className="text-sm">
          {t("audit.to")}
          <input type="date" className={`${input} block w-full`} value={draft.to} onChange={set("to")} />
        </label>
        <label className="flex items-center gap-2 self-end text-sm">
          <input type="checkbox" checked={draft.deniedOnly} onChange={set("deniedOnly")} />
          {t("audit.refusedOnly")}
        </label>
        <div className="flex gap-2 sm:col-span-3">
          <button type="submit" className={button}>
            {t("audit.search")}
          </button>
          <button type="button" className={button} onClick={download} disabled={busy}>
            {t("audit.export")}
          </button>
          {exporting && <p className="self-center text-sm text-slate-500">{exporting}</p>}
        </div>
      </form>
      {q.isLoading && <p className="text-slate-500">{t("audit.loading")}</p>}
      {q.isError && <p className="text-slate-500">{q.error.message.includes("audit.read") ? t("audit.notAllowed") : t("audit.failed", { error: q.error.message })}</p>}
      {q.data && rows.length === 0 && <p className={card}>{t("audit.none")}</p>}
      {rows.length > 0 && (
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead>
              <tr className="text-slate-500">
                <th className="py-1 pr-3 font-medium">{t("audit.col.when")}</th>
                <th className="py-1 pr-3 font-medium">{t("audit.col.who")}</th>
                <th className="py-1 pr-3 font-medium">{t("audit.col.action")}</th>
                <th className="py-1 pr-3 font-medium">{t("audit.record")}</th>
                <th className="py-1 pr-3 font-medium">{t("audit.col.place")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={String(r.id)} className="border-t border-slate-100 dark:border-slate-800">
                  <td className="py-1 pr-3 whitespace-nowrap">{when(r.at_ns)}</td>
                  <td className="py-1 pr-3" title={r.actor}>
                    {r.actor_name ?? (FILES_ACTIONS.has(r.action) ? t("audit.filesService") : r.actor.slice(0, 11) + "…")}
                  </td>
                  <td className="py-1 pr-3">
                    {r.action}
                    {r.denied && <span className="ml-2 rounded bg-red-100 px-1 text-xs text-red-800 dark:bg-red-950 dark:text-red-200">{t("audit.refused")}</span>}
                  </td>
                  <td className="py-1 pr-3">{r.record ?? ""}</td>
                  <td className="py-1 pr-3">{r.node_name ?? t("audit.organization")}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {q.hasNextPage && (
            <button type="button" className={`${button} mt-3`} disabled={q.isFetchingNextPage} onClick={() => q.fetchNextPage()}>
              {t("audit.more")}
            </button>
          )}
        </div>
      )}
    </>
  );
}
