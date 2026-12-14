// Plans > What-if (#314; decisions 0013 and 0035, mockup board 34). Levers on
// top of the current pace, projected for 36 months: cash against the pace and
// the floor, profit, interest and loans, and when the change pays for itself.
// Scenarios are saved and compared, can start a draft budget, and never change
// the books. The canister runs the numbers and checks who may plan.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, type LeverView, type SavedScenarioView, type ScenarioOutcomeView } from "../bindings/organization/organization";
import { money } from "../books/money";
import { button, input, primary } from "../books/style";
import { useT, type MessageKey } from "../i18n";
import { useNodes } from "../shell/data";
import { takeScenario } from "../assistant/drafts";

type Kind = LeverView["__kind__"];
type FieldType = "text" | "int" | "money" | "pct";
type Field = [path: string, label: MessageKey, type: FieldType];

const dollars = (c: bigint) => {
  const abs = c < 0n ? -c : c;
  const text = abs >= 100_000_000n ? `$${(Number(abs) / 100_000_000).toFixed(2)}M` : money(abs).replace(/\.\d\d$/, "");
  return c < 0n ? `-${text}` : text;
};
const noFunding = () => ({ loan_cents: 0n, rate_bp: 0n, term_months: 60 });

export const KINDS: [Kind, MessageKey][] = [
  ["Hire", "wi.kind.hire"],
  ["ChangePrices", "wi.kind.prices"],
  ["OpenLocation", "wi.kind.location"],
  ["Promotion", "wi.kind.promotion"],
  ["LoseClient", "wi.kind.loseClient"],
  ["LaunchLine", "wi.kind.line"],
];

export function newLever(kind: Kind): LeverView {
  switch (kind) {
    case "Hire":
      return { __kind__: "Hire", Hire: { title: "", count: 1, monthly_cost_cents: 0n, monthly_revenue_cents: 0n, start_month: 1, ramp_months: 3 } };
    case "ChangePrices":
      return { __kind__: "ChangePrices", ChangePrices: { change_bp: 0n, start_month: 1 } };
    case "OpenLocation":
      return { __kind__: "OpenLocation", OpenLocation: { name: "", upfront_cents: 0n, monthly_revenue_cents: 0n, monthly_cost_cents: 0n, start_month: 3, ramp_months: 12, funding: noFunding() } };
    case "Promotion":
      return { __kind__: "Promotion", Promotion: { change_bp: 0n, cost_cents: 0n, start_month: 1, months: 1 } };
    case "LoseClient":
      return { __kind__: "LoseClient", LoseClient: { name: "", monthly_revenue_cents: 0n, start_month: 1 } };
    case "LaunchLine":
      return { __kind__: "LaunchLine", LaunchLine: { name: "", upfront_cents: 0n, monthly_revenue_cents: 0n, monthly_cost_cents: 0n, start_month: 1, ramp_months: 6, funding: noFunding() } };
  }
}

const FUNDING: Field[] = [
  ["funding.loan_cents", "wi.f.loan", "money"],
  ["funding.rate_bp", "wi.f.rate", "pct"],
  ["funding.term_months", "wi.f.term", "int"],
];
const FIELDS: Record<Kind, Field[]> = {
  Hire: [
    ["title", "wi.f.title", "text"],
    ["count", "wi.f.count", "int"],
    ["monthly_cost_cents", "wi.f.costEach", "money"],
    ["monthly_revenue_cents", "wi.f.salesEach", "money"],
    ["start_month", "wi.f.start", "int"],
    ["ramp_months", "wi.f.ramp", "int"],
  ],
  ChangePrices: [
    ["change_bp", "wi.f.change", "pct"],
    ["start_month", "wi.f.start", "int"],
  ],
  OpenLocation: [
    ["name", "wi.f.name", "text"],
    ["upfront_cents", "wi.f.upfront", "money"],
    ["monthly_revenue_cents", "wi.f.sales", "money"],
    ["monthly_cost_cents", "wi.f.costs", "money"],
    ["start_month", "wi.f.start", "int"],
    ["ramp_months", "wi.f.ramp", "int"],
    ...FUNDING,
  ],
  Promotion: [
    ["change_bp", "wi.f.change", "pct"],
    ["cost_cents", "wi.f.costMonth", "money"],
    ["start_month", "wi.f.start", "int"],
    ["months", "wi.f.months", "int"],
  ],
  LoseClient: [
    ["name", "wi.f.client", "text"],
    ["monthly_revenue_cents", "wi.f.sales", "money"],
    ["start_month", "wi.f.start", "int"],
  ],
  LaunchLine: [
    ["name", "wi.f.name", "text"],
    ["upfront_cents", "wi.f.upfront", "money"],
    ["monthly_revenue_cents", "wi.f.sales", "money"],
    ["monthly_cost_cents", "wi.f.costs", "money"],
    ["start_month", "wi.f.start", "int"],
    ["ramp_months", "wi.f.ramp", "int"],
    ...FUNDING,
  ],
};

