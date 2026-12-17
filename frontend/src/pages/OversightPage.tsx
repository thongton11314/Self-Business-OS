// Home > Oversight > Compare (#315; decision 0035, mockup board 35). Regions and
// districts group locations across companies for oversight and reports; they
// hold no money. Compare shows this month for each location in a group side by
// side, with a total. Oversee access on a group reads and reviews its locations
// but never posts, pays or approves pay. The canister decides who sees what.
import { Crumbs } from "../nav/Crumbs";
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { DOT_CLASS, SHOWN_WORD, shownHealth } from "../home/health";
import { HealthKey, NodeKindKey, type ComparisonView, type GroupView, type NodeView } from "../bindings/organization/organization";
import { money } from "../books/money";
import { input, primary } from "../books/style";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { managesOrganization } from "../setup/steps";
import { useMe, useNodes } from "../shell/data";
import { Directives } from "./Directives";
import { Reviews } from "./Reviews";
import { useRoles } from "../shell/Shell";
import { hasOwnerPowers } from "../nav/roles";

/** "December" for 202712, in the reader's language. */
export const monthName = (period: number) => new Date(Math.floor(period / 100), (period % 100) - 1, 15).toLocaleDateString(dateLocale(), { month: "long" });
const dollars = (c: bigint) => (c < 0n ? `-${money(-c)}` : money(c)).replace(/\.\d\d$/, "");
const sum = (xs: bigint[]) => xs.reduce((a, b) => a + b, 0n);

/** A share in whole percent, or a dash without a base. */
export function share(part: bigint, whole: bigint): string {
  if (whole <= 0n) return "–";
  return `${Math.round((Number(part) * 100) / Number(whole))}%`;
}

/** Sales against budget, as "+3%" or "−12%"; a dash without a budget. */
export function vsBudget(sales: bigint, budget: bigint | undefined): string {
  if (budget === undefined || budget <= 0n) return "–";
  const pct = ((Number(sales) - Number(budget)) * 100) / Number(budget);
  const r = Math.abs(pct) < 1 && pct !== 0 ? Math.round(pct * 10) / 10 : Math.round(pct);
  return r > 0 ? `+${r}%` : r < 0 ? `−${Math.abs(r)}%` : "0%";
}

const DOT: Record<HealthKey, string> = {
  [HealthKey.Green]: "bg-green-600",
  [HealthKey.Amber]: "bg-amber-500",
  [HealthKey.Red]: "bg-red-600",
};
const HEALTH: Record<HealthKey, MessageKey> = {
  [HealthKey.Green]: "ov.good",
  [HealthKey.Amber]: "ov.watch",
  [HealthKey.Red]: "ov.act",
};

