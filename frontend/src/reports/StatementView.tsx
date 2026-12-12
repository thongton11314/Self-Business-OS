// Statements on the Reports screen (#97): P&L, balance sheet and cash flow, each
// number clickable to the ledger lines behind it.
import {
  StatementKind,
  StatementSection,
  type DrillRef,
  type ReportScopeKey,
  type StatementView,
} from "../bindings/organization/organization";
import { money, periodLabel } from "../books/money";
import { table } from "../books/style";

export const KIND_LABEL: Record<StatementKind, string> = {
  [StatementKind.ProfitAndLoss]: "Profit and loss",
  [StatementKind.BalanceSheet]: "Balance sheet",
  [StatementKind.CashFlow]: "Cash flow",
};

const SECTION_LABEL: Record<StatementSection, string> = {
  [StatementSection.Revenue]: "Revenue",
  [StatementSection.Expense]: "Expenses",
  [StatementSection.CashAdjustment]: "Cash-basis adjustments",
  [StatementSection.Asset]: "Assets",
  [StatementSection.Liability]: "Liabilities",
  [StatementSection.Equity]: "Equity",
  [StatementSection.Operating]: "Operating activities",
  [StatementSection.Investing]: "Investing activities",
  [StatementSection.Financing]: "Financing activities",
};

const SECTIONS: Record<StatementKind, StatementSection[]> = {
  [StatementKind.ProfitAndLoss]: [StatementSection.Revenue, StatementSection.Expense, StatementSection.CashAdjustment],
  [StatementKind.BalanceSheet]: [StatementSection.Asset, StatementSection.Liability, StatementSection.Equity],
  [StatementKind.CashFlow]: [StatementSection.Operating, StatementSection.Investing, StatementSection.Financing],
};

const TOTAL_LABEL: Record<string, string> = {
  revenue: "Total revenue",
  expenses: "Total expenses",
  net_income: "Net income",
  assets: "Total assets",
  liabilities: "Total liabilities",
  equity: "Total equity",
  operating: "Net cash from operating",
  investing: "Net cash from investing",
  financing: "Net cash from financing",
  net_change: "Net change in cash",
  cash_start: "Cash at the start",
  cash_end: "Cash at the end",
};

/** Keys for a scope, usable in query keys and selects. */
export function scopeKey(s: ReportScopeKey): string {
  return s.__kind__ === "Organization" ? "org" : s.__kind__ === "Company" ? `c${s.Company}` : `u${s.Unit}`;
}

export function scopeFromKey(k: string): ReportScopeKey {
  if (k === "org") return { __kind__: "Organization", Organization: null };
  const id = BigInt(k.slice(1));
  return k[0] === "c" ? { __kind__: "Company", Company: id } : { __kind__: "Unit", Unit: id };
}

export function Statement({ st, onDrill }: { st: StatementView; onDrill?: (refs: DrillRef[], label: string) => void }) {
  const title =
    st.kind === StatementKind.BalanceSheet
      ? `As of the end of ${periodLabel(st.to_period)}`
      : st.from_period === st.to_period
        ? periodLabel(st.to_period)
        : `${periodLabel(st.from_period)} to ${periodLabel(st.to_period)}`;
  const total = (n: string) => st.totals.find((t) => t.name === n)?.amount_cents ?? 0n;
  return (
    <section aria-label={KIND_LABEL[st.kind]} className="space-y-3">
      <p className="text-sm text-slate-500">
        {title}
        {st.basis === "Cash" && st.kind === StatementKind.ProfitAndLoss && ", cash basis"}
      </p>
      {st.lines.length === 0 && <p className="text-sm text-slate-500">Nothing posted in these months.</p>}
      <table className={table}>
        <tbody>
          {SECTIONS[st.kind].map((sec) => {
            const lines = st.lines.filter((l) => l.section === sec);
            if (!lines.length) return null;
            return [
              <tr key={sec}>
                <th colSpan={2} className="pt-3 text-left font-semibold">
                  {SECTION_LABEL[sec]}
                </th>
              </tr>,
              ...lines.map((l, i) => (
                <tr key={`${sec}-${i}`}>
                  <td className="py-0.5 pl-4">
                    {l.code && <span className="mr-2 font-mono text-slate-500">{l.code}</span>}
                    {l.name}
                  </td>
                  <td className="text-right tabular-nums">
                    {onDrill && l.drill.length > 0 ? (
                      <button
                        type="button"
                        className="text-teal-700 hover:underline dark:text-teal-400"
                        aria-label={`Lines behind ${l.name}`}
                        onClick={() => onDrill(l.drill, l.name)}
                      >
                        {money(l.amount_cents, true)}
                      </button>
                    ) : (
                      money(l.amount_cents, true)
                    )}
                  </td>
                </tr>
              )),
            ];
          })}
        </tbody>
        <tfoot>
          {st.totals.map((t) => (
            <tr key={t.name} className={t.name === "net_income" || t.name === "net_change" ? "border-t border-slate-300 font-semibold dark:border-slate-700" : ""}>
              <td className="py-0.5">{TOTAL_LABEL[t.name] ?? t.name}</td>
              <td className="text-right tabular-nums" data-testid={`total-${t.name}`}>
                {money(t.amount_cents, true)}
              </td>
            </tr>
          ))}
          {st.kind === StatementKind.BalanceSheet && total("assets") !== total("liabilities") + total("equity") && (
            <tr>
              <td colSpan={2} role="alert" className="text-red-700">
                Assets don't equal liabilities plus equity. Tell the accountant.
              </td>
            </tr>
          )}
        </tfoot>
      </table>
    </section>
  );
}
