// Who worked when (#390, board 48): each person's clock-in to clock-out bars for
// a day, or their hours per day for a week, with week totals, overtime, and
// flags for missed clock-outs, edits and offline punches. Staff see only their
// own row. The read is the canister's `time_timeline`, the same one behind the
// dashboard widget and Ask; Export CSV is audited there.
import { CheckBadge, uncheckedCount } from "./CheckBadge";
import { ClockCheckKind } from "../bindings/organization/enums";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { NodeView, TimelineBarView, TimelineRowView, TimelineView } from "../bindings/organization/organization";
import { dateLocale, useT } from "../i18n";

const NS_PER_MS = 1_000_000n;
const nsOf = (ms: number): bigint => BigInt(Math.round(ms)) * NS_PER_MS;
const msOf = (ns: bigint): number => Number(ns / NS_PER_MS);
const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

export type Mode = "day" | "week";

/** Local midnight of the day `daysBack` before `nowMs`, or of that week's Monday. */
export function rangeOf(nowMs: number, mode: Mode, back: number): [number, number] {
  const d = new Date(nowMs);
  d.setHours(0, 0, 0, 0);
  if (mode === "day") {
    d.setDate(d.getDate() - back);
    const from = d.getTime();
    d.setDate(d.getDate() + 1);
    return [from, d.getTime()];
  }
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7) - 7 * back);
  const from = d.getTime();
  d.setDate(d.getDate() + 7);
  return [from, d.getTime()];
}

/** Minutes of each bar inside each local day from `fromMs`, for `days` days. */
export function minutesByDay(bars: readonly TimelineBarView[], fromMs: number, days: number, nowMs: number): number[] {
  const out = Array<number>(days).fill(0);
  const starts: number[] = [];
  const d = new Date(fromMs);
  for (let i = 0; i <= days; i++) {
    starts.push(d.getTime());
    d.setDate(d.getDate() + 1);
  }
  for (const b of bars) {
    const a = msOf(b.started_at_ns);
    const e = b.ended_at_ns === undefined ? Math.max(a, nowMs) : msOf(b.ended_at_ns);
    for (let i = 0; i < days; i++) out[i] += Math.max(0, Math.min(e, starts[i + 1]) - Math.max(a, starts[i])) / 60_000;
  }
  return out.map(Math.round);
}

export const hm = (m: number | bigint): string => {
  const n = Number(m);
  return `${Math.floor(n / 60)}:${String(Math.round(n % 60)).padStart(2, "0")}`;
};

function clock(ns: bigint): string {
  return new Date(msOf(ns)).toLocaleTimeString(dateLocale(), { hour: "numeric", minute: "2-digit" });
}

/** The flags on one bar, for its color and label. */
export function flags(b: TimelineBarView): { tone: "open" | "missed" | "edited" | "plain"; notes: string[] } {
  const notes: string[] = [];
  if (b.forgotten) notes.push("missed");
  else if (b.ended_at_ns === undefined) notes.push("open");
  if (b.edited_by) notes.push("edited");
  if (b.offline) notes.push("offline");
  if (b.auto_closed) notes.push("auto");
  const tone = b.forgotten || b.auto_closed ? "missed" : b.edited_by ? "edited" : b.ended_at_ns === undefined ? "open" : "plain";
  return { tone, notes };
}

const TONE = {
  plain: "bg-teal-500",
  open: "bg-teal-300 bg-[repeating-linear-gradient(45deg,transparent,transparent_4px,rgba(255,255,255,.5)_4px,rgba(255,255,255,.5)_8px)]",
  missed: "bg-red-500",
  edited: "bg-amber-500",
} as const;