type Body = Record<string, unknown> & { funding?: Record<string, unknown> };
const bodyOf = (l: LeverView) => (l as unknown as Record<string, Body>)[l.__kind__];
const read = (b: Body, path: string) => (path.startsWith("funding.") ? b.funding?.[path.slice(8)] : b[path]);

/** What an input shows for a stored value. */
export function display(v: unknown, type: FieldType): string {
  if (type === "money") return (Number(v as bigint) / 100).toString();
  if (type === "pct") return (Number(v as bigint) / 100).toString();
  return String(v ?? "");
}

/** The stored value for an input, or undefined when it doesn't parse. */
export function parse(text: string, type: FieldType): unknown {
  if (type === "text") return text;
  const n = Number(text.replace(/[$,%\s]/g, "") || "0");
  if (!Number.isFinite(n)) return undefined;
  if (type === "int") return Number.isInteger(n) && n >= 0 ? n : undefined;
  return BigInt(Math.round(n * 100));
}

function withField(l: LeverView, path: string, value: unknown): LeverView {
  const b = { ...bodyOf(l) };
  if (path.startsWith("funding.")) b.funding = { ...b.funding, [path.slice(8)]: value };
  else b[path] = value;
  return { __kind__: l.__kind__, [l.__kind__]: b } as unknown as LeverView;
}

function LeverEditor({ lever, onChange, onRemove }: { lever: LeverView; onChange: (l: LeverView) => void; onRemove: () => void }) {
  const { t } = useT();
  const body = bodyOf(lever);
  const [texts, setTexts] = useState<Record<string, string>>({});
  const label = KINDS.find(([k]) => k === lever.__kind__)![1];
  return (
    <fieldset className="mb-2 rounded border border-slate-200 p-2 dark:border-slate-700">
      <legend className="font-medium">{t(label)}</legend>
      <div className="flex flex-wrap gap-2">
        {FIELDS[lever.__kind__].map(([path, fl, type]) => (
          <label key={path} className="text-sm">
            {t(fl)}{" "}
            <input
              className={`${input} ${type === "text" ? "w-40" : "w-24 text-right"}`}
              value={texts[path] ?? display(read(body, path), type)}
              onChange={(e) => {
                setTexts({ ...texts, [path]: e.target.value });
                const v = parse(e.target.value, type);
                if (v !== undefined) onChange(withField(lever, path, v));
              }}
            />
          </label>
        ))}
        <button type="button" className={`${button} self-end`} onClick={onRemove}>
          {t("wi.remove")}
        </button>
      </div>
    </fieldset>
  );
}

function CashChart({ o }: { o: ScenarioOutcomeView }) {
  const { t } = useT();
  const W = 640;
  const H = 180;
  const all = [o.cash_today_cents, ...o.cash, ...o.pace_cash, ...(o.floor_cents !== undefined ? [o.floor_cents] : [])];
  const lo = all.reduce((a, b) => (b < a ? b : a));
  const hi = all.reduce((a, b) => (b > a ? b : a));
  const span = hi - lo === 0n ? 1n : hi - lo;
  const x = (i: number) => 30 + (i * (W - 40)) / o.cash.length;
  const y = (v: bigint) => 10 + Number(((hi - v) * BigInt(H - 20)) / span);
  const path = (vs: BigInt64Array | bigint[]) => [`M${x(0)},${y(o.cash_today_cents)}`, ...[...vs].map((v, i) => `L${x(i + 1)},${y(v)}`)].join(" ");
  return (
    <svg viewBox={`0 0 ${W} ${H + 16}`} role="img" aria-label={t("wi.chartLabel")} className="w-full max-w-2xl">
      {o.floor_cents !== undefined && <line x1={30} x2={W - 10} y1={y(o.floor_cents)} y2={y(o.floor_cents)} className="stroke-red-600" strokeDasharray="4 3" />}
      <path d={path(o.pace_cash)} className="fill-none stroke-slate-400" strokeWidth={1.5} strokeDasharray="5 4" />
      <path d={path(o.cash)} className="fill-none stroke-teal-700" strokeWidth={2} />
      {[0, 6, 12, 18, 24, 30, 36].map((m) => (
        <text key={m} x={x(m)} y={H + 12} textAnchor="middle" className="fill-slate-500 text-[10px]">
          {m === 0 ? t("wi.now") : `M${m}`}
        </text>
      ))}
    </svg>
  );
}

