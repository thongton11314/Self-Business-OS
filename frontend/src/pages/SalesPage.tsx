// Sales (#90; decision 0014, design doc "Customers and sales, B2C", mockup board
// 18): a day's sales by location and business line, visits, new customers,
// average sale, card fees and the card deposit to expect. Admins pick each
// location's point of sale (Square, or a file import for any other) and tag menu
// items with a business line. Square is read every 15 minutes and each closed
// day posts to the books on its own. The canister decides who may do what.
import { useTabParam } from "../nav/tabs";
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
  type SalesDayView,
  type SavePosConnection,
  type SquareLocationView,
} from "../bindings/organization/organization";
import { uploadFile } from "../api/files";
import { useMe, useNodes } from "../shell/data";
import { CashDrawers, type CashActions } from "./CashDrawer";
import { dollars } from "./AdminPage";
import { CustomersSection } from "./CustomersSection";
import { PosImport, type PosImportActions } from "./PosImport";
import { getLang, translate, useT } from "../i18n";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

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

export function SalesPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const qc = useQueryClient();
  const [day, setDay] = useState(today());
  const nodes = useNodes(true).data ?? [];
  const days = useQuery({
    queryKey: ["sales-days", principal, day],
    enabled: !!api,
    queryFn: async () => ok(await api!.list_sales_days(day, null)),
  });
  const connections = useQuery({
    queryKey: ["pos-connections", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.list_pos_connections()),
  });
  const items = useQuery({
    queryKey: ["pos-items", principal],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.list_pos_items()),
  });
  const catalogs = useQuery({
    queryKey: ["catalogs", principal],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.list_catalogs()),
  });
  const drawers = useQuery({
    queryKey: ["cash-drawers", principal],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.list_cash_drawers(null)),
  });
  const toReview = useQuery({
    queryKey: ["cash-review", principal],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.cash_closes_to_review()),
  });
  const refresh = () => {
    qc.invalidateQueries({ queryKey: ["cash-drawers"] });
    qc.invalidateQueries({ queryKey: ["cash-review"] });
    qc.invalidateQueries({ queryKey: ["pos-connections"] });
    qc.invalidateQueries({ queryKey: ["pos-items"] });
    qc.invalidateQueries({ queryKey: ["sales-days"] });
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
    [api],
  );
  const cashActions: CashActions = {
    day: async (d) => ok(await api!.cash_drawer_day(d, null)),
    saveDrawer: (d) => m.mutateAsync(async () => ok(await api!.save_cash_drawer(d))),
    categories: async (u) => ok(await api!.claim_categories(u)),
    upload: files ? async (f, u) => (await uploadFile(api!, files, f, u)).fileId : undefined,
    addPaidOut: async (po) => ok(await api!.add_cash_paid_out(po)),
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
  const runsDrawers = grants.some((g) => g.mode === AccessMode.Operate && (g.role === RoleKey.Owner || g.role === RoleKey.LocationManager));
  const places = nodes.filter((n) => n.kind !== NodeKindKey.LegalEntity && n.kind !== NodeKindKey.Organization && !n.archived);
  const filePlaces = (connections.data?.connections ?? []).filter((c) => c.provider === PosProvider.File);
  return (
    <section>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold">{t("sales.sales")}</h1>
        <label className="text-sm">
          Day <input type="date" className={input} value={day} max={today()} onChange={(e) => e.target.value && setDay(e.target.value)} />
        </label>
      </div>
      {days.error ? (
        <p role="alert" className="mt-3">
          {days.error.message}
        </p>
      ) : days.isLoading ? (
        <p className="mt-3">{t("sales.loading")}</p>
      ) : (
        <SalesScreen
          days={days.data ?? []}
          connections={connections.data}
          units={nodes.filter((n) => n.kind !== NodeKindKey.LegalEntity && n.kind !== NodeKindKey.Organization && !n.archived)}
          lines={catalogs.data?.business_lines ?? []}
          items={items.data}
          actions={actions}
          fileImport={filePlaces.length ? <PosImport places={filePlaces} actions={importActions} /> : undefined}
          cash={
            runsDrawers || (drawers.data?.length ?? 0) > 0 || (toReview.data?.length ?? 0) > 0 ? (
              <CashDrawers drawers={drawers.data ?? []} units={runsDrawers ? places : []} toReview={toReview.data ?? []} actions={cashActions} />
            ) : undefined
          }
          customers={<CustomersSection units={nodes.filter((n) => n.kind !== NodeKindKey.LegalEntity && n.kind !== NodeKindKey.Organization && !n.archived)} />}
        />
      )}
    </section>
  );
}

