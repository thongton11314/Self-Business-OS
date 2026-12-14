// Plans > Budget vs actual (#312; decision 0035, mockup board 32). Actuals
// against the newest approved budget by category and by place, for a month or
// the year to date; over-budget months with the location manager's note; the
// owner's alert thresholds. The canister decides who sees which places.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HealthKey, type BudgetAlertSettings, type BudgetComparisonView, type BudgetOverView } from "../bindings/organization/organization";
import { fiscalYearStart, money, periodLabel, periodOfDate } from "../books/money";
import { button, input, primary } from "../books/style";
import { useT, type MessageKey } from "../i18n";
import { MonthPicker } from "./BooksPage";

const dollars = (c: bigint) => money(c).replace(/\.00$/, "");
const DOT: Record<HealthKey, string> = { [HealthKey.Green]: "bg-green-600", [HealthKey.Amber]: "bg-amber-500", [HealthKey.Red]: "bg-red-600" };
const HEALTH: Record<HealthKey, MessageKey> = { [HealthKey.Green]: "home.health.green", [HealthKey.Amber]: "home.health.amber", [HealthKey.Red]: "home.health.red" };

/** "-9.3 pts" from basis points. */
export function points(bp: bigint): string {
  const sign = bp < 0n ? "-" : "+";
  const abs = bp < 0n ? -bp : bp;
  return `${sign}${abs / 100n}.${(abs % 100n) / 10n} pts`;
}

export type CompareActions = {
  note: (row: BudgetOverView, text: string) => Promise<unknown>;
  saveSettings?: (s: BudgetAlertSettings) => Promise<unknown>;
};

function NoteForm({ row, onSave }: { row: BudgetOverView; onSave: (text: string) => Promise<unknown> }) {
  const { t } = useT();
  const [text, setText] = useState("");
  const save = useMutation({ mutationFn: () => onSave(text) });
  return (
    <span className="ml-2 inline-flex gap-1">
      <input className={input} aria-label={t("bva.noteFor", { text: row.text })} value={text} onChange={(e) => setText(e.target.value)} placeholder={t("bva.notePlaceholder")} />
      <button type="button" className={button} disabled={save.isPending || !text.trim()} onClick={() => save.mutate()}>
        {t("bva.addNote")}
      </button>
      {save.isError && <span role="alert">{(save.error as Error).message}</span>}
    </span>
  );
}

function Thresholds({ value, onSave }: { value: BudgetAlertSettings; onSave: (s: BudgetAlertSettings) => Promise<unknown> }) {
  const { t } = useT();
  const [s, setS] = useState({ over: String(value.over_pct), amber: String(value.amber_pts), red: String(value.red_pts) });
  const save = useMutation({ mutationFn: () => onSave({ over_pct: Number(s.over), amber_pts: Number(s.amber), red_pts: Number(s.red) }) });
  const field = (k: keyof typeof s, label: MessageKey) => (
    <label className="block">
      {t(label)} <input className={`${input} w-16 text-right`} inputMode="numeric" value={s[k]} onChange={(e) => setS({ ...s, [k]: e.target.value })} />
    </label>
  );
  return (
    <section className="mt-4">
      <h2>{t("bva.whenTitle")}</h2>
      {field("over", "bva.overPct")}
      {field("amber", "bva.amberPts")}
      {field("red", "bva.redPts")}
      <button type="button" className={`${primary} mt-2`} disabled={save.isPending} onClick={() => save.mutate()}>
        {t("bva.saveThresholds")}
      </button>
      {save.isSuccess && <span role="status"> {t("bva.saved")}</span>}
      {save.isError && <p role="alert">{(save.error as Error).message}</p>}
    </section>
  );
}

