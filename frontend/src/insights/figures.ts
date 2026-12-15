// Figures and chart options for Insights (#99). Pure functions, so the numbers
// on screen are unit tested.
import type { EChartsCoreOption } from "echarts/core";
import type { InsightMonth, InsightYear, RoiView } from "../bindings/organization/organization";
import { periodLabel } from "../books/money";
import { getLang, translate, translateCount, type MessageKey, type Vars } from "../i18n";

const tr = (key: MessageKey, vars?: Vars) => translate(getLang(), key, vars);

/** "$3.18M", "$548k", "$950". */
export function short(cents: bigint): string {
  const neg = cents < 0n;
  const d = Number(neg ? -cents : cents) / 100;
  const t = d >= 1_000_000 ? `$${(d / 1_000_000).toFixed(2)}M` : d >= 10_000 ? `$${Math.round(d / 1000)}k` : d >= 1000 ? `$${(d / 1000).toFixed(1)}k` : `$${Math.round(d)}`;
  return neg ? `-${t}` : t;
}

/** An axis tick in dollars: "$0", "$0.50", "$12.5k", "$1.25M". Unlike `short`, it keeps
 * the step's fraction, so two ticks never read the same (#480). */
export function axisDollars(v: number): string {
  const d = Math.abs(v);
  const trim = (n: number) => String(Number(n.toFixed(2)));
  const t = d >= 1_000_000 ? `$${trim(d / 1_000_000)}M` : d >= 1000 ? `$${trim(d / 1000)}k` : Number.isInteger(d) ? `$${d}` : `$${d.toFixed(2)}`;
  return v < 0 ? `-${t}` : t;
}

/** Percent change from `before` to `now`, or null when there was nothing before. */
export function change(now: bigint, before: bigint): number | null {
  if (before <= 0n) return null;
  return (Number(now - before) / Number(before)) * 100;
}

/** "▲ 12%", "▼ 3%", or "New". */
export function changeText(now: bigint, before: bigint): string {
  const c = change(now, before);
  if (c === null) return now > 0n ? tr("insight.new") : "–";
  const r = Math.round(c);
  return r >= 0 ? `▲ ${r}%` : `▼ ${-r}%`;
}

/** Profit as a share of revenue, in percent; null without revenue. */
export function margin(profit: bigint, revenue: bigint): number | null {
  return revenue > 0n ? (Number(profit) / Number(revenue)) * 100 : null;
}

/** Yearly growth compounded from the first to the last full year; null with fewer than 2. */
export function compounded(years: readonly InsightYear[]): number | null {
  const full = years.filter((y) => y.months === 12);
  if (full.length < 2) return null;
  const a = Number(full[0].revenue_cents);
  const b = Number(full[full.length - 1].revenue_cents);
  if (a <= 0 || b <= 0) return null;
  return (Math.pow(b / a, 1 / (full.length - 1)) - 1) * 100;
}

/** The last `years` × 12 months, with the same months a year earlier. */
export function window(months: readonly InsightMonth[], years: number) {
  const n = Math.min(years * 12, months.length);
  const shown = months.slice(months.length - n);
  const before = months.slice(months.length - n - 12, months.length - 12);
  return { shown, before };
}

/** One sentence for the trend chart. */
export function trendSentence(months: readonly InsightMonth[], years: number): string {
  const { shown, before } = window(months, years);
  const withData = shown.filter((m) => m.revenue_cents !== 0n || m.expense_cents !== 0n);
  if (!withData.length) return tr("insight.trend.none");
  const total = withData.reduce((s, m) => s + m.revenue_cents, 0n);
  const prior = before.reduce((s, m) => s + m.revenue_cents, 0n);
  const imported = withData.filter((m) => m.imported).length;
  const c = change(total, prior);
  const vars = { range: rangeText(years), total: short(total), pct: c === null ? 0 : Math.abs(Math.round(c)) };
  let s = tr(c === null ? "insight.trend.total" : c >= 0 ? "insight.trend.up" : "insight.trend.down", vars);
  if (imported) s += " " + translateCount(getLang(), "insight.trend.imported", imported);
  return s;
}

/** "year" or "3 years", for "the last …". */
export function rangeText(years: number): string {
  return years === 1 ? tr("insight.range.year") : tr("insight.range.years", { n: years });
}