export function SalesScreen(p: {
  days: SalesDayView[];
  connections: PosConnectionsView | undefined;
  units: NodeView[];
  lines: BusinessLineView[];
  /** Undefined when the caller can't manage points of sale. */
  items: PosItemView[] | undefined;
  actions: SalesActions;
  /** The customers tab (#93), when given. */
  customers?: ReactNode;
  /** The file import tab (#91), when a place imports files. */
  fileImport?: ReactNode;
  /** The cash drawer tab (#92), when the caller runs or reviews drawers. */
  cash?: ReactNode;
}) {
  const { t } = useT();
  type SalesTab = "day" | "cash" | "customers" | "import" | "setup";
  const canManage = p.items !== undefined;
  const tabs: [SalesTab, string][] = [["day", t("sales.tab.day")]];
  if (p.cash) tabs.push(["cash", t("sales.tab.cash")]);
  if (p.customers) tabs.push(["customers", t("sales.tab.customers")]);
  if (p.fileImport) tabs.push(["import", t("bank.tab.import")]);
  if (canManage) tabs.push(["setup", t("sales.pointOfSale")]);
  // With no point of sale connected yet, whoever can connect one starts there (#366).
  const nothingConnected = p.connections !== undefined && p.connections.connections.length === 0;
  const [tab, setTab] = useTabParam<SalesTab>(
    tabs.map(([id]) => id),
    canManage && nothingConnected ? "setup" : "day",
  );
  return (
    <div className="mt-4">
      {tabs.length > 1 && (
        <div role="tablist" className="flex gap-2 border-b border-slate-200 dark:border-slate-800">
          {tabs.map(([id, label]) => (
            <button
              key={id}
              role="tab"
              aria-selected={tab === id}
              type="button"
              className={`-mb-px border-b-2 px-3 py-2 text-sm ${tab === id ? "border-teal-600 font-medium" : "border-transparent text-slate-500"}`}
              onClick={() => setTab(id)}
            >
              {label}
            </button>
          ))}
        </div>
      )}
      <div className="mt-4">
        {tab === "day" && <Day days={p.days} lines={p.lines} connections={p.connections} />}
        {tab === "cash" && p.cash}
        {tab === "customers" && p.customers}
        {tab === "import" && p.fileImport}
        {tab === "setup" && canManage && <Setup {...p} items={p.items!} />}
      </div>
    </div>
  );
}

function lineName(lines: BusinessLineView[], id: bigint | undefined): string {
  if (id === undefined) return translate(getLang(), "sales.notTagged");
  return lines.find((l) => l.id === id)?.name ?? translate(getLang(), "sales.lineN", { id: String(id) });
}

function Tile({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <p className="text-xs text-slate-500">{label}</p>
      <p className="text-lg font-semibold">{value}</p>
    </div>
  );
}

