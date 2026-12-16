// Team hours (#535; decision 0069; mockup board 61): each person's hours for
// today, this week or this year so far, against their published shifts, with
// the on-time rate, no-shows, overtime and days off. Today opens first; the
// year is for reviews. The read is the canister's `time_team_hours`, the same
// one behind the "Team hours this week" widget and Ask; Export CSV is audited
// there. Staff see only their own row.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { LaborSharesView, NodeView, TeamHoursRowView, TeamHoursView } from "../bindings/organization/organization";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { hm } from "./Timeline";

const NS_PER_MS = 1_000_000n;
const nsOf = (ms: number): bigint => BigInt(Math.round(ms)) * NS_PER_MS;
const msOf = (ns: bigint): number => Number(ns / NS_PER_MS);
const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const chip = "min-h-11 rounded-full border border-slate-300 px-4 text-sm font-semibold dark:border-slate-700";
const warn = "text-amber-700 dark:text-amber-300";

export type Period = "today" | "week" | "year";
const PERIODS: readonly Period[] = ["today", "week", "year"];
/** Hours this week that show "near overtime": within 2 hours of 40. */
export const NEAR_OVERTIME_MIN = 38 * 60;

/** The `period` in the address, else today. */
export function periodFromAddress(search: string = window.location.search): Period {
  const p = new URLSearchParams(search).get("period");
  return (PERIODS as readonly string[]).includes(p ?? "") ? (p as Period) : "today";
}

/** Local midnight today to tomorrow; Monday to next Monday; Jan 1 to now. */
export function periodRange(nowMs: number, period: Period): [number, number] {
  const d = new Date(nowMs);
  d.setHours(0, 0, 0, 0);
  if (period === "year") {
    d.setMonth(0, 1);
    return [d.getTime(), Math.max(nowMs, d.getTime() + 1)];
  }
  if (period === "week") d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
  const from = d.getTime();
  d.setDate(d.getDate() + (period === "week" ? 7 : 1));
  return [from, d.getTime()];
}

/** On time out of all started shifts, for a set of rows; undefined without any. */
export function onTimeRate(rows: readonly TeamHoursRowView[]): number | undefined {
  let on = 0;
  let all = 0;
  for (const r of rows) {
    on += r.on_time;
    all += r.on_time + r.late + r.no_shows;
  }
  return all === 0 ? undefined : Math.round((on * 100) / all);
}

/** What to call out about one person in this period. */
export function rowFlags(r: TeamHoursRowView, period: Period): { key: MessageKey; vars?: Record<string, string> }[] {
  const out: { key: MessageKey; vars?: Record<string, string> }[] = [];
  if (r.not_in_yet > 0) out.push({ key: "hours.flagNotIn" });
  if (period === "today" && r.late > 0) out.push({ key: "hours.flagLate" });
  if (period !== "today" && r.no_shows > 0) out.push({ key: "hours.flagNoShows", vars: { count: String(r.no_shows) } });
  if (r.missed_clock_outs > 0) out.push({ key: "hours.flagMissed", vars: { count: String(r.missed_clock_outs) } });
  if (period === "week" && r.overtime_minutes > 0n) out.push({ key: "hours.flagOvertime", vars: { hours: hm(r.overtime_minutes) } });
  else if (period === "week" && r.last_week_minutes >= BigInt(NEAR_OVERTIME_MIN)) out.push({ key: "hours.flagNear", vars: { hours: hm(2400n - r.last_week_minutes) } });
  return out;
}

const sum = (rows: readonly TeamHoursRowView[], f: (r: TeamHoursRowView) => bigint | number): bigint => rows.reduce((a, r) => a + BigInt(f(r)), 0n);
const pct = (n: number | undefined) => (n === undefined ? "–" : `${n}%`);

type Tile = { label: string; value: string; sub: string; warn?: boolean };

