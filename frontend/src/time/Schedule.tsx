// Work schedules (#461, board 59, decision 0059): managers plan a place's week,
// copy last week and publish; staff see their next shift on Today and, if they
// turn it on, get asked to clock in when they open the app near work. A
// schedule is a plan only: hours still come from the clock.
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { MyScheduleView, NodeView, ShiftView } from "../bindings/organization/organization";
import { NodeKindKey } from "../bindings/organization/enums";
import { ApiFailure, ok, type Api } from "../api/organization";
import { longDate, useT } from "../i18n";
import { ShiftRequestsPanel } from "./ShiftRequests";
import { fitsDay, useDayText } from "./Availability";
import { AddShiftsDialog, Confirmations, onFloor, ScheduleRulesCard } from "./WeekPlanner";

const hatch = "bg-[repeating-linear-gradient(45deg,transparent,transparent_6px,rgba(148,163,184,0.25)_6px,rgba(148,163,184,0.25)_12px)]";

const input = "min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-teal-700 px-4 font-medium text-white hover:bg-teal-800 disabled:opacity-50";

/** Minutes after midnight as "9:00 AM". */
export function minText(min: number): string {
  const h = Math.floor(min / 60) % 24;
  const m = min % 60;
  const h12 = h % 12 === 0 ? 12 : h % 12;
  return `${h12}:${String(m).padStart(2, "0")} ${h < 12 ? "AM" : "PM"}`;
}

/** "09:30" from a time input as minutes after midnight. */
export function minOf(v: string): number | undefined {
  const m = /^(\d{1,2}):(\d{2})$/.exec(v);
  if (!m) return undefined;
  const n = Number(m[1]) * 60 + Number(m[2]);
  return n < 1440 ? n : undefined;
}

/** The date `n` days after a YYYY-MM-DD date. */
export function addDays(date: string, n: number): string {
  const [y, m, d] = date.split("-").map(Number);
  const t = new Date(Date.UTC(y, m - 1, d + n));
  return t.toISOString().slice(0, 10);
}

const today = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

const span = (s: ShiftView) => `${minText(s.start_min)} – ${minText(s.end_min)}`;

