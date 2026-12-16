// Insights › Plans as one page for owners (decision 0070, #541, mockup board 72):
// will cash stay above the floor, one card per place with its plan status and
// one main button, and Try a change in plain words. The detailed screens
// (budget grid and versions, budget vs actual, the forecast week by week, the
// full what-if) stay one link away. Same endpoints, approvals and limits; plans
// never change the books.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useCallback, useEffect, useRef, useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  BudgetStatus,
  NodeKindKey,
  type BudgetComparisonView,
  type BudgetVersionView,
  type CashForecastView,
  type LeverView,
  type NodeView,
  type ScenarioOutcomeView,
} from "../bindings/organization/organization";
import { money, parseMoney, periodOfDate } from "../books/money";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { useNodes } from "../shell/data";
import { defaultYear } from "./PlansPage";
import { StatusChip, type Tone } from "../ui/StatusChip";

const UNIT_KINDS = [NodeKindKey.HeadOffice, NodeKindKey.HoldingOffice, NodeKindKey.Location];
const dollars = (c: bigint) => money(c).replace(/\.00$/, "");
const card = "flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900";
const chip = "min-h-11 rounded-full border px-4 text-sm font-semibold";
const chipOn = "border-teal-700 bg-teal-50 text-teal-900 dark:border-teal-400 dark:bg-teal-950 dark:text-teal-100";
const chipOff = "border-slate-300 dark:border-slate-700";
const chipSm = "min-h-9 rounded-full border px-3 text-xs font-semibold";
const primary = "min-h-11 rounded-lg bg-teal-700 px-4 text-sm font-semibold text-white hover:bg-teal-800 disabled:opacity-60 dark:bg-teal-400 dark:text-slate-950";
const plain =
  "flex min-h-11 items-center justify-center rounded-lg border border-slate-300 px-4 text-sm font-semibold hover:bg-slate-50 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const warnText = "text-amber-800 dark:text-amber-300";

type T = (k: MessageKey, v?: Record<string, string | number>) => string;

function weekOf(start: string | undefined): string {
  if (!start) return "";
  const [y, m, d] = start.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });
}

/** One sentence on cash for the next 13 weeks, and whether it is a warning. */
export function cashSentence(f: CashForecastView, t: T): { text: string; warn: boolean } {
  const lowest = dollars(f.lowest_cents);
  const week = weekOf(f.weeks[f.lowest_week]?.start);
  if (f.floor_cents !== undefined && f.under_floor_week !== undefined)
    return { text: t("plansHome.cashUnder", { floor: dollars(f.floor_cents), week: weekOf(f.weeks[f.under_floor_week]?.start) }), warn: true };
  if (f.floor_cents !== undefined) return { text: t("plansHome.cashAbove", { floor: dollars(f.floor_cents), lowest, week }), warn: false };
  return { text: t("plansHome.cashNoFloor", { lowest, week }), warn: false };
}

export type PlaceState = { kind: "none" } | { kind: "draft"; version: BudgetVersionView } | { kind: "waiting"; version: BudgetVersionView } | { kind: "approved"; version: BudgetVersionView };

/** What a place's plan needs, from its versions (newest first). */
export function placeState(versions: BudgetVersionView[]): PlaceState {
  const open = versions.find((v) => v.status !== BudgetStatus.Superseded);
  if (!open) return { kind: "none" };
  if (open.status === BudgetStatus.Submitted) return { kind: "waiting", version: open };
  if (open.status === BudgetStatus.Approved) return { kind: "approved", version: open };
  return { kind: "draft", version: open };
}