function Day({ days, lines, connections }: { days: SalesDayView[]; lines: BusinessLineView[]; connections: PosConnectionsView | undefined }) {
  const { t } = useT();
  const total = useMemo(() => {
    const sum = (f: (d: SalesDayView) => bigint) => days.reduce((n, d) => n + f(d), 0n);
    const visits = days.reduce((n, d) => n + d.visits, 0);
    const sales = sum((d) => d.sales_cents);
    return {
      sales,
      visits,
      newCustomers: days.reduce((n, d) => n + d.new_customers, 0),
      average: visits ? sales / BigInt(visits) : 0n,
      fees: sum((d) => d.fees_cents),
      deposit: sum((d) => d.expected_deposit_cents),
    };
  }, [days]);
  const byLine = useMemo(() => {
    const m = new Map<string, bigint>();
    for (const d of days)
      for (const l of d.by_line) {
        const k = l.business_line_id?.toString() ?? "";
        m.set(k, (m.get(k) ?? 0n) + l.net_cents);
      }
    return [...m.entries()].sort((a, b) => Number(b[1] - a[1]));
  }, [days]);
  const lastRead = connections?.square_last_read_ns;
  const squareError = connections?.square_error;
  if (days.length === 0) {
    return <p className="text-sm text-slate-500">{t("sales.noSalesForThis")}</p>;
  }
  return (
    <div className="space-y-4">
      {squareError && (
        <p role="alert" className="rounded-md bg-amber-50 p-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          Square: {squareError}
        </p>
      )}
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-6">
        <Tile label={t("sales.sales")} value={dollars(total.sales)} />
        <Tile label={t("sales.visits")} value={String(total.visits)} />
        <Tile label={t("sales.newCustomers")} value={String(total.newCustomers)} />
        <Tile label={t("sales.averageSale")} value={dollars(total.average)} />
        <Tile label={t("sales.cardFees")} value={dollars(total.fees)} />
        <Tile label={t("sales.cardDepositToExpect")} value={dollars(total.deposit)} />
      </div>
      <table className="w-full text-sm" aria-label={t("sales.salesByLocation")}>
        <thead>
          <tr className="text-left text-slate-500">
            <th className="py-1">{t("sales.location")}</th>
            <th className="text-right">{t("sales.sales")}</th>
            <th className="text-right">{t("sales.tax")}</th>
            <th className="text-right">{t("sales.tips")}</th>
            <th className="text-right">{t("sales.card")}</th>
            <th className="text-right">{t("sales.cash")}</th>
            <th className="text-right">{t("sales.refunds")}</th>
            <th className="text-right">{t("sales.visits")}</th>
            <th className="pl-3">{t("sales.books")}</th>
          </tr>
        </thead>
        <tbody>
          {days.map((d) => (
            <tr key={d.unit_id.toString()} className="border-t border-slate-100 dark:border-slate-800">
              <td className="py-1">{d.unit_name}</td>
              <td className="text-right">{dollars(d.sales_cents)}</td>
              <td className="text-right">{dollars(d.tax_cents)}</td>
              <td className="text-right">{dollars(d.tips_cents)}</td>
              <td className="text-right">{dollars(d.card_cents)}</td>
              <td className="text-right">{dollars(d.cash_cents)}</td>
              <td className="text-right">
                {dollars(d.refunds_cents)}
                {d.refund_count > 0 && <span className="text-slate-500"> ({d.refund_count})</span>}
              </td>
              <td className="text-right">{d.visits}</td>
              <td className="pl-3">{d.journal_id !== undefined ? t("sales.posted") : t("sales.postsAfterClose")}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <section aria-label={t("sales.salesByBusinessLine")}>
        <h2 className="text-sm font-medium">{t("sales.byBusinessLine")}</h2>
        <ul className="mt-1 text-sm">
          {byLine.map(([k, v]) => (
            <li key={k} className="flex justify-between border-t border-slate-100 py-1 dark:border-slate-800">
              <span>{lineName(lines, k === "" ? undefined : BigInt(k))}</span>
              <span>{dollars(v)}</span>
            </li>
          ))}
        </ul>
      </section>
      {lastRead !== undefined && <p className="text-xs text-slate-500">Square last read {new Date(Number(lastRead / 1_000_000n)).toLocaleString()}.</p>}
    </div>
  );
}

function Setup(p: { connections: PosConnectionsView | undefined; units: NodeView[]; lines: BusinessLineView[]; items: PosItemView[]; actions: SalesActions }) {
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
