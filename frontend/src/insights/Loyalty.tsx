// Customers and loyalty (#94; decisions 0014 and 0016, mockup board 16): repeat
// rate (came back within 90 days), visits per customer, average sale, lifetime
// value, new versus returning by month, and at-risk customers with an export for
// managers. The canister limits it to managers and the owner and logs exports.
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import type { EChartsCoreOption } from "echarts/core";
import { ok, type Api } from "../api/organization";
import type { AtRiskContactView, LoyaltyMonth, LoyaltyView, ReportScopeKey } from "../bindings/organization/organization";
import { money, periodLabel } from "../books/money";
import { formatDate, getLang, translate, useT, type MessageKey, type Vars } from "../i18n";

const tr = (key: MessageKey, vars?: Vars) => translate(getLang(), key, vars);
import { button, table, th } from "../books/style";
import { EChart } from "../charts/EChart";
import { short } from "./figures";

const card = "flex min-w-0 flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900";

/** Share in percent, or null when there is nothing to divide by. */
export function share(part: number, whole: number): number | null {
  return whole > 0 ? (part / whole) * 100 : null;
}

export function repeatText(v: LoyaltyView): { value: string; note: string } {
  const now = share(v.repeat_returned, v.repeat_base);
  const before = share(v.repeat_returned_prior, v.repeat_base_prior);
  if (now === null) return { value: "–", note: tr("loyalty.repeat.needs") };
  const value = `${Math.round(now)}%`;
  if (before === null) return { value, note: tr("loyalty.repeat.cameBack", { n: v.repeat_returned, of: v.repeat_base }) };
  const d = Math.round(now - before);
  return { value, note: tr(d >= 0 ? "loyalty.repeat.up" : "loyalty.repeat.down", { points: Math.abs(d) }) };
}

export function perCustomer(cents: bigint, n: number): string {
  return n > 0 ? short(cents / BigInt(n)) : "–";
}

export function mixSentence(months: readonly LoyaltyMonth[]): string {
  const n = months.reduce((a, m) => a + m.new, 0);
  const r = months.reduce((a, m) => a + m.returning, 0);
  if (n + r === 0) return tr("loyalty.mix.none");
  return tr("loyalty.mix", { n, r });
}

export function mixOption(months: readonly LoyaltyMonth[]): EChartsCoreOption {
  const x = months.map((m) => periodLabel(m.period));
  return {
    grid: { left: 40, right: 12, top: 28, bottom: 24 },
    tooltip: { trigger: "axis" },
    legend: { top: 0 },
    xAxis: { type: "category", data: x },
    yAxis: { type: "value", minInterval: 1 },
    series: [
      { name: tr("loyalty.returning"), type: "bar", stack: "c", data: months.map((m) => m.returning), itemStyle: { color: "#0d9488" } },
      { name: tr("loyalty.new"), type: "bar", stack: "c", data: months.map((m) => m.new), itemStyle: { color: "#94a3b8" } },
    ],
  };
}

/** A spreadsheet cell: quoted, and text that a spreadsheet would run as a formula is made plain. */
export function cell(v: string): string {
  const safe = /^[=+\-@\t\r]/.test(v) ? `'${v}` : v;
  return `"${safe.replace(/"/g, '""')}"`;
}

export function atRiskCsv(rows: readonly AtRiskContactView[]): string {
  const head = ["First name", "Last name", "Phone", "Email", "Marketing consent", "Last visit", "Days since", "Usually every (days)", "Visits", "Lifetime spend"];
  const lines = rows.map((r) =>
    [
      r.customer.first_name,
      r.last_name,
      r.phone ?? "",
      r.email ?? "",
      r.consent_marketing ? "Yes" : "No",
      r.customer.last_visit,
      String(r.customer.days_since),
      String(r.customer.usual_gap_days),
      String(r.customer.visits),
      money(r.customer.lifetime_cents),
    ]
      .map(cell)
      .join(","),
  );
  return [head.map(cell).join(","), ...lines].join("\r\n") + "\r\n";
}

