// Plans > Cash forecast (#313; decision 0035, mockup board 33). Thirteen weeks
// from this Monday: known money in and out, the approved budget filling the
// rest, a range from past budget misses, and the cash floor. "Bills and
// invoices only" shows the Release 1 outlook. The canister computes it.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { CashForecastView } from "../bindings/organization/organization";
import { money, parseMoney } from "../books/money";
import { button, input, primary } from "../books/style";
import { dateLocale, useT } from "../i18n";

const dollars = (c: bigint) => money(c).replace(/\.\d\d$/, "");
const shortDate = (iso: string) => new Date(`${iso}T12:00:00`).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });

/** Cash at the end of each week from known items only (the Release 1 outlook). */
export function knownOnly(f: CashForecastView): bigint[] {
  let cash = f.cash_today_cents;
  return f.weeks.map((w) => (cash += w.known_in_cents - w.known_out_cents));
}

function Chart({ f, ends, budgets, floor }: { f: CashForecastView; ends: bigint[]; budgets: boolean; floor?: bigint }) {
  const { t } = useT();
  const W = 640;
  const H = 180;
  const values = [
    f.cash_today_cents,
    ...ends,
    ...(budgets ? f.weeks.flatMap((w) => [w.low_end_cents ?? w.cash_end_cents, w.high_end_cents ?? w.cash_end_cents]) : []),
    ...(floor !== undefined ? [floor] : []),
  ];
  const lo = values.reduce((a, b) => (b < a ? b : a));
  const hi = values.reduce((a, b) => (b > a ? b : a));
  const span = hi - lo === 0n ? 1n : hi - lo;
  const x = (i: number) => 30 + (i * (W - 40)) / ends.length;
  const y = (v: bigint) => 10 + Number(((hi - v) * BigInt(H - 20)) / span);
  const line = [`M${x(0)},${y(f.cash_today_cents)}`, ...ends.map((v, i) => `L${x(i + 1)},${y(v)}`)].join(" ");
  const ranged = budgets && f.weeks.every((w) => w.low_end_cents !== undefined);
  const band = ranged
    ? [
        `M${x(0)},${y(f.cash_today_cents)}`,
        ...f.weeks.map((w, i) => `L${x(i + 1)},${y(w.high_end_cents!)}`),
        ...[...f.weeks].reverse().map((w, i) => `L${x(f.weeks.length - i)},${y(w.low_end_cents!)}`),
        "Z",
      ].join(" ")
    : undefined;
  return (
    <svg viewBox={`0 0 ${W} ${H + 16}`} role="img" aria-label={t("fc.chartLabel")} className="w-full max-w-2xl">
      {band && <path d={band} className="fill-teal-600/15" />}
      {floor !== undefined && (
        <>
          <line x1={30} x2={W - 10} y1={y(floor)} y2={y(floor)} className="stroke-red-600" strokeDasharray="4 3" />
          <text x={W - 10} y={y(floor) - 3} textAnchor="end" className="fill-red-700 text-[10px]">
            {t("fc.floorLine", { amount: dollars(floor) })}
          </text>
        </>
      )}
      <path d={line} className="fill-none stroke-teal-700" strokeWidth={2} />
      {ends.map((_, i) =>
        i % 2 === 0 ? (
          <text key={i} x={x(i + 1)} y={H + 12} textAnchor="middle" className="fill-slate-500 text-[10px]">
            W{i + 1}
          </text>
        ) : null,
      )}
    </svg>
  );
}

