// "Changes this period" on the payroll dashboard (#276; decision 0031, mockup
// board 25): jobs that started or ended, and pay changes, old and new. Pay is
// sealed with vetKeys, so the canister returns ciphertext and the browser of
// the owner or an HR manager opens it with the company's HR key. Loading is a
// button, not automatic, because each person's pay that is opened is logged.
import { useMutation } from "@tanstack/react-query";
import { JobChangeKind, PayScheduleKind } from "../bindings/organization/enums";
import { type PayDetailsView, type PayrollDashboardView } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { payText, realVault, type Vault } from "../people/Sensitive";
import type { SensitiveFields, VaultApi } from "../people/vault";

const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

/** The details with each copy opened (undefined when it couldn't be). */
export interface OpenedPay {
  details: PayDetailsView;
  /** Per person, per copy, in the same order as `details`. */
  opened: (SensitiveFields | undefined)[][];
}

/** Opens every copy with the company's HR key for its version. A copy that fails to open stays undefined. */
export async function openPayDetails(api: VaultApi, company: bigint, details: PayDetailsView, vault: Vault = realVault): Promise<OpenedPay> {
  if (!details.can_open) return { details, opened: details.people.map(() => []) };
  const keys = new Map<number, unknown>();
  const opened: (SensitiveFields | undefined)[][] = [];
  for (const p of details.people) {
    const row: (SensitiveFields | undefined)[] = [];
    for (const c of p.copies) {
      try {
        if (!keys.has(c.hr_version)) keys.set(c.hr_version, (await vault.key(api, { company, version: c.hr_version })).vetKey);
        row.push(await vault.open(keys.get(c.hr_version) as never, c.hr_ciphertext as Uint8Array));
      } catch {
        row.push(undefined);
      }
    }
    opened.push(row);
  }
  return { details, opened };
}

export interface PayChangeRow {
  personId: bigint;
  name: string;
  date: string;
  /** Undefined when the copies couldn't be opened (no HR key). */
  before?: SensitiveFields;
  after?: SensitiveFields;
  /** True when this is the first pay on file. */
  first: boolean;
}

/** Minutes as hours, such as "6.5 h". */
export const hoursText = (m: bigint | number) => `${Math.round((Number(m) / 60) * 100) / 100} h`;

const samePay = (a?: SensitiveFields, b?: SensitiveFields) => a?.pay_cents === b?.pay_cents && (a?.pay_per ?? "hour") === (b?.pay_per ?? "hour");

/** Pay changes saved during the period. A save that changed only other private details is left out. */
export function payChanges(o: OpenedPay, start: string, end: string): PayChangeRow[] {
  const rows: PayChangeRow[] = [];
  o.details.people.forEach((p, i) => {
    if (!o.details.can_open) {
      if (p.changed_in_period) rows.push({ personId: p.person_id, name: p.person_name, date: "", first: false });
      return;
    }
    p.copies.forEach((c, j) => {
      if (c.saved_on < start || c.saved_on > end) return;
      const before = j > 0 ? o.opened[i]?.[j - 1] : undefined;
      const after = o.opened[i]?.[j];
      if (j > 0 && samePay(before, after)) return;
      if (after?.pay_cents === undefined && before?.pay_cents === undefined) return;
      rows.push({ personId: p.person_id, name: p.person_name, date: c.saved_on, before, after, first: j === 0 });
    });
  });
  return rows;
}

export const PERIODS_PER_YEAR: Record<PayScheduleKind, number> = {
  [PayScheduleKind.Weekly]: 52,
  [PayScheduleKind.Biweekly]: 26,
  [PayScheduleKind.Semimonthly]: 24,
  [PayScheduleKind.Monthly]: 12,
};

/**
 * Estimated gross in cents (#277): hourly pay times regular hours and paid time
 * off, plus one and a half times for overtime; a yearly salary divided by the
 * periods in a year. Undefined without a rate.
 */
export function estimateGross(f: SensitiveFields | undefined, minutes: { regular: number; overtime: number; timeOff: number }, periodsPerYear: number): number | undefined {
  if (f?.pay_cents === undefined) return undefined;
  if ((f.pay_per ?? "hour") === "year") return Math.round(f.pay_cents / periodsPerYear);
  return Math.round((f.pay_cents * (minutes.regular + minutes.timeOff + 1.5 * minutes.overtime)) / 60);
}

export interface GrossRow {
  personId: bigint;
  name: string;
  cents?: number;
  /** Pay changed during the period; the estimate uses the newest rate. */
  changed: boolean;
}

