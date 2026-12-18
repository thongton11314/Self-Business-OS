// Sales (#90; decision 0014, design doc "Customers and sales, B2C", mockup board
// 18): a day's sales by location and business line, visits, new customers,
// average sale, card fees and the card deposit to expect. Admins pick each
// location's point of sale (Square, or a file import for any other) and tag menu
// items with a business line. Square is read every 15 minutes and each closed
// day posts to the books on its own. The canister decides who may do what.
import { Tabs } from "../nav/Tabs";
import { tabFromAddress, useTabParam } from "../nav/tabs";
import { Link, Navigate } from "@tanstack/react-router";
import { SalesToday, needsYou, periodRanges, type Period, type Range } from "./SalesToday";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo, useState, type ReactNode } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  AccessMode,
  NodeKindKey,
  PosProvider,
  RoleKey,
  type BusinessLineView,
  type NodeView,
  type PosConnectionsView,
  type PosItemView,
  type SavePosConnection,
  type SquareLocationView,
} from "../bindings/organization/organization";
import { uploadFile } from "../api/files";
import { useMe, useNodes } from "../shell/data";
import { useScope } from "../shell/Shell";
import { underScope } from "../shell/company";
import { CashDrawers, type CashActions } from "./CashDrawer";
import { CustomersSection } from "./CustomersSection";
import { PosImport, type PosImportActions } from "./PosImport";
import { useT } from "../i18n";
import { withRequestKey } from "../api/requestKey";
import { FIELD, SECONDARY } from "../ui/controls";

const input = FIELD;
const button = SECONDARY;