export function TimelineScreen({ data, mode, fromMs, nowMs, nodes }: { data: TimelineView; mode: Mode; fromMs: number; nowMs: number; nodes: readonly NodeView[] }) {
  const { t } = useT();
  const place = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? "";
  if (data.rows.length === 0) return <p className="text-sm text-slate-500">{t("timeline.empty")}</p>;
  const unchecked = uncheckedCount(data.rows.flatMap((r) => r.bars));
  const spanMs = msOf(data.to_ns) - msOf(data.from_ns);
  const barText = (b: TimelineBarView) => {
    const f = flags(b);
    const end = b.ended_at_ns === undefined ? t(b.forgotten ? "timeline.missed" : "timeline.stillIn") : clock(b.ended_at_ns);
    const extra = [b.edited_by ? t("timeline.editedBy", { name: b.edited_by }) : "", b.offline ? t("timeline.offline") : "", b.auto_closed ? t("auto.badge") : ""].filter(Boolean);
    return { f, text: `${place(b.place_id)} ${clock(b.started_at_ns)} – ${end}${extra.length ? ` · ${extra.join(" · ")}` : ""}` };
  };
  const uncheckedNote = unchecked > 0 && (
    <p role="status" className="rounded-md bg-amber-50 p-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
      {t("clockCheck.unchecked", { count: unchecked })}
    </p>
  );
  if (mode === "day") {
    return (
      <>
        {uncheckedNote}
        <ul className="space-y-3" aria-label={t("timeline.title")}>
          {data.rows.map((r) => (
            <li key={r.person_id.toString()} className="grid grid-cols-[8rem_1fr_4rem] items-center gap-3 text-sm">
              <span className="truncate font-medium">{r.person_name}</span>
              <div className="relative h-6 rounded bg-slate-100 dark:bg-slate-800">
                {r.bars.map((b) => {
                  const { f, text } = barText(b);
                  const a = Math.max(0, msOf(b.started_at_ns) - fromMs);
                  const e = Math.min(spanMs, (b.ended_at_ns === undefined ? nowMs : msOf(b.ended_at_ns)) - fromMs);
                  return (
                    <span
                      key={b.entry_id.toString()}
                      title={text}
                      aria-label={text}
                      data-tone={f.tone}
                      className={`absolute top-0 h-6 rounded ${TONE[f.tone]}`}
                      style={{ left: `${(a / spanMs) * 100}%`, width: `${Math.max(0.5, ((e - a) / spanMs) * 100)}%` }}
                    />
                  );
                })}
              </div>
              <span className="text-right tabular-nums">{hm(r.minutes)}</span>
              <ul className="col-span-3 -mt-2 text-xs text-slate-500">
                {r.busy_days.map((d) => (
                  <li key={d.date} className="font-medium text-amber-700 dark:text-amber-300">
                    ! {t("timeline.busy", { count: String(d.punches), date: d.date })}
                  </li>
                ))}
                {r.bars
                  .filter((b) => flags(b).tone !== "plain" || b.offline || b.check !== ClockCheckKind.NotAsked)
                  .map((b) => (
                    <li key={b.entry_id.toString()}>
                      {barText(b).text}
                      <CheckBadge entryId={b.entry_id} check={b.check} newDevice={b.check_new_device} reason={b.check_reason} hasPhoto={b.has_photo} />
                    </li>
                  ))}
              </ul>
            </li>
          ))}
        </ul>
      </>
    );
  }
  const days = Array.from({ length: 7 }, (_, i) => {
    const d = new Date(fromMs);
    d.setDate(d.getDate() + i);
    return d;
  });
  return (
    <>
      {uncheckedNote}
      <table className="w-full text-sm" aria-label={t("timeline.title")}>
        <thead>
          <tr className="text-left text-slate-500">
            <th className="py-2">{t("timeline.person")}</th>
            {days.map((d) => (
              <th key={d.getTime()} className="text-right">
                {d.toLocaleDateString(dateLocale(), { weekday: "short", day: "numeric" })}
              </th>
            ))}
            <th className="text-right">{t("timeline.week")}</th>
          </tr>
        </thead>
        <tbody>
          {data.rows.map((r: TimelineRowView) => {
            const byDay = minutesByDay(r.bars, fromMs, 7, nowMs);
            const marks = r.bars.filter((b) => flags(b).tone !== "plain");
            return (
              <tr key={r.person_id.toString()} className="border-t border-slate-200 dark:border-slate-800">
                <td className="py-2">
                  <span className="font-medium">{r.person_name}</span>
                  {marks.map((b) => (
                    <span key={b.entry_id.toString()} className="block text-xs text-slate-500">
                      {barText(b).text}
                    </span>
                  ))}
                </td>
                {byDay.map((m, i) => (
                  <td key={i} className="text-right tabular-nums">
                    {m > 0 ? hm(m) : "–"}
                  </td>
                ))}
                <td className="text-right tabular-nums">
                  {hm(r.minutes)}
                  {r.overtime_minutes > 0n && <span className="block text-xs font-medium text-amber-700 dark:text-amber-300">{t("timeline.overtime", { hours: hm(r.overtime_minutes) })}</span>}
                  {r.busy_days.map((d) => (
                    <span key={d.date} className="block text-xs font-medium text-amber-700 dark:text-amber-300">
                      ! {t("timeline.busy", { count: String(d.punches), date: d.date })}
                    </span>
                  ))}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </>
  );
}

/** The Timeline tab: day or week, a place and a name filter, and Export CSV. */
export function TimelineTab({ api, nodes, scope }: { api: Pick<Api, "time_timeline" | "time_timeline_csv">; nodes: readonly NodeView[]; scope?: bigint }) {
  const { t } = useT();
  const [nowMs] = useState(() => Date.now());
  const [mode, setMode] = useState<Mode>("day");
  const [back, setBack] = useState(0);
  const [place, setPlace] = useState<bigint | undefined>(undefined);
  const [who, setWho] = useState("");
  const [note, setNote] = useState("");
  const [fromMs, toMs] = rangeOf(nowMs, mode, back);
  const at = place ?? scope ?? null;
  const q = useQuery({
    queryKey: ["time_timeline", at?.toString(), fromMs, toMs],
    queryFn: async () => ok(await api.time_timeline(at, nsOf(fromMs), nsOf(toMs))),
  });
  const shown: TimelineView | undefined = q.data && {
    ...q.data,
    rows: q.data.rows.filter((r) => r.person_name.toLowerCase().includes(who.trim().toLowerCase())),
  };
  const exportCsv = async () => {
    setNote("");
    try {
      const csv = ok(await api.time_timeline_csv(at, nsOf(fromMs), nsOf(toMs)));
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([csv], { type: "text/csv" }));
      a.download = `timeline-${new Date(fromMs).toISOString().slice(0, 10)}.csv`;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    } catch (e) {
      setNote((e as Error).message);
    }
  };
  const label = new Date(fromMs).toLocaleDateString(dateLocale(), { weekday: "short", month: "short", day: "numeric" });
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label={t("timeline.range")}
          className={input}
          value={mode}
          onChange={(e) => {
            setMode(e.target.value as Mode);
            setBack(0);
          }}
        >
          <option value="day">{t("timeline.day")}</option>
          <option value="week">{t("timeline.weekOf")}</option>
        </select>
        <button type="button" className={button} aria-label={t("timeline.earlier")} onClick={() => setBack(back + 1)}>
          ‹
        </button>
        <span className="text-sm font-medium">{label}</span>
        <button type="button" className={button} aria-label={t("timeline.later")} disabled={back === 0} onClick={() => setBack(back - 1)}>
          ›
        </button>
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
      {shown && <TimelineScreen data={shown} mode={mode} fromMs={fromMs} nowMs={nowMs} nodes={nodes} />}
      <p className="flex flex-wrap gap-3 text-xs text-slate-500">
        <span>
          <span className={`mr-1 inline-block h-2 w-4 rounded ${TONE.plain}`} />
          {t("timeline.legendWorked")}
        </span>
        <span>
          <span className={`mr-1 inline-block h-2 w-4 rounded ${TONE.open}`} />
          {t("timeline.stillIn")}
        </span>
        <span>
          <span className={`mr-1 inline-block h-2 w-4 rounded ${TONE.missed}`} />
          {t("timeline.missed")}
        </span>
        <span>
          <span className={`mr-1 inline-block h-2 w-4 rounded ${TONE.edited}`} />
          {t("timeline.legendEdited")}
        </span>
      </p>
    </section>
  );
}
