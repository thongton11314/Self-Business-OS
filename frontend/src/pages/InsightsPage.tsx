// Insights (#99; decision 0013, mockup boards 13 to 15): trends over 1 to 3
// years with the year before and imported months shaded, year over year,
// run-rate figures, revenue growth by location or business line, and return on
// what was invested in each location and business line. Read-only; the
// canister decides which places a person sees.
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { InsightKind, type InsightsView, type RoiView } from "../bindings/organization/organization";
import { periodLabel, periodOfDate } from "../books/money";
import { button, input, table, th } from "../books/style";
import { EChart } from "../charts/EChart";
import { change, changeText, compounded, margin, paybackText, roiOption, roiPercent, short, trendOption, trendSentence } from "../insights/figures";
import { LoyaltyPanel } from "../insights/Loyalty";
import { scopeFromKey, scopeKey } from "../reports/StatementView";

type Tab = "Trends" | "Run rate" | "Programs and ROI" | "Customers and loyalty";
const TABS: Tab[] = ["Trends", "Run rate", "Programs and ROI", "Customers and loyalty"];

const card = "flex min-w-0 flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900";

function Kpi({ label, value, note }: { label: string; value: string; note: string }) {
  return (
    <div className={card}>
      <span className="text-sm font-medium text-slate-500">{label}</span>
      <span className="text-2xl font-bold tabular-nums">{value}</span>
      <span className="text-xs font-medium text-slate-600 dark:text-slate-400">{note}</span>
    </div>
  );
}

const pct = (n: number | null, digits = 0) => (n === null ? "–" : `${n.toFixed(digits)}%`);

export function Trends({ data }: { data: InsightsView }) {
  const [years, setYears] = useState(1);
  const [split, setSplit] = useState<InsightKind>(InsightKind.Location);
  const option = useMemo(() => trendOption(data.months, years), [data, years]);
  const r = data.run_rate;
  const m12 = margin(r.trailing12_profit_cents, r.trailing12_revenue_cents);
  const mPrior = margin(r.prior12_profit_cents, r.prior12_revenue_cents);
  const growth = compounded(data.years);
  const rows = data.growth.filter((g) => g.kind === split);
  const maxGrowth = Math.max(1, ...rows.map((g) => Math.abs(change(g.last12_cents, g.prior12_cents) ?? 0)));
  const fastest = [...rows].sort((a, b) => (change(b.last12_cents, b.prior12_cents) ?? -1e9) - (change(a.last12_cents, a.prior12_cents) ?? -1e9))[0];
  const lastYears = data.years.slice(-3);
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Kpi label="Revenue, last 12 months" value={short(r.trailing12_revenue_cents)} note={`${changeText(r.trailing12_revenue_cents, r.prior12_revenue_cents)} vs prior 12 months`} />
        <Kpi
          label="Profit, last 12 months"
          value={short(r.trailing12_profit_cents)}
          note={m12 === null ? "No revenue yet" : `Margin ${m12.toFixed(1)}%${mPrior === null ? "" : `, ${m12 >= mPrior ? "up" : "down"} ${Math.abs(m12 - mPrior).toFixed(1)} points`}`}
        />
        <Kpi label="Annual run rate" value={short(r.revenue_cents)} note="Last 3 months × 4" />
        <Kpi label={`Growth per year${lastYears.length > 1 ? `, ${data.years.filter((y) => y.months === 12).length} years` : ""}`} value={pct(growth)} note={growth === null ? "Needs two full years" : "Full years, compounded"} />
      </div>
      <section className={card} aria-label="Monthly revenue">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-semibold">Monthly revenue, last {years === 1 ? "year" : `${years} years`}</h2>
          <div role="group" aria-label="Range" className="flex gap-1">
            {[1, 2, 3].map((y) => (
              <button key={y} type="button" aria-pressed={years === y} className={`${button} ${years === y ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => setYears(y)}>
                {y}Y
              </button>
            ))}
          </div>
        </div>
        <p className="text-sm text-slate-600 dark:text-slate-400">{trendSentence(data.months, years)}</p>
        <EChart option={option} label={trendSentence(data.months, years)} />
        <p className="text-xs text-slate-500">Months before go-live come from the past-years upload in Admin. They show in charts only and are never posted to the books.</p>
      </section>
      <div className="grid gap-4 lg:grid-cols-[3fr_2fr]">
        <section className={card} aria-label="Year over year">
          <h2 className="font-semibold">Year over year</h2>
          {lastYears.length === 0 ? (
            <p className="text-sm text-slate-500">No full months yet.</p>
          ) : (
            <div className="overflow-x-auto">
              <table className={table}>
                <thead>
                  <tr>
                    <th className={th}>Measure</th>
                    {lastYears.map((y) => (
                      <th key={y.year} className={`${th} text-right`}>
                        {y.year}
                        {y.months < 12 && <span className="font-normal"> ({y.months} mo)</span>}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {(
                    [
                      ["Revenue", (y) => short(y.revenue_cents)],
                      ["Profit", (y) => short(y.profit_cents)],
                      ["Profit margin", (y) => pct(margin(y.profit_cents, y.revenue_cents), 1)],
                      ["Labor as share of revenue", (y) => pct(margin(y.labor_cents, y.revenue_cents))],
                      ["Active customers", (y) => (y.customers === undefined ? "–" : y.customers.toLocaleString())],
                      ["Staff", (y) => (y.staff === undefined ? "–" : y.staff.toString())],
                    ] as [string, (y: InsightsView["years"][number]) => string][]
                  ).map(([name, f]) => (
                    <tr key={name}>
                      <th scope="row" className="py-1 text-left font-medium">
                        {name}
                      </th>
                      {lastYears.map((y) => (
                        <td key={y.year} className="text-right tabular-nums">
                          {f(y)}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
        <section className={card} aria-label="Revenue growth">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="font-semibold">Revenue growth by</h2>
            <div role="group" aria-label="Split by" className="flex gap-1">
              {[InsightKind.Location, InsightKind.BusinessLine].map((k) => (
                <button key={k} type="button" aria-pressed={split === k} className={`${button} ${split === k ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => setSplit(k)}>
                  {k === InsightKind.Location ? "Location" : "Business line"}
                </button>
              ))}
            </div>
          </div>
          {fastest && change(fastest.last12_cents, fastest.prior12_cents) !== null && (
            <p className="text-sm text-slate-600 dark:text-slate-400">
              {fastest.name} grew fastest, {changeText(fastest.last12_cents, fastest.prior12_cents).replace("▲ ", "up ").replace("▼ ", "down ")}.
            </p>
          )}
          {rows.length === 0 && <p className="text-sm text-slate-500">Nothing to compare yet.</p>}
          {rows.map((g) => {
            const c = change(g.last12_cents, g.prior12_cents);
            return (
              <div key={`${g.kind}-${g.id}`} className="grid grid-cols-[8rem_minmax(0,1fr)_4rem] items-center gap-2 text-sm">
                <span className="truncate">{g.name}</span>
                <span className="h-3 rounded bg-slate-100 dark:bg-slate-800">
                  <span className="block h-3 rounded bg-teal-600" style={{ width: c === null || c < 0 ? "0%" : `${Math.round((c / maxGrowth) * 100)}%` }} />
                </span>
                <span className={`text-right font-semibold ${c === null ? "text-slate-500" : c >= 0 ? "text-green-700" : "text-orange-700"}`}>{changeText(g.last12_cents, g.prior12_cents)}</span>
              </div>
            );
          })}
          <p className="text-xs text-slate-500">Growth versus the same 12 months a year earlier. New means no revenue in that earlier year.</p>
        </section>
      </div>
    </div>
  );
}