export function TeamHoursScreen({ data, period, nodes }: { data: TeamHoursView; period: Period; nodes: readonly NodeView[] }) {
  const { t } = useT();
  const place = (id?: bigint) => (id === undefined ? "" : (nodes.find((n) => n.id === id)?.name ?? ""));
  const rows = data.rows;
  const clock = (ns?: bigint) => (ns === undefined ? "–" : new Date(msOf(ns)).toLocaleTimeString(dateLocale(), { hour: "numeric", minute: "2-digit" }));
  const worked = sum(rows, (r) => r.minutes);
  const scheduled = sum(rows, (r) => r.scheduled_minutes);
  const overtime = sum(rows, (r) => r.overtime_minutes);
  const rate = onTimeRate(rows);
  const started = rows.reduce((a, r) => a + r.on_time + r.late + r.no_shows, 0);
  const onTime = rows.reduce((a, r) => a + r.on_time, 0);
  const tiles: Tile[] =
    period === "today"
      ? [
          { label: t("hours.tileWorked"), value: hm(worked), sub: t("hours.ofScheduled", { hours: hm(scheduled) }) },
          { label: t("hours.tileIn"), value: String(rows.filter((r) => r.clocked_in_now).length), sub: t("hours.people", { count: String(rows.length) }) },
          {
            label: t("hours.tileLate"),
            value: String(rows.filter((r) => r.late > 0 || r.not_in_yet > 0).length),
            sub: t("hours.noShows", { count: String(rows.reduce((a, r) => a + r.no_shows, 0)) }),
            warn: rows.some((r) => r.late > 0 || r.not_in_yet > 0),
          },
          { label: t("hours.tileMissed"), value: String(rows.reduce((a, r) => a + r.missed_clock_outs, 0)), sub: t("hours.missedSub") },
        ]
      : period === "week"
        ? [
            { label: t("hours.tileWorkedWeek"), value: hm(worked), sub: t("hours.ofScheduled", { hours: hm(scheduled) }) },
            {
              label: t("hours.tileOvertime"),
              value: hm(overtime),
              sub: t("hours.overNear", {
                over: String(rows.filter((r) => r.overtime_minutes > 0n).length),
                near: String(rows.filter((r) => r.overtime_minutes === 0n && r.last_week_minutes >= BigInt(NEAR_OVERTIME_MIN)).length),
              }),
              warn: overtime > 0n,
            },
            { label: t("hours.tileOnTime"), value: pct(rate), sub: t("hours.shiftsOnTime", { on: String(onTime), all: String(started) }) },
            { label: t("hours.tileNoShows"), value: String(rows.reduce((a, r) => a + r.no_shows, 0)), sub: t("hours.people", { count: String(rows.length) }) },
          ]
        : [
            { label: t("hours.tileWorkedYear"), value: hm(worked), sub: t("hours.people", { count: String(rows.length) }) },
            { label: t("hours.tileOnTime"), value: pct(rate), sub: t("hours.shiftsOnTime", { on: String(onTime), all: String(started) }) },
            { label: t("hours.tileOvertime"), value: hm(overtime), sub: t("hours.overPeople", { count: String(rows.filter((r) => r.overtime_minutes > 0n).length) }), warn: overtime > 0n },
            { label: t("hours.tileNoShows"), value: String(rows.reduce((a, r) => a + r.no_shows, 0)), sub: t("hours.daysOff", { count: String(rows.reduce((a, r) => a + r.time_off_days, 0)) }) },
          ];
  const cols: string[] =
    period === "today"
      ? [t("hours.colIn"), t("hours.colNow"), t("hours.colWorked"), t("hours.colScheduled")]
      : period === "week"
        ? [t("hours.colWorked"), t("hours.colScheduled"), t("hours.colOnTime"), t("hours.colOvertime"), t("hours.colVs")]
        : [t("hours.colWorked"), t("hours.colAvgWeek"), t("hours.colOnTime"), t("hours.colNoShows"), t("hours.colOvertime"), t("hours.colDaysOff")];
  const weeks = Math.max(1, (msOf(data.to_ns) - msOf(data.from_ns)) / (7 * 24 * 3_600_000));
  const cells = (r: TeamHoursRowView): string[] => {
    if (period === "today") {
      const now = r.clocked_in_now ? t("hours.inNow") : r.last_out_ns !== undefined ? t("hours.outAt", { time: clock(r.last_out_ns) }) : r.not_in_yet > 0 ? t("hours.notIn") : "–";
      return [clock(r.first_in_ns), now, hm(r.minutes), hm(r.scheduled_minutes)];
    }
    const on = r.on_time_pct === undefined ? "–" : `${r.on_time_pct}%`;
    if (period === "week") {
      const vs = Number(r.minutes) - Number(r.scheduled_minutes);
      return [hm(r.minutes), hm(r.scheduled_minutes), on, hm(r.overtime_minutes), r.scheduled_minutes === 0n ? "–" : `${vs < 0 ? "−" : "+"}${hm(Math.abs(vs))}`];
    }
    return [hm(r.minutes), hm(Math.round(Number(r.minutes) / weeks)), on, String(r.no_shows), hm(r.overtime_minutes), String(r.time_off_days)];
  };
  return (
    <>
      <ul className="grid grid-cols-[repeat(auto-fit,minmax(12rem,1fr))] gap-3" aria-label={t("hours.summary")}>
        {tiles.map((x) => (
          <li key={x.label} className="rounded-xl border border-slate-200 p-4 dark:border-slate-700">
            <span className="block text-sm text-slate-600 dark:text-slate-400">{x.label}</span>
            <span className={`block text-2xl font-semibold tabular-nums ${x.warn ? warn : ""}`}>{x.value}</span>
            <span className="block text-xs text-slate-600 dark:text-slate-400">{x.sub}</span>
          </li>
        ))}
      </ul>
      {rows.length === 0 ? (
        <p className="text-sm text-slate-500">{t("hours.empty")}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[40rem] text-sm" aria-label={t("hours.title")}>
            <thead>
              <tr className="text-right text-slate-500">
                <th className="py-2 text-left">{t("timeline.person")}</th>
                {cols.map((c) => (
                  <th key={c} className="px-2">
                    {c}
                  </th>
                ))}
                <th className="text-left">{t("hours.colFlags")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.person_id.toString()} className="border-t border-slate-200 text-right dark:border-slate-800">
                  <td className="py-2 text-left">
                    <span className="block font-medium">{r.person_name}</span>
                    <span className="block text-xs text-slate-500">{place(r.place_id)}</span>
                  </td>
                  {cells(r).map((c, i) => (
                    <td key={i} className="px-2 tabular-nums">
                      {c}
                    </td>
                  ))}
                  <td className={`text-left text-xs font-medium ${warn}`}>
                    {rowFlags(r, period)
                      .map((f) => t(f.key, f.vars))
                      .join(" · ")}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </>
  );
}

/** The Team hours tab: today, this week or this year, a place and a name filter, and Export CSV. */
/** Dollars without cents: 123456 cents -> "$1,235". */
const dollars = (cents: bigint | number) => (Number(cents) / 100).toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 0 });