/** The comparison: category bars, the place table, over-budget months and thresholds. */
export function ComparisonScreen({ data, label, actions, onChanged }: { data: BudgetComparisonView; label: string; actions: CompareActions; onChanged: () => void }) {
  const { t } = useT();
  const max = data.categories.reduce((m, c) => (c.actual_cents > m ? c.actual_cents : c.budget_cents > m ? c.budget_cents : m), 1n);
  const pct = (c: bigint) => `${Number((c * 1000n) / max) / 10}%`;
  return (
    <div>
      <h2>{t("bva.byCategory", { period: label })}</h2>
      <p className="text-sm text-slate-500">{t("bva.legend", { pct: data.settings.over_pct })}</p>
      {data.categories.length === 0 && <p>{t("bva.nothing")}</p>}
      <ul className="space-y-1">
        {data.categories.map((c) => (
          <li key={c.account_id.toString()} className="grid grid-cols-[12rem_1fr_12rem] items-center gap-2 text-sm">
            <span>
              {c.name}
              {c.over && <strong className="ml-1 text-red-700"> {t("bva.over")}</strong>}
            </span>
            <span className="relative h-3 rounded bg-slate-100 dark:bg-slate-800">
              <span className={`absolute inset-y-0 left-0 rounded ${c.over ? "bg-red-500" : "bg-teal-600"}`} style={{ width: pct(c.actual_cents) }} />
              {c.budget_cents > 0n && <span className="absolute inset-y-[-2px] w-0.5 bg-slate-900 dark:bg-white" style={{ left: pct(c.budget_cents) }} title={t("bva.budget")} />}
            </span>
            <span className="text-right">{t("bva.actualOfBudget", { actual: dollars(c.actual_cents), budget: dollars(c.budget_cents) })}</span>
          </li>
        ))}
      </ul>
      <h2 className="mt-4">{t("bva.byPlace")}</h2>
      <div className="table-wrap">
        <table className="w-full text-sm">
          <thead>
            <tr>
              <th className="text-left">{t("bva.colPlace")}</th>
              <th className="text-right">{t("bva.budget")}</th>
              <th className="text-right">{t("bva.actual")}</th>
              <th className="text-right">{t("bva.difference")}</th>
              <th className="text-right">{t("bva.marginVsPlan")}</th>
            </tr>
          </thead>
          <tbody>
            {data.units.map((u) => (
              <tr key={u.unit_id.toString()}>
                <td>{u.name}</td>
                {u.has_budget ? (
                  <>
                    <td className="text-right">{dollars(u.budget_profit_cents)}</td>
                    <td className="text-right">{dollars(u.actual_profit_cents)}</td>
                    <td className="text-right">{dollars(u.actual_profit_cents - u.budget_profit_cents)}</td>
                    <td className="text-right">
                      {u.margin_gap_bp !== undefined ? points(u.margin_gap_bp) : "–"}
                      {u.health && <span className={`ml-2 inline-block h-2.5 w-2.5 rounded-full ${DOT[u.health]}`} role="img" aria-label={t(HEALTH[u.health])} />}
                    </td>
                  </>
                ) : (
                  <td colSpan={4} className="text-slate-500">
                    {t("bva.noBudget")}
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="text-sm text-slate-500">{t("bva.profitNote")}</p>
      {data.alerts.length > 0 && (
        <section className="mt-4">
          <h2>{t("bva.overTitle")}</h2>
          <ul>
            {data.alerts.map((a) => (
              <li key={`${a.unit_id}:${a.account_id}:${a.period}`}>
                {a.text}
                {a.note ? (
                  <em> · {t("bva.noteBy", { note: a.note, who: a.note_by ?? "" })}</em>
                ) : (
                  <NoteForm
                    row={a}
                    onSave={async (text) => {
                      await actions.note(a, text);
                      onChanged();
                    }}
                  />
                )}
              </li>
            ))}
          </ul>
          <p className="text-sm text-slate-500">{t("bva.overNote")}</p>
        </section>
      )}
      {actions.saveSettings && (
        <Thresholds
          value={data.settings}
          onSave={async (s) => {
            await actions.saveSettings!(s);
            onChanged();
          }}
        />
      )}
    </div>
  );
}

/** Budget vs actual for a company (all its places, or one) and a month or year to date. */
export function BudgetVsActual({ company, unit, fyStartMonth, isOwner }: { company: bigint; unit?: bigint; fyStartMonth: number; isOwner: boolean }) {
  const { api, principal } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const [month, setMonth] = useState(() => periodOfDate(new Date()));
  const [ytd, setYtd] = useState(false);
  const from = ytd ? fiscalYearStart(month, fyStartMonth) : month;
  const key = ["budget_vs_actual", principal, company.toString(), unit?.toString(), from, month];
  const data = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.budget_vs_actual(company, unit ?? null, from, month)) });
  const actions: CompareActions = {
    note: async (row, text) => ok(await api!.note_budget_overrun(row.unit_id, row.account_id, row.period, text)),
    saveSettings: isOwner ? async (s) => ok(await api!.set_budget_alert_settings(s)) : undefined,
  };
  const label = ytd ? t("bva.ytdLabel", { to: periodLabel(month) }) : periodLabel(month);
  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <MonthPicker label={t("bva.period")} value={month} onChange={setMonth} />
        <label>
          <input type="checkbox" checked={ytd} onChange={(e) => setYtd(e.target.checked)} /> {t("bva.ytd")}
        </label>
      </div>
      {data.isError && <p role="alert">{(data.error as Error).message}</p>}
      {data.data && <ComparisonScreen data={data.data} label={label} actions={actions} onChanged={() => void qc.invalidateQueries({ queryKey: ["budget_vs_actual"] })} />}
    </div>
  );
}