/** The figures under the chart. */
export function Facts({ o }: { o: ScenarioOutcomeView }) {
  const { t } = useT();
  const rows: [MessageKey, string][] = [
    ["wi.profitYear1", `${dollars(o.profit_year1_cents)} (${t("wi.pace")} ${dollars(o.pace_profit_year1_cents)})`],
    ["wi.profit3y", `${dollars(o.profit_3y_cents)} (${t("wi.pace")} ${dollars(o.pace_profit_3y_cents)})`],
    ["wi.lowestCash", t("wi.inMonth", { amount: dollars(o.lowest_cash_cents), m: o.lowest_month })],
    ["wi.interest", dollars(o.interest_cents)],
    ["wi.loanOwed", dollars(o.loan_owed_cents)],
    ["wi.paysBack", o.pays_back_month !== undefined ? t("wi.month", { m: o.pays_back_month }) : t("wi.notIn36")],
  ];
  const underFloor = o.floor_cents !== undefined && o.lowest_cash_cents < o.floor_cents;
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 text-sm">
      {rows.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-slate-500">{t(k)}</dt>
          <dd>{v}</dd>
        </div>
      ))}
      {underFloor && (
        <dd className="col-span-2 text-red-700" role="status">
          {t("wi.underFloor", { floor: dollars(o.floor_cents!) })}
        </dd>
      )}
    </dl>
  );
}