/** This month's sales and spending as a percent of plan, and the largest overspend. */
export function monthAgainstPlan(c: BudgetComparisonView): { salesPct?: number; spendPct?: number; worst?: { name: string; over: bigint; pct: number } } {
  const pct = (a: bigint, b: bigint) => (b > 0n ? Math.round((Number(a) / Number(b)) * 100) : undefined);
  let salesA = 0n,
    salesB = 0n,
    spendA = 0n,
    spendB = 0n;
  let worst: { name: string; over: bigint; pct: number } | undefined;
  for (const r of c.categories) {
    if (r.revenue) {
      salesA += r.actual_cents;
      salesB += r.budget_cents;
    } else {
      spendA += r.actual_cents;
      spendB += r.budget_cents;
      const over = r.actual_cents - r.budget_cents;
      if (r.over && over > 0n && (!worst || over > worst.over)) worst = { name: r.name, over, pct: pct(over, r.budget_cents) ?? 0 };
    }
  }
  return { salesPct: pct(salesA, salesB), spendPct: pct(spendA, spendB), worst };
}

function CashAhead() {
  const { api, principal } = useAuth();
  const { t } = useT();
  const f = useQuery({ queryKey: ["cash_forecast", principal, "all"], enabled: !!api, retry: false, queryFn: async () => ok(await api!.cash_forecast(null)) });
  if (!f.data || f.data.weeks.length === 0) return null;
  const s = cashSentence(f.data, t);
  const ends = f.data.weeks.map((w) => w.cash_end_cents);
  const top = ends.reduce((a, b) => (b > a ? b : a), 1n);
  const floor = f.data.floor_cents;
  return (
    <section aria-label={t("plansHome.cashTitle")} className={card}>
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex max-w-xl flex-col gap-1">
          <span className="text-sm text-slate-600 dark:text-slate-400">{t("plansHome.cashTitle")}</span>
          <p className={`text-lg font-bold ${s.warn ? warnText : ""}`}>{s.text}</p>
        </div>
        <div aria-hidden="true" className="flex h-16 items-end gap-1">
          {ends.map((c, i) => (
            <div
              key={i}
              className={`w-3 rounded-sm ${i === f.data!.lowest_week || (floor !== undefined && c < floor) ? "bg-amber-600" : "bg-teal-700 dark:bg-teal-400"}`}
              style={{ height: `${c > 0n ? Math.max(4, Number((c * 64n) / top)) : 4}px` }}
            />
          ))}
        </div>
      </div>
      <Link to="/plans" search={{ tab: "forecast" }} className="flex min-h-11 items-center text-sm font-semibold text-teal-800 underline dark:text-teal-300">
        {t("plansHome.weekByWeek")}
      </Link>
    </section>
  );
}

const GROWTH = [0, 5, 10, 15];

/**
 * One place's plan as a table row (#579, board 88; was one card per place on
 * board 72): its status, what the plan says, and one button. Each row reads its
 * own versions, through the same guarded calls as before.
 */
