// The owner's desktop Home (#515, mockup board 7): a filter bar, a row of key
// numbers, the cash outlook beside what needs you, then profit by location,
// location health and customers. Phones and tablets keep the board 1 stack.
// It reuses the Home reply and the dashboard widgets, each of which reads only
// what the viewer's grants reach; nothing new is asked of the canister.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { DashboardFilterView, HomeView, TaskView, WidgetDataView } from "../bindings/organization/organization";
import { money, periodLabel } from "../books/money";
import { FilterBar, Widget } from "../dashboards/DashboardsPage";
import { localizeDates, shortDate, useT } from "../i18n";
import { AppLink } from "../nav/AppLink";
import { useNodes } from "../shell/data";
import { Alerts, Places, change, pct } from "../pages/HomePage";
import { groupReviewReminders, localToday } from "../tasks/reviewReminders";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
/** The board's widgets, from the Owner dashboard template. */
const WIDGETS = ["cash_outlook", "profit_by_location", "new_vs_returning"] as const;

export function OwnerBoard({ home, footer }: { home: HomeView; footer?: React.ReactNode }) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const nodes = useNodes(true).data ?? [];
  const [filter, setFilter] = useState<DashboardFilterView>({});
  const board = useQuery({
    queryKey: ["home-board", principal, filter.company_id?.toString(), filter.location_id?.toString(), filter.period],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.dashboard({ __kind__: "Template", Template: "owner" }, filter)),
  });
  const extra = useQuery({
    queryKey: ["home-board-customers", principal, filter.company_id?.toString(), filter.location_id?.toString(), filter.period],
    enabled: !!api,
    retry: false,
    // Customers aren't on the Owner template; ask for them as a saved-view-free widget set.
    queryFn: async () => ok(await api!.dashboard({ __kind__: "Template", Template: "location_manager" }, filter)),
  });
  const widgets = new Map<string, WidgetDataView>([...(extra.data?.widgets ?? []), ...(board.data?.widgets ?? [])].map((w) => [w.widget, w]));
  const w = (k: (typeof WIDGETS)[number]) => widgets.get(k);
  return (
    <div className="space-y-4" aria-label={t("home.board.label")}>
      <FilterBar nodes={nodes} filter={filter} onChange={setFilter} />
      <Kpis home={home} />
      <div className="grid gap-4 lg:grid-cols-3">
        <div className="min-w-0 lg:col-span-2 [&_svg]:max-h-60">{w("cash_outlook") ? <Widget w={{ ...w("cash_outlook")!, wide: false }} /> : null}</div>
        <NeedsYouList home={home} />
      </div>
      <div className="grid gap-4 lg:grid-cols-3">
        {w("profit_by_location") && (
          <div className="min-w-0">
            <Widget w={{ ...w("profit_by_location")!, wide: false }} />
          </div>
        )}
        {home.places.length > 0 && (
          <div className="min-w-0 space-y-2">
            <Places places={home.places} />
            <Link to="/locations" className="inline-block text-sm underline">
              {t("home.openMap")}
            </Link>
          </div>
        )}
        {w("new_vs_returning") && (
          <div className="min-w-0 [&_svg]:max-h-60">
            <Widget w={{ ...w("new_vs_returning")!, wide: false }} />
          </div>
        )}
      </div>
      {home.alerts.length > 0 && <Alerts alerts={home.alerts} />}
      {footer}
    </div>
  );
}

function Kpis({ home }: { home: HomeView }) {
  const { t } = useT();
  const m = home.month;
  const margin = m && m.revenue_cents > 0n ? ((m.revenue_cents - m.expense_cents) * 10000n) / m.revenue_cents : undefined;
  const tiles: { label: string; value: string; note: string; warn?: boolean }[] = [];
  if (home.cash) {
    const below = home.cash.floor_cents !== undefined && home.cash.total_cents < home.cash.floor_cents;
    tiles.push({
      label: t("home.cash"),
      value: money(home.cash.total_cents),
      note: change(home.cash.total_cents, home.cash.week_ago_cents, "week") || t("home.weekChangeLater"),
      warn: below,
    });
  }
  if (m) {
    tiles.push({ label: t("home.revenue", { period: periodLabel(m.period) }), value: money(m.revenue_cents), note: change(m.revenue_cents, m.last_revenue_cents, "month") });
    tiles.push({
      label: t("home.margin"),
      value: margin === undefined ? t("home.noRevenue") : pct(margin),
      note: m.target_margin_bp !== undefined ? t("home.target", { pct: pct(m.target_margin_bp) }) : "",
      warn: margin !== undefined && m.target_margin_bp !== undefined && margin < m.target_margin_bp,
    });
    tiles.push({ label: t("home.moneyOut", { period: periodLabel(m.period) }), value: money(m.expense_cents), note: "" });
  }
  if (tiles.length === 0) return null;
  return (
    <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
      {tiles.map((k) => (
        <div key={k.label} className={card}>
          <h2 className="text-sm font-semibold text-slate-500">{k.label}</h2>
          <p className="text-2xl font-bold tabular-nums">{k.value}</p>
          {k.note && <p className={`text-sm ${k.warn ? "font-semibold text-red-700 dark:text-red-400" : "text-slate-600 dark:text-slate-400"}`}>{k.note}</p>}
        </div>
      ))}
    </div>
  );
}

/** Needs you with the actual items (up to 5), each opening its record. */
export function NeedsYouList({ home }: { home: HomeView }) {
  const { t, tn } = useT();
  const { api, principal } = useAuth();
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.tasks()) });
  const grouped: TaskView[] = groupReviewReminders(tasks.data ?? [], localToday());
  const items = grouped.slice(0, 5);
  const waiting = home.needs_you.reduce((n, w) => n + w.count, 0);
  // The badge counts what the card lists (tasks as grouped) plus its alerts.
  const count = (tasks.data ? grouped.length : waiting) + home.alerts.length;
  return (
    <section className={`${card} min-w-0`} aria-label={t("home.needsYou")}>
      <h2 className="font-semibold">
        {t("home.needsYou")} <span className="ml-1 rounded-full bg-teal-700 px-2 text-sm text-white">{count}</span>
      </h2>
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
            <li key={x.key} className="py-2">
              {x.path ? (
                <AppLink path={x.path} className="font-medium underline-offset-2 hover:underline">
                  {localizeDates(x.title)}
                </AppLink>
              ) : (
                <span className="font-medium">{localizeDates(x.title)}</span>
              )}
              {x.due_date && <span className={`ml-2 whitespace-nowrap ${x.late ? "text-red-700 dark:text-red-400" : "text-slate-500"}`}>{shortDate(x.due_date)}</span>}
            </li>
          ))}
        </ul>
      )}
      <div className="mt-3 flex flex-wrap gap-2">
        {waiting > 0 && (
          <Link to="/tasks" className="rounded-md bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">
            {t("home.reviewApprovals")}
          </Link>
        )}
        <Link to="/tasks" className="rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700">
          {t("home.openTasks")}
        </Link>
        {home.alerts.length > 0 && (
          <a href="#alerts" className="self-center text-sm underline">
            {tn("home.alerts", home.alerts.length)}
          </a>
        )}
      </div>
    </section>
  );
}
