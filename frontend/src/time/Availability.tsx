// When each person can work (#597, board 101, decision 0077): the person sees
// what is in force, asks for a change from a date and reminds whoever it waits
// on; managers answer changes beside shift requests, and the planner marks
// "Can't work" days. Outside availability is a warning, never a refusal.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { AvailabilityDay, AvailabilityView } from "../bindings/organization/organization";
import { ok, type Api } from "../api/organization";
import { formatDateTime, longDate, useLang, useT, type MessageKey } from "../i18n";
import { minOf, minText } from "./Schedule";

const input = "min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-teal-700 px-4 font-medium text-white hover:bg-teal-800 disabled:opacity-50";
const card = "space-y-2 rounded-lg border border-slate-200 p-4 dark:border-slate-800";

export const WEEKDAYS: readonly MessageKey[] = ["avail.mon", "avail.tue", "avail.wed", "avail.thu", "avail.fri", "avail.sat", "avail.sun"];

/** Whether a slot of local minutes fits a day; an end at or before the start runs past midnight. */
export function fitsDay(d: AvailabilityDay | null | undefined, start: number, end: number): boolean {
  if (!d || d.__kind__ === "Any") return true;
  if (d.__kind__ === "Off") return false;
  const { start_min, end_min } = d.Hours;
  const we = end_min <= start_min ? end_min + 1440 : end_min;
  const se = end <= start ? end + 1440 : end;
  return start >= start_min && se <= we;
}

export function useDayText() {
  const { t } = useT();
  return (d: AvailabilityDay | null | undefined) =>
    !d || d.__kind__ === "Any" ? t("avail.any") : d.__kind__ === "Off" ? t("avail.off") : `${minText(d.Hours.start_min)} – ${minText(d.Hours.end_min)}`;
}

/** Monday of a YYYY-MM-DD day, then the weekday index 0 (Mon) to 6 (Sun). */
export function weekdayOf(day: string): number {
  const [y, m, d] = day.split("-").map(Number);
  return (new Date(Date.UTC(y, m - 1, d)).getUTCDay() + 6) % 7;
}

function Week({ v }: { v: AvailabilityView }) {
  const { t } = useT();
  const text = useDayText();
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
      {WEEKDAYS.map((k, i) => (
        <div key={k} className="contents">
          <dt className="font-medium">{t(k)}</dt>
          <dd className={v.days[i]?.__kind__ === "Off" ? "text-slate-500" : ""}>{text(v.days[i])}</dd>
        </div>
      ))}
      <dt className="font-medium">{t("avail.most")}</dt>
      <dd>{v.max_week_min === undefined ? t("avail.noLimit") : t("avail.hoursWeek", { hours: v.max_week_min / 60 })}</dd>
      <dt className="font-medium">{t("avail.alerts")}</dt>
      <dd>{t(v.open_alerts ? "avail.alertsOn" : "avail.alertsOff")}</dd>
    </dl>
  );
}

type Kind = "any" | "off" | "hours";
type Row = { kind: Kind; start: string; end: string };
const rowOf = (d?: AvailabilityDay): Row =>
  !d || d.__kind__ === "Any"
    ? { kind: "any", start: "09:00", end: "17:00" }
    : d.__kind__ === "Off"
      ? { kind: "off", start: "09:00", end: "17:00" }
      : { kind: "hours", start: hhmm(d.Hours.start_min), end: hhmm(d.Hours.end_min) };
