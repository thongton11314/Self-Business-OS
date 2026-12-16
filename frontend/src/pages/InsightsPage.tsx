// Insights (#99; decision 0013, mockup boards 13 to 15): trends over 1 to 3
// years with the year before and imported months shaded, year over year,
// run-rate figures, revenue growth by location or business line, and return on
// what was invested in each location and business line. Read-only; the
// canister decides which places a person sees.
import { Tabs } from "../nav/Tabs";
import { useSluggedTabParam } from "../nav/tabs";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { InsightKind, NodeKindKey, type InsightsView, type RoiView } from "../bindings/organization/organization";
import { useNodes } from "../shell/data";
import { EmptyPage } from "../shell/EmptyPage";
import { periodLabel, periodOfDate } from "../books/money";
import { button, input, table, th } from "../books/style";
import { EChart } from "../charts/EChart";
import { change, changeText, compounded, margin, paybackText, rangeText, roiOption, roiPercent, short, trendOption, trendSentence } from "../insights/figures";
import { LoyaltyPanel } from "../insights/Loyalty";
import { scopeFromKey, scopeKey } from "../reports/StatementView";
import { useT, type MessageKey } from "../i18n";

type Tab = "Trends" | "Run rate" | "Programs and ROI" | "Customers and loyalty";
const TABS: Tab[] = ["Trends", "Run rate", "Programs and ROI", "Customers and loyalty"];
const TAB_LABEL: Record<Tab, MessageKey> = {
  Trends: "insight.tab.trends",
  "Run rate": "insight.tab.runRate",
  "Programs and ROI": "insight.tab.roi",
  "Customers and loyalty": "insight.tab.loyalty",
};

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
  const { t } = useT();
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
        <Kpi label={t("insight.kpi.revenue12")} value={short(r.trailing12_revenue_cents)} note={t("insight.vsPrior12", { change: changeText(r.trailing12_revenue_cents, r.prior12_revenue_cents) })} />
        <Kpi
          label={t("insight.kpi.profit12")}
          value={short(r.trailing12_profit_cents)}
          note={
            m12 === null
              ? t("insight.noRevenue")
              : mPrior === null
                ? t("insight.margin", { pct: m12.toFixed(1) })
                : t(m12 >= mPrior ? "insight.marginUp" : "insight.marginDown", { pct: m12.toFixed(1), points: Math.abs(m12 - mPrior).toFixed(1) })
          }
        />
        <Kpi label={t("insight.kpi.runRate")} value={short(r.revenue_cents)} note={t("insight.kpi.runRateShort")} />
        <Kpi
          label={lastYears.length > 1 ? t("insight.kpi.growthYears", { n: data.years.filter((y) => y.months === 12).length }) : t("insight.kpi.growth")}
          value={pct(growth)}
          note={growth === null ? t("insight.needsTwoYears") : t("insight.compounded")}
        />
      </div>
      <section className={card} aria-label={t("insight.monthly")}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-semibold">{t("insight.monthlyLast", { range: rangeText(years) })}</h2>
          <div role="group" aria-label={t("insight.range")} className="flex gap-1">
            {[1, 2, 3].map((y) => (
              <button key={y} type="button" aria-pressed={years === y} className={`${button} ${years === y ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => setYears(y)}>
                {t("insight.yearsShort", { n: y })}
              </button>
            ))}
          </div>
        </div>
        <p className="text-sm text-slate-600 dark:text-slate-400">{trendSentence(data.months, years)}</p>
        <EChart option={option} label={trendSentence(data.months, years)} />
        <p className="text-xs text-slate-500">{t("insight.importedNote")}</p>
      </section>
      <div className="grid gap-4 lg:grid-cols-[3fr_2fr]">
        <section className={card} aria-label={t("insight.yoy")}>
          <h2 className="font-semibold">{t("insight.yoy")}</h2>
          {lastYears.length === 0 ? (
            <p className="text-sm text-slate-500">{t("insight.noFullMonths")}</p>
          ) : (
            <div className="overflow-x-auto">
              <table className={table}>
                <thead>
                  <tr>
                    <th className={th}>{t("insight.measure")}</th>
                    {lastYears.map((y) => (
                      <th key={y.year} className={`${th} text-right`}>
                        {y.year}
                        {y.months < 12 && <span className="font-normal"> {t("insight.monthsShort", { n: y.months })}</span>}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {(
                    [
                      ["insight.row.revenue", (y) => short(y.revenue_cents)],
                      ["insight.row.profit", (y) => short(y.profit_cents)],
                      ["insight.row.margin", (y) => pct(margin(y.profit_cents, y.revenue_cents), 1)],
                      ["insight.row.labor", (y) => pct(margin(y.labor_cents, y.revenue_cents))],
                      ["insight.row.customers", (y) => (y.customers === undefined ? "–" : y.customers.toLocaleString())],
                      ["insight.row.staff", (y) => (y.staff === undefined ? "–" : y.staff.toString())],
                    ] as [MessageKey, (y: InsightsView["years"][number]) => string][]
                  ).map(([name, f]) => (
                    <tr key={name}>
                      <th scope="row" className="py-1 text-left font-medium">
                        {t(name)}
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
        <section className={card} aria-label={t("insight.growth")}>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="font-semibold">{t("insight.growthBy")}</h2>
            <div role="group" aria-label={t("insight.splitBy")} className="flex gap-1">
              {[InsightKind.Location, InsightKind.BusinessLine].map((k) => (
                <button key={k} type="button" aria-pressed={split === k} className={`${button} ${split === k ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => setSplit(k)}>
                  {k === InsightKind.Location ? t("insight.location") : t("insight.businessLine")}
                </button>
              ))}
            </div>
          </div>
          {fastest && change(fastest.last12_cents, fastest.prior12_cents) !== null && (
            <p className="text-sm text-slate-600 dark:text-slate-400">
              {t((change(fastest.last12_cents, fastest.prior12_cents) ?? 0) >= 0 ? "insight.fastestUp" : "insight.fastestDown", {
                name: fastest.name,
                pct: Math.abs(Math.round(change(fastest.last12_cents, fastest.prior12_cents) ?? 0)),
              })}
            </p>
          )}
          {rows.length === 0 && <p className="text-sm text-slate-500">{t("insight.nothingToCompare")}</p>}
          {/* Every row "New" with an empty bar says nothing (#516): one sentence instead. */}
          {rows.length > 0 && rows.every((g) => change(g.last12_cents, g.prior12_cents) === null) && <p className="text-sm text-slate-600 dark:text-slate-400">{t("insight.noYearEarlier")}</p>}
          {rows.some((g) => change(g.last12_cents, g.prior12_cents) !== null) &&
            rows.map((g) => {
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
          <p className="text-xs text-slate-500">{t("insight.growthNote")}</p>
        </section>
      </div>
    </div>
  );
}

export function RunRate({ data }: { data: InsightsView }) {
  const { t } = useT();
  const r = data.run_rate;
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <Kpi label={t("insight.kpi.runRate")} value={short(r.revenue_cents)} note={t("insight.runRateNote")} />
        <Kpi label={t("insight.kpi.profitRunRate")} value={short(r.profit_cents)} note={t("insight.profitRunRateNote")} />
        <Kpi
          label={t("insight.kpi.revenueTrailing")}
          value={short(r.trailing12_revenue_cents)}
          note={t("insight.vs12Before", { change: changeText(r.trailing12_revenue_cents, r.prior12_revenue_cents) })}
        />
        <Kpi
          label={t("insight.kpi.profitTrailing")}
          value={short(r.trailing12_profit_cents)}
          note={t("insight.vs12Before", { change: changeText(r.trailing12_profit_cents, r.prior12_profit_cents) })}
        />
        <Kpi label={t("insight.kpi.cash")} value={short(r.cash_cents)} note={t("insight.cashNote", { period: periodLabel(data.to_period) })} />
        {r.loans_owed_cents !== undefined && <Kpi label={t("insight.kpi.loans")} value={short(r.loans_owed_cents)} note={t("insight.loansNote")} />}
      </div>
      <p className="text-sm text-slate-500">{t("insight.whatIfLater")}</p>
    </div>
  );
}

export function Roi({ data }: { data: InsightsView }) {
  const { t } = useT();
  const [picked, setPicked] = useState<string>();
  const key = (r: RoiView) => `${r.kind}-${r.id}`;
  const sel = data.roi.find((r) => key(r) === picked) ?? data.roi[0];
  const option = useMemo(() => (sel ? roiOption(sel) : undefined), [sel]);
  if (!data.roi.length) return <p className="text-sm text-slate-500">{t("insight.roi.none")}</p>;
  return (
    <div className="grid gap-4 lg:grid-cols-[3fr_2fr]">
      <section className={card} aria-label={t("insight.roi.title")}>
        <h2 className="font-semibold">{t("insight.roi.title")}</h2>
        <div className="overflow-x-auto">
          <table className={table}>
            <thead>
              <tr>
                <th className={th}>{t("insight.roi.name")}</th>
                <th className={th}>{t("insight.roi.type")}</th>
                <th className={`${th} text-right`}>{t("insight.roi.invested")}</th>
                <th className={`${th} text-right`}>{t("insight.roi.returned")}</th>
                <th className={`${th} text-right`}>ROI</th>
                <th className={th}>{t("insight.roi.payback")}</th>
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
                      {r.since !== undefined && <span className="block text-xs font-normal text-slate-500">{t("insight.roi.since", { period: periodLabel(r.since) })}</span>}
                    </th>
                    <td>{r.kind === InsightKind.Location ? t("insight.location") : t("insight.businessLine")}</td>
                    <td className="text-right tabular-nums">{short(r.invested_cents)}</td>
                    <td className="text-right tabular-nums">{short(r.returned_cents)}</td>
                    <td className={`text-right font-semibold tabular-nums ${p === null ? "text-slate-500" : p >= 0 ? "text-green-700" : "text-orange-700"}`}>
                      {p === null ? "–" : `${p >= 0 ? "+" : ""}${Math.round(p)}%`}
                    </td>
                    <td>{paybackText(r)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        <p className="text-xs text-slate-500">{t("insight.roi.note")}</p>
      </section>
      {sel && option && (
        <section className={card} aria-label={sel.name}>
          <h2 className="font-semibold">{sel.name}</h2>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {sel.invested_cents > 0n
              ? t("insight.roi.summary", { invested: short(sel.invested_cents), returned: short(sel.returned_cents), payback: paybackText(sel) })
              : sel.since !== undefined
                ? t("insight.roi.profitSince", { profit: short(sel.returned_cents), period: periodLabel(sel.since) })
                : t("insight.roi.profitStart", { profit: short(sel.returned_cents) })}
          </p>
          <EChart option={option} label={t("insight.roi.chart", { name: sel.name })} height={220} />
        </section>
      )}
    </div>
  );
}

export function InsightsScreen({ api, principal }: { api: Pick<Api, "report_scopes" | "insights" | "customer_loyalty" | "export_at_risk_customers">; principal?: string }) {
  const { t } = useT();
  const scopes = useQuery({ queryKey: ["report_scopes", principal], queryFn: async () => ok(await api.report_scopes()) });
  const [picked, setPicked] = useState<string>();
  const [tab, setTab] = useSluggedTabParam<Tab>(TABS, "Trends");
  const key = picked ?? (scopes.data?.[0] ? scopeKey(scopes.data[0].scope) : undefined);
  const to = periodOfDate(new Date());
  const q = useQuery({
    queryKey: ["insights", principal, key, to],
    enabled: !!key && tab !== "Customers and loyalty",
    queryFn: async () => ok(await api.insights(scopeFromKey(key!), to)),
  });
  if (scopes.isLoading) return <p>{t("common.loading")}</p>;
  if (!scopes.data?.length) return <p>{t("insight.none")}</p>;
  return (
    <section className="space-y-4">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="text-2xl font-semibold">{t("insight.title")}</h1>
        <select aria-label={t("report.place")} className={input} value={key} onChange={(e) => setPicked(e.target.value)}>
          {scopes.data.map((s) => (
            <option key={scopeKey(s.scope)} value={scopeKey(s.scope)}>
              {s.scope.__kind__ === "Organization" ? t("report.allCompanies", { name: s.name }) : s.name}
            </option>
          ))}
        </select>
      </header>
      <Tabs tabs={TABS.map((x) => [x, t(TAB_LABEL[x])] as const)} value={tab} onChange={setTab} label={t("insight.title")} />
      {tab === "Customers and loyalty" && key && <LoyaltyPanel api={api} principal={principal} scope={scopeFromKey(key)} />}
      {tab !== "Customers and loyalty" && q.error && (
        <p role="alert" className="text-sm text-red-700">
          {q.error.message}
        </p>
      )}
      {tab !== "Customers and loyalty" && q.isLoading && <p>{t("common.loading")}</p>}
      {q.data && tab === "Trends" && <Trends data={q.data} />}
      {q.data && tab === "Run rate" && <RunRate data={q.data} />}
      {q.data && tab === "Programs and ROI" && <Roi data={q.data} />}
    </section>
  );
}

export function InsightsPage() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const nodes = useNodes(!!api);
  if (!api || nodes.isPending) return <p>{t("common.loading")}</p>;
  // Before the first company there is nothing to chart: say so, not an error (#366).
  if (nodes.data && !nodes.data.some((n) => n.kind === NodeKindKey.LegalEntity && !n.archived)) return <EmptyPage title={t("insight.title")} message={t("empty.insights")} setup />;
  return <InsightsScreen api={api} principal={principal} />;
}
