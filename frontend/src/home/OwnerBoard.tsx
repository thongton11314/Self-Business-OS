// The owner's desktop Home (#515, board 7; reordered by #573, board 80): what
// needs you and alerts first, then a filter bar that every card follows (each
// card tagged with what it covers), the key numbers, cash outlook and profit by
// location, location health and customers. Phones and tablets keep the board 1 stack.
// It reuses the Home reply and the dashboard widgets, each of which reads only
// what the viewer's grants reach; nothing new is asked of the canister.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { DashboardFilterView, HomeView, NodeView, TaskView, WidgetDataView } from "../bindings/organization/organization";
import { money, periodLabel } from "../books/money";
import { thisMonth } from "../dashboards/DashboardsPage";
import { ScopeTag } from "./ScopeTag";
import { FilterBar, Widget } from "../dashboards/DashboardsPage";
import { localizeDates, shortDate, useT } from "../i18n";
import { AppLink } from "../nav/AppLink";
import { useNodes } from "../shell/data";
import { Alerts, Places, change, pct } from "../pages/HomePage";
import { groupReviewReminders, localToday } from "../tasks/reviewReminders";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
/** The board's widgets, from the Owner dashboard template. */
const WIDGETS = ["cash_today", "revenue_expenses", "cash_outlook", "profit_by_location", "new_vs_returning"] as const;

export function OwnerBoard({ home, footer }: { home: HomeView; footer?: React.ReactNode }) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const nodes = useNodes(true).data ?? [];
  const [filter, setFilter] = useState<DashboardFilterView>({});
  const key = [principal, filter.company_id?.toString(), filter.location_id?.toString(), filter.period];
  const board = useQuery({
    queryKey: ["home-board", ...key],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.dashboard({ __kind__: "Template", Template: "owner" }, filter)),
  });
  const extra = useQuery({
    queryKey: ["home-board-customers", ...key],
    enabled: !!api,
    retry: false,
    // Customers aren't on the Owner template; ask for them as a saved-view-free widget set.
    queryFn: async () => ok(await api!.dashboard({ __kind__: "Template", Template: "location_manager" }, filter)),
  });
  const widgets = new Map<string, WidgetDataView>([...(extra.data?.widgets ?? []), ...(board.data?.widgets ?? [])].map((w) => [w.widget, w]));
  const w = (k: (typeof WIDGETS)[number]) => widgets.get(k);
  const period = periodLabel(filter.period ?? thisMonth());
  const where = scopeName(nodes, filter, t("home.scope.allPlaces"));
  const places = home.places.filter((p) => inScope(filter, p));
  return (
    <div className="space-y-4" aria-label={t("home.board.label")}>
      <div className="flex flex-wrap items-end gap-x-4 gap-y-2 rounded-lg border border-slate-200 px-4 py-3 dark:border-slate-800">
        <FilterBar nodes={nodes} filter={filter} onChange={setFilter} />
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("home.scope.every", { where, period })}</p>
      </div>
      <div className="grid gap-4 lg:grid-cols-5">
        <div className="min-w-0 lg:col-span-3">
          <NeedsYouList home={home} />
        </div>
        <div className="min-w-0 lg:col-span-2">{home.alerts.length > 0 ? <Alerts alerts={home.alerts} tag={<ScopeTag text={t("home.scope.now")} />} /> : <NoAlerts />}</div>
      </div>
      <Kpis home={home} cash={w("cash_today")} money={w("revenue_expenses")} filter={filter} period={period} />
      <div className="grid gap-4 lg:grid-cols-5">
        <div className="min-w-0 lg:col-span-3 [&_svg]:max-h-60">{w("cash_outlook") ? <Widget w={{ ...w("cash_outlook")!, wide: false }} scope={t("home.scope.next13")} /> : null}</div>
        <div className="min-w-0 lg:col-span-2">{w("profit_by_location") && <Widget w={{ ...w("profit_by_location")!, wide: false }} scope={period} />}</div>
      </div>
      <div className="grid gap-4 lg:grid-cols-2">
        {places.length > 0 && (
          <div className="min-w-0 space-y-2">
            <Places places={places} tag={<ScopeTag text={t("home.scope.thisMonth")} />} />
            <Link to="/locations" className="inline-block text-sm underline">
              {t("home.openMap")}
            </Link>
          </div>
        )}
        {w("new_vs_returning") && (
          <div className="min-w-0 [&_svg]:max-h-60">
            <Widget w={{ ...w("new_vs_returning")!, wide: false }} scope={t("home.scope.upTo", { period })} />
          </div>
        )}
      </div>
      {footer}
    </div>
  );
}

/** The place or company the filter narrows to, else "all places". */
export function scopeName(nodes: readonly NodeView[], f: DashboardFilterView, all: string): string {
  const id = f.location_id ?? f.company_id;
  return (id !== undefined && nodes.find((n) => n.id === id)?.name) || all;
}

/** Whether a place is inside the filter's company and location. */
export function inScope(f: DashboardFilterView, p: { unit_id: bigint; company_id: bigint }): boolean {
  if (f.location_id !== undefined) return p.unit_id === f.location_id;
  if (f.company_id !== undefined) return p.company_id === f.company_id;
  return true;
}

function NoAlerts() {
  const { t } = useT();
  return (
    <section className={card} aria-label={t("home.alertsTitle")}>
      <h2 className="font-semibold">{t("home.alertsTitle")}</h2>
      <p className="mt-2 text-sm text-slate-500">{t("home.noAlerts")}</p>
    </section>
  );
}