function PlaceRow({ unit, year, startAll, onState }: { unit: NodeView; year: number; startAll: number; onState: (id: bigint, startable: boolean) => void }) {
  const { api, principal } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const [growth, setGrowth] = useState(5);
  const versions = useQuery({ queryKey: ["budget_versions", principal, unit.id.toString(), year], enabled: !!api, queryFn: async () => ok(await api!.budget_versions(unit.id, year)) });
  const state = placeState(versions.data?.versions ?? []);
  const waitingId = state.kind === "waiting" ? state.version.id : undefined;
  const detail = useQuery({ queryKey: ["budget", principal, waitingId?.toString()], enabled: !!api && waitingId !== undefined, queryFn: async () => ok(await api!.budget(waitingId!)) });
  const month = periodOfDate(new Date());
  const against = useQuery({
    queryKey: ["budget_vs_actual", principal, unit.legal_entity_id?.toString(), unit.id.toString(), month, month],
    enabled: !!api && state.kind === "approved" && unit.legal_entity_id !== undefined,
    retry: false,
    queryFn: async () => ok(await api!.budget_vs_actual(unit.legal_entity_id!, unit.id, month, month)),
  });
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: ["budget_versions"] });
    void qc.invalidateQueries({ queryKey: ["budget"] });
    void qc.invalidateQueries({ queryKey: ["tasks"] });
  };
  const start = useMutation({
    mutationFn: async (g: number) => {
      const id = ok(await api!.start_budget(unit.id, year));
      ok(await api!.fill_budget_from_last_year(id, g));
      return id;
    },
    onSuccess: refresh,
  });
  const decide = useMutation({ mutationFn: async (approve: boolean) => ok(await api!.decide_budget(waitingId!, approve, "")), onSuccess: refresh });
  const startable = !!versions.data && state.kind === "none" && versions.data.can_draft;
  useEffect(() => onState(unit.id, startable), [unit.id, startable, onState]);
  // "Start all from last year" above the table starts every row that has no plan yet.
  const seen = useRef(startAll);
  useEffect(() => {
    if (startAll !== seen.current) {
      seen.current = startAll;
      if (startable && !start.isPending) start.mutate(5);
    }
  }, [startAll, startable, start]);
  const edit = { tab: "budgets", unit: unit.id.toString() };
  const error = (versions.error ?? start.error ?? decide.error) as Error | null;
  const chipOf: Record<PlaceState["kind"], [MessageKey, Tone]> = {
    none: ["plansHome.tagNone", "neutral"],
    draft: ["plansHome.tagDraft", "neutral"],
    waiting: ["plansHome.tagWaiting", "wait"],
    approved: ["plansHome.tagApproved", "good"],
  };
  const m = against.data ? monthAgainstPlan(against.data) : undefined;
  const [chipKey, tone] = chipOf[state.kind];
  return (
    <tr aria-label={unit.name} className="border-t border-slate-100 align-middle dark:border-slate-800">
      <th scope="row" className="py-3 pr-3 text-left font-semibold">
        {unit.name}
      </th>
      <td className="py-3 pr-3">{versions.data && <StatusChip tone={tone}>{t(chipKey)}</StatusChip>}</td>
      <td className="py-3 pr-3 text-sm text-slate-700 dark:text-slate-300">
        {error && <p role="alert">{error.message}</p>}
        {startable && (
          <div role="group" aria-label={t("plansHome.growth")} className="flex flex-wrap gap-1.5">
            {GROWTH.map((g) => (
              <button key={g} type="button" aria-pressed={g === growth} className={`${chipSm} ${g === growth ? chipOn : chipOff}`} onClick={() => setGrowth(g)}>
                {g === 0 ? t("plansHome.same") : `+${g}%`}
              </button>
            ))}
          </div>
        )}
        {versions.data && state.kind === "none" && !versions.data.can_draft && t("plansHome.noneWait")}
        {state.kind === "draft" &&
          (state.version.status === BudgetStatus.Returned ? t("plansHome.returned", { note: state.version.note || "-" }) : t("plansHome.rowDraft", { sales: dollars(state.version.money_in_cents) }))}
        {state.kind === "waiting" &&
          t("plansHome.rowWaiting", { who: state.version.updated_by, sales: dollars(state.version.money_in_cents), profit: dollars(state.version.money_in_cents - state.version.money_out_cents) })}
        {state.kind === "approved" &&
          (m?.worst
            ? t("plansHome.worst", { name: m.worst.name, amount: dollars(m.worst.over), pct: m.worst.pct })
            : m?.salesPct !== undefined
              ? t("plansHome.rowSalesPct", { pct: m.salesPct })
              : t("plansHome.onPlan"))}
      </td>
      <td className="py-3 text-right">
        <div className="flex flex-wrap justify-end gap-2">
          {startable && (
            <button type="button" className={primary} disabled={start.isPending} onClick={() => start.mutate(growth)}>
              {t("plansHome.startShort")}
            </button>
          )}
          {state.kind === "draft" && (
            <Link to="/plans" search={edit} className={plain}>
              {t("plansHome.continue")}
            </Link>
          )}
          {state.kind === "waiting" &&
            (detail.data?.can_decide ? (
              <>
                <button type="button" className={primary} disabled={decide.isPending} onClick={() => decide.mutate(true)}>
                  {t("plansHome.approve")}
                </button>
                <Link to="/plans" search={edit} className={plain}>
                  {t("plansHome.sendBack")}
                </Link>
              </>
            ) : (
              <Link to="/plans" search={edit} className={plain}>
                {t("plansHome.look")}
              </Link>
            ))}
          {state.kind === "approved" && (
            <Link to="/plans" search={m?.worst ? { tab: "actual" } : edit} className={plain}>
              {m?.worst ? t("plansHome.seeOver") : t("plansHome.look")}
            </Link>
          )}
        </div>
      </td>
    </tr>
  );
}

