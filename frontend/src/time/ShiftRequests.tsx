// Shift requests and open shifts (#595, boards 97, 99 and 100, decision 0077):
// staff see their shifts, ask for a shift or an open shift, see who a request
// waits on and remind them; planners answer requests and post open shifts.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { ClockPlaceView, NodeView, OpenShiftView, ShiftRequestView } from "../bindings/organization/organization";
import { ShiftRequestStatus, ShiftSwapStatus } from "../bindings/organization/enums";
import { ok, type Api } from "../api/organization";
import { formatDateTime, longDate, useLang, useT, type MessageKey } from "../i18n";
import { minOf, minText } from "./Schedule";
import { AvailabilityChanges, MyAvailability } from "./Availability";
import { MySwaps, ShiftMenu, SwapApprovals } from "./ShiftSwaps";
import { ConfirmWeek } from "./WeekPlanner";

const input = "min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-teal-700 px-4 font-medium text-white hover:bg-teal-800 disabled:opacity-50";
const card = "space-y-2 rounded-lg border border-slate-200 p-4 dark:border-slate-800";

const STATUS: Record<ShiftRequestStatus, [MessageKey, string]> = {
  [ShiftRequestStatus.Pending]: ["shiftReq.status.pending", "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200"],
  [ShiftRequestStatus.Approved]: ["shiftReq.status.approved", "bg-green-100 text-green-900 dark:bg-green-950 dark:text-green-200"],
  [ShiftRequestStatus.SentBack]: ["shiftReq.status.sentBack", "bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-200"],
  [ShiftRequestStatus.Cancelled]: ["shiftReq.status.cancelled", "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"],
  [ShiftRequestStatus.Expired]: ["shiftReq.status.expired", "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"],
  [ShiftRequestStatus.Filled]: ["shiftReq.status.filled", "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"],
};

/** "Sat, Dec 26, 10:00 AM to 6:00 PM" */
export function slotText(day: string, start: number, end: number): string {
  return `${longDate(day)}, ${minText(start)} – ${minText(end)}`;
}

/** Hours with at most one decimal: 22.5 */
export const hours = (min: number) => Math.round(min / 6) / 10;

/** The length of a slot in minutes; an end at or before the start runs past midnight. */
export const lengthMin = (start: number, end: number) => (end > start ? end - start : end + 1440 - start);

function Chip({ status }: { status: ShiftRequestStatus }) {
  const { t } = useT();
  const [key, cls] = STATUS[status];
  return <span className={`inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-semibold ${cls}`}>{t(key)}</span>;
}