/**
 * The four numbers. Cash and the month follow the filter bar through the
 * dashboard widgets; before they arrive (or without access to them) Home's own
 * organization-wide numbers show, tagged as such.
 */
export function Kpis({ home, cash, money: rev, filter, period }: { home: HomeView; cash?: WidgetDataView; money?: WidgetDataView; filter: DashboardFilterView; period: string }) {
  const { t } = useT();
  const tiles: { label: string; value: string; note: string; tag: string; warn?: boolean }[] = [];
  const cashRows = cash?.rows ?? [];
  const today = cashRows.at(-1)?.values[0];
  const weekAgo = cashRows.length > 1 ? cashRows.at(-2)?.values[0] : undefined;
  if (today !== undefined) {
    const floor = filter.company_id === undefined && filter.location_id === undefined ? home.cash?.floor_cents : undefined;
    tiles.push({
      label: t("home.cash"),
      value: money(today),
      note: change(today, weekAgo, "week") || t("home.weekChangeLater"),
      tag: t("home.scope.today"),
      warn: floor !== undefined && today < floor,
    });
  } else if (home.cash && !cash) {
    tiles.push({
      label: t("home.cash"),
      value: money(home.cash.total_cents),
      note: change(home.cash.total_cents, home.cash.week_ago_cents, "week") || t("home.weekChangeLater"),
      tag: t("home.scope.today"),
    });
  }
  const months = rev?.rows ?? [];
  const now = months.at(-1)?.values;
  const before = months.length > 1 ? months.at(-2)?.values : undefined;
  const m = now
    ? { r: now[0], e: now[1], lastR: before?.[0], lastE: before?.[1] }
    : home.month && !rev
      ? { r: home.month.revenue_cents, e: home.month.expense_cents, lastR: home.month.last_revenue_cents, lastE: home.month.last_expense_cents }
      : undefined;
  if (m) {
    const margin = m.r > 0n ? ((m.r - m.e) * 10000n) / m.r : undefined;
    const target =
      filter.location_id !== undefined ? home.places.find((p) => p.unit_id === filter.location_id)?.target_margin_bp : filter.company_id === undefined ? home.month?.target_margin_bp : undefined;
    tiles.push({ label: t("home.revenueTile"), value: money(m.r), note: change(m.r, m.lastR, "month"), tag: period });
    tiles.push({
      label: t("home.margin"),
      value: margin === undefined ? t("home.noRevenue") : pct(margin),
      note: target !== undefined ? t("home.target", { pct: pct(target) }) : "",
      tag: period,
      warn: margin !== undefined && target !== undefined && margin < target,
    });
    tiles.push({ label: t("home.moneyOutTile"), value: money(m.e), note: change(m.e, m.lastE, "month"), tag: period });
  }
  if (tiles.length === 0) return null;
  return (
    <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
      {tiles.map((k) => (
        <div key={k.label} className={card}>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-slate-500">{k.label}</h2>
            <ScopeTag text={k.tag} />
          </div>
          <p className="text-2xl font-bold tabular-nums">{k.value}</p>
          {k.note && <p className={`text-sm ${k.warn ? "font-semibold text-red-700 dark:text-red-400" : "text-slate-600 dark:text-slate-400"}`}>{k.note}</p>}
        </div>
      ))}
    </div>
  );
}

/** Needs you with the actual items (up to 5), each with one button to act on it. */
export function NeedsYouList({ home }: { home: HomeView }) {
  const { t, tn } = useT();
  const { api, principal } = useAuth();
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.task_inbox()) });
  const grouped: TaskView[] = groupReviewReminders(tasks.data ?? [], localToday());
  const items = grouped.slice(0, 5);
  const waiting = home.needs_you.reduce((n, w) => n + w.count, 0);
  // The badge counts what the card lists (tasks as grouped) plus its alerts.
  const count = (tasks.data ? grouped.length : waiting) + home.alerts.length;
  return (
    <section className={`${card} min-w-0`} aria-label={t("home.needsYou")}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="font-semibold">
          {t("home.needsYou")} <span className="ml-1 rounded-full bg-teal-700 px-2 text-sm text-white">{count}</span>
        </h2>
        <ScopeTag text={t("home.scope.now")} />
        <Link to="/tasks" className="ml-auto text-sm font-medium text-teal-700 underline-offset-2 hover:underline dark:text-teal-400">
          {t("home.openTasks")}
        </Link>
      </div>
      {items.length === 0 && home.alerts.length > 0 ? (
        // Only alerts wait: say so instead of "nothing is waiting" next to a non-zero badge.
        <p className="mt-2 text-sm">
          <a href="#alerts" className="font-medium underline">
            {tn("home.alerts", home.alerts.length)}
          </a>
        </p>
      ) : items.length === 0 ? (
        <p className="mt-2 text-sm text-slate-500">{t("home.nothingWaiting")}</p>
      ) : (
        <ul className="mt-2 divide-y divide-slate-100 text-sm dark:divide-slate-800">
          {items.map((x) => (
            <li key={x.key} className="flex items-center gap-3 py-2">
              <div className="min-w-0 flex-1">
                <p className="font-medium">{localizeDates(x.title)}</p>
                {x.due_date && <p className={`whitespace-nowrap ${x.late ? "text-red-700 dark:text-red-400" : "text-slate-500"}`}>{t("home.dueOn", { date: shortDate(x.due_date) })}</p>}
              </div>
              {x.path && (
                <AppLink path={x.path} className="shrink-0 rounded-md bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">
                  {t("home.open")}
                </AppLink>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
