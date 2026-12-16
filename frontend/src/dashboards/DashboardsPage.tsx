// Dashboards (#101; design doc "Dashboards and charts", mockup board 8). The
// viewer opens a dashboard assigned to their role (or its template), narrows it
// with the filter bar, clicks a bar or tile to narrow it to that place or
// client, and exports any widget as PNG or CSV. Every widget is computed by the
// canister for the viewer's grants, so a manager sees only their places.
import { ScopeTag } from "../home/ScopeTag";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  NodeKindKey,
  type DashboardDataView,
  type DashboardFilterView,
  type DashboardView,
  type NodeView,
  type WhichView,
  type WidgetDataView,
  type WidgetInfoView,
  type WidgetRowView,
} from "../bindings/organization/organization";
import { useNodes } from "../shell/data";
import { NoCompanyNote } from "../shell/EmptyPage";
import { Chart, DataTable, ListOrTiles, allZero } from "./Chart";
import { downloadCsv, downloadPng } from "./format";
import { SavedViews, setViewParam, viewParam } from "./SavedViews";
import { useT } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";

export function whichOf(d: DashboardView): WhichView {
  return d.id > 0n ? { __kind__: "Saved", Saved: d.id } : { __kind__: "Template", Template: d.template ?? "" };
}

function keyOf(d: DashboardView): string {
  return d.id > 0n ? `saved:${d.id}` : `template:${d.template}`;
}

/** The same key for a dashboard reference. */
export function keyOfWhich(w: WhichView): string {
  return w.__kind__ === "Saved" ? `saved:${w.Saved}` : `template:${w.Template}`;
}

/** YYYYMM from an <input type="month"> value, and back. */
export function toPeriod(v: string): number | undefined {
  const m = /^(\d{4})-(\d{2})$/.exec(v);
  return m ? Number(m[1]) * 100 + Number(m[2]) : undefined;
}
export function fromPeriod(p?: number): string {
  return p ? `${Math.floor(p / 100)}-${String(p % 100).padStart(2, "0")}` : "";
}

/** This month as YYYYMM: what an empty Period means (#516), so the field never shows "--------- ----". */
export function thisMonth(now: Date = new Date()): number {
  return now.getFullYear() * 100 + now.getMonth() + 1;
}