export function ForecastScreen({ f, onFloor }: { f: CashForecastView; onFloor?: (cents: bigint | undefined) => Promise<unknown> }) {
  const { t } = useT();
  const [budgets, setBudgets] = useState(f.with_budget);
  const [all, setAll] = useState(false);
  const known = knownOnly(f);
  const ends = budgets ? f.weeks.map((w) => w.cash_end_cents) : known;
  const lowest = ends.reduce((m, v, i) => (v < ends[m] ? i : m), 0);
  const under = f.under_floor_week;
  const show = all ? f.weeks.map((_, i) => i) : [...new Set([0, 1, 2, 3, ...(under !== undefined ? [under] : []), lowest])].sort((a, b) => a - b);
  const [floorText, setFloorText] = useState(f.floor_cents !== undefined ? (Number(f.floor_cents) / 100).toString() : "");
  const saveFloor = useMutation({
    mutationFn: async () => {
      const cents = floorText.trim() === "" ? undefined : parseMoney(floorText);
      if (cents === null) throw new Error(t("fc.badFloor"));
      return onFloor!(cents);
    },
  });
  const low = under !== undefined ? f.weeks[under] : undefined;
  return (
    <div>
      <div className="mb-3 flex flex-wrap gap-6">
        <div>
          <div className="text-sm text-slate-500">{t("fc.cashToday")}</div>
          <div className="text-xl font-semibold">{dollars(f.cash_today_cents)}</div>
        </div>
        <div>
          <div className="text-sm text-slate-500">{t("fc.lowest")}</div>
          <div className="text-xl font-semibold">{dollars(ends[lowest])}</div>
          <div className="text-sm">{t("fc.weekOf", { n: lowest + 1, date: shortDate(f.weeks[lowest].start) })}</div>
        </div>
        {budgets && low && (
          <div>
            <div className="text-sm text-slate-500">{t("fc.lowCase")}</div>
            <div className="text-xl font-semibold text-red-700">{dollars(low.low_end_cents ?? low.cash_end_cents)}</div>
            <div className="text-sm" role="status">
              {t("fc.underFloor", { n: under! + 1 })}
            </div>
          </div>
        )}
      </div>
      <div className="mb-2 flex gap-1" role="group" aria-label={t("fc.source")}>
        <button type="button" aria-pressed={!budgets} className={button} onClick={() => setBudgets(false)}>
          {t("fc.knownOnly")}
        </button>
        <button type="button" aria-pressed={budgets} className={button} disabled={!f.with_budget} onClick={() => setBudgets(true)}>
          {t("fc.withBudgets")}
        </button>
      </div>
      {!f.with_budget && <p role="note">{t("fc.noBudget")}</p>}
      {!budgets && f.with_budget && <p className="text-sm text-slate-500">{t("fc.knownNote")}</p>}
      {budgets && <p className="text-sm text-slate-500">{f.range_months >= 3 ? t("fc.rangeNote", { n: f.range_months }) : t("fc.noRange")}</p>}
      <Chart f={f} ends={ends} budgets={budgets} floor={f.floor_cents} />
      <h2 className="mt-4">{t("fc.weekByWeek")}</h2>
      <div className="table-wrap">
        <table className="w-full text-sm">
          <thead>
            <tr>
              <th className="text-left">{t("fc.colWeek")}</th>
              <th className="text-right">{t("fc.colKnownIn")}</th>
              {budgets && <th className="text-right">{t("fc.colFromBudget")}</th>}
              <th className="text-right">{t("fc.colKnownOut")}</th>
              {budgets && <th className="text-right">{t("fc.colFromBudget")}</th>}
              <th className="text-right">{t("fc.colCashEnd")}</th>
            </tr>
          </thead>
          <tbody>
            {show.map((i) => {
              const w = f.weeks[i];
              return (
                <tr key={w.start} className={i === under && budgets ? "bg-red-50 dark:bg-red-950" : undefined}>
                  <td>{t("fc.weekRow", { n: i + 1, date: shortDate(w.start) })}</td>
                  <td className="text-right">{dollars(w.known_in_cents)}</td>
                  {budgets && <td className="text-right">{dollars(w.budget_in_cents)}</td>}
                  <td className="text-right">{dollars(w.known_out_cents)}</td>
                  {budgets && <td className="text-right">{dollars(w.budget_out_cents)}</td>}
                  <td className="text-right font-medium">{dollars(ends[i])}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {!all && (
        <button type="button" className={`${button} mt-2`} onClick={() => setAll(true)}>
          {t("fc.showAll")}
        </button>
      )}
      <h2 className="mt-4">{t("fc.builtFrom")}</h2>
      <p className="text-sm">{t("fc.builtKnown")}</p>
      <p className="text-sm">{t("fc.builtBudget")}</p>
      {onFloor && (
        <section className="mt-4">
          <h2>{t("fc.floorTitle")}</h2>
          <label>
            {t("fc.warnBelow")} <input className={`${input} w-28 text-right`} inputMode="decimal" value={floorText} onChange={(e) => setFloorText(e.target.value)} />
          </label>
          <button type="button" className={`${primary} ml-2`} disabled={saveFloor.isPending} onClick={() => saveFloor.mutate()}>
            {t("fc.saveFloor")}
          </button>
          {saveFloor.isSuccess && <span role="status"> {t("bva.saved")}</span>}
          {saveFloor.isError && <p role="alert">{(saveFloor.error as Error).message}</p>}
          <p className="text-sm text-slate-500">{t("fc.floorNote")}</p>
        </section>
      )}
    </div>
  );
}

/** The forecast for one company, or all of them combined. */
export function CashForecast({ company, isOwner }: { company?: bigint; isOwner: boolean }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const data = useQuery({ queryKey: ["cash_forecast", principal, company?.toString()], enabled: !!api, queryFn: async () => ok(await api!.cash_forecast(company ?? null)) });
  const targets = useQuery({ queryKey: ["home_targets", principal], enabled: !!api && isOwner && company !== undefined, queryFn: async () => ok(await api!.home_targets()) });
  const onFloor =
    isOwner && company !== undefined
      ? async (cents: bigint | undefined) => {
          const margin = targets.data?.find((x) => x.node_id === company)?.target_margin_bp;
          await ok(await api!.set_home_target({ node_id: company, target_margin_bp: margin, cash_floor_cents: cents }));
          await qc.invalidateQueries({ queryKey: ["cash_forecast"] });
        }
      : undefined;
  if (data.isError) return <p role="alert">{(data.error as Error).message}</p>;
  if (!data.data) return null;
  return <ForecastScreen key={company?.toString() ?? "all"} f={data.data} onFloor={onFloor} />;
}