export function LoyaltyPanel({ api, principal, scope }: { api: Pick<Api, "customer_loyalty" | "export_at_risk_customers">; principal?: string; scope: ReportScopeKey }) {
  const scopeId = scope.__kind__ === "Organization" ? "org" : `${scope.__kind__}:${scope.__kind__ === "Company" ? scope.Company : scope.Unit}`;
  const q = useQuery({
    queryKey: ["customer_loyalty", principal, scopeId],
    queryFn: async () => ok(await api.customer_loyalty(scope)),
  });
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  const option = useMemo(() => (q.data ? mixOption(q.data.months) : undefined), [q.data]);
  if (q.isLoading) return <p>{t("common.loading")}</p>;
  if (q.error)
    return (
      <p role="alert" className="text-sm text-red-700">
        {q.error.message}
      </p>
    );
  const v = q.data!;
  const r = repeatText(v);
  const exportList = async () => {
    setBusy(true);
    setError(undefined);
    try {
      const rows = ok(await api.export_at_risk_customers(scope));
      const url = URL.createObjectURL(new Blob([atRiskCsv(rows)], { type: "text/csv" }));
      const a = document.createElement("a");
      a.href = url;
      a.download = `at-risk-customers-${v.as_of}.csv`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-4">
      <p className="text-xs text-slate-500">{v.live ? t("loyalty.live") : t("loyalty.asOf", { date: formatDate(getLang(), v.as_of) })}</p>
      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <div className={card}>
          <span className="text-sm font-medium text-slate-500">{t("loyalty.repeatRate")}</span>
          <span className="text-2xl font-bold tabular-nums">{r.value}</span>
          <span className="text-xs font-medium text-slate-600 dark:text-slate-400">{r.note}</span>
        </div>
        <div className={card}>
          <span className="text-sm font-medium text-slate-500">{t("loyalty.visitsPer")}</span>
          <span className="text-2xl font-bold tabular-nums">{v.customers_12m > 0 ? (v.visits_12m / v.customers_12m).toFixed(1) : "–"}</span>
          <span className="text-xs font-medium text-slate-600 dark:text-slate-400">{t("loyalty.customers12", { n: v.customers_12m.toLocaleString() })}</span>
        </div>
        <div className={card}>
          <span className="text-sm font-medium text-slate-500">{t("loyalty.averageSale")}</span>
          <span className="text-2xl font-bold tabular-nums">{perCustomer(v.sales_12m_cents, v.orders_12m)}</span>
          <span className="text-xs font-medium text-slate-600 dark:text-slate-400">{t("loyalty.sales12", { n: v.orders_12m.toLocaleString() })}</span>
        </div>
        <div className={card}>
          <span className="text-sm font-medium text-slate-500">{t("loyalty.lifetime")}</span>
          <span className="text-2xl font-bold tabular-nums">{perCustomer(v.lifetime_cents, v.customers_all)}</span>
          <span className="text-xs font-medium text-slate-600 dark:text-slate-400">{t("loyalty.lifetimeNote")}</span>
        </div>
      </div>
      <section className={card} aria-label={t("loyalty.mixTitle")}>
        <h2 className="font-semibold">{t("loyalty.mixTitle")}</h2>
        <p className="text-sm text-slate-600 dark:text-slate-400">{mixSentence(v.months)}</p>
        {option && <EChart option={option} label={mixSentence(v.months)} height={220} />}
      </section>
      <section className={card} aria-label={t("loyalty.atRisk")}>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-semibold">{t("loyalty.atRiskCount", { n: v.at_risk_total.toLocaleString() })}</h2>
          <button type="button" className={button} disabled={busy || v.at_risk_total === 0} onClick={exportList}>
            {busy ? t("loyalty.exporting") : t("loyalty.export")}
          </button>
        </div>
        <p className="text-xs text-slate-500">{t("loyalty.atRiskNote")}</p>
        {error && (
          <p role="alert" className="text-sm text-red-700">
            {error}
          </p>
        )}
        {v.at_risk.length === 0 ? (
          <p className="text-sm text-slate-500">{t("loyalty.noneAtRisk")}</p>
        ) : (
          <div className="overflow-x-auto">
            <table className={table}>
              <thead>
                <tr>
                  <th className={th}>{t("loyalty.customer")}</th>
                  <th className={th}>{t("loyalty.lastVisit")}</th>
                  <th className={`${th} text-right`}>{t("loyalty.usually")}</th>
                  <th className={`${th} text-right`}>{t("loyalty.daysSince")}</th>
                  <th className={`${th} text-right`}>{t("loyalty.visits")}</th>
                  <th className={`${th} text-right`}>{t("loyalty.lifetimeSpend")}</th>
                </tr>
              </thead>
              <tbody>
                {v.at_risk.map((a) => (
                  <tr key={a.customer_id.toString()}>
                    <td>
                      {a.first_name}
                      {a.last_initial && ` ${a.last_initial}.`}
                    </td>
                    <td>{formatDate(getLang(), a.last_visit)}</td>
                    <td className="text-right tabular-nums">{t("loyalty.days", { n: a.usual_gap_days })}</td>
                    <td className="text-right tabular-nums">{a.days_since}</td>
                    <td className="text-right tabular-nums">{a.visits}</td>
                    <td className="text-right tabular-nums">{money(a.lifetime_cents)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {v.at_risk_total > v.at_risk.length && <p className="text-xs text-slate-500">{t("loyalty.top", { n: v.at_risk.length })}</p>}
          </div>
        )}
      </section>
    </div>
  );
}