export function DashboardsPage() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const nodes = useNodes(true).data ?? [];
  const list = useQuery({ queryKey: ["dashboards", principal], enabled: !!api, queryFn: async () => ok(await api!.dashboards()), retry: false });
  const [chosen, setChosen] = useState<string>();
  const [filter, setFilter] = useState<DashboardFilterView>({});
  const [openId, setOpenId] = useState<bigint>();
  const [notice, setNotice] = useState<string>();
  const all = list.data ?? [];
  const current = all.find((d) => keyOf(d) === chosen) ?? all[0];
  // A saved view's link (#327): open its dashboard and filters, with the viewer's own access.
  useEffect(() => {
    const id = viewParam();
    if (!api || id === undefined) return;
    void api.open_saved_view(id).then((r) => {
      if (r.__kind__ === "Err") {
        setViewParam(undefined);
        setNotice(t("views.gone"));
        return;
      }
      setChosen(keyOfWhich(r.Ok.view.which));
      setFilter(r.Ok.view.filter);
      setOpenId(r.Ok.view.id);
      setNotice(r.Ok.dropped ? t("views.dropped", { name: r.Ok.view.name }) : undefined);
    });
  }, [api]); // eslint-disable-line react-hooks/exhaustive-deps
  const changeFilter = (f: DashboardFilterView) => {
    setFilter(f);
    if (openId !== undefined) {
      setOpenId(undefined);
      setViewParam(undefined);
    }
  };
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h1 className="text-2xl font-semibold">{t("ask.dashboards")}</h1>
        <Link to="/admin/dashboards" className="text-sm underline">
          {t("ask.buildDashboards")}
        </Link>
      </div>
      {nodes.length > 0 && !nodes.some((n) => n.kind === NodeKindKey.LegalEntity && !n.archived) && <NoCompanyNote />}
      {notice && (
        <p role="status" className="rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {notice}
        </p>
      )}
      {list.isLoading && <p className="text-slate-500">{t("ask.loading")}</p>}
      {list.isError && <p className="text-slate-500">{t("ask.dashboardsCouldnTLoad2")}</p>}
      {all.length > 1 && (
        <label className="block text-sm">
          {t("ask.dashboard")}
          <select
            className="ml-2 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
            value={current ? keyOf(current) : ""}
            onChange={(e) => {
              setChosen(e.target.value);
              changeFilter({});
            }}
          >
            {all.map((d) => (
              <option key={keyOf(d)} value={keyOf(d)}>
                {d.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {current && api && <FilterBar nodes={nodes} filter={filter} onChange={changeFilter} />}
      {current && api && (
        <div className="grid gap-4 lg:grid-cols-[1fr_20rem]">
          <Board api={api} which={whichOf(current)} filter={filter} onFilter={changeFilter} />
          <SavedViews
            api={api}
            which={whichOf(current)}
            filter={filter}
            openId={openId}
            onOpen={(v) => {
              setFilter(v.filter);
              setOpenId(v.id);
              setNotice(undefined);
            }}
          />
        </div>
      )}
    </section>
  );
}

export function FilterBar({ nodes, filter, onChange }: { nodes: readonly NodeView[]; filter: DashboardFilterView; onChange: (f: DashboardFilterView) => void }) {
  const { t } = useT();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const places = nodes.filter(
    (n) => n.kind !== NodeKindKey.Organization && n.kind !== NodeKindKey.LegalEntity && !n.archived && (filter.company_id === undefined || n.legal_entity_id === filter.company_id),
  );
  const sel = "ml-1 rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
  const num = (v: string) => (v ? BigInt(v) : undefined);
  return (
    <div role="group" aria-label={t("ask.filters")} className="flex flex-wrap items-end gap-3 text-sm">
      <label>
        {t("ask.period")}
        <input type="month" className={sel} value={fromPeriod(filter.period ?? thisMonth())} onChange={(e) => onChange({ ...filter, period: toPeriod(e.target.value) })} />
      </label>
      {companies.length > 1 && (
        <label>
          {t("ask.company")}
          <select className={sel} value={filter.company_id?.toString() ?? ""} onChange={(e) => onChange({ ...filter, company_id: num(e.target.value), location_id: undefined })}>
            <option value="">{t("ask.all")}</option>
            {companies.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <label>
        {t("ask.location")}
        <select className={sel} value={filter.location_id?.toString() ?? ""} onChange={(e) => onChange({ ...filter, location_id: num(e.target.value) })}>
          <option value="">{t("ask.all")}</option>
          {places.map((p) => (
            <option key={String(p.id)} value={String(p.id)}>
              {p.name}
            </option>
          ))}
        </select>
      </label>
      {filter.client_id !== undefined && (
        <button type="button" className="rounded-full border border-slate-300 px-3 py-1 dark:border-slate-700" onClick={() => onChange({ ...filter, client_id: undefined })}>
          {t("ask.oneClientClear")}
        </button>
      )}
      {(filter.period || filter.company_id || filter.location_id || filter.client_id) && (
        <button type="button" className="underline" onClick={() => onChange({})}>
          {t("ask.clearFilters")}
        </button>
      )}
    </div>
  );
}

function Board({ api, which, filter, onFilter }: { api: Api; which: WhichView; filter: DashboardFilterView; onFilter: (f: DashboardFilterView) => void }) {
  const { t } = useT();
  const { principal } = useAuth();
  const data = useQuery({
    queryKey: ["dashboard", principal, which, filter],
    queryFn: async () => ok(await api.dashboard(which, filter)),
    retry: false,
  });
  if (data.isLoading) return <p className="text-slate-500">{t("ask.loading")}</p>;
  if (data.isError || !data.data) return <p className="text-slate-500">{t("ask.thisDashboardCouldnT")}</p>;
  return <BoardBody api={api} which={which} view={data.data} onPick={(r) => onFilter(r.client_id !== undefined ? { ...filter, client_id: r.client_id } : { ...filter, location_id: r.node_id })} />;
}

export function BoardBody({ api, which, view, onPick }: { api: Pick<Api, "save_my_dashboard" | "dashboard_widgets">; which: WhichView; view: DashboardDataView; onPick: (r: WidgetRowView) => void }) {
  return (
    <div className="space-y-3">
      <div className="grid gap-3 md:grid-cols-2">
        {view.widgets.map((w) => (
          <Widget key={w.widget} w={w} onPick={onPick} />
        ))}
      </div>
      {view.dashboard.allow_personal && <MyView api={api} which={which} view={view} />}
    </div>
  );
}

export function Widget({ w, onPick, scope }: { w: WidgetDataView; onPick?: (r: WidgetRowView) => void; scope?: string }) {
  const { t } = useT();
  const svg = useRef<SVGSVGElement>(null);
  const [table, setTable] = useState(false);
  // Nothing to draw: say so instead of an empty frame or bare axes (#574, board 82).
  const empty = w.chart !== "list" && w.chart !== "tiles" && (w.rows.length === 0 || allZero(w));
  const isSvg = !empty && w.chart !== "list" && w.chart !== "tiles";
  return (
    <article className={card + (w.wide ? " md:col-span-2" : "")} aria-label={w.title}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="text-sm font-semibold text-slate-600 dark:text-slate-400">{w.title}</h2>
        {scope && <ScopeTag text={scope} />}
        {w.rows.length > 0 && (
          <details className="relative ml-auto">
            <summary
              aria-label={t("dash.chartTools", { title: w.title })}
              className="flex h-11 w-11 cursor-pointer list-none items-center justify-center rounded-md text-lg md:h-8 md:w-9 leading-none text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800 [&::-webkit-details-marker]:hidden"
            >
              ⋯
            </summary>
            <div className="absolute right-0 z-10 mt-1 flex w-52 flex-col rounded-lg border border-slate-200 bg-white p-1 text-sm shadow-lg dark:border-slate-700 dark:bg-slate-900 [&>button]:min-h-11 md:[&>button]:min-h-9 [&>button]:rounded-md [&>button]:px-3 [&>button]:text-left hover:[&>button]:bg-slate-100 dark:hover:[&>button]:bg-slate-800">
              <button type="button" onClick={() => setTable(!table)}>
                {table ? t("dash.hideTable") : t("dash.showTable")}
              </button>
              <button type="button" onClick={() => downloadCsv(w)}>
                {t("ask.csv")}
              </button>
              {isSvg && (
                <button type="button" onClick={() => svg.current && downloadPng(w, svg.current)}>
                  {t("ask.png")}
                </button>
              )}
            </div>
          </details>
        )}
      </div>
      <p className="mt-1 font-medium">{w.finding}</p>
      <div className="mt-2">
        {empty ? (
          <div className="flex min-h-28 flex-col items-center justify-center gap-1 rounded-lg border border-dashed border-slate-300 bg-slate-50 p-4 text-center text-sm dark:border-slate-700 dark:bg-slate-900">
            <svg aria-hidden="true" width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="#94a3b8" strokeWidth="1.6">
              <path d="M4 20V10M10 20V4M16 20v-7M22 20H2" />
            </svg>
            <p className="font-medium">{scope ? t("dash.emptyFor", { scope }) : t("dash.empty")}</p>
            <p className="text-slate-600 dark:text-slate-400">{t("dash.emptyHint")}</p>
          </div>
        ) : (
          <>
            <Chart ref={svg} w={w} onPick={onPick} />
            <ListOrTiles w={w} onPick={onPick} />
          </>
        )}
      </div>
      {table && <DataTable w={w} />}
    </article>
  );
}

function MyView({ api, which, view }: { api: Pick<Api, "save_my_dashboard" | "dashboard_widgets">; which: WhichView; view: DashboardDataView }) {
  const { t } = useT();
  const qc = useQueryClient();
  const library = useQuery({ queryKey: ["dashboard_widgets"], queryFn: async () => ok(await api.dashboard_widgets()) });
  const [hidden, setHidden] = useState<string[]>(view.hidden);
  const [added, setAdded] = useState<string[]>(view.added);
  const save = useMutation({
    mutationFn: async () => ok(await api.save_my_dashboard(which, hidden, added)),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["dashboard"] }),
  });
  const onBoard = new Set(view.dashboard.widgets.map((w) => w.widget));
  const toggle = (list: string[], set: (v: string[]) => void, k: string) => set(list.includes(k) ? list.filter((x) => x !== k) : [...list, k]);
  return (
    <details className={card}>
      <summary className="cursor-pointer text-sm font-semibold">{t("ask.changeMyView")}</summary>
      <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">{t("ask.onlyYouSeeThese")}</p>
      <ul className="mt-2 grid gap-1 text-sm sm:grid-cols-2">
        {(library.data ?? []).map((w: WidgetInfoView) => {
          const shown = onBoard.has(w.key) ? !hidden.includes(w.key) : added.includes(w.key);
          return (
            <li key={w.key}>
              <label>
                <input type="checkbox" className="mr-2" checked={shown} onChange={() => (onBoard.has(w.key) ? toggle(hidden, setHidden, w.key) : toggle(added, setAdded, w.key))} />
                {w.title}
              </label>
            </li>
          );
        })}
      </ul>
      <button type="button" className="mt-2 rounded bg-slate-900 px-3 py-1 text-sm text-white dark:bg-slate-100 dark:text-slate-900" disabled={save.isPending} onClick={() => save.mutate()}>
        {t("ask.saveMyView")}
      </button>
      {save.isError && <p className="mt-1 text-sm text-red-700">{save.error.message}</p>}
    </details>
  );
}