/** Per person estimates for the period, from approved lines (own and carried) and time off. */
export function grossRows(o: OpenedPay, dash: PayrollDashboardView, kind: PayScheduleKind): GrossRow[] {
  const per = new Map<bigint, { regular: number; overtime: number; timeOff: number }>();
  const get = (id: bigint) => per.get(id) ?? per.set(id, { regular: 0, overtime: 0, timeOff: 0 }).get(id)!;
  for (const l of [...dash.lines, ...dash.carried]) {
    const m = get(l.person_id);
    m.regular += Number(l.regular_minutes);
    m.overtime += Number(l.overtime_minutes);
  }
  for (const t of dash.time_off ?? []) get(t.person_id).timeOff += t.minutes;
  return o.details.people
    .map((p, i): GrossRow | undefined => {
      const paid = per.get(p.person_id);
      const opened = o.opened[i] ?? [];
      const current = opened[opened.length - 1];
      // Salaried people are paid for the period even with no hours; hourly people only for hours.
      const salaried = (current?.pay_per ?? (p.pay_type === "salary" ? "year" : "hour")) === "year";
      if (!paid && !salaried) return undefined;
      return {
        personId: p.person_id,
        name: p.person_name,
        cents: estimateGross(current, paid ?? { regular: 0, overtime: 0, timeOff: 0 }, PERIODS_PER_YEAR[kind]),
        changed: p.changed_in_period && opened.length > 1,
      };
    })
    .filter((r): r is GrossRow => r !== undefined);
}

const usd = (c: number) => (c / 100).toLocaleString("en-US", { style: "currency", currency: "USD" });

export function EstimatedGross({ o, dash, kind }: { o: OpenedPay; dash: PayrollDashboardView; kind: PayScheduleKind }) {
  const { t } = useT();
  if (!o.details.can_open) return null;
  const rows = grossRows(o, dash, kind);
  const known = rows.filter((r) => r.cents !== undefined);
  const total = known.reduce((a, r) => a + r.cents!, 0);
  const missing = rows.length - known.length;
  return (
    <div aria-label={t("payc.gross.label")} role="group" className="space-y-1">
      <h4 className="font-medium">{t("payc.gross.title")}</h4>
      <table className="w-full text-sm">
        <tbody>
          {rows.map((r) => (
            <tr key={r.personId.toString()}>
              <td className="py-0.5">
                {r.name}
                {r.changed && <span className="ml-1 text-xs text-slate-500">{t("payc.gross.newRate")}</span>}
              </td>
              <td className="text-right">{r.cents === undefined ? t("payc.gross.noRate") : usd(r.cents)}</td>
            </tr>
          ))}
          <tr className="font-medium">
            <td className="py-0.5">{missing > 0 ? t("payc.gross.totalMissing", { n: missing }) : t("payc.gross.total")}</td>
            <td className="text-right">{usd(total)}</td>
          </tr>
        </tbody>
      </table>
      <p className="text-xs text-slate-500">{t("payc.gross.help")}</p>
    </div>
  );
}

export function PeriodChanges({ dash, load, kind }: { dash: PayrollDashboardView; load: () => Promise<OpenedPay>; kind?: PayScheduleKind }) {
  const { t } = useT();
  const q = useMutation({ mutationFn: load });
  const o = q.data;
  const pay = o ? payChanges(o, dash.start, dash.end) : [];
  return (
    <section aria-label={t("payc.label")} className="space-y-2">
      <h3 className="font-semibold">{t("payc.title")}</h3>
      {!o && (
        <div className="space-y-1">
          <button type="button" className={button} disabled={q.isPending} onClick={() => q.mutate()}>
            {q.isPending ? t("payc.opening") : t("payc.show")}
          </button>
          <p className="text-xs text-slate-500">{t("payc.showHelp")}</p>
        </div>
      )}
      {q.error && (
        <p role="alert" className="text-sm text-red-700">
          {q.error.message}
        </p>
      )}
      {o && (
        <>
          {o.details.job_changes.length === 0 && pay.length === 0 && <p className="text-sm text-slate-500">{t("payc.none")}</p>}
          <ul className="space-y-1 text-sm">
            {o.details.job_changes.map((j) => (
              <li key={`j-${j.person_id}-${j.kind}-${j.date}`}>
                {t(j.kind === JobChangeKind.Started ? "payc.job.started" : "payc.job.ended", { name: j.person_name, date: j.date })}
                {j.place_name ? t("payc.job.at", { place: j.place_name }) : ""}
              </li>
            ))}
            {(o.details.rate_splits ?? []).map((r) => (
              <li key={`s-${r.change_id}`}>{t("payc.split", { name: r.person_name, date: r.date, before: hoursText(r.minutes_before), from: hoursText(r.minutes_from) })}</li>
            ))}
            {pay.map((r, k) =>
              !o.details.can_open ? (
                <li key={`p-${r.personId}-${k}`}>{t("payc.private", { name: r.name })}</li>
              ) : (
                <li key={`p-${r.personId}-${k}`}>
                  {r.first ? t("payc.set", { name: r.name }) : t("payc.changed", { name: r.name, before: r.before ? payText(r.before) : t("payc.unknown") })}{" "}
                  <span className="font-medium">{r.after ? payText(r.after) : t("payc.unknown")}</span> {t("payc.on", { date: r.date })}
                </li>
              ),
            )}
          </ul>
          <p className="text-xs text-slate-500">{t("payc.checkProvider")}</p>
          {kind && <EstimatedGross o={o} dash={dash} kind={kind} />}
        </>
      )}
    </section>
  );
}