export function RunRate({ data }: { data: InsightsView }) {
  const r = data.run_rate;
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <Kpi label="Annual run rate" value={short(r.revenue_cents)} note="Revenue in the last 3 complete months × 4" />
        <Kpi label="Profit run rate" value={short(r.profit_cents)} note="Profit in the last 3 complete months × 4" />
        <Kpi label="Revenue, trailing 12 months" value={short(r.trailing12_revenue_cents)} note={`${changeText(r.trailing12_revenue_cents, r.prior12_revenue_cents)} vs the 12 before`} />
        <Kpi label="Profit, trailing 12 months" value={short(r.trailing12_profit_cents)} note={`${changeText(r.trailing12_profit_cents, r.prior12_profit_cents)} vs the 12 before`} />
        <Kpi label="Cash" value={short(r.cash_cents)} note={`Bank, drawers and in transit at the end of ${periodLabel(data.to_period)}`} />
        {r.loans_owed_cents !== undefined && <Kpi label="Loans owed" value={short(r.loans_owed_cents)} note="Open loans in Admin, Business setup" />}
      </div>
      <p className="text-sm text-slate-500">What-if scenarios (hiring, prices, a new location or business line, loans) arrive in Release 2.</p>
    </div>
  );
}

export function Roi({ data }: { data: InsightsView }) {
  const [picked, setPicked] = useState<string>();
  const key = (r: RoiView) => `${r.kind}-${r.id}`;
  const sel = data.roi.find((r) => key(r) === picked) ?? data.roi[0];
  const option = useMemo(() => (sel ? roiOption(sel) : undefined), [sel]);
  if (!data.roi.length) return <p className="text-sm text-slate-500">No locations or business lines with activity yet.</p>;
  return (
    <div className="grid gap-4 lg:grid-cols-[3fr_2fr]">
      <section className={card} aria-label="Return on what you invested">
        <h2 className="font-semibold">Return on what you invested</h2>
        <div className="overflow-x-auto">
          <table className={table}>
            <thead>
              <tr>
                <th className={th}>Name</th>
                <th className={th}>Type</th>
                <th className={`${th} text-right`}>Invested</th>
                <th className={`${th} text-right`}>Returned</th>
                <th className={`${th} text-right`}>ROI</th>
                <th className={th}>Payback</th>
              </tr>
            </thead>
            <tbody>
              {data.roi.map((r) => {
                const p = roiPercent(r);
                return (
                  <tr key={key(r)} className={`cursor-pointer ${sel && key(sel) === key(r) ? "bg-teal-50 dark:bg-teal-950" : ""}`} onClick={() => setPicked(key(r))}>
                    <th scope="row" className="py-1 text-left font-medium">
                      <button type="button" className="text-left" onClick={() => setPicked(key(r))}>
                        {r.name}
                      </button>
                      {r.since !== undefined && <span className="block text-xs font-normal text-slate-500">Since {periodLabel(r.since)}</span>}
                    </th>
                    <td>{r.kind === InsightKind.Location ? "Location" : "Business line"}</td>
                    <td className="text-right tabular-nums">{short(r.invested_cents)}</td>
                    <td className="text-right tabular-nums">{short(r.returned_cents)}</td>
                    <td className={`text-right font-semibold tabular-nums ${p === null ? "text-slate-500" : p >= 0 ? "text-green-700" : "text-orange-700"}`}>{p === null ? "–" : `${p >= 0 ? "+" : ""}${Math.round(p)}%`}</td>
                    <td>{paybackText(r)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <p className="text-xs text-slate-500">
          Invested is equipment, furniture and leasehold improvements bought for the place or line. Returned is its profit since it started, including imported months for locations.
        </p>
      </section>
      {sel && option && (
        <section className={card} aria-label={sel.name}>
          <h2 className="font-semibold">{sel.name}</h2>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {sel.invested_cents > 0n
              ? `${short(sel.invested_cents)} invested, ${short(sel.returned_cents)} returned so far. ${paybackText(sel)}.`
              : `${short(sel.returned_cents)} profit since ${sel.since !== undefined ? periodLabel(sel.since) : "it started"}, with no investment recorded.`}
          </p>
          <EChart option={option} label={`Cumulative invested and returned for ${sel.name}`} height={220} />
        </section>
      )}
    </div>
  );
}

export function InsightsScreen({ api, principal }: { api: Pick<Api, "report_scopes" | "insights" | "customer_loyalty" | "export_at_risk_customers">; principal?: string }) {
  const scopes = useQuery({ queryKey: ["report_scopes", principal], queryFn: async () => ok(await api.report_scopes()) });
  const [picked, setPicked] = useState<string>();
  const [tab, setTab] = useState<Tab>("Trends");
  const key = picked ?? (scopes.data?.[0] ? scopeKey(scopes.data[0].scope) : undefined);
  const to = periodOfDate(new Date());
  const q = useQuery({
    queryKey: ["insights", principal, key, to],
    enabled: !!key && tab !== "Customers and loyalty",
    queryFn: async () => ok(await api.insights(scopeFromKey(key!), to)),
  });
  if (scopes.isLoading) return <p>Loading…</p>;
  if (!scopes.data?.length) return <p>No insights to show for your access.</p>;
  return (
    <section className="space-y-4">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="text-2xl font-semibold">Insights</h1>
        <select aria-label="Place" className={input} value={key} onChange={(e) => setPicked(e.target.value)}>
          {scopes.data.map((s) => (
            <option key={scopeKey(s.scope)} value={scopeKey(s.scope)}>
              {s.scope.__kind__ === "Organization" ? `${s.name} (all companies)` : s.name}
            </option>
          ))}
        </select>
      </header>
      <nav aria-label="Insights" className="flex flex-wrap gap-1 border-b border-slate-200 dark:border-slate-800">
        {TABS.map((t) => (
          <button key={t} type="button" aria-pressed={tab === t} className={`px-3 py-2 text-sm ${tab === t ? "border-b-2 border-teal-600 font-semibold" : "text-slate-600 dark:text-slate-400"}`} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
      </nav>
      {tab === "Customers and loyalty" && key && <LoyaltyPanel api={api} principal={principal} scope={scopeFromKey(key)} />}
      {tab !== "Customers and loyalty" && q.error && <p role="alert" className="text-sm text-red-700">{q.error.message}</p>}
      {tab !== "Customers and loyalty" && q.isLoading && <p>Loading…</p>}
      {q.data && tab === "Trends" && <Trends data={q.data} />}
      {q.data && tab === "Run rate" && <RunRate data={q.data} />}
      {q.data && tab === "Programs and ROI" && <Roi data={q.data} />}
    </section>
  );
}

export function InsightsPage() {
  const { api, principal } = useAuth();
  if (!api) return <p>Loading…</p>;
  return <InsightsScreen api={api} principal={principal} />;
}