export function CompareTable({ pace, saved }: { pace?: ScenarioOutcomeView; saved: SavedScenarioView[] }) {
  const { t } = useT();
  return (
    <div className="table-wrap">
      <table className="w-full text-sm">
        <thead>
          <tr>
            <th className="text-left">{t("wi.colScenario")}</th>
            <th className="text-right">{t("wi.profitYear1")}</th>
            <th className="text-right">{t("wi.profit3y")}</th>
            <th className="text-right">{t("wi.lowestCash")}</th>
            <th className="text-right">{t("wi.paysBack")}</th>
          </tr>
        </thead>
        <tbody>
          {pace && (
            <tr>
              <td>{t("wi.currentPace")}</td>
              <td className="text-right">{dollars(pace.pace_profit_year1_cents)}</td>
              <td className="text-right">{dollars(pace.pace_profit_3y_cents)}</td>
              <td className="text-right">{dollars([...pace.pace_cash].reduce((a, b) => (b < a ? b : a), pace.cash_today_cents))}</td>
              <td className="text-right">{t("wi.na")}</td>
            </tr>
          )}
          {saved.map((s) => (
            <tr key={s.id.toString()}>
              <td>{s.name}</td>
              <td className="text-right">{dollars(s.outcome.profit_year1_cents)}</td>
              <td className="text-right">{dollars(s.outcome.profit_3y_cents)}</td>
              <td className="text-right">{dollars(s.outcome.lowest_cash_cents)}</td>
              <td className="text-right">{s.outcome.pays_back_month !== undefined ? t("wi.month", { m: s.outcome.pays_back_month }) : t("wi.notIn36")}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** JSON for query keys: bigints as strings. */
const keyOf = (v: unknown) => JSON.stringify(v, (_, x) => (typeof x === "bigint" ? x.toString() : x));

export function WhatIf() {
  const { api, principal } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const nodes = useNodes(true).data ?? [];
  const root = nodes.find((n) => n.kind === NodeKindKey.Organization);
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const units = nodes.filter((n) => [NodeKindKey.HeadOffice, NodeKindKey.HoldingOffice, NodeKindKey.Location].includes(n.kind) && !n.archived);
  // A what-if Ask drafted (#332) opens here, still unsaved.
  const [fromAsk] = useState(takeScenario);
  const [scopePick, setScopePick] = useState<bigint | undefined>(fromAsk?.scope_id);
  const scope = scopePick ?? root?.id;
  const [current, setCurrent] = useState<bigint | undefined>();
  const [name, setName] = useState(fromAsk?.name ?? "");
  const [levers, setLevers] = useState<LeverView[]>(fromAsk ? [...fromAsk.levers] : []);
  const [addKind, setAddKind] = useState<Kind>("Hire");
  const [budgetUnit, setBudgetUnit] = useState("");
  const [budgetYear, setBudgetYear] = useState(() => String(new Date().getFullYear() + 1));

  const outcome = useQuery({
    queryKey: ["run_scenario", principal, scope?.toString(), keyOf(levers)],
    enabled: !!api && scope !== undefined,
    queryFn: async () => ok(await api!.run_scenario(scope!, levers)),
  });
  const saved = useQuery({ queryKey: ["scenarios", principal, scope?.toString()], enabled: !!api && scope !== undefined, queryFn: async () => ok(await api!.scenarios(scope!)) });
  const refresh = () => void qc.invalidateQueries({ queryKey: ["scenarios"] });
  const save = useMutation({
    mutationFn: async () => ok(await api!.save_scenario(current ?? null, scope!, name, levers)),
    onSuccess: (id) => {
      setCurrent(id);
      refresh();
    },
  });
  const remove = useMutation({
    mutationFn: async () => ok(await api!.delete_scenario(current!)),
    onSuccess: () => {
      setCurrent(undefined);
      setName("");
      setLevers([]);
      refresh();
    },
  });
  const toBudget = useMutation({ mutationFn: async () => ok(await api!.budget_from_scenario(current!, BigInt(budgetUnit), Number(budgetYear))) });
  const open = (s?: SavedScenarioView) => {
    setCurrent(s?.id);
    setName(s?.name ?? "");
    setLevers(s ? [...s.levers] : []);
    save.reset();
    toBudget.reset();
  };
  const error = [outcome, saved].find((q) => q.isError)?.error ?? [save, remove, toBudget].find((m) => m.isError)?.error;

  return (
    <div>
      <p className="text-sm text-slate-500">{t("wi.neverBooks")}</p>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <label>
          {t("bva.scope")}{" "}
          <select
            className={input}
            value={scope?.toString() ?? ""}
            onChange={(e) => {
              setScopePick(BigInt(e.target.value));
              open(undefined);
            }}
          >
            {root && <option value={root.id.toString()}>{t("wi.wholeOrg")}</option>}
            {companies.map((c) => (
              <option key={c.id.toString()} value={c.id.toString()}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("wi.scenario")}{" "}
          <select className={input} value={current?.toString() ?? ""} onChange={(e) => open(saved.data?.find((s) => s.id.toString() === e.target.value))}>
            <option value="">{t("wi.newScenario")}</option>
            {saved.data?.map((s) => (
              <option key={s.id.toString()} value={s.id.toString()}>
                {s.name}
              </option>
            ))}
          </select>
        </label>
      </div>
      {error && <p role="alert">{(error as Error).message}</p>}
      <div className="flex flex-col gap-6 lg:flex-row">
        <section className="lg:w-1/2">
          <h2>{t("wi.levers")}</h2>
          {levers.map((l, i) => (
            <LeverEditor key={`${i}:${l.__kind__}`} lever={l} onChange={(n) => setLevers(levers.map((x, j) => (j === i ? n : x)))} onRemove={() => setLevers(levers.filter((_, j) => j !== i))} />
          ))}
          <div className="flex gap-2">
            <select className={input} aria-label={t("wi.leverKind")} value={addKind} onChange={(e) => setAddKind(e.target.value as Kind)}>
              {KINDS.map(([k, label]) => (
                <option key={k} value={k}>
                  {t(label)}
                </option>
              ))}
            </select>
            <button type="button" className={button} disabled={levers.length >= 12} onClick={() => setLevers([...levers, newLever(addKind)])}>
              {t("wi.addLever")}
            </button>
          </div>
          <p className="mt-1 text-sm text-slate-500">{t("wi.monthsNote")}</p>
        </section>
        <section className="min-w-0 flex-1">
          <h2>{t("wi.cash36")}</h2>
          {outcome.data && (
            <>
              <CashChart o={outcome.data} />
              <p className="text-sm text-slate-500">{t("wi.legend")}</p>
              <Facts o={outcome.data} />
            </>
          )}
        </section>
      </div>
      <div className="mt-4 flex flex-wrap items-center gap-2">
        <input className={input} aria-label={t("wi.name")} placeholder={t("wi.name")} value={name} onChange={(e) => setName(e.target.value)} />
        <button type="button" className={primary} disabled={save.isPending || !name.trim()} onClick={() => save.mutate()}>
          {current ? t("wi.saveChanges") : t("wi.save")}
        </button>
        {current && (
          <button type="button" className={button} disabled={remove.isPending} onClick={() => remove.mutate()}>
            {t("wi.delete")}
          </button>
        )}
        {save.isSuccess && <span role="status">{t("bva.saved")}</span>}
      </div>
      {current && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <select className={input} aria-label={t("wi.budgetPlace")} value={budgetUnit} onChange={(e) => setBudgetUnit(e.target.value)}>
            <option value="">{t("wi.budgetPlace")}</option>
            {units.map((u) => (
              <option key={u.id.toString()} value={u.id.toString()}>
                {u.name}
              </option>
            ))}
          </select>
          <input className={`${input} w-20`} aria-label={t("wi.budgetYear")} value={budgetYear} onChange={(e) => setBudgetYear(e.target.value)} />
          <button type="button" className={button} disabled={!budgetUnit || toBudget.isPending} onClick={() => toBudget.mutate()}>
            {t("wi.toBudget")}
          </button>
          {toBudget.isSuccess && <span role="status">{t("wi.budgetStarted")}</span>}
        </div>
      )}
      <p className="text-sm text-slate-500">{t("wi.toBudgetNote")}</p>
      <h2 className="mt-4">{t("wi.compare")}</h2>
      <CompareTable pace={outcome.data} saved={saved.data ?? []} />
    </div>
  );
}
