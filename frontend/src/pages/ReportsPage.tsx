// Reports (#97): P&L, balance sheet, cash flow, trial balance and general ledger
// for a location, a company or the whole organization, with drill-down from any
// number to its ledger lines. Read-only; the canister decides which places a
// person sees (a location manager: their own location only).
import { useQueries, useQuery } from "@tanstack/react-query";
import { MonthReviews } from "../reports/MonthReview";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AccountTypeKey, BasisKey, StatementKind, type AccountView, type DrillRef } from "../bindings/organization/organization";
import { LedgerTab, TrialBalanceTab } from "../books/BooksTabs";
import { fiscalYearStart, periodOfDate } from "../books/money";
import { button, input } from "../books/style";
import { KIND_LABEL, Statement, scopeFromKey, scopeKey } from "../reports/StatementView";
import { useNodes } from "../shell/data";
import { MonthPicker } from "./BooksPage";
import { MonthEndVersions, SalesTaxReport } from "../reports/MonthEnd";
import { useRoles } from "../shell/Shell";
import { RoleKey } from "../bindings/organization/organization";
import { useT, type MessageKey } from "../i18n";
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";

type View = StatementKind | "TrialBalance" | "SalesTax" | "MonthEnd";

/** Filters from an "Open this" link (Ask): ?kind=pnl&scope=u3&from=202601&to=202612&basis=cash. */
export function linkFilters(search: string): { scope?: string; from?: number; to?: number; view?: StatementKind; basis?: BasisKey } {
  const q = new URLSearchParams(search);
  const period = (v: string | null) => (v && /^\d{6}$/.test(v) ? Number(v) : undefined);
  const kinds: Record<string, StatementKind> = { pnl: StatementKind.ProfitAndLoss, balance_sheet: StatementKind.BalanceSheet, cash_flow: StatementKind.CashFlow };
  const scope = q.get("scope") ?? undefined;
  return {
    scope: scope && /^(org|[cu]\d+)$/.test(scope) ? scope : undefined,
    from: period(q.get("from")),
    to: period(q.get("to")),
    view: kinds[q.get("kind") ?? ""],
    basis: q.get("basis") === "cash" ? BasisKey.Cash : undefined,
  };
}
/** Each view's name in the address, `/reports?tab=balance-sheet` (#511, decision 0037). */
const SLUG: Record<View, string> = {
  [StatementKind.ProfitAndLoss]: "pnl",
  [StatementKind.BalanceSheet]: "balance-sheet",
  [StatementKind.CashFlow]: "cash-flow",
  TrialBalance: "trial-balance",
  SalesTax: "sales-tax",
  MonthEnd: "month-end",
};
const isStatement = (v: View): v is StatementKind => (Object.values(StatementKind) as string[]).includes(v);