/** The Compare table for one group, with its total. */
export function CompareTable({ data }: { data: ComparisonView }) {
  const { t, tn } = useT();
  const rows = data.rows;
  const budgeted = rows.filter((r) => r.budget_sales_cents !== undefined);
  const total = {
    sales: sum(rows.map((r) => r.sales_cents)),
    expense: sum(rows.map((r) => r.expense_cents)),
    labor: sum(rows.map((r) => r.labor_cents)),
    cash: sum(rows.map((r) => r.cash_cents)),
    open: sum(rows.map((r) => r.open_items)),
    budgetSales: sum(budgeted.map((r) => r.sales_cents)),
    budget: budgeted.length ? sum(budgeted.map((r) => r.budget_sales_cents!)) : undefined,
  };
  const vsColor = (s: string) => (s.startsWith("+") ? "text-green-700 dark:text-green-400" : s.startsWith("−") ? "text-amber-800 dark:text-amber-300" : "");
  const num = "px-2 py-2 text-right tabular-nums";
  return (
    <section className="rounded-xl border border-slate-200 p-4 dark:border-slate-700">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-lg font-semibold">{t("ov.heading", { name: data.name, month: monthName(data.period) })}</h2>
        <span className="text-sm text-slate-600 dark:text-slate-400">
          {tn("ov.places", rows.length)}, {tn("ov.companies", data.companies)}
        </span>
      </div>
      {rows.length === 0 ? (
        <p className="mt-3 text-sm text-slate-600 dark:text-slate-400">{t("ov.empty")}</p>
      ) : (
        <div className="mt-3 overflow-x-auto">
          <table className="w-full text-sm">
            <thead>
              <tr className="border-b border-slate-200 text-left text-xs text-slate-600 dark:border-slate-700 dark:text-slate-400">
                <th className="px-2 py-2">{t("ov.location")}</th>
                <th className="px-2 py-2">{t("ov.company")}</th>
                <th className={num}>{t("ov.sales")}</th>
                <th className={num}>{t("ov.vsBudget")}</th>
                <th className={num}>{t("ov.margin")}</th>
                <th className={num}>{t("ov.labor")}</th>
                <th className={num}>{t("ov.cash")}</th>
                <th className="px-2 py-2">{t("ov.health")}</th>
                <th className={num}>{t("ov.open")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const vs = vsBudget(r.sales_cents, r.budget_sales_cents);
                return (
                  <tr key={String(r.unit_id)} className="border-b border-slate-100 dark:border-slate-800">
                    <td className="px-2 py-2 font-medium">{r.name}</td>
                    <td className="px-2 py-2 text-slate-700 dark:text-slate-300">{r.company_name}</td>
                    <td className={num}>{dollars(r.sales_cents)}</td>
                    <td className={`${num} font-medium ${vsColor(vs)}`}>{vs}</td>
                    <td className={num}>{share(r.sales_cents - r.expense_cents, r.sales_cents)}</td>
                    <td className={num}>{share(r.labor_cents, r.sales_cents)}</td>
                    <td className={num}>{dollars(r.cash_cents)}</td>
                    <td className="px-2 py-2" title={r.reason}>
                      {(() => {
                        // A color only with sales behind it (#575); Compare has no targets, so no-target isn't judged here.
                        const s = shownHealth(r.health, r.sales_cents, null);
                        return (
                          <span className="inline-flex items-center gap-1.5">
                            <span aria-hidden="true" className={`inline-block h-2.5 w-2.5 rounded-full ${s === "nodata" ? DOT_CLASS.nodata : DOT[r.health]}`} />
                            {s === "nodata" ? t(SHOWN_WORD.nodata) : t(HEALTH[r.health])}
                          </span>
                        );
                      })()}
                    </td>
                    <td className={num}>{String(r.open_items)}</td>
                  </tr>
                );
              })}
              <tr className="font-semibold">
                <td className="px-2 py-2">{t("ov.total")}</td>
                <td />
                <td className={num}>{dollars(total.sales)}</td>
                <td className={num}>{vsBudget(total.budgetSales, total.budget)}</td>
                <td className={num}>{share(total.sales - total.expense, total.sales)}</td>
                <td className={num}>{share(total.labor, total.sales)}</td>
                <td className={num}>{dollars(total.cash)}</td>
                <td />
                <td className={num}>{String(total.open)}</td>
              </tr>
            </tbody>
          </table>
        </div>
      )}
      <p className="mt-2 text-xs text-slate-600 dark:text-slate-400">{t("ov.note")}</p>
      <div className="mt-4 grid gap-4 sm:grid-cols-2">
        <div className="space-y-1">
          <h3 className="text-sm font-semibold">{t("ov.whoOversees", { name: data.name })}</h3>
          <p className="text-sm">
            {data.overseers.length ? data.overseers.map((o) => `${o.name ?? o.principal.slice(0, 11)}, ${o.role}`).join("; ") : data.group_id === undefined ? t("ov.theOwner") : t("ov.nobody")}
          </p>
          <p className="text-xs text-slate-600 dark:text-slate-400">{t("ov.overseeMeans")}</p>
        </div>
        <div className="space-y-1">
          <h3 className="text-sm font-semibold">{t("ov.needsLook")}</h3>
          <p className="text-sm">{data.needs_look ?? t("ov.allGood")}</p>
        </div>
      </div>
    </section>
  );
}

type TreeLine = { id: bigint; kind: NodeKindKey; name: string; depth: number };

/** Regions, their districts and their locations, in order, for the tree card. */
export function treeLines(groups: GroupView[], places: Map<bigint, string>): TreeLine[] {
  const out: TreeLine[] = [];
  const add = (g: GroupView, depth: number) => {
    out.push({ id: g.id, kind: g.kind, name: g.name, depth });
    for (const d of groups.filter((x) => x.parent_group_id === g.id)) add(d, depth + 1);
    for (const u of g.unit_ids) out.push({ id: u, kind: NodeKindKey.Location, name: places.get(u) ?? `#${u}`, depth: depth + 1 });
  };
  for (const g of groups.filter((x) => x.parent_group_id === undefined || !groups.some((p) => p.id === x.parent_group_id))) add(g, 0);
  return out;
}

const KIND: Partial<Record<NodeKindKey, MessageKey>> = {
  [NodeKindKey.Region]: "ov.kindRegion",
  [NodeKindKey.District]: "ov.kindDistrict",
  [NodeKindKey.Location]: "ov.kindLocation",
};