const hhmm = (m: number) => `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
const todayIso = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

/** Time › My shifts › When I can work (board 101). */
export function MyAvailability({ api, nowMs }: { api: Pick<Api, "my_availability" | "ask_availability_change" | "cancel_availability" | "remind_availability">; nowMs: number }) {
  const { t } = useT();
  const lang = useLang();
  const mine = useQuery({ queryKey: ["my_availability"], queryFn: async () => ok(await api.my_availability()) });
  const [editing, setEditing] = useState(false);
  const [msg, setMsg] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const run = async (f: () => Promise<string>) => {
    setBusy(true);
    setMsg("");
    setError("");
    try {
      setMsg(await f());
      await mine.refetch();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const m = mine.data;
  const nowNs = BigInt(nowMs) * 1_000_000n;
  return (
    <section aria-labelledby="when-i-can-work" className={card}>
      <h2 id="when-i-can-work" className="text-lg font-semibold">
        {t("avail.title")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("avail.help")}</p>
      {m && !m.in_force && <p className="text-sm">{t("avail.notSet")}</p>}
      {m?.in_force && (
        <>
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("avail.since", { date: longDate(m.in_force.effective_from) })}</p>
          <Week v={m.in_force} />
        </>
      )}
      {m?.upcoming.map((v) => (
        <div key={String(v.id)} className="rounded-md bg-teal-50 p-3 dark:bg-teal-950">
          <p className="text-sm font-medium">{t("avail.startsOn", { date: longDate(v.effective_from) })}</p>
          <Week v={v} />
        </div>
      ))}
      {m?.pending && (
        <div className="space-y-2 rounded-md border border-amber-300 p-3 dark:border-amber-800">
          <p className="text-sm font-medium">{t("avail.pendingFrom", { date: longDate(m.pending.effective_from) })}</p>
          <p className="text-sm">{t("avail.waitingOn", { names: m.pending.waiting_on.join(", ") || t("avail.aManager") })}</p>
          <Week v={m.pending} />
          <div className="flex flex-wrap gap-2">
            {m.pending.remind_from_ns !== undefined && m.pending.remind_from_ns > nowNs ? (
              <p className="text-sm text-slate-600 dark:text-slate-400">{t("avail.remindAgain", { time: formatDateTime(lang, Number(m.pending.remind_from_ns / 1_000_000n)) })}</p>
            ) : (
              <button type="button" className={primary} disabled={busy} onClick={() => run(async () => t("avail.reminded", { count: ok(await api.remind_availability(m.pending!.id)) }))}>
                {t("avail.remind")}
              </button>
            )}
            <button
              type="button"
              className={button}
              disabled={busy}
              onClick={() =>
                run(async () => {
                  ok(await api.cancel_availability(m.pending!.id));
                  return t("avail.cancelled");
                })
              }
            >
              {t("avail.cancel")}
            </button>
          </div>
        </div>
      )}
      {m?.sent_back && !m.pending && <p className="text-sm text-red-700 dark:text-red-400">{t("avail.sentBack", { date: longDate(m.sent_back.effective_from), why: m.sent_back.answer ?? "" })}</p>}
      {m && !m.pending && !editing && (
        <button type="button" className={button} onClick={() => setEditing(true)}>
          {t("avail.change")}
        </button>
      )}
      {editing && m && (
        <AvailabilityForm
          start={m.upcoming.at(-1) ?? m.in_force}
          busy={busy}
          submitLabel={t("avail.send")}
          onCancel={() => setEditing(false)}
          onSubmit={(input) =>
            run(async () => {
              ok(await api.ask_availability_change(input));
              setEditing(false);
              return t("avail.sent");
            })
          }
        />
      )}
      {msg && (
        <p role="status" className="text-sm text-teal-800 dark:text-teal-300">
          {msg}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
    </section>
  );
}

/** The change form: from a date, each weekday, most hours, alerts and a note. */
export function AvailabilityForm({
  start,
  busy,
  submitLabel,
  onSubmit,
  onCancel,
}: {
  start?: AvailabilityView;
  busy: boolean;
  submitLabel: string;
  onSubmit: (input: Parameters<Api["ask_availability_change"]>[0]) => void;
  onCancel: () => void;
}) {
  const { t } = useT();
  const [from, setFrom] = useState(todayIso);
  const [rows, setRows] = useState<Row[]>(() => WEEKDAYS.map((_, i) => rowOf(start?.days[i])));
  const [most, setMost] = useState(start?.max_week_min === undefined ? "" : String(start.max_week_min / 60));
  const [alerts, setAlerts] = useState(start?.open_alerts ?? true);
  const [note, setNote] = useState("");
  const [bad, setBad] = useState("");
  const set = (i: number, r: Partial<Row>) => setRows((all) => all.map((x, j) => (j === i ? { ...x, ...r } : x)));
  const submit = () => {
    const days: AvailabilityDay[] = [];
    for (const r of rows) {
      if (r.kind === "any") days.push({ __kind__: "Any", Any: null });
      else if (r.kind === "off") days.push({ __kind__: "Off", Off: null });
      else {
        const s = minOf(r.start);
        const e = minOf(r.end);
        if (s === undefined || e === undefined || s === e) return setBad(t("avail.badTime"));
        days.push({ __kind__: "Hours", Hours: { start_min: s, end_min: e } });
      }
    }
    const h = most.trim() === "" ? undefined : Number(most);
    if (h !== undefined && (!Number.isFinite(h) || h < 0 || h > 168)) return setBad(t("avail.badHours"));
    setBad("");
    onSubmit({ effective_from: from, days, max_week_min: h === undefined ? undefined : Math.round(h * 60), open_alerts: alerts, note: note.trim() || undefined });
  };
  return (
    <form
      className="space-y-3 rounded-md border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <label className="flex flex-col gap-1 text-sm">
        {t("avail.from")}
        <input type="date" className={input} value={from} min={todayIso()} onChange={(e) => setFrom(e.target.value)} required />
      </label>
      <fieldset className="space-y-2">
        <legend className="text-sm font-medium">{t("avail.eachDay")}</legend>
        {WEEKDAYS.map((k, i) => (
          <div key={k} className="flex flex-wrap items-end gap-2">
            <label className="flex w-40 flex-col gap-1 text-sm">
              {t(k)}
              <select className={input} value={rows[i].kind} onChange={(e) => set(i, { kind: e.target.value as Kind })}>
                <option value="any">{t("avail.any")}</option>
                <option value="hours">{t("avail.hours")}</option>
                <option value="off">{t("avail.off")}</option>
              </select>
            </label>
            {rows[i].kind === "hours" && (
              <>
                <label className="flex flex-col gap-1 text-sm">
                  {t("avail.dayFrom", { day: t(k) })}
                  <input type="time" className={input} value={rows[i].start} onChange={(e) => set(i, { start: e.target.value })} />
                </label>
                <label className="flex flex-col gap-1 text-sm">
                  {t("avail.dayTo", { day: t(k) })}
                  <input type="time" className={input} value={rows[i].end} onChange={(e) => set(i, { end: e.target.value })} />
                </label>
              </>
            )}
          </div>
        ))}
      </fieldset>
      <label className="flex flex-col gap-1 text-sm">
        {t("avail.mostLabel")}
        <input type="number" inputMode="decimal" min={0} max={168} step={0.5} className={input} value={most} onChange={(e) => setMost(e.target.value)} />
      </label>
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" className="h-5 w-5 accent-teal-700" checked={alerts} onChange={(e) => setAlerts(e.target.checked)} />
        {t("avail.alertsLabel")}
      </label>
      <label className="flex flex-col gap-1 text-sm">
        {t("avail.note")}
        <input className={input} value={note} maxLength={500} onChange={(e) => setNote(e.target.value)} />
      </label>
      {bad && (
        <p role="alert" className="text-sm text-red-600">
          {bad}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="submit" className={primary} disabled={busy}>
          {submitLabel}
        </button>
        <button type="button" className={button} onClick={onCancel}>
          {t("avail.cancel")}
        </button>
      </div>
    </form>
  );
}

/** Availability changes waiting on a manager, beside shift requests. */
export function AvailabilityChanges({ api }: { api: Pick<Api, "availability_to_approve" | "decide_availability"> }) {
  const { t } = useT();
  const list = useQuery({ queryKey: ["availability_to_approve"], queryFn: async () => ok(await api.availability_to_approve()) });
  const [backing, setBacking] = useState<bigint>();
  const [why, setWhy] = useState("");
  const [msg, setMsg] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const decide = async (v: AvailabilityView, approve: boolean) => {
    setBusy(true);
    setMsg("");
    setError("");
    try {
      ok(await api.decide_availability(v.id, approve, approve ? null : why));
      setBacking(undefined);
      setWhy("");
      await list.refetch();
      setMsg(t(approve ? "avail.approved" : "avail.sentBackTo", { name: v.person_name }));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const items = list.data ?? [];
  if (items.length === 0 && !msg) return null;
  return (
    <section aria-labelledby="availability-changes" className={card}>
      <h2 id="availability-changes" className="text-lg font-semibold">
        {t("avail.changesTitle")}
      </h2>
      <ul className="space-y-3">
        {items.map((v) => (
          <li key={String(v.id)} className="space-y-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
            <p className="font-medium">{t("avail.asksChange", { name: v.person_name, date: longDate(v.effective_from) })}</p>
            {v.note && <p className="text-sm text-slate-700 dark:text-slate-300">“{v.note}”</p>}
            <Week v={v} />
            {backing === v.id ? (
              <div className="flex flex-wrap items-end gap-2">
                <label className="flex flex-1 flex-col gap-1 text-sm">
                  {t("avail.why")}
                  <input className={input} value={why} maxLength={500} onChange={(e) => setWhy(e.target.value)} />
                </label>
                <button type="button" className={button} disabled={busy || !why.trim()} onClick={() => decide(v, false)}>
                  {t("avail.sendBack")}
                </button>
              </div>
            ) : (
              <div className="flex flex-wrap gap-2">
                <button type="button" className={primary} disabled={busy} onClick={() => decide(v, true)}>
                  {t("avail.approve")}
                </button>
                <button type="button" className={button} disabled={busy} onClick={() => setBacking(v.id)}>
                  {t("avail.sendBack")}
                </button>
              </div>
            )}
          </li>
        ))}
      </ul>
      {msg && (
        <p role="status" className="text-sm text-teal-800 dark:text-teal-300">
          {msg}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
    </section>
  );
}