export function ReportsPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const roles = useRoles();
  const canShare = [RoleKey.Accountant, RoleKey.Owner, RoleKey.Cpa].some((r) => roles.includes(r));
  const nodes = useNodes(true).data ?? [];
  const scopes = useQuery({ queryKey: ["report_scopes", principal], enabled: !!api, queryFn: async () => ok(await api!.report_scopes()) });
  const [link] = useState(() => linkFilters(window.location.search));
  const [picked, setPicked] = useState<string | undefined>(link.scope);
  const key = picked ?? (scopes.data?.[0] ? scopeKey(scopes.data[0].scope) : undefined);
  const scope = key ? scopeFromKey(key) : undefined;
  const thisMonth = periodOfDate(new Date());
  const company = scope?.__kind__ === "Company" ? scope.Company : scope?.__kind__ === "Unit" ? nodes.find((n) => n.id === scope.Unit)?.legal_entity_id : undefined;
  const fyMonth = nodes.find((n) => n.id === company)?.entity?.fiscal_year_start_month ?? 1;
  const [from, setFrom] = useState(link.from ?? fiscalYearStart(thisMonth, fyMonth));
  const [to, setTo] = useState(link.to ?? thisMonth);
  const views: View[] = [StatementKind.ProfitAndLoss, StatementKind.BalanceSheet, StatementKind.CashFlow, ...(company !== undefined ? (["TrialBalance", "SalesTax", "MonthEnd"] as const) : [])];
  const [tab, setTab] = useTabParam(
    views.map((v) => SLUG[v]),
    SLUG[link.view ?? StatementKind.ProfitAndLoss],
  );
  const view = views.find((v) => SLUG[v] === tab) ?? StatementKind.ProfitAndLoss;
  const [basis, setBasis] = useState<BasisKey>(link.basis ?? BasisKey.Accrual);
  const [drill, setDrill] = useState<{ refs: DrillRef[]; label: string } | null>(null);
  const unit = scope?.__kind__ === "Unit" ? scope.Unit : undefined;

  const st = useQuery({
    queryKey: ["statement", principal, key, view, basis, from, to],
    enabled: !!api && !!scope && isStatement(view),
    queryFn: async () => ok(await api!.statement({ scope: scope!, kind: view as StatementKind, basis, from_period: from, to_period: to })),
  });
  const tb = useQuery({
    queryKey: ["report_tb", principal, key, from, to],
    enabled: !!api && company !== undefined && view === "TrialBalance",
    queryFn: async () => ok(await api!.trial_balance(company!, unit ?? null, from, to)),
  });
  const accounts = useQuery({
    queryKey: ["accounts", principal, String(company)],
    enabled: !!api && company !== undefined && view === "TrialBalance",
    queryFn: async () => ok(await api!.list_accounts(company!)),
  });
  const drillLines = useQueries({
    queries: (drill?.refs ?? []).map((r) => ({
      queryKey: ["drill", principal, String(r.legal_entity_id), String(r.account_id), String(unit), from, to],
      enabled: !!api,
      queryFn: async () =>
        ok(
          await api!.general_ledger({
            legal_entity_id: r.legal_entity_id,
            account_id: r.account_id,
            unit_id: unit,
            from_period: view === StatementKind.BalanceSheet ? 200001 : from,
            to_period: to,
            before_line_id: undefined,
            limit: 200,
          }),
        ),
    })),
  });

  if (scopes.isLoading) return <p>{t("common.loading")}</p>;
  if (!scopes.data?.length) return <p>{t("report.none")}</p>;
  const drillAccounts: AccountView[] = (drill?.refs ?? []).map((r) => ({
    id: r.account_id,
    legal_entity_id: r.legal_entity_id,
    code: "",
    name: drill!.label,
    archived: false,
    bank: false,
    account_type: AccountTypeKey.Asset,
  }));

  const VIEW_LABEL: Record<string, MessageKey> = { TrialBalance: "report.view.trialBalance", SalesTax: "report.view.salesTax", MonthEnd: "report.view.monthEnd" };
  return (
    <section className="space-y-4">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="text-2xl font-semibold">{t("report.title")}</h1>
        <select aria-label={t("report.place")} className={input} value={key} onChange={(e) => (setPicked(e.target.value), setDrill(null))}>
          {scopes.data.map((s) => (
            <option key={scopeKey(s.scope)} value={scopeKey(s.scope)}>
              {s.scope.__kind__ === "Organization" ? t("report.allCompanies", { name: s.name }) : s.name}
            </option>
          ))}
        </select>
        <Link to="/plans" className={`${button} ml-auto`}>
          {t("report.budgets")}
        </Link>
        {[RoleKey.Owner, RoleKey.Admin, RoleKey.FinanceController, RoleKey.Cpa].some((r) => roles.includes(r)) && (
          <Link to="/admin/audit" className={button}>
            {t("report.auditTrail")}
          </Link>
        )}
      </header>
      {api && <MonthReviews api={api} />}
      <Tabs label={t("report.title")} tabs={views.map((v) => [SLUG[v], t(VIEW_LABEL[v] ?? KIND_LABEL[v as StatementKind])] as const)} value={tab} onChange={(next) => (setTab(next), setDrill(null))} />
      {view !== "MonthEnd" && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          {view !== StatementKind.BalanceSheet && view !== "SalesTax" && <MonthPicker label={t("report.from")} value={from} onChange={setFrom} />}
          <MonthPicker label={view === StatementKind.BalanceSheet ? t("report.asOf") : view === "SalesTax" ? t("report.month") : t("report.to")} value={to} onChange={setTo} />
          {view === StatementKind.ProfitAndLoss && (
            <select aria-label={t("report.basis")} className={input} value={basis} onChange={(e) => setBasis(e.target.value as BasisKey)}>
              <option value={BasisKey.Accrual}>{t("report.accrual")}</option>
              <option value={BasisKey.Cash}>{t("report.cashBasis")}</option>
            </select>
          )}
        </div>
      )}
      {isStatement(view) && st.error && (
        <p role="alert" className="text-sm text-red-700">
          {String(st.error.message)}
        </p>
      )}
      {view === "SalesTax" && company !== undefined && <SalesTaxReport api={api!} entity={company} period={to} />}
      {view === "MonthEnd" && company !== undefined && <MonthEndVersions api={api!} entity={company} canShare={canShare} files={files} />}
      {isStatement(view) && st.data && <Statement st={st.data} companyName={(id) => nodes.find((n) => n.id === id)?.name ?? `Company ${id}`} onDrill={(refs, label) => setDrill({ refs, label })} />}
      {view === "TrialBalance" && <TrialBalanceTab rows={tb.data ?? []} accounts={accounts.data ?? []} />}
      {drill && (
        <aside aria-label={t("report.linesBehindNumber")} className="rounded-md border border-slate-200 p-3 dark:border-slate-800">
          <div className="mb-2 flex items-center justify-between">
            <h2 className="font-semibold">{drill.label}</h2>
            <button type="button" className={button} onClick={() => setDrill(null)}>
              {t("common.close")}
            </button>
          </div>
          <LedgerTab lines={drillLines.flatMap((q) => q.data ?? []).sort((a, b) => (a.line_id < b.line_id ? 1 : -1))} accounts={drillAccounts} units={nodes} hasMore={false} onMore={() => {}} />
          {drillLines.some((q) => (q.data?.length ?? 0) >= 200) && <p className="mt-2 text-xs text-slate-500">{t("report.latest200")}</p>}
        </aside>
      )}
    </section>
  );
}