/**
 * Labor cost as a share of posted sales (#547): wages, payroll taxes and
 * benefits from the books against sales posted for the same days. Owner and
 * finance roles only; below 3 people at a place the canister keeps labor back.
 */
export function LaborTile({ data }: { data: LaborSharesView }) {
  const { t } = useT();
  const s = data.total;
  const value = s.sales_cents <= 0n ? t("hours.laborNoSales") : s.pct === undefined ? "–" : `${s.pct}%`;
  const sub =
    s.sales_cents <= 0n ? t("hours.laborSource") : s.labor_cents === undefined ? t("hours.laborHidden") : t("hours.laborSub", { labor: dollars(s.labor_cents), sales: dollars(s.sales_cents) });
  return (
    <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-700" data-testid="labor-tile">
      <span className="block text-sm text-slate-600 dark:text-slate-400">{t("hours.laborTitle")}</span>
      <span className="block text-2xl font-semibold tabular-nums">{value}</span>
      <span className="block text-xs text-slate-600 dark:text-slate-400">{sub}</span>
      {s.sales_cents > 0n && <span className="block text-xs text-slate-500">{t("hours.laborSource")}</span>}
    </div>
  );
}

export function TeamHoursTab({
  api,
  nodes,
  scope,
  labor = false,
}: {
  api: Pick<Api, "time_team_hours" | "time_team_hours_csv" | "time_labor_share">;
  nodes: readonly NodeView[];
  scope?: bigint;
  /** The caller reads the books (owner and finance roles): show labor cost. */
  labor?: boolean;
}) {
  const { t } = useT();
  const [nowMs] = useState(() => Date.now());
  const [period, setPeriodState] = useState<Period>(() => periodFromAddress());
  const setPeriod = (p: Period) => {
    setPeriodState(p);
    const q = new URLSearchParams(window.location.search);
    q.set("period", p);
    window.history.replaceState(window.history.state, "", `${window.location.pathname}?${q.toString()}`);
  };
  const [place, setPlace] = useState<bigint | undefined>(undefined);
  const [who, setWho] = useState("");
  const [note, setNote] = useState("");
  const [fromMs, toMs] = periodRange(nowMs, period);
  const at = place ?? scope ?? null;
  const q = useQuery({
    queryKey: ["time_team_hours", at?.toString(), fromMs, toMs],
    queryFn: async () => ok(await api.time_team_hours(at, nsOf(fromMs), nsOf(toMs))),
  });
  const laborQ = useQuery({
    queryKey: ["time_labor_share", at?.toString(), fromMs, toMs],
    enabled: labor && period !== "today",
    queryFn: async () => ok(await api.time_labor_share(at, nsOf(fromMs), nsOf(toMs))),
    retry: false,
  });
  const shown: TeamHoursView | undefined = q.data && {
    ...q.data,
    rows: q.data.rows.filter((r) => r.person_name.toLowerCase().includes(who.trim().toLowerCase())),
  };
  const exportCsv = async () => {
    setNote("");
    try {
      const csv = ok(await api.time_team_hours_csv(at, nsOf(fromMs), nsOf(toMs)));
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([csv], { type: "text/csv" }));
      a.download = `team-hours-${period}-${new Date(fromMs).toISOString().slice(0, 10)}.csv`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    } catch (e) {
      setNote((e as Error).message);
    }
  };
  const names: Record<Period, MessageKey> = { today: "hours.today", week: "hours.week", year: "hours.year" };
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <div role="group" aria-label={t("hours.period")} className="flex flex-wrap gap-2">
          {PERIODS.map((p) => (
            <button
              key={p}
              type="button"
              aria-pressed={period === p}
              className={`${chip} ${period === p ? "bg-teal-50 text-teal-900 dark:bg-teal-950 dark:text-teal-100" : ""}`}
              onClick={() => setPeriod(p)}
            >
              {t(names[p])}
            </button>
          ))}
        </div>
        {!q.data?.own_only && (
          <>
            <select aria-label={t("timeline.place")} className={input} value={place?.toString() ?? ""} onChange={(e) => setPlace(e.target.value ? BigInt(e.target.value) : undefined)}>
              <option value="">{t("timeline.allPlaces")}</option>
              {nodes.map((n) => (
                <option key={n.id.toString()} value={n.id.toString()}>
                  {n.name}
                </option>
              ))}
            </select>
            <input aria-label={t("timeline.findPerson")} placeholder={t("timeline.findPerson")} className={input} value={who} onChange={(e) => setWho(e.target.value)} />
          </>
        )}
        <button type="button" className={`${button} ml-auto`} onClick={() => void exportCsv()} disabled={!q.data || q.data.rows.length === 0}>
          {t("timeline.export")}
        </button>
      </div>
      {q.data?.own_only && <p className="text-xs text-slate-500">{t("timeline.ownOnly")}</p>}
      {note && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-300">
          {note}
        </p>
      )}
      {q.isLoading && <p className="text-sm text-slate-500">{t("time.loading")}</p>}
      {q.error && <p role="alert">{q.error.message}</p>}
      {labor && period !== "today" && laborQ.data && <LaborTile data={laborQ.data} />}
      {shown && <TeamHoursScreen data={shown} period={period} nodes={nodes} />}
      <p className="text-xs text-slate-500">{t("hours.legend")}</p>
    </section>
  );
}