export function useRun() {
  const [msg, setMsg] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const run = async (f: () => Promise<string>) => {
    setBusy(true);
    setMsg("");
    setError("");
    try {
      setMsg(await f());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const notes = (
    <>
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
    </>
  );
  return { run, busy, notes };
}

/** Time › My shifts (boards 99 and 100): the person's shifts, requests and open shifts. */
export function MyShiftsTab({ api, places, nodes, nowMs }: { api: Api; places: readonly ClockPlaceView[]; nodes: readonly NodeView[]; nowMs: number }) {
  const { t } = useT();
  const lang = useLang();
  const schedule = useQuery({ queryKey: ["my_schedule"], queryFn: async () => ok(await api.my_schedule()) });
  const requests = useQuery({ queryKey: ["my_shift_requests"], queryFn: async () => ok(await api.my_shift_requests()) });
  const open = useQuery({ queryKey: ["my_open_shifts"], queryFn: async () => ok(await api.my_open_shifts()) });
  const swaps = useQuery({ queryKey: ["my_shift_swaps"], queryFn: async () => ok(await api.my_shift_swaps()) });
  const { run, busy, notes } = useRun();
  const refresh = async () => {
    await Promise.all([requests.refetch(), open.refetch(), schedule.refetch(), swaps.refetch()]);
  };
  // Shifts with a swap waiting show its chip instead of the ⋯ menu (#596).
  const swapping = new Set(
    [...(swaps.data?.asked ?? []), ...(swaps.data?.to_answer ?? [])]
      .filter((w) => w.status === ShiftSwapStatus.Asking || w.status === ShiftSwapStatus.Pending || w.status === ShiftSwapStatus.Offered)
      .flatMap((w) => [w.from.shift_id, ...(w.to ? [w.to.shift_id] : [])])
      .map(String),
  );
  const swapClose = BigInt(nowMs + 24 * 3_600_000) * 1_000_000n;
  const placeName = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? "";
  const zone = (id: bigint) => nodes.find((n) => n.id === id)?.time_zone;
  const nowNs = BigInt(nowMs) * 1_000_000n;
  const waiting = (requests.data ?? []).filter((r) => r.status === ShiftRequestStatus.Pending);
  const past = (requests.data ?? []).filter((r) => r.status !== ShiftRequestStatus.Pending);

  return (
    <div className="space-y-6">
      <ConfirmWeek api={api} shifts={schedule.data?.shifts ?? []} onDone={refresh} />
      <section aria-labelledby="my-shifts" className={card}>
        <h2 id="my-shifts" className="text-lg font-semibold">
          {t("shiftReq.upcoming")}
        </h2>
        {(schedule.data?.shifts ?? []).length === 0 ? (
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("shiftReq.noShifts")}</p>
        ) : (
          <ul className="divide-y divide-slate-200 dark:divide-slate-800">
            {schedule.data!.shifts.map((s) => (
              <li key={String(s.id)} className="flex min-h-11 items-center justify-between gap-3 py-2">
                <span className="font-medium">{slotText(s.day, s.start_min, s.end_min)}</span>
                <span className="flex items-center gap-2">
                  <span className="text-sm text-slate-600 dark:text-slate-400">{placeName(s.place_id)}</span>
                  {s.start_ns > swapClose && <ShiftMenu api={api} shift={s} busyShift={swapping.has(String(s.id))} onDone={refresh} />}
                </span>
              </li>
            ))}
          </ul>
        )}
      </section>

      <MySwaps api={api} nowMs={nowMs} zoneOf={zone} onChange={refresh} />

      <section aria-labelledby="my-requests" className={card}>
        <h2 id="my-requests" className="text-lg font-semibold">
          {t("shiftReq.mine")}
        </h2>
        {waiting.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("shiftReq.noneWaiting")}</p>}
        <ul className="space-y-3">
          {waiting.map((r) => (
            <li key={String(r.id)} className="space-y-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-semibold">{slotText(r.day, r.start_min, r.end_min)}</span>
                <Chip status={r.status} />
              </div>
              <p className="text-sm text-slate-700 dark:text-slate-300">{t("shiftReq.waitingOn", { names: r.waiting_on.join(", ") || t("shiftReq.aManager"), place: r.place_name })}</p>
              <div className="flex flex-wrap gap-2">
                <button
                  type="button"
                  className={button}
                  disabled={busy || (r.remind_from_ns !== undefined && r.remind_from_ns > nowNs)}
                  onClick={() =>
                    run(async () => {
                      const n = ok(await api.remind_shift_request(r.id));
                      await refresh();
                      return t("shiftReq.reminded", { count: n });
                    })
                  }
                >
                  {r.remind_from_ns !== undefined && r.remind_from_ns > nowNs
                    ? t("shiftReq.remindAt", { time: formatDateTime(lang, Number(r.remind_from_ns / 1_000_000n), zone(r.place_id)) })
                    : t("shiftReq.remind", { names: r.waiting_on[0] ?? t("shiftReq.aManager") })}
                </button>
                <button
                  type="button"
                  className={button}
                  disabled={busy}
                  onClick={() =>
                    run(async () => {
                      ok(await api.cancel_shift_request(r.id));
                      await refresh();
                      return t("shiftReq.cancelled");
                    })
                  }
                >
                  {t("shiftReq.cancel")}
                </button>
              </div>
              <p className="text-xs text-slate-600 dark:text-slate-400">{t("shiftReq.autoRemind")}</p>
            </li>
          ))}
        </ul>
        {past.length > 0 && (
          <details>
            <summary className="min-h-11 cursor-pointer py-2 text-sm font-medium text-teal-800 dark:text-teal-300">{t("shiftReq.past", { count: past.length })}</summary>
            <ul className="divide-y divide-slate-200 dark:divide-slate-800">
              {past.map((r) => (
                <li key={String(r.id)} className="flex flex-wrap items-center gap-2 py-2 text-sm">
                  <span>{slotText(r.day, r.start_min, r.end_min)}</span>
                  <Chip status={r.status} />
                  {r.answer && <span className="text-slate-600 dark:text-slate-400">{r.answer}</span>}
                </li>
              ))}
            </ul>
          </details>
        )}
      </section>

      <section aria-labelledby="open-shifts" className={card}>
        <h2 id="open-shifts" className="text-lg font-semibold">
          {t("shiftReq.openTitle")}
        </h2>
        {(open.data ?? []).length === 0 ? (
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("shiftReq.noOpen")}</p>
        ) : (
          <ul className="divide-y divide-slate-200 dark:divide-slate-800">
            {open.data!.map((o) => (
              <li key={String(o.id)} className="flex flex-wrap items-center gap-3 py-2">
                <div className="min-w-0 flex-1">
                  <p className="font-medium">{slotText(o.day, o.start_min, o.end_min)}</p>
                  <p className="text-sm text-slate-600 dark:text-slate-400">
                    {o.place_name}
                    {o.note ? ` · ${o.note}` : ""}
                  </p>
                </div>
                {o.asked_by_me ? (
                  <Chip status={ShiftRequestStatus.Pending} />
                ) : (
                  <button
                    type="button"
                    className={button}
                    disabled={busy}
                    onClick={() =>
                      run(async () => {
                        ok(await api.ask_for_shift({ __kind__: "Open", Open: { open_shift_id: o.id } }));
                        await refresh();
                        return t("shiftReq.sent");
                      })
                    }
                  >
                    {t("shiftReq.askForIt")}
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>

      {/* The place's rules can turn "any day and time" off (#598). */}
      <AskForm api={api} places={places.filter((p) => schedule.data?.asks.find((a) => a.place_id === p.place_id)?.any_time ?? true)} nodes={nodes} onSent={refresh} />
      <MyAvailability api={api} nowMs={nowMs} />
      {notes}
    </div>
  );
}

/** Ask for any day and time at one of the person's places (board 100). */
function AskForm({ api, places, nodes, onSent }: { api: Api; places: readonly ClockPlaceView[]; nodes: readonly NodeView[]; onSent: () => Promise<void> }) {
  const { t } = useT();
  const ids = [...new Set(places.map((p) => p.place_id))];
  const [place, setPlace] = useState(ids[0]?.toString() ?? "");
  const [day, setDay] = useState("");
  const [start, setStart] = useState("10:00");
  const [end, setEnd] = useState("18:00");
  const [note, setNote] = useState("");
  const { run, busy, notes } = useRun();
  if (ids.length === 0) return null;
  const s = minOf(start);
  const e = minOf(end);
  return (
    <section aria-labelledby="ask-shift" className={card}>
      <h2 id="ask-shift" className="text-lg font-semibold">
        {t("shiftReq.askTitle")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("shiftReq.askHelp")}</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1 text-sm">
          {t("schedule.place")}
          <select className={input} value={place} onChange={(ev) => setPlace(ev.target.value)}>
            {ids.map((id) => (
              <option key={String(id)} value={String(id)}>
                {nodes.find((n) => n.id === id)?.name ?? String(id)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("schedule.day")}
          <input type="date" className={input} value={day} onChange={(ev) => setDay(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("schedule.start")}
          <input type="time" className={input} value={start} onChange={(ev) => setStart(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("schedule.end")}
          <input type="time" className={input} value={end} onChange={(ev) => setEnd(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm sm:col-span-2">
          {t("shiftReq.note")}
          <input className={input} value={note} maxLength={500} onChange={(ev) => setNote(ev.target.value)} />
        </label>
      </div>
      <button
        type="button"
        className={primary}
        disabled={busy || !day || s === undefined || e === undefined}
        onClick={() =>
          run(async () => {
            ok(
              await api.ask_for_shift({
                __kind__: "Slot",
                Slot: { place_id: BigInt(place), day, start_min: s!, end_min: e!, note: note.trim() || undefined },
              }),
            );
            setNote("");
            await onSent();
            return t("shiftReq.sent");
          })
        }
      >
        {t("shiftReq.send")}
      </button>
      {notes}
    </section>
  );
}

/** The planner's Requests panel and open shifts for one place (board 97). */
export function ShiftRequestsPanel({ api, place }: { api: Api; place: string }) {
  const { t } = useT();
  const toApprove = useQuery({ queryKey: ["shift_requests_to_approve"], queryFn: async () => ok(await api.shift_requests_to_approve()) });
  const open = useQuery({
    queryKey: ["open_shifts_at", place],
    enabled: place !== "",
    queryFn: async () => ok(await api.open_shifts_at(BigInt(place))),
  });
  const { run, busy, notes } = useRun();
  const [backing, setBacking] = useState<bigint>();
  const [why, setWhy] = useState("");
  const here = (toApprove.data ?? []).filter((r) => place === "" || r.place_id.toString() === place);
  const refresh = async () => {
    await Promise.all([toApprove.refetch(), open.refetch()]);
  };
  const decide = (r: ShiftRequestView, approve: boolean) =>
    run(async () => {
      ok(await api.decide_shift_request(r.id, approve, approve ? null : why));
      setBacking(undefined);
      setWhy("");
      await refresh();
      return t(approve ? "shiftReq.approved" : "shiftReq.sentBack", { name: r.person_name });
    });

  return (
    <div className="space-y-6">
      <section aria-labelledby="team-requests" className={card}>
        <div className="flex items-center gap-2">
          <h2 id="team-requests" className="text-lg font-semibold">
            {t("shiftReq.teamTitle")}
          </h2>
          {here.length > 0 && <span className="rounded-full bg-amber-100 px-2 text-xs font-semibold text-amber-900 dark:bg-amber-950 dark:text-amber-200">{here.length}</span>}
        </div>
        {here.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("shiftReq.noneToApprove")}</p>}
        <ul className="space-y-3">
          {here.map((r) => (
            <li key={String(r.id)} className="space-y-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
              <p>
                {t(r.open_shift_id !== undefined ? "shiftReq.asksOpen" : "shiftReq.asks", { name: r.person_name })} <span className="font-semibold">{slotText(r.day, r.start_min, r.end_min)}</span>
              </p>
              {r.note && <p className="text-sm text-slate-700 dark:text-slate-300">“{r.note}”</p>}
              <p className="text-sm">{t("shiftReq.weekIf", { hours: hours(r.week_min + lengthMin(r.start_min, r.end_min)) })}</p>
              {r.clash && (
                <p role="alert" className="text-sm font-medium text-red-700 dark:text-red-400">
                  {t("shiftReq.clash")}
                </p>
              )}
              {r.outside_availability && <p className="text-sm font-medium text-amber-800 dark:text-amber-300">{t("avail.outside", { name: r.person_name })}</p>}
              {r.reminded_at_ns !== undefined && <p className="text-sm text-amber-900 dark:text-amber-200">{t("shiftReq.theyReminded", { name: r.person_name })}</p>}
              {backing === r.id ? (
                <div className="flex flex-wrap items-end gap-2">
                  <label className="flex flex-1 flex-col gap-1 text-sm">
                    {t("shiftReq.why")}
                    <input className={input} value={why} maxLength={500} onChange={(e) => setWhy(e.target.value)} />
                  </label>
                  <button type="button" className={button} disabled={busy || !why.trim()} onClick={() => decide(r, false)}>
                    {t("shiftReq.sendBack")}
                  </button>
                </div>
              ) : (
                <div className="flex flex-wrap gap-2">
                  <button type="button" className={primary} disabled={busy || r.clash} onClick={() => decide(r, true)}>
                    {t("shiftReq.approve")}
                  </button>
                  <button type="button" className={button} disabled={busy} onClick={() => setBacking(r.id)}>
                    {t("shiftReq.sendBack")}
                  </button>
                </div>
              )}
            </li>
          ))}
        </ul>
      </section>
      <SwapApprovals api={api} place={place} />
      <AvailabilityChanges api={api} />
      {place !== "" && <OpenShifts api={api} place={place} list={open.data ?? []} onChange={refresh} />}
      {notes}
    </div>
  );
}

function OpenShifts({ api, place, list, onChange }: { api: Api; place: string; list: readonly OpenShiftView[]; onChange: () => Promise<void> }) {
  const { t } = useT();
  const [day, setDay] = useState("");
  const [start, setStart] = useState("12:00");
  const [end, setEnd] = useState("20:00");
  const [note, setNote] = useState("");
  const { run, busy, notes } = useRun();
  const s = minOf(start);
  const e = minOf(end);
  return (
    <section aria-labelledby="open-at" className={card}>
      <h2 id="open-at" className="text-lg font-semibold">
        {t("shiftReq.openTitle")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("shiftReq.openHelp")}</p>
      {list.length > 0 && (
        <ul className="divide-y divide-slate-200 dark:divide-slate-800">
          {list.map((o) => (
            <li key={String(o.id)} className="flex flex-wrap items-center gap-3 py-2">
              <div className="min-w-0 flex-1">
                <p className="font-medium">{slotText(o.day, o.start_min, o.end_min)}</p>
                <p className="text-sm text-slate-600 dark:text-slate-400">
                  {t("shiftReq.askedCount", { count: o.asked })}
                  {o.note ? ` · ${o.note}` : ""}
                </p>
              </div>
              <button
                type="button"
                className={button}
                disabled={busy}
                aria-label={t("shiftReq.removeOpen", { slot: slotText(o.day, o.start_min, o.end_min) })}
                onClick={() =>
                  run(async () => {
                    ok(await api.remove_open_shift(o.id));
                    await onChange();
                    return t("shiftReq.openRemoved");
                  })
                }
              >
                {t("shiftReq.remove")}
              </button>
            </li>
          ))}
        </ul>
      )}
      <div className="grid gap-3 sm:grid-cols-4">
        <label className="flex flex-col gap-1 text-sm">
          {t("shiftReq.openDay")}
          <input type="date" className={input} value={day} onChange={(ev) => setDay(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("shiftReq.openStart")}
          <input type="time" className={input} value={start} onChange={(ev) => setStart(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("shiftReq.openEnd")}
          <input type="time" className={input} value={end} onChange={(ev) => setEnd(ev.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("shiftReq.openNote")}
          <input className={input} value={note} maxLength={500} onChange={(ev) => setNote(ev.target.value)} />
        </label>
      </div>
      <button
        type="button"
        className={button}
        disabled={busy || !day || s === undefined || e === undefined}
        onClick={() =>
          run(async () => {
            ok(await api.post_open_shift({ place_id: BigInt(place), day, start_min: s!, end_min: e!, note: note.trim() || undefined }));
            setNote("");
            await onChange();
            return t("shiftReq.openPosted");
          })
        }
      >
        {t("shiftReq.post")}
      </button>
      {notes}
    </section>
  );
}