export function SchedulePlanner({ api, nodes, startPlace }: { api: Api; nodes: readonly NodeView[]; /** Where the picker starts: the top bar's place or company (#743). */ startPlace?: bigint }) {
  const { t } = useT();
  const places = nodes.filter((n) => !n.archived && n.kind !== NodeKindKey.Organization);
  const [picked, setPlace] = useState<string>();
  const place = picked ?? (places.some((p) => p.id === startPlace) ? String(startPlace) : (places[0]?.id.toString() ?? ""));
  const [date, setDate] = useState(today);
  const week = useQuery({
    queryKey: ["schedule_week", place, date],
    enabled: place !== "",
    queryFn: async () => ok(await api.schedule_week(BigInt(place), date)),
  });
  // When each person can work, for "Can't work" cells and warnings (#597).
  const avail = useQuery({
    queryKey: ["availability_at", place, date],
    enabled: place !== "",
    queryFn: async () => ok(await api.availability_at(BigInt(place), date)),
  });
  const dayText = useDayText();
  const availOf = (person: bigint, i: number) => avail.data?.find((a) => a.person_id === person)?.days[i] ?? undefined;
  const [person, setPerson] = useState("");
  const [day, setDay] = useState("");
  const [start, setStart] = useState("09:00");
  const [end, setEnd] = useState("17:00");
  const [msg, setMsg] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  // A required license is missing or expired (#587): ask before scheduling.
  const [licenseAsk, setLicenseAsk] = useState("");
  // Board 113: scheduling someone whose training is late or expired asks once to confirm.
  const [confirmFor, setConfirmFor] = useState("");
  // Board 98: the "Add shifts" dialog with repeats and checks (#598).
  const [adding, setAdding] = useState(false);
  const [nowMs] = useState(() => Date.now());
  // Drag a shift to another person or day (#598): the canister re-checks it.
  const [dragging, setDragging] = useState<ShiftView>();
  const w = week.data;
  const closedOn = (d: string) => w?.closed.find((c) => c.day === d);
  const move = (s: ShiftView, personId: bigint, d: string) => {
    setDragging(undefined);
    if (s.person_id === personId && s.day === d) return;
    void act(async () => {
      ok(
        await api.save_shift({
          id: s.id,
          place_id: s.place_id,
          person_id: personId,
          day: d,
          start_min: s.start_min,
          end_min: s.end_min,
          confirm_license: undefined,
        }),
      );
      return t("plan.moved");
    });
  };
  const days = w ? Array.from({ length: 7 }, (_, i) => addDays(w.week_start, i)) : [];
  const drafts = w?.shifts.filter((s) => !s.published).length ?? 0;
  const act = async (f: () => Promise<string>) => {
    setBusy(true);
    setError("");
    setMsg("");
    setLicenseAsk("");
    try {
      setMsg(await f());
      await week.refetch();
    } catch (e) {
      const why = licenseWarning(e);
      if (why) setLicenseAsk(why);
      else setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  const chosenId = person || (w?.people[0]?.id ?? 0n).toString();
  const chosen = w?.people.find((p) => p.id.toString() === chosenId);
  const needsConfirm = (chosen?.training_late.length ?? 0) > 0 && confirmFor !== chosenId;
  const warning = (p: { training_late: string[]; training_expired: boolean }) =>
    p.training_late.length === 0 ? "" : t(p.training_expired ? "schedule.trainingExpired" : "schedule.trainingLate", { programs: p.training_late.join(", ") });
  const add = (confirm = false) =>
    act(async () => {
      if (needsConfirm && !confirm) {
        setConfirmFor(chosenId);
        return "";
      }
      const s = minOf(start);
      const e = minOf(end);
      if (s === undefined || e === undefined) throw new Error(t("schedule.badTime"));
      ok(
        await api.save_shift({
          id: undefined,
          place_id: BigInt(place),
          person_id: BigInt(chosenId),
          day: day || days[0],
          start_min: s,
          end_min: e,
          confirm_license: confirm ? true : undefined,
        }),
      );
      setConfirmFor("");
      return t("schedule.added");
    });
  if (places.length === 0) return null;
  return (
    <div className="space-y-6">
      <section aria-labelledby="schedule-title" className="space-y-3">
        <h2 id="schedule-title" className="text-lg font-semibold">
          {t("schedule.title")}
        </h2>
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("schedule.help")}</p>
        <div className="flex flex-wrap items-end gap-2">
          <label className="flex flex-col gap-1 text-sm">
            {t("schedule.place")}
            <select className={input} value={place} onChange={(e) => setPlace(e.target.value)}>
              {places.map((n) => (
                <option key={n.id.toString()} value={n.id.toString()}>
                  {n.name}
                </option>
              ))}
            </select>
          </label>
          <button type="button" className={button} onClick={() => setDate(addDays(w?.week_start ?? date, -7))}>
            {t("schedule.prev")}
          </button>
          <span className="min-h-11 py-2 font-medium">{w ? t("schedule.weekOf", { date: longDate(w.week_start) }) : ""}</span>
          <button type="button" className={button} onClick={() => setDate(addDays(w?.week_start ?? date, 7))}>
            {t("schedule.next")}
          </button>
        </div>
        {week.error && (
          <p role="alert" className="text-sm text-red-600">
            {week.error.message}
          </p>
        )}
        {w && (
          <>
            <div className="overflow-x-auto">
              <table className="min-w-full text-sm">
                <caption className="sr-only">{t("schedule.weekOf", { date: longDate(w.week_start) })}</caption>
                <thead>
                  <tr>
                    <th scope="col" className="p-1 text-left">
                      {t("schedule.person")}
                    </th>
                    {days.map((d) => (
                      <th key={d} scope="col" className={`p-1 text-left whitespace-nowrap ${closedOn(d) ? hatch : ""}`}>
                        {d.slice(5)}
                        {closedOn(d) && <span className="block text-xs font-normal text-slate-600 dark:text-slate-400">{t("plan.closedNamed", { name: closedOn(d)!.name })}</span>}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {w.people.map((p) => (
                    <tr key={p.id.toString()} className="border-t border-slate-200 dark:border-slate-800">
                      <th scope="row" className="p-1 text-left font-medium">
                        {p.name}
                        {p.training_late.length > 0 && <span className="block text-xs font-normal text-red-700 dark:text-red-400">{warning(p)}</span>}
                      </th>
                      {days.map((d, i) => (
                        <td
                          key={d}
                          className={`p-1 align-top ${availOf(p.id, i)?.__kind__ === "Off" || closedOn(d) ? hatch : ""} ${dragging && !closedOn(d) ? "outline-1 outline-dashed outline-teal-600" : ""}`}
                          onDragOver={(e) => {
                            if (dragging && !closedOn(d)) e.preventDefault();
                          }}
                          onDrop={(e) => {
                            e.preventDefault();
                            if (dragging) move(dragging, p.id, d);
                          }}
                        >
                          {closedOn(d) && <span className="block text-xs text-slate-500">{t("plan.closed")}</span>}
                          {!closedOn(d) && availOf(p.id, i)?.__kind__ === "Off" && <span className="block text-xs text-slate-500">{t("avail.cantWork")}</span>}
                          {availOf(p.id, i)?.__kind__ === "Hours" && <span className="block text-xs text-slate-500">{t("avail.canWork", { hours: dayText(availOf(p.id, i)) })}</span>}
                          {w.shifts
                            .filter((s) => s.person_id === p.id && s.day === d)
                            .map((s) => (
                              <span
                                key={s.id.toString()}
                                draggable
                                onDragStart={() => setDragging(s)}
                                onDragEnd={() => setDragging(undefined)}
                                title={s.note ?? undefined}
                                className={`mb-1 block cursor-grab rounded px-1 whitespace-nowrap ${s.published ? "bg-teal-50 dark:bg-teal-950" : "border border-dashed border-amber-500"}`}
                              >
                                {span(s)}
                                {s.break_min > 0 && <span className="ml-1 text-xs text-slate-500">{t("plan.breakShort", { min: s.break_min })}</span>}
                                {!s.published && <span className="sr-only"> {t("schedule.draft")}</span>}
                                {s.published && s.confirmed_at_ns !== undefined && (
                                  <span className="ml-1 text-xs font-semibold text-teal-800 dark:text-teal-300" title={t("plan.confirmedChip")}>
                                    ✓<span className="sr-only"> {t("plan.confirmedChip")}</span>
                                  </span>
                                )}
                                {s.problem && (
                                  <span className="ml-1 rounded bg-red-100 px-1 text-xs font-medium text-red-900 dark:bg-red-950 dark:text-red-200" title={s.problem}>
                                    {t("plan.problemChip")}
                                    <span className="sr-only">: {s.problem}</span>
                                  </span>
                                )}
                                {!fitsDay(availOf(p.id, i), s.start_min, s.end_min) && (
                                  <span className="ml-1 rounded bg-amber-100 px-1 text-xs font-medium text-amber-900 dark:bg-amber-950 dark:text-amber-200">{t("avail.outsideShort")}</span>
                                )}
                                {s.license_warning && (
                                  <span className="ml-1 text-xs font-semibold text-rose-700 dark:text-rose-400" title={s.license_warning}>
                                    {t("schedule.licenseFlag")}
                                    <span className="sr-only">: {s.license_warning}</span>
                                  </span>
                                )}
                                <button
                                  type="button"
                                  className="ml-1 min-h-6 px-1 text-red-700 underline dark:text-red-400"
                                  aria-label={t("schedule.remove", { name: p.name, day: d })}
                                  disabled={busy}
                                  onClick={() =>
                                    act(async () => {
                                      ok(await api.remove_shift(s.id));
                                      return t("schedule.removed");
                                    })
                                  }
                                >
                                  ×
                                </button>
                              </span>
                            ))}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
                <tfoot>
                  <tr className="border-t-2 border-slate-300 dark:border-slate-700">
                    <th scope="row" className="p-1 text-left font-medium">
                      {t("plan.onFloor")}
                    </th>
                    {onFloor(w, days).map((f) => (
                      <td key={f.day} className={`p-1 text-xs ${f.usual > 0 && f.people < f.usual ? "font-semibold text-amber-800 dark:text-amber-300" : "text-slate-600 dark:text-slate-400"}`}>
                        {f.usual > 0 ? t("plan.floorOf", { people: f.people, usual: f.usual }) : f.people}
                      </td>
                    ))}
                  </tr>
                </tfoot>
              </table>
            </div>
            {w.people.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("schedule.nobody")}</p>}
            {w.people.length > 0 && (
              <div className="flex flex-wrap items-end gap-2">
                <label className="flex flex-col gap-1 text-sm">
                  {t("schedule.person")}
                  <select className={input} value={person} onChange={(e) => setPerson(e.target.value)}>
                    {w.people.map((p) => (
                      <option key={p.id.toString()} value={p.id.toString()}>
                        {p.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="flex flex-col gap-1 text-sm">
                  {t("schedule.day")}
                  <select className={input} value={day || days[0]} onChange={(e) => setDay(e.target.value)}>
                    {days.map((d) => (
                      <option key={d} value={d}>
                        {d}
                      </option>
                    ))}
                  </select>
                </label>
                <label className="flex flex-col gap-1 text-sm">
                  {t("schedule.start")}
                  <input type="time" className={input} value={start} onChange={(e) => setStart(e.target.value)} />
                </label>
                <label className="flex flex-col gap-1 text-sm">
                  {t("schedule.end")}
                  <input type="time" className={input} value={end} onChange={(e) => setEnd(e.target.value)} />
                </label>
                <button type="button" className={button} disabled={busy} onClick={() => add()}>
                  {chosen && chosen.training_late.length > 0 && confirmFor === chosenId ? t("schedule.addAnyway") : t("schedule.add")}
                </button>
              </div>
            )}
            {chosen && chosen.training_late.length > 0 && confirmFor === chosenId && (
              <p role="alert" className="text-sm text-red-700 dark:text-red-400">
                {warning(chosen)} {t("schedule.trainingConfirm")}
              </p>
            )}
            {adding && (
              <AddShiftsDialog
                api={api}
                week={w}
                onDone={async () => {
                  await week.refetch();
                }}
                onClose={() => setAdding(false)}
              />
            )}
            <div className="flex flex-wrap gap-2">
              <button type="button" className={button} disabled={busy || adding} onClick={() => setAdding(true)}>
                {t("plan.addShifts")}
              </button>
              <button
                type="button"
                className={button}
                disabled={busy}
                onClick={() =>
                  act(async () => {
                    const n = ok(await api.copy_last_week(BigInt(place), w.week_start));
                    return t("schedule.copied", { count: n });
                  })
                }
              >
                {t("schedule.copy")}
              </button>
              <button
                type="button"
                className={primary}
                disabled={busy || drafts === 0}
                onClick={() =>
                  act(async () => {
                    const n = ok(await api.publish_schedule(BigInt(place), w.week_start));
                    return t("schedule.published", { count: n });
                  })
                }
              >
                {t("schedule.publish", { count: drafts })}
              </button>
            </div>
          </>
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
        {licenseAsk && (
          <div role="alert" className="flex flex-wrap items-center gap-2 rounded-md bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
            <span className="flex-1">{t("schedule.licenseAsk", { why: licenseAsk })}</span>
            <button type="button" className={button} disabled={busy} onClick={() => add(true)}>
              {t("schedule.licenseConfirm")}
            </button>
            <button type="button" className={button} onClick={() => setLicenseAsk("")}>
              {t("schedule.licenseCancel")}
            </button>
          </div>
        )}
      </section>
      {w && <Confirmations api={api} place={place} weekStart={w.week_start} zone={w.time_zone} nowMs={nowMs} />}
      <ScheduleRulesCard api={api} place={place} />
      {/* Its own section, beside the plan: requests and open shifts (#595). */}
      <ShiftRequestsPanel api={api} place={place} />
    </div>
  );
}

/** Today's shift card: the shift now or next, and the one after. */
export function MyShifts({ data, nodes, nowMs }: { data: MyScheduleView; nodes: readonly NodeView[]; nowMs: number }) {
  const { t } = useT();
  const [first, second] = data.shifts;
  if (!first) return null;
  const place = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? "";
  const nowNs = BigInt(nowMs) * 1_000_000n;
  const current = first.start_ns <= nowNs;
  return (
    <div aria-label={t("schedule.mine")} role="region" className="space-y-1 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <p className="font-medium">{t(current ? "schedule.now" : "schedule.nextShift", { day: first.day, time: span(first), place: place(first.place_id) })}</p>
      {second && <p className="text-sm text-slate-600 dark:text-slate-400">{t("schedule.after", { day: second.day, time: span(second) })}</p>}
    </div>
  );
}

const NEAR_KEY = "bos.nearWork";
/** Meters within which the phone counts as at the place. */
export const NEAR_M = 200;

export const nearWorkOn = () => {
  try {
    return localStorage.getItem(NEAR_KEY) === "1";
  } catch {
    return false;
  }
};

/** Meters between two points (haversine). */
export function meters(lat1: number, lng1: number, lat2: number, lng2: number): number {
  const r = (d: number) => (d * Math.PI) / 180;
  const a = Math.sin(r(lat2 - lat1) / 2) ** 2 + Math.cos(r(lat1)) * Math.cos(r(lat2)) * Math.sin(r(lng2 - lng1) / 2) ** 2;
  return 6_371_000 * 2 * Math.asin(Math.sqrt(a));
}

/** The opt-in switch for "remind me when I get to work" (on Me). */
export function NearWorkSetting() {
  const { t } = useT();
  const [on, setOn] = useState(nearWorkOn);
  const flip = () => {
    const next = !on;
    try {
      localStorage.setItem(NEAR_KEY, next ? "1" : "0");
    } catch {
      // Private browsing: the setting lasts this visit.
    }
    setOn(next);
  };
  return (
    <section aria-labelledby="near-title" className="space-y-2">
      <h2 id="near-title" className="text-lg font-semibold">
        {t("near.title")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("near.help")}</p>
      <label className="flex min-h-11 items-center gap-2">
        <input type="checkbox" checked={on} onChange={flip} />
        {t("near.toggle")}
      </label>
    </section>
  );
}

/**
 * While the app is open and the person turned it on: when the phone is near
 * one of their places and they aren't clocked in, offer to clock in there. The
 * location is compared on the phone and never sent.
 */
export function NearWork({
  pins,
  clockedIn,
  placeName,
  onClockIn,
}: {
  pins: MyScheduleView["pins"];
  clockedIn: boolean;
  placeName: (id: bigint) => string;
  /** Undefined for a place that checks Face ID or a photo: clock in on the card below. */
  onClockIn: (place: bigint) => (() => void) | undefined;
}) {
  const { t } = useT();
  const [here, setHere] = useState<bigint>();
  const [dismissed, setDismissed] = useState(false);
  useEffect(() => {
    if (clockedIn || pins.length === 0 || !nearWorkOn() || !("geolocation" in navigator)) return;
    navigator.geolocation.getCurrentPosition(
      (p) => {
        const near = pins.find((pin) => meters(p.coords.latitude, p.coords.longitude, Number(pin.lat_e6) / 1e6, Number(pin.lng_e6) / 1e6) <= NEAR_M);
        if (near) setHere(near.place_id);
      },
      () => {},
      { maximumAge: 60_000, timeout: 10_000 },
    );
  }, [clockedIn, pins]);
  if (here === undefined || clockedIn || dismissed) return null;
  return (
    <div role="status" className="flex flex-wrap items-center gap-2 rounded-md bg-teal-50 p-3 text-sm dark:bg-teal-950">
      <span>{t("near.offer", { place: placeName(here) })}</span>
      {onClockIn(here) ? (
        <button type="button" className={primary} onClick={onClockIn(here)}>
          {t("time.clockIn")}
        </button>
      ) : (
        <span>{t("near.below")}</span>
      )}
      <button type="button" className={button} onClick={() => setDismissed(true)}>
        {t("near.notNow")}
      </button>
    </div>
  );
}

/** The reason a shift needs a second look for a license (#587), if that is why it was refused. */
export function licenseWarning(e: unknown): string | undefined {
  if (e instanceof ApiFailure && e.error.__kind__ === "Invalid" && e.error.Invalid.startsWith("license: ")) {
    return e.error.Invalid.slice("license: ".length).replace(/\. Confirm to schedule them anyway\.$/, "");
  }
  return undefined;
}