export type GroupActions = {
  create: (kind: NodeKindKey, name: string, parent: bigint | null) => Promise<unknown>;
  move: (unit: bigint, group: bigint | null) => Promise<unknown>;
  remove: (group: bigint) => Promise<unknown>;
};

/** The tree card; owners and admins also add groups and move locations here. */
export function GroupTree({ groups, nodes, manages, actions, picked }: { groups: GroupView[]; nodes: NodeView[]; manages: boolean; actions: GroupActions; picked?: bigint }) {
  const { t } = useT();
  const locations = nodes.filter((n) => n.kind === NodeKindKey.Location && !n.archived);
  const places = new Map(locations.map((n) => [n.id, n.name]));
  const lines = treeLines(groups, places);
  const groupOf = new Map<bigint, bigint>();
  for (const g of groups) for (const u of g.unit_ids) groupOf.set(u, g.id);
  const regions = groups.filter((g) => g.kind === NodeKindKey.Region);
  const [kind, setKind] = useState<NodeKindKey>(NodeKindKey.Region);
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [error, setError] = useState("");
  const run = (p: Promise<unknown>, after?: () => void) =>
    p.then(
      () => {
        setError("");
        after?.();
      },
      (e: unknown) => setError(e instanceof Error ? e.message : String(e)),
    );
  return (
    <section aria-label={t("ov.tree")} className="space-y-2 rounded-xl border border-slate-200 p-4 dark:border-slate-700">
      <h2 className="text-base font-semibold">{t("ov.tree")}</h2>
      {lines.length === 0 ? <p className="text-sm text-slate-600 dark:text-slate-400">{t("ov.noGroups")}</p> : null}
      <ul className="space-y-0.5">
        {lines.map((l) => (
          <li
            key={`${l.kind}-${l.id}`}
            className={`flex items-center gap-2 rounded-md px-2 py-1 text-sm ${picked === l.id && l.kind !== NodeKindKey.Location ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`}
            style={{ paddingLeft: `${8 + l.depth * 18}px` }}
          >
            <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-bold text-slate-700 dark:bg-slate-800 dark:text-slate-300">{KIND[l.kind] ? t(KIND[l.kind]!) : ""}</span>
            <span>{l.name}</span>
            {manages && l.kind !== NodeKindKey.Location && !groups.some((g) => g.parent_group_id === l.id) && !groups.find((g) => g.id === l.id)?.unit_ids.length ? (
              <button type="button" className="ml-auto text-xs underline" onClick={() => void run(actions.remove(l.id))}>
                {t("ov.remove", { name: l.name })}
              </button>
            ) : null}
          </li>
        ))}
      </ul>
      <p className="text-xs text-slate-600 dark:text-slate-400">{t("ov.treeNote")}</p>
      {manages ? (
        <>
          <form
            className="flex flex-wrap items-end gap-2 border-t border-slate-200 pt-3 dark:border-slate-700"
            onSubmit={(e) => {
              e.preventDefault();
              void run(actions.create(kind, name, kind === NodeKindKey.District && parent ? BigInt(parent) : null), () => setName(""));
            }}
          >
            <label className="text-sm">
              {t("ov.addKind")}
              <select className={`${input} ml-1`} value={kind} onChange={(e) => setKind(e.target.value as NodeKindKey)}>
                <option value={NodeKindKey.Region}>{t("ov.kindRegion")}</option>
                <option value={NodeKindKey.District}>{t("ov.kindDistrict")}</option>
              </select>
            </label>
            <label className="text-sm">
              {t("ov.name")}
              <input className={`${input} ml-1 w-40`} value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            {kind === NodeKindKey.District ? (
              <label className="text-sm">
                {t("ov.underRegion")}
                <select className={`${input} ml-1`} value={parent} onChange={(e) => setParent(e.target.value)}>
                  <option value="">{t("ov.noRegion")}</option>
                  {regions.map((r) => (
                    <option key={String(r.id)} value={String(r.id)}>
                      {r.name}
                    </option>
                  ))}
                </select>
              </label>
            ) : null}
            <button type="submit" className={primary} disabled={!name.trim()}>
              {t("ov.add")}
            </button>
          </form>
          {groups.length && locations.length ? (
            <div className="space-y-1 border-t border-slate-200 pt-3 dark:border-slate-700">
              <h3 className="text-sm font-semibold">{t("ov.placeLocations")}</h3>
              {locations.map((n) => (
                <label key={String(n.id)} className="flex items-center justify-between gap-2 text-sm">
                  {n.name}
                  <select
                    className={input}
                    value={String(groupOf.get(n.id) ?? "")}
                    aria-label={t("ov.groupFor", { name: n.name })}
                    onChange={(e) => void run(actions.move(n.id, e.target.value ? BigInt(e.target.value) : null))}
                  >
                    <option value="">{t("ov.noGroup")}</option>
                    {groups.map((g) => (
                      <option key={String(g.id)} value={String(g.id)}>
                        {g.name}
                      </option>
                    ))}
                  </select>
                </label>
              ))}
              <p className="text-xs text-slate-600 dark:text-slate-400">{t("ov.moveNote")}</p>
            </div>
          ) : null}
        </>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      ) : null}
    </section>
  );
}