const css = (name: string, fallback: string) => (typeof document === "undefined" ? fallback : getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback);

/** Monthly revenue with last year's line and imported months shaded. */
export function trendOption(months: readonly InsightMonth[], years: number): EChartsCoreOption {
  const { shown, before } = window(months, years);
  const dollars = (c: bigint) => Number(c) / 100;
  const labels = shown.map((m) => periodLabel(m.period));
  // Shade runs of imported months.
  const areas: [{ xAxis: string }, { xAxis: string }][] = [];
  let start: number | null = null;
  shown.forEach((m, i) => {
    if (m.imported && start === null) start = i;
    if ((!m.imported || i === shown.length - 1) && start !== null) {
      const end = m.imported ? i : i - 1;
      areas.push([{ xAxis: labels[start] }, { xAxis: labels[end] }]);
      start = null;
    }
  });
  const teal = css("--color-teal-700", "#0B6E69");
  return {
    animation: false,
    grid: { left: 56, right: 16, top: 28, bottom: 28 },
    tooltip: { trigger: "axis", valueFormatter: (v: unknown) => `$${Math.round(Number(v)).toLocaleString()}` },
    legend: { top: 0, data: [tr("insight.chart.thisPeriod"), tr("insight.chart.yearEarlier")] },
    xAxis: { type: "category", data: labels },
    yAxis: { type: "value", minInterval: 1, axisLabel: { formatter: axisDollars } },
    series: [
      {
        name: tr("insight.chart.thisPeriod"),
        type: "line",
        data: shown.map((m) => dollars(m.revenue_cents)),
        lineStyle: { width: 3, color: teal },
        itemStyle: { color: teal },
        showSymbol: false,
        markArea: areas.length ? { silent: true, itemStyle: { color: "rgba(148,163,184,0.18)" }, label: { show: true, formatter: tr("insight.chart.imported") }, data: areas } : undefined,
      },
      {
        name: tr("insight.chart.yearEarlier"),
        type: "line",
        data: before.map((m) => dollars(m.revenue_cents)),
        lineStyle: { width: 2, color: "#A7DCD6" },
        itemStyle: { color: "#A7DCD6" },
        showSymbol: false,
      },
    ],
  };
}

/** Cumulative invested and returned for one location or line. */
export function roiOption(r: RoiView): EChartsCoreOption {
  return {
    animation: false,
    grid: { left: 56, right: 16, top: 28, bottom: 28 },
    tooltip: { trigger: "axis", valueFormatter: (v: unknown) => `$${Math.round(Number(v)).toLocaleString()}` },
    legend: { top: 0, data: [tr("insight.chart.invested"), tr("insight.chart.returned")] },
    xAxis: { type: "category", data: r.curve.map((p) => periodLabel(p.period)) },
    yAxis: { type: "value", minInterval: 1, axisLabel: { formatter: axisDollars } },
    series: [
      {
        name: tr("insight.chart.invested"),
        type: "line",
        data: r.curve.map((p) => Number(p.invested_cents) / 100),
        lineStyle: { color: "#C2410C" },
        itemStyle: { color: "#C2410C" },
        showSymbol: false,
      },
      {
        name: tr("insight.chart.returned"),
        type: "line",
        data: r.curve.map((p) => Number(p.returned_cents) / 100),
        lineStyle: { width: 3, color: "#0B6E69" },
        itemStyle: { color: "#0B6E69" },
        showSymbol: false,
      },
    ],
  };
}

/** ROI in percent, or null when nothing was invested. */
export function roiPercent(r: RoiView): number | null {
  if (r.invested_cents <= 0n) return null;
  return (Number(r.returned_cents - r.invested_cents) / Number(r.invested_cents)) * 100;
}

/** "Paid back in month 7", "Not yet", or "No investment recorded". */
export function paybackText(r: RoiView): string {
  if (r.invested_cents <= 0n) return tr("insight.payback.none");
  if (r.paid_back === undefined || r.since === undefined) return tr("insight.payback.notYet");
  const months = (Math.floor(r.paid_back / 100) - Math.floor(r.since / 100)) * 12 + (r.paid_back % 100) - (r.since % 100) + 1;
  return tr("insight.payback.month", { n: months });
}