/** Today as YYYY-MM-DD in this browser's time zone. */
export function today(now = new Date()): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${p(now.getMonth() + 1)}-${p(now.getDate())}`;
}

export type SalesActions = {
  saveConnection: (c: SavePosConnection) => Promise<unknown>;
  removeConnection: (unit: bigint) => Promise<unknown>;
  squareLocations: () => Promise<SquareLocationView[]>;
  setItemLine: (itemKey: string, line: bigint | undefined) => Promise<unknown>;
};

/** Reads, writes and refresh for point-of-sale setup, shared by Sales and Settings › Integrations. */
function usePosSetup() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const nodes = useNodes(true).data ?? [];
  const connections = useQuery({ queryKey: ["pos-connections", principal], enabled: !!api, queryFn: async () => ok(await api!.list_pos_connections()) });
  const items = useQuery({ queryKey: ["pos-items", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_pos_items()) });
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_catalogs()) });
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: ["pos-connections"] });
    void qc.invalidateQueries({ queryKey: ["pos-items"] });
    void qc.invalidateQueries({ queryKey: ["sales-range"] });
  };
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: refresh });
  const actions: SalesActions = {
    saveConnection: (c) => m.mutateAsync(async () => ok(await api!.save_pos_connection(c))),
    removeConnection: (u) => m.mutateAsync(async () => ok(await api!.remove_pos_connection(u))),
    squareLocations: async () => ok(await api!.list_square_locations()),
    setItemLine: (k, l) => m.mutateAsync(async () => ok(await api!.set_pos_item_line(k, l ?? null))),
  };
  const importActions: PosImportActions = useMemo(
    () => ({
      mapping: async (u) => ok(await api!.pos_file_mapping(u)) ?? undefined,
      saveMapping: async (u, j) => ok(await api!.save_pos_file_mapping(u, j)),
      importLines: async (u, rows) => {
        const r = ok(await api!.import_pos_file(u, rows));
        refresh();
        return r;
      },
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [api],
  );
  const places = nodes.filter((n) => n.kind !== NodeKindKey.LegalEntity && n.kind !== NodeKindKey.Organization && !n.archived);
  const filePlaces = (connections.data?.connections ?? []).filter((c) => c.provider === PosProvider.File);
  return { connections: connections.data, items: items.data, lines: catalogs.data?.business_lines ?? [], places, filePlaces, actions, importActions };
}

/**
 * Point of sale setup in Settings › Integrations (decision 0070): which point of
 * sale each place reads, menu items by business line, and file imports. Shown
 * only to people who can manage points of sale.
 */
export function PointOfSaleSettings() {
  const { t } = useT();
  const s = usePosSetup();
  if (s.items === undefined) return null;
  return (
    <section id="point-of-sale" aria-label={t("sales.pointOfSale")} className="mt-8 max-w-4xl space-y-6">
      <h2 className="text-lg font-semibold">{t("sales.pointOfSale")}</h2>
      <PosSetup connections={s.connections} units={s.places} lines={s.lines} items={s.items} actions={s.actions} />
      {s.filePlaces.length > 0 && (
        <div>
          <h3 className="font-medium">{t("bank.tab.import")}</h3>
          <PosImport places={s.filePlaces} actions={s.importActions} />
        </div>
      )}
    </section>
  );
}

export function SalesPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const qc = useQueryClient();
  const [period, setPeriod] = useState<Period>("yesterday");
  const [now] = useState(() => new Date());
  const ranges = useMemo(() => periodRanges(period, now), [period, now]);
  const nodes = useNodes(true).data ?? [];
  const range = (r: Range) => ({
    queryKey: ["sales-range", principal, r.from, r.to],
    enabled: !!api,
    queryFn: async () => ok(await api!.list_sales_range(r.from, r.to, null)),
  });
  const days = useQuery(range(ranges.range));
  const compare = useQuery(range(ranges.compare));
  const connections = useQuery({ queryKey: ["pos-connections", principal], enabled: !!api, queryFn: async () => ok(await api!.list_pos_connections()) });
  const items = useQuery({ queryKey: ["pos-items", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_pos_items()) });
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_catalogs()) });
  const allDrawers = useQuery({ queryKey: ["cash-drawers", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_cash_drawers(null)) });
  const allToReview = useQuery({ queryKey: ["cash-review", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.cash_closes_to_review()) });
  // Drawers follow the top bar: a company picked there shows only its drawers (#743).
  const scope = useScope();
  const here = (unit: bigint) => underScope(nodes, scope, unit);
  const drawers = { data: allDrawers.data?.filter((d) => here(d.unit_id)) };
  const toReview = { data: allToReview.data?.filter((c) => here(c.unit_id)) };
  const yesterday = periodRanges("yesterday", now).range.from;
  // A drawer the person can close that has no count for yesterday goes to Needs you.
  const uncounted = useQuery({
    queryKey: ["cash-uncounted", principal, yesterday, (drawers.data ?? []).map((d) => d.id.toString()).join(",")],
    enabled: !!api && (drawers.data?.length ?? 0) > 0,
    retry: false,
    queryFn: async () => {
      const out: { unit_name: string; day: string }[] = [];
      for (const d of drawers.data ?? []) {
        const day = ok(await api!.cash_drawer_day(d.id, yesterday));
        if (day.can_close && day.close === undefined) out.push({ unit_name: d.unit_name, day: yesterday });
      }
      return out;
    },
  });
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: ["cash-drawers"] });
    void qc.invalidateQueries({ queryKey: ["cash-review"] });
    void qc.invalidateQueries({ queryKey: ["cash-uncounted"] });
    void qc.invalidateQueries({ queryKey: ["sales-range"] });
  };
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: refresh });
  const cashActions: CashActions = {
    day: async (d) => ok(await api!.cash_drawer_day(d, null)),
    saveDrawer: (d) => m.mutateAsync(async () => ok(await api!.save_cash_drawer(d))),
    categories: async (u) => ok(await api!.claim_categories(u)),
    upload: files ? async (f, u) => (await uploadFile(api!, files, f, u)).fileId : undefined,
    addPaidOut: async (po) => ok(await withRequestKey("add_cash_paid_out", [po], (k) => api!.add_cash_paid_out(po, k))),
    close: async (d, dy, c, n) => {
      const r = ok(await api!.close_cash_drawer(d, dy, c, n));
      refresh();
      return r;
    },
    review: (c, n) => m.mutateAsync(async () => ok(await api!.review_cash_close(c, n))),
    reopen: (c) => m.mutateAsync(async () => ok(await api!.reopen_cash_close(c))),
  };
  // Drawers are run by location managers and the owner (operate mode); the
  // canister decides, this only hides a tab nobody else could use.
  const grants = useMe().data?.grants ?? [];
  const runsDrawers = grants.some((g) => g.mode === AccessMode.Operate && (g.role === RoleKey.Owner || g.role === RoleKey.Admin || g.role === RoleKey.LocationManager));
  const places = nodes.filter((n) => n.kind !== NodeKindKey.LegalEntity && n.kind !== NodeKindKey.Organization && !n.archived && here(n.id));
  const canManage = items.data !== undefined;
  const nothingConnected = connections.data !== undefined && connections.data.connections.length === 0;
  const needs = needsYou(
    {
      squareError: connections.data?.square_error,
      uncounted: uncounted.data ?? [],
      toReview: toReview.data ?? [],
      days: days.data ?? [],
      compare: compare.data ?? [],
    },
    t,
  );
  const error = days.error ?? compare.error;
  return (
    <section>
      <h1 className="text-2xl font-semibold">{t("sales.sales")}</h1>
      {canManage && nothingConnected && (
        <p className="mt-3 rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {t("salesToday.connectFirst")}{" "}
          <Link to="/admin/integrations" hash="point-of-sale" className="font-semibold underline">
            {t("salesToday.connectLink")}
          </Link>
        </p>
      )}
      {error ? (
        <p role="alert" className="mt-3">
          {error.message}
        </p>
      ) : days.isLoading ? (
        <p className="mt-3">{t("sales.loading")}</p>
      ) : (
        <SalesScreen
          today={
            <SalesToday
              period={period}
              onPeriod={setPeriod}
              ranges={ranges}
              days={days.data ?? []}
              compare={compare.data ?? []}
              lines={catalogs.data?.business_lines ?? []}
              needs={needs}
              squareReadNs={connections.data?.square_last_read_ns}
            />
          }
          cash={
            runsDrawers || (drawers.data?.length ?? 0) > 0 || (toReview.data?.length ?? 0) > 0 ? (
              <CashDrawers drawers={drawers.data ?? []} units={runsDrawers ? places : []} toReview={toReview.data ?? []} actions={cashActions} />
            ) : undefined
          }
          customers={<CustomersSection units={places} />}
        />
      )}
    </section>
  );
}

/**
 * Today, the cash drawer and customers. Point of sale setup and file import live
 * in Settings › Integrations now (decision 0070); their old tab links go there.
 */
export function SalesScreen(p: { today: ReactNode; customers?: ReactNode; cash?: ReactNode }) {
  const { t } = useT();
  type SalesTab = "day" | "cash" | "customers";
  const tabs: [SalesTab, string][] = [["day", t("salesToday.today")]];
  if (p.cash) tabs.push(["cash", t("sales.tab.cash")]);
  if (p.customers) tabs.push(["customers", t("sales.tab.customers")]);
  const asked = tabFromAddress();
  const [tab, setTab] = useTabParam<SalesTab>(
    tabs.map(([id]) => id),
    "day",
  );
  if (asked === "setup" || asked === "import") return <Navigate to="/admin/integrations" hash="point-of-sale" replace />;
  return (
    <div className="mt-4">
      {tabs.length > 1 && <Tabs tabs={tabs} value={tab} onChange={setTab} label={t("menu.sales")} />}
      <div className="mt-4">
        {tab === "day" && p.today}
        {tab === "cash" && p.cash}
        {tab === "customers" && p.customers}
      </div>
    </div>
  );
}

export function PosSetup(p: { connections: PosConnectionsView | undefined; units: NodeView[]; lines: BusinessLineView[]; items: PosItemView[]; actions: SalesActions }) {
  const { t } = useT();
  const [square, setSquare] = useState<SquareLocationView[]>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const activeLines = p.lines.filter((l) => !l.archived && !l.planned);
  const run = async (f: () => Promise<unknown>) => {
    setError(undefined);
    setBusy(true);
    try {
      await f();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const byUnit = new Map((p.connections?.connections ?? []).map((c) => [c.unit_id.toString(), c]));
  return (
    <div className="space-y-6">
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <section aria-label={t("sales.pointOfSaleBy")}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p className="text-sm text-slate-500">{t("sales.eachLocationReadsIts")}</p>
          <button type="button" className={button} disabled={busy} onClick={() => run(async () => setSquare(await p.actions.squareLocations()))}>
            {t("sales.loadSquareLocations")}
          </button>
        </div>
        <table className="mt-2 w-full text-sm">
          <thead>
            <tr className="text-left text-slate-500">
              <th className="py-1">{t("sales.location")}</th>
              <th>{t("sales.pointOfSale")}</th>
              <th>{t("sales.lastDayPosted")}</th>
            </tr>
          </thead>
          <tbody>
            {p.units.map((u) => {
              const c = byUnit.get(u.id.toString());
              const value = !c ? "" : c.provider === PosProvider.File ? "file" : `square:${c.square_location_id ?? ""}`;
              const options = [...(square ?? [])];
              const current = c?.square_location_id;
              if (current && !options.some((o) => o.id === current)) options.push({ id: current, name: current });
              return (
                <tr key={u.id.toString()} className="border-t border-slate-100 dark:border-slate-800">
                  <td className="py-1">{u.name}</td>
                  <td>
                    <select
                      aria-label={t("sales.posFor", { name: u.name })}
                      className={input}
                      value={value}
                      disabled={busy}
                      onChange={(e) =>
                        run(async () => {
                          const v = e.target.value;
                          if (v === "") return p.actions.removeConnection(u.id);
                          const sq = v.startsWith("square:") ? v.slice(7) : undefined;
                          return p.actions.saveConnection({
                            unit_id: u.id,
                            provider: sq ? PosProvider.Square : PosProvider.File,
                            square_location_id: sq,
                            default_business_line_id: c?.default_business_line_id,
                          });
                        })
                      }
                    >
                      <option value="">{t("sales.none")}</option>
                      <option value="file">{t("sales.fileImport")}</option>
                      {options.map((o) => (
                        <option key={o.id} value={`square:${o.id}`}>
                          Square: {o.name}
                        </option>
                      ))}
                    </select>
                  </td>
                  <td>{c?.last_posted_day ?? ""}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </section>
      <section aria-label={t("sales.menuItems")}>
        <h2 className="text-sm font-medium">{t("sales.menuItemsAndBusiness")}</h2>
        <p className="text-sm text-slate-500">{t("sales.eachItemSSales")}</p>
        {p.items.length === 0 ? (
          <p className="mt-2 text-sm text-slate-500">{t("sales.itemsShowHereAfter")}</p>
        ) : (
          <ul className="mt-2 text-sm">
            {p.items.map((i) => (
              <li key={i.item_key} className="flex items-center justify-between gap-2 border-t border-slate-100 py-1 dark:border-slate-800">
                <span>{i.name}</span>
                <select
                  aria-label={t("sales.lineFor", { name: i.name })}
                  className={input}
                  value={i.business_line_id?.toString() ?? ""}
                  disabled={busy}
                  onChange={(e) => run(() => p.actions.setItemLine(i.item_key, e.target.value ? BigInt(e.target.value) : undefined))}
                >
                  <option value="">{t("sales.notTagged")}</option>
                  {activeLines.map((l) => (
                    <option key={l.id?.toString()} value={l.id?.toString()}>
                      {l.name}
                    </option>
                  ))}
                </select>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