type Tab = "compare" | "directives" | "reviews";

export function OversightPage() {
  const { t } = useT();
  const roles = useRoles();
  const [tab, setTab] = useTabParam<Tab>(["compare", "directives", "reviews"], "compare");
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div>
          <Crumbs parent="insights" />
          <h1 className="text-2xl font-semibold">{tab === "compare" ? t("ov.title") : tab === "directives" ? t("dir.title") : t("rev.title")}</h1>
        </div>
        <Tabs
          tabs={(
            [
              ["compare", "ov.tabCompare"],
              ["directives", "ov.tabDirectives"],
              ["reviews", "ov.tabReviews"],
            ] as const
          ).map(([k, label]) => [k, t(label)] as const)}
          value={tab}
          onChange={setTab}
          label={t("ov.tabs")}
        />
      </div>
      {tab === "compare" ? <Compare /> : tab === "directives" ? <Directives /> : <Reviews isOwner={hasOwnerPowers(roles)} onCorrection={() => setTab("directives")} />}
    </div>
  );
}

function Compare() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const grants = useMe().data?.grants ?? [];
  const nodes = useNodes(true).data ?? [];
  const manages = managesOrganization(grants, nodes);
  const groups = useQuery({ queryKey: ["groups", principal], enabled: !!api, queryFn: async () => ok(await api!.groups()), retry: false });
  const list = groups.data ?? [];
  const [picked, setPicked] = useState<bigint | null>(null);
  const comparable = list.filter((g) => g.can_compare);
  const group = picked ?? comparable[0]?.id ?? null;
  const compare = useQuery({
    queryKey: ["compare_group", principal, String(group)],
    enabled: !!api && groups.isSuccess,
    queryFn: async () => ok(await api!.compare_group(group)),
    retry: false,
  });
  const changed = () => {
    void qc.invalidateQueries({ queryKey: ["groups"] });
    void qc.invalidateQueries({ queryKey: ["compare_group"] });
    void qc.invalidateQueries({ queryKey: ["nodes"] });
  };
  const create = useMutation({ mutationFn: async (a: { kind: NodeKindKey; name: string; parent: bigint | null }) => ok(await api!.create_group(a.kind, a.name, a.parent)), onSuccess: changed });
  const move = useMutation({ mutationFn: async (a: { unit: bigint; group: bigint | null }) => ok(await api!.set_group_member(a.unit, a.group)), onSuccess: changed });
  const remove = useMutation({ mutationFn: async (g: bigint) => ok(await api!.remove_group(g)), onSuccess: changed });
  const actions: GroupActions = {
    create: (kind, name, parent) => create.mutateAsync({ kind, name, parent }),
    move: (unit, g) => move.mutateAsync({ unit, group: g }),
    remove: (g) => remove.mutateAsync(g),
  };
  const chip = (id: bigint | null, label: string) => (
    <button
      key={String(id)}
      type="button"
      aria-pressed={group === id}
      className={`rounded-full border px-3 py-1.5 text-sm font-semibold ${group === id ? "border-teal-600 bg-teal-600 text-white" : "border-slate-300 dark:border-slate-600"}`}
      onClick={() => setPicked(id)}
    >
      {label}
    </button>
  );
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-sm text-slate-600 dark:text-slate-400">{t("ov.group")}</span>
        {comparable.map((g) => chip(g.id, g.name))}
        {chip(null, t("ov.all"))}
      </div>
      <div className="flex flex-wrap items-start gap-4">
        <div className="min-w-[16rem] flex-1">
          <GroupTree groups={list} nodes={nodes} manages={manages} actions={actions} picked={group ?? undefined} />
        </div>
        <div className="min-w-0 flex-[3_1_40rem]">
          {compare.data ? (
            <CompareTable data={compare.data} />
          ) : compare.error ? (
            <p className="text-sm text-slate-600 dark:text-slate-400">{t("ov.cantRead")}</p>
          ) : (
            <p className="text-sm">{t("ov.loading")}</p>
          )}
        </div>
      </div>
    </div>
  );
}
