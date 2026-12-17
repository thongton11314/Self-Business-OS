// Planning the week (#598, boards 97, 98 and 99, decision 0077): the "Add
// shifts" dialog with repeats and live checks, who confirmed their week with
// Remind, the place's rules and closed days, and the person's own Confirm card.
// Every rule and check lives in the canister (schedule_plan); this only shows it.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { AddShiftsInput, ScheduleRulesInput, ScheduleWeekView, ShiftView } from "../bindings/organization/organization";
import { ok, type Api } from "../api/organization";
import { formatDateTime, longDate, useLang, useT } from "../i18n";
import { slotText, useRun } from "./ShiftRequests";

const input = "min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-teal-700 px-4 font-medium text-white hover:bg-teal-800 disabled:opacity-50";
const card = "space-y-2 rounded-lg border border-slate-200 p-4 dark:border-slate-800";

/** Monday first, as the canister counts weekdays. */
const WEEKDAYS = ["plan.mon", "plan.tue", "plan.wed", "plan.thu", "plan.fri", "plan.sat", "plan.sun"] as const;

const hm = (min: number) => `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;
const minOf = (v: string) => {
  const m = /^(\d{1,2}):(\d{2})$/.exec(v);
  if (!m) return undefined;
  const n = Number(m[1]) * 60 + Number(m[2]);
  return n < 1440 ? n : undefined;
};
const hoursText = (min: number) => (min % 60 === 0 ? String(min / 60) : (min / 60).toFixed(1));

/** Board 98: add shifts for a person or as open shifts, on several days, repeating. */
export function AddShiftsDialog({ api, week, onDone, onClose }: { api: Api; week: ScheduleWeekView; onDone: () => Promise<void>; onClose: () => void }) {
  const { t } = useT();
  const [person, setPerson] = useState(week.people[0]?.id.toString() ?? "open");
  const [days, setDays] = useState<number[]>([]);
  const [start, setStart] = useState("09:00");
  const [end, setEnd] = useState("17:00");
  const [brk, setBrk] = useState("30");
  const [repeat, setRepeat] = useState(false);
  const [until, setUntil] = useState("");
  const [note, setNote] = useState("");
  const { run, busy, notes } = useRun();
  const s = minOf(start);
  const e = minOf(end);
  const ready = days.length > 0 && s !== undefined && e !== undefined && (!repeat || until !== "");
  const req: AddShiftsInput | undefined = ready
    ? {
        place_id: week.place_id,
        person_id: person === "open" ? undefined : BigInt(person),
        week_of: week.week_start,
        weekdays: Uint8Array.from(days),
        start_min: s!,
        end_min: e!,
        break_min: Math.max(0, Math.min(240, Number(brk) || 0)),
        until: repeat ? until : undefined,
        note: note.trim() || undefined,
      }
    : undefined;
  const checks = useQuery({
    queryKey: ["check_shifts", person, days.join(","), start, end, brk, repeat ? until : "", note.trim(), week.week_start],
    enabled: req !== undefined,
    queryFn: async () => ok(await api.check_shifts(req!)),
  });
  const c = checks.data;
  const refused = c !== undefined && (c.clashes.length > 0 || c.closed.length > 0 || c.days.length === 0);
  const save = (publish: boolean) =>
    run(async () => {
      const ids = ok(await api.add_shifts(req!, publish));
      await onDone();
      onClose();
      return t(publish ? "plan.addedPublished" : "plan.added", { count: ids.length });
    });
  const flip = (d: number) => setDays((xs) => (xs.includes(d) ? xs.filter((x) => x !== d) : [...xs, d].sort()));
  return (
    <div role="dialog" aria-modal="true" aria-labelledby="add-shifts-title" className={`${card} bg-white dark:bg-slate-950`}>
      <h3 id="add-shifts-title" className="text-lg font-semibold">
        {t("plan.addTitle")}
      </h3>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-sm sm:col-span-2">
          {t("schedule.person")}
          <select className={input} value={person} onChange={(ev) => setPerson(ev.target.value)}>
            {week.people.map((p) => (
              <option key={p.id.toString()} value={p.id.toString()}>
                {p.name}
              </option>
            ))}
            <option value="open">{t("plan.openShift")}</option>
          </select>
        </label>
        <fieldset className="sm:col-span-2">
          <legend className="text-sm">{t("plan.days")}</legend>
          <div className="mt-1 flex flex-wrap gap-2">
            {WEEKDAYS.map((k, i) => {
              const closed = week.closed.find((x) => x.day === addDays(week.week_start, i));
              return (
                <label
                  key={k}
                  className={`flex min-h-11 items-center gap-1 rounded-md border px-2 ${days.includes(i) ? "border-teal-700 bg-teal-50 dark:bg-teal-950" : "border-slate-300 dark:border-slate-700"}`}
                >
                  <input type="checkbox" checked={days.includes(i)} onChange={() => flip(i)} />
                  {t(k)}
                  {closed && <span className="text-xs text-slate-500">({t("plan.closed")})</span>}
                </label>
              );
            })}
          </div>
        </fieldset>
        <label className="flex flex-col gap-1 text-sm">
          {t("schedule.start")}
          <input type="time" className={input} value={start} onChange={(ev) => setStart(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("schedule.end")}
          <input type="time" className={input} value={end} onChange={(ev) => setEnd(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("plan.break")}
          <input type="number" min={0} max={240} step={5} className={input} value={brk} onChange={(ev) => setBrk(ev.target.value)} />
        </label>
        <div className="flex flex-col gap-1 text-sm">
          <label className="flex min-h-11 items-center gap-2">
            <input type="checkbox" checked={repeat} onChange={(ev) => setRepeat(ev.target.checked)} />
            {t("plan.repeat")}
          </label>
          {repeat && (
            <label className="flex flex-col gap-1">
              {t("plan.until")}
              <input type="date" className={input} value={until} min={week.week_start} onChange={(ev) => setUntil(ev.target.value)} />
            </label>
          )}
        </div>
        <label className="flex flex-col gap-1 text-sm sm:col-span-2">
          {t("plan.note")}
          <input className={input} value={note} maxLength={300} onChange={(ev) => setNote(ev.target.value)} />
        </label>
      </div>
      {c && (
        <div aria-label={t("plan.checks")} role="region" className="space-y-1 rounded-md bg-slate-50 p-3 text-sm dark:bg-slate-900">
          <p className="font-medium">{t("plan.willAdd", { count: c.days.length, weeks: c.weeks })}</p>
          {c.stops_after && <p>{t("plan.stopsAfter", { day: longDate(c.stops_after) })}</p>}
          {c.clashes.length > 0 && <p className="text-red-700 dark:text-red-400">{t("plan.clashes", { days: c.clashes.join(", ") })}</p>}
          {c.closed.length > 0 && <p className="text-red-700 dark:text-red-400">{t("plan.closedOn", { days: c.closed.join(", ") })}</p>}
          {c.outside_availability.length > 0 && <p className="text-amber-800 dark:text-amber-300">{t("plan.outside", { days: c.outside_availability.join(", ") })}</p>}
          {c.time_off.length > 0 && <p className="text-amber-800 dark:text-amber-300">{t("plan.timeOff", { days: c.time_off.join(", ") })}</p>}
          {c.over_40.length > 0 && <p className="text-amber-800 dark:text-amber-300">{t("plan.over40", { hours: hoursText(c.week_min) })}</p>}
          {c.crowded.map((x) => (
            <p key={x.day} className="text-amber-800 dark:text-amber-300">
              {t("plan.crowded", { day: x.day, people: x.people, usual: x.usual })}
            </p>
          ))}
          {!refused && c.outside_availability.length + c.time_off.length + c.over_40.length + c.crowded.length === 0 && <p className="text-teal-800 dark:text-teal-300">{t("plan.allClear")}</p>}
        </div>
      )}
      {checks.error && (
        <p role="alert" className="text-sm text-red-600">
          {checks.error.message}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" className={button} disabled={busy || !ready || refused || checks.isFetching} onClick={() => save(false)}>
          {t("plan.saveDraft")}
        </button>
        {person !== "open" && (
          <button type="button" className={primary} disabled={busy || !ready || refused || checks.isFetching} onClick={() => save(true)}>
            {t("plan.savePublish")}
          </button>
        )}
        <button type="button" className={button} onClick={onClose}>
          {t("plan.cancel")}
        </button>
      </div>
      {notes}
    </div>
  );
}

/** The date `n` days after a YYYY-MM-DD date. */
function addDays(date: string, n: number): string {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d + n)).toISOString().slice(0, 10);
}

/** Board 97: who confirmed their published week, with Remind for the rest. */
export function Confirmations({ api, place, weekStart, zone, nowMs }: { api: Api; place: string; weekStart: string; zone?: string; nowMs: number }) {
  const { t } = useT();
  const lang = useLang();
  const q = useQuery({
    queryKey: ["schedule_confirmations", place, weekStart],
    enabled: place !== "",
    queryFn: async () => ok(await api.schedule_confirmations(BigInt(place), weekStart)),
  });
  const { run, busy, notes } = useRun();
  const c = q.data;
  if (!c || c.people === 0) return null;
  const nowNs = BigInt(nowMs) * 1_000_000n;
  return (
    <section aria-labelledby="confirm-title" className={card}>
      <h3 id="confirm-title" className="font-semibold">
        {t("plan.confirmedCount", { confirmed: c.confirmed, people: c.people })}
      </h3>
      <ul className="divide-y divide-slate-200 dark:divide-slate-800">
        {c.waiting.map((w) => {
          const resting = w.remind_from_ns !== undefined && w.remind_from_ns > nowNs;
          return (
            <li key={String(w.person_id)} className="flex flex-wrap items-center gap-2 py-2 text-sm">
              <span className="flex-1">
                <span className="font-medium">{w.name}</span>
                {w.problem && <span className="ml-2 rounded bg-red-100 px-1 text-xs font-medium text-red-900 dark:bg-red-950 dark:text-red-200">{t("plan.problem", { note: w.problem })}</span>}
              </span>
              <button
                type="button"
                className={button}
                disabled={busy || resting}
                onClick={() =>
                  run(async () => {
                    ok(await api.remind_to_confirm(BigInt(place), weekStart, w.person_id));
                    await q.refetch();
                    return t("plan.reminded", { name: w.name });
                  })
                }
              >
                {resting ? t("shiftReq.remindAt", { time: formatDateTime(lang, Number(w.remind_from_ns! / 1_000_000n), zone) }) : t("plan.remind", { name: w.name })}
              </button>
            </li>
          );
        })}
      </ul>
      {notes}
    </section>
  );
}

/** The "On the floor" row: people scheduled each day against the usual need. */
export function onFloor(week: ScheduleWeekView, days: readonly string[]): { day: string; people: number; usual: number }[] {
  return days.map((d, i) => ({
    day: d,
    people: new Set(week.shifts.filter((s) => s.day === d).map((s) => String(s.person_id))).size,
    usual: week.usual_need[i] ?? 0,
  }));
}

/** Board 99: the place's rules. Owners and Global Admins change them; planners read them. */
export function ScheduleRulesCard({ api, place }: { api: Api; place: string }) {
  const { t } = useT();
  const q = useQuery({
    queryKey: ["schedule_rules", place],
    enabled: place !== "",
    queryFn: async () => ok(await api.schedule_rules(BigInt(place))),
  });
  const [draft, setDraft] = useState<ScheduleRulesInput>();
  const [newDay, setNewDay] = useState("");
  const [newName, setNewName] = useState("");
  const { run, busy, notes } = useRun();
  if (!q.data) return null;
  const r = draft ?? q.data.rules;
  const can = q.data.can_change;
  const set = (patch: Partial<ScheduleRulesInput>) => setDraft({ ...r, ...patch });
  const num = (v: string, lo: number, hi: number) => Math.max(lo, Math.min(hi, Math.round(Number(v) || lo)));
  return (
    <details className={card}>
      <summary className="min-h-11 cursor-pointer py-2 font-semibold">{t("plan.rulesTitle")}</summary>
      {!can && <p className="text-sm text-slate-600 dark:text-slate-400">{t("plan.rulesReadOnly")}</p>}
      <fieldset disabled={!can || busy} className="space-y-3">
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input type="checkbox" checked={r.open_requests} onChange={(ev) => set({ open_requests: ev.target.checked })} />
          {t("plan.ruleOpen")}
        </label>
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input type="checkbox" checked={r.any_requests} onChange={(ev) => set({ any_requests: ev.target.checked })} />
          {t("plan.ruleAny")}
        </label>
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input type="checkbox" checked={r.swaps_need_ok} onChange={(ev) => set({ swaps_need_ok: ev.target.checked })} />
          {t("plan.ruleSwaps")}
        </label>
        <div className="grid gap-3 sm:grid-cols-2">
          <label className="flex flex-col gap-1 text-sm">
            {t("plan.ruleClose")}
            <input type="number" min={1} max={168} className={input} value={r.close_hours} onChange={(ev) => set({ close_hours: num(ev.target.value, 1, 168) })} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t("plan.ruleRemind")}
            <input type="number" min={1} max={168} className={input} value={r.remind_after_hours} onChange={(ev) => set({ remind_after_hours: num(ev.target.value, 1, 168) })} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t("plan.rulePublishDay")}
            <select
              className={input}
              value={r.publish_by_weekday === undefined ? "" : String(r.publish_by_weekday)}
              onChange={(ev) =>
                ev.target.value === ""
                  ? set({ publish_by_weekday: undefined, publish_by_min: undefined })
                  : set({ publish_by_weekday: Number(ev.target.value), publish_by_min: r.publish_by_min ?? 18 * 60 })
              }
            >
              <option value="">{t("plan.rulePublishOff")}</option>
              {WEEKDAYS.map((k, i) => (
                <option key={k} value={String(i)}>
                  {t(k)}
                </option>
              ))}
            </select>
          </label>
          {r.publish_by_weekday !== undefined && (
            <label className="flex flex-col gap-1 text-sm">
              {t("plan.rulePublishTime")}
              <input type="time" className={input} value={hm(r.publish_by_min ?? 18 * 60)} onChange={(ev) => set({ publish_by_min: minOf(ev.target.value) ?? 18 * 60 })} />
            </label>
          )}
        </div>
        <fieldset>
          <legend className="text-sm">{t("plan.usualNeed")}</legend>
          <div className="mt-1 grid grid-cols-7 gap-1">
            {WEEKDAYS.map((k, i) => (
              <label key={k} className="flex flex-col gap-1 text-xs">
                {t(k)}
                <input
                  type="number"
                  min={0}
                  max={500}
                  className={input}
                  value={r.usual_need[i] ?? 0}
                  onChange={(ev) => set({ usual_need: r.usual_need.map((n, j) => (j === i ? num(ev.target.value, 0, 500) : n)) })}
                />
              </label>
            ))}
          </div>
        </fieldset>
        <fieldset className="space-y-2">
          <legend className="text-sm">{t("plan.closedDays")}</legend>
          <ul className="text-sm">
            {r.closed.map((d) => (
              <li key={d.day} className="flex min-h-11 items-center gap-2">
                <span className="flex-1">
                  {longDate(d.day)} · {d.name}
                </span>
                <button type="button" className={button} onClick={() => set({ closed: r.closed.filter((x) => x.day !== d.day) })}>
                  {t("plan.removeClosed")}
                </button>
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-col gap-1 text-sm">
              {t("schedule.day")}
              <input type="date" className={input} value={newDay} onChange={(ev) => setNewDay(ev.target.value)} />
            </label>
            <label className="flex flex-col gap-1 text-sm">
              {t("plan.closedName")}
              <input className={input} value={newName} maxLength={60} onChange={(ev) => setNewName(ev.target.value)} />
            </label>
            <button
              type="button"
              className={button}
              disabled={!newDay || !newName.trim()}
              onClick={() => {
                set({ closed: [...r.closed.filter((x) => x.day !== newDay), { day: newDay, name: newName.trim() }].sort((a, b) => a.day.localeCompare(b.day)) });
                setNewDay("");
                setNewName("");
              }}
            >
              {t("plan.addClosed")}
            </button>
          </div>
        </fieldset>
        {can && (
          <button
            type="button"
            className={primary}
            disabled={busy || draft === undefined}
            onClick={() =>
              run(async () => {
                ok(await api.set_schedule_rules(BigInt(place), r));
                setDraft(undefined);
                await q.refetch();
                return t("plan.rulesSaved");
              })
            }
          >
            {t("plan.rulesSave")}
          </button>
        )}
      </fieldset>
      {notes}
    </details>
  );
}

/** Monday of the week a YYYY-MM-DD day falls in. */
export function mondayOf(day: string): string {
  const [y, m, d] = day.split("-").map(Number);
  const wd = (new Date(Date.UTC(y, m - 1, d)).getUTCDay() + 6) % 7;
  return addDays(day, -wd);
}

/** Board 100: the person confirms each published week, or says what's wrong. */
export function ConfirmWeek({ api, shifts, onDone }: { api: Api; shifts: readonly ShiftView[]; onDone: () => Promise<void> }) {
  const { t } = useT();
  const [wrong, setWrong] = useState("");
  const [note, setNote] = useState("");
  const { run, busy, notes } = useRun();
  const weeks = [...new Set(shifts.filter((s) => s.published && s.confirmed_at_ns === undefined && s.problem === undefined).map((s) => mondayOf(s.day)))].sort();
  const week = weeks[0];
  if (!week) return notes;
  const inWeek = shifts.filter((s) => mondayOf(s.day) === week);
  const minutes = inWeek.reduce((n, s) => n + ((s.end_min - s.start_min + 1440) % 1440 || 1440) - s.break_min, 0);
  return (
    <section aria-labelledby="confirm-week" className={`${card} border-teal-700`}>
      <h2 id="confirm-week" className="text-lg font-semibold">
        {t("plan.confirmTitle", { date: longDate(week) })}
      </h2>
      <p className="text-sm text-slate-700 dark:text-slate-300">{t("plan.confirmSummary", { count: inWeek.length, hours: hoursText(minutes) })}</p>
      <ul className="text-sm">
        {inWeek.map((s) => (
          <li key={String(s.id)}>
            {slotText(s.day, s.start_min, s.end_min)}
            {s.note ? ` · ${s.note}` : ""}
          </li>
        ))}
      </ul>
      {wrong === week ? (
        <div className="space-y-2">
          <label className="flex flex-col gap-1 text-sm">
            {t("plan.whatsWrong")}
            <input className={input} value={note} maxLength={300} onChange={(ev) => setNote(ev.target.value)} />
          </label>
          <button
            type="button"
            className={primary}
            disabled={busy || !note.trim()}
            onClick={() =>
              run(async () => {
                ok(await api.confirm_my_week(week, false, note.trim()));
                setWrong("");
                setNote("");
                await onDone();
                return t("plan.toldPlanners");
              })
            }
          >
            {t("plan.sendProblem")}
          </button>
        </div>
      ) : (
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            className={primary}
            disabled={busy}
            onClick={() =>
              run(async () => {
                ok(await api.confirm_my_week(week, true, null));
                await onDone();
                return t("plan.confirmed");
              })
            }
          >
            {t("plan.confirm")}
          </button>
          <button type="button" className={button} disabled={busy} onClick={() => setWrong(week)}>
            {t("plan.somethingWrong")}
          </button>
        </div>
      )}
      {notes}
    </section>
  );
}