/** Every place's plan in one table, with "Start all" for those without one. */
export function PlacesTable({ units, yearOf }: { units: NodeView[]; yearOf: (u: NodeView) => number }) {
  const { t } = useT();
  const [startAll, setStartAll] = useState(0);
  const [startable, setStartable] = useState<Record<string, boolean>>({});
  const onState = useCallback((id: bigint, can: boolean) => setStartable((s) => (s[id.toString()] === can ? s : { ...s, [id.toString()]: can })), []);
  const none = Object.values(startable).filter(Boolean).length;
  return (
    <section aria-label={t("plansHome.places")} className={card}>
      <div className="flex flex-wrap items-center gap-3">
        <h2 className="text-lg font-semibold">{t("plansHome.places")}</h2>
        {none > 0 && <StatusChip>{t("plansHome.noPlanCount", { count: none, total: units.length })}</StatusChip>}
        {none > 1 && (
          <button type="button" className={`${plain} ml-auto`} onClick={() => setStartAll((n) => n + 1)}>
            {t("plansHome.startAll", { count: none })}
          </button>
        )}
      </div>
      <div className="table-wrap">
        <table className="w-full text-sm">
          <thead>
            <tr className="text-left text-xs font-semibold text-slate-600 dark:text-slate-400">
              <th scope="col" className="py-2 pr-3">
                {t("plansHome.colPlace")}
              </th>
              <th scope="col" className="py-2 pr-3">
                {t("plansHome.colStatus")}
              </th>
              <th scope="col" className="py-2 pr-3">
                {t("plansHome.colPlan")}
              </th>
              <th scope="col" className="py-2">
                <span className="sr-only">{t("plansHome.colAction")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {units.map((u) => (
              <PlaceRow key={u.id.toString()} unit={u} year={yearOf(u)} startAll={startAll} onState={onState} />
            ))}
          </tbody>
        </table>
      </div>
    </section>
  );
}

type Kind = LeverView["__kind__"];
type Simple = [key: string, label: MessageKey, type: "money" | "pct"];

/** The few plain fields each change asks for; the rest take sensible defaults. */
export const SIMPLE: Record<Kind, { label: MessageKey; fields: Simple[] }> = {
  ChangePrices: { label: "plansHome.lever.prices", fields: [["change_bp", "plansHome.f.byHowMuch", "pct"]] },
  Hire: {
    label: "plansHome.lever.hire",
    fields: [
      ["monthly_cost_cents", "plansHome.f.costMonth", "money"],
      ["monthly_revenue_cents", "plansHome.f.salesMonth", "money"],
    ],
  },
  OpenLocation: {
    label: "plansHome.lever.place",
    fields: [
      ["upfront_cents", "plansHome.f.setup", "money"],
      ["monthly_revenue_cents", "plansHome.f.salesMonth", "money"],
      ["monthly_cost_cents", "plansHome.f.costMonth", "money"],
    ],
  },
  Promotion: {
    label: "plansHome.lever.promo",
    fields: [
      ["change_bp", "plansHome.f.moreSales", "pct"],
      ["cost_cents", "plansHome.f.costMonth", "money"],
    ],
  },
  LoseClient: { label: "plansHome.lever.drop", fields: [["monthly_revenue_cents", "plansHome.f.lostMonth", "money"]] },
  LaunchLine: {
    label: "plansHome.lever.line",
    fields: [
      ["upfront_cents", "plansHome.f.setup", "money"],
      ["monthly_revenue_cents", "plansHome.f.salesMonth", "money"],
    ],
  },
};
const KIND_ORDER: Kind[] = ["ChangePrices", "Hire", "OpenLocation", "Promotion", "LoseClient", "LaunchLine"];
const noFunding = { loan_cents: 0n, rate_bp: 0n, term_months: 60 };

/** A lever from the plain fields (dollars or percent as typed), or undefined while any is empty or wrong. */
export function leverFrom(kind: Kind, texts: Record<string, string>, name: string): LeverView | undefined {
  const v: Record<string, bigint> = {};
  for (const [key, , type] of SIMPLE[kind].fields) {
    const text = (texts[key] ?? "").trim();
    if (!text) return undefined;
    if (type === "pct") {
      const n = Number(text.replace(/[%\s]/g, ""));
      if (!Number.isFinite(n)) return undefined;
      v[key] = BigInt(Math.round(n * 100));
    } else {
      const c = parseMoney(text);
      if (c === null || c === undefined) return undefined;
      v[key] = c;
    }
  }
  switch (kind) {
    case "ChangePrices":
      return { __kind__: "ChangePrices", ChangePrices: { change_bp: v.change_bp, start_month: 1 } };
    case "Hire":
      return { __kind__: "Hire", Hire: { title: name, count: 1, monthly_cost_cents: v.monthly_cost_cents, monthly_revenue_cents: v.monthly_revenue_cents, start_month: 1, ramp_months: 3 } };
    case "OpenLocation":
      return {
        __kind__: "OpenLocation",
        OpenLocation: {
          name,
          upfront_cents: v.upfront_cents,
          monthly_revenue_cents: v.monthly_revenue_cents,
          monthly_cost_cents: v.monthly_cost_cents,
          start_month: 3,
          ramp_months: 12,
          funding: noFunding,
        },
      };
    case "Promotion":
      return { __kind__: "Promotion", Promotion: { change_bp: v.change_bp, cost_cents: v.cost_cents, start_month: 1, months: 1 } };
    case "LoseClient":
      return { __kind__: "LoseClient", LoseClient: { name, monthly_revenue_cents: v.monthly_revenue_cents, start_month: 1 } };
    case "LaunchLine":
      return {
        __kind__: "LaunchLine",
        LaunchLine: { name, upfront_cents: v.upfront_cents, monthly_revenue_cents: v.monthly_revenue_cents, monthly_cost_cents: 0n, start_month: 1, ramp_months: 6, funding: noFunding },
      };
  }
}

/** The result in one line, and whether cash stays above the floor. */
export function resultLines(o: ScenarioOutcomeView, t: T): { profit: string; cash: string; warn: boolean } {
  const diff = o.profit_year1_cents - o.pace_profit_year1_cents;
  const profit = diff >= 0n ? t("plansHome.moreProfit", { amount: dollars(diff) }) : t("plansHome.lessProfit", { amount: dollars(-diff) });
  const payback = o.pays_back_month !== undefined ? ` ${t("plansHome.paysBack", { m: o.pays_back_month })}` : "";
  const under = o.floor_cents !== undefined && o.lowest_cash_cents < o.floor_cents;
  const cash = under ? t("plansHome.cashUnderIf", { floor: dollars(o.floor_cents!), m: o.lowest_month }) : t("plansHome.cashLowest", { amount: dollars(o.lowest_cash_cents), m: o.lowest_month });
  return { profit: profit + payback, cash, warn: under };
}

function TryAChange({ scope }: { scope: bigint }) {
  const { api, principal } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const [kind, setKind] = useState<Kind>("ChangePrices");
  const [texts, setTexts] = useState<Record<string, string>>({});
  const name = t(SIMPLE[kind].label);
  const lever = leverFrom(kind, texts, name);
  const outcome = useQuery({
    queryKey: ["run_scenario", principal, scope.toString(), kind, JSON.stringify(texts)],
    enabled: !!api && lever !== undefined,
    retry: false,
    queryFn: async () => ok(await api!.run_scenario(scope, [lever!])),
  });
  const save = useMutation({
    mutationFn: async () => ok(await api!.save_scenario(null, scope, name, [lever!])),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["scenarios"] }),
  });
  const r = outcome.data ? resultLines(outcome.data, t) : undefined;
  return (
    <section aria-label={t("plansHome.tryTitle")} className={card}>
      <div className="flex flex-col gap-1">
        <h2 className="text-lg font-semibold">{t("plansHome.tryTitle")}</h2>
        <p className="text-sm text-slate-700 dark:text-slate-300">{t("plansHome.tryText")}</p>
      </div>
      <div role="group" aria-label={t("plansHome.tryTitle")} className="flex flex-wrap gap-2">
        {KIND_ORDER.map((k) => (
          <button
            key={k}
            type="button"
            aria-pressed={k === kind}
            className={`${chip} ${k === kind ? chipOn : chipOff}`}
            onClick={() => {
              setKind(k);
              setTexts({});
              save.reset();
            }}
          >
            {t(SIMPLE[k].label)}
          </button>
        ))}
      </div>
      <div className="grid gap-4 md:grid-cols-2">
        <div className="flex flex-col gap-3">
          {SIMPLE[kind].fields.map(([key, label, type]) => (
            <label key={key} className="flex flex-col gap-1 text-sm font-semibold">
              {t(label)}
              <input
                className="min-h-11 rounded-lg border border-slate-300 px-3 font-normal dark:border-slate-700 dark:bg-slate-900"
                inputMode="decimal"
                placeholder={type === "pct" ? "5%" : "$"}
                value={texts[key] ?? ""}
                onChange={(e) => setTexts((s) => ({ ...s, [key]: e.target.value }))}
              />
            </label>
          ))}
        </div>
        <div className="flex flex-col gap-2 rounded-lg bg-teal-50 p-4 dark:bg-teal-950">
          {!lever && <p className="text-sm text-slate-700 dark:text-slate-300">{t("plansHome.fillIn")}</p>}
          {outcome.isError && <p role="alert">{(outcome.error as Error).message}</p>}
          {r && (
            <>
              <p className="text-lg font-bold text-teal-900 dark:text-teal-100">{r.profit}</p>
              <p className={`text-sm ${r.warn ? warnText : "text-slate-700 dark:text-slate-300"}`}>{r.cash}</p>
            </>
          )}
          <div className="flex flex-wrap gap-2">
            <button type="button" className={primary} disabled={!r || save.isPending || save.isSuccess} onClick={() => save.mutate()}>
              {save.isSuccess ? t("plansHome.saved") : t("plansHome.save")}
            </button>
            <Link to="/plans" search={{ tab: "whatif" }} className={plain}>
              {t("plansHome.moreOptions")}
            </Link>
          </div>
          {save.isError && <p role="alert">{(save.error as Error).message}</p>}
        </div>
      </div>
    </section>
  );
}

export function PlansOverview() {
  const { t } = useT();
  const nodes = useNodes(true).data ?? [];
  const units = nodes.filter((n) => UNIT_KINDS.includes(n.kind) && !n.archived);
  const root = nodes.find((n) => n.kind === NodeKindKey.Organization);
  const scope = root?.id ?? nodes.find((n) => n.kind === NodeKindKey.LegalEntity)?.id;
  const [today] = useState(() => new Date());
  const fyOf = (u: NodeView) => nodes.find((n) => n.id === u.legal_entity_id)?.entity?.fiscal_year_start_month ?? 1;
  const year = units[0] ? defaultYear(today, fyOf(units[0])) : today.getFullYear();
  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-col gap-1">
        <h2 className="text-2xl font-bold">{t("plansHome.title", { year })}</h2>
        <p className="text-slate-700 dark:text-slate-300">{t("plansHome.intro", { year })}</p>
      </div>
      <CashAhead />
      {units.length === 0 && <p>{t("plans.noUnits")}</p>}
      {units.length > 0 && <PlacesTable units={units} yearOf={(u) => defaultYear(today, fyOf(u))} />}
      {scope !== undefined && <TryAChange scope={scope} />}
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("plansHome.gridNote")}</p>
    </div>
  );
}
