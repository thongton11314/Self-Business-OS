// Shift swaps and give-aways (#596, boards 97 and 100, decision 0077): the ⋯
// menu on My shifts (Swap, Give away, Can't make it), the coworker's
// Accept/Decline, the person's swaps with Remind, and the approver's card with
// the overtime check and "Offer to someone else".
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { ShiftSwapView, ShiftView, SwapSlotView } from "../bindings/organization/organization";
import { ShiftSwapOutcome, ShiftSwapStatus, ShiftSwapKind } from "../bindings/organization/enums";
import { ok, type Api } from "../api/organization";
import { formatDateTime, useLang, useT, type MessageKey } from "../i18n";
import { hours, slotText, useRun } from "./ShiftRequests";

const input = "min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 disabled:opacity-50 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-teal-700 px-4 font-medium text-white hover:bg-teal-800 disabled:opacity-50";
const card = "space-y-2 rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const grey = "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300";

const STATUS: Record<ShiftSwapStatus, [MessageKey, string]> = {
  [ShiftSwapStatus.Asking]: ["swap.status.asking", "bg-sky-100 text-sky-900 dark:bg-sky-950 dark:text-sky-200"],
  [ShiftSwapStatus.Pending]: ["swap.status.pending", "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200"],
  [ShiftSwapStatus.Offered]: ["swap.status.offered", "bg-sky-100 text-sky-900 dark:bg-sky-950 dark:text-sky-200"],
  [ShiftSwapStatus.Approved]: ["swap.status.approved", "bg-green-100 text-green-900 dark:bg-green-950 dark:text-green-200"],
  [ShiftSwapStatus.Declined]: ["swap.status.declined", "bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-200"],
  [ShiftSwapStatus.SentBack]: ["swap.status.sentBack", "bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-200"],
  [ShiftSwapStatus.Cancelled]: ["swap.status.cancelled", grey],
  [ShiftSwapStatus.OutOfDate]: ["swap.status.outOfDate", grey],
  [ShiftSwapStatus.Expired]: ["swap.status.expired", grey],
};

const isOpen = (s: ShiftSwapStatus) => s === ShiftSwapStatus.Asking || s === ShiftSwapStatus.Pending || s === ShiftSwapStatus.Offered;

const slot = (s: SwapSlotView) => slotText(s.day, s.start_min, s.end_min);

function SwapChip({ status }: { status: ShiftSwapStatus }) {
  const { t } = useT();
  const [key, cls] = STATUS[status];
  return <span className={`inline-flex items-center rounded-full px-2.5 py-0.5 text-xs font-semibold ${cls}`}>{t(key)}</span>;
}

/** One line saying what the swap is: "Hannah gives Lily Wed, Dec 23, 9:00 AM – 5:00 PM". */
function useSummary() {
  const { t } = useT();
  return (w: ShiftSwapView) =>
    w.kind === ShiftSwapKind.Swap && w.to
      ? t("swap.summarySwap", { from: w.from_name, to: w.to_name ?? "", mine: slot(w.from), theirs: slot(w.to) })
      : w.to_name
        ? t("swap.summaryGive", { from: w.from_name, to: w.to_name, shift: slot(w.from) })
        : t("swap.summaryAnyone", { from: w.from_name, shift: slot(w.from) });
}

type Mode = "swap" | "give" | "anyone";

/** The ⋯ menu on one of the person's shifts (board 100). */
export function ShiftMenu({ api, shift, busyShift, onDone }: { api: Api; shift: ShiftView; busyShift: boolean; onDone: () => Promise<void> }) {
  const { t } = useT();
  const [open, setOpen] = useState(false);
  const [mode, setMode] = useState<Mode>();
  const label = slotText(shift.day, shift.start_min, shift.end_min);
  if (busyShift) return <SwapChip status={ShiftSwapStatus.Asking} />;
  return (
    <div className="relative">
      <button type="button" className={button} aria-expanded={open} aria-label={t("swap.menu", { shift: label })} onClick={() => setOpen((o) => !o)}>
        ⋯
      </button>
      {open && !mode && (
        <ul role="menu" className="absolute right-0 z-10 mt-1 w-48 rounded-md border border-slate-200 bg-white p-1 shadow dark:border-slate-700 dark:bg-slate-900">
          {(["swap", "give", "anyone"] as const).map((m) => (
            <li key={m} role="none">
              <button type="button" role="menuitem" className="min-h-11 w-full rounded px-3 text-left hover:bg-slate-100 dark:hover:bg-slate-800" onClick={() => setMode(m)}>
                {t(m === "swap" ? "swap.swap" : m === "give" ? "swap.giveAway" : "swap.cantMake")}
              </button>
            </li>
          ))}
        </ul>
      )}
      {open && mode && (
        <SwapForm
          api={api}
          shift={shift}
          mode={mode}
          onClose={() => {
            setMode(undefined);
            setOpen(false);
          }}
          onDone={onDone}
        />
      )}
    </div>
  );
}

function SwapForm({ api, shift, mode, onClose, onDone }: { api: Api; shift: ShiftView; mode: Mode; onClose: () => void; onDone: () => Promise<void> }) {
  const { t } = useT();
  const options = useQuery({
    queryKey: ["shift_swap_options", shift.id.toString()],
    enabled: mode !== "anyone",
    queryFn: async () => ok(await api.shift_swap_options(shift.id)),
  });
  const [person, setPerson] = useState("");
  const [theirs, setTheirs] = useState("");
  const [note, setNote] = useState("");
  const { run, busy, notes } = useRun();
  const coworkers = (options.data ?? []).filter((c) => mode !== "swap" || c.shifts.length > 0);
  const chosen = coworkers.find((c) => c.person_id.toString() === person);
  const ready = mode === "anyone" || (mode === "give" && chosen) || (mode === "swap" && chosen && theirs !== "");
  const title = t(mode === "swap" ? "swap.swapTitle" : mode === "give" ? "swap.giveTitle" : "swap.cantTitle", { shift: slotText(shift.day, shift.start_min, shift.end_min) });
  return (
    <div role="dialog" aria-label={title} className="absolute right-0 z-10 mt-1 w-80 space-y-3 rounded-md border border-slate-200 bg-white p-3 shadow dark:border-slate-700 dark:bg-slate-900">
      <p className="font-semibold">{title}</p>
      {mode === "anyone" ? (
        <p className="text-sm text-slate-700 dark:text-slate-300">{t("swap.cantHelp")}</p>
      ) : (
        <>
          {options.isSuccess && coworkers.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t(mode === "swap" ? "swap.noShiftsToSwap" : "swap.noCoworkers")}</p>}
          <label className="flex flex-col gap-1 text-sm">
            {t("swap.coworker")}
            <select
              className={input}
              value={person}
              onChange={(e) => {
                setPerson(e.target.value);
                setTheirs("");
              }}
            >
              <option value="">{t("swap.pick")}</option>
              {coworkers.map((c) => (
                <option key={String(c.person_id)} value={String(c.person_id)}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
          {mode === "swap" && chosen && (
            <label className="flex flex-col gap-1 text-sm">
              {t("swap.theirShift", { name: chosen.name })}
              <select className={input} value={theirs} onChange={(e) => setTheirs(e.target.value)}>
                <option value="">{t("swap.pick")}</option>
                {chosen.shifts.map((s) => (
                  <option key={String(s.shift_id)} value={String(s.shift_id)}>
                    {slot(s)}
                  </option>
                ))}
              </select>
            </label>
          )}
        </>
      )}
      <label className="flex flex-col gap-1 text-sm">
        {t("shiftReq.note")}
        <input className={input} value={note} maxLength={500} onChange={(e) => setNote(e.target.value)} />
      </label>
      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          className={primary}
          disabled={busy || !ready}
          onClick={() =>
            run(async () => {
              ok(
                await api.ask_shift_swap({
                  shift_id: shift.id,
                  offer:
                    mode === "anyone"
                      ? { __kind__: "Anyone", Anyone: null }
                      : mode === "give"
                        ? { __kind__: "GiveTo", GiveTo: { person_id: BigInt(person) } }
                        : { __kind__: "Swap", Swap: { their_shift_id: BigInt(theirs) } },
                  note: note.trim() || undefined,
                }),
              );
              await onDone();
              onClose();
              return t("swap.sent");
            })
          }
        >
          {t(mode === "anyone" ? "swap.offerEveryone" : "swap.ask")}
        </button>
        <button type="button" className={button} onClick={onClose}>
          {t("swap.close")}
        </button>
      </div>
      {notes}
    </div>
  );
}

/** My shifts: swaps asking the person, and the swaps they asked. */
export function MySwaps({ api, nowMs, zoneOf, onChange }: { api: Api; nowMs: number; zoneOf: (place: bigint) => string | undefined; onChange: () => Promise<void> }) {
  const { t } = useT();
  const lang = useLang();
  const summary = useSummary();
  const swaps = useQuery({ queryKey: ["my_shift_swaps"], queryFn: async () => ok(await api.my_shift_swaps()) });
  const { run, busy, notes } = useRun();
  const nowNs = BigInt(nowMs) * 1_000_000n;
  const refresh = async () => {
    await Promise.all([swaps.refetch(), onChange()]);
  };
  const toAnswer = swaps.data?.to_answer ?? [];
  const asked = swaps.data?.asked ?? [];
  const waiting = asked.filter((w) => isOpen(w.status));
  const past = asked.filter((w) => !isOpen(w.status));
  if (toAnswer.length === 0 && asked.length === 0) return null;
  const answer = (w: ShiftSwapView, accept: boolean) =>
    run(async () => {
      const out = ok(await api.answer_shift_swap(w.id, accept));
      await refresh();
      return out === ShiftSwapOutcome.OutOfDate ? t("swap.outOfDate") : t(accept ? "swap.accepted" : "swap.declined", { name: w.from_name });
    });
  return (
    <section aria-labelledby="my-swaps" className={card}>
      <h2 id="my-swaps" className="text-lg font-semibold">
        {t("swap.title")}
      </h2>
      {toAnswer.length > 0 && (
        <ul className="space-y-3" aria-label={t("swap.askingYou")}>
          {toAnswer.map((w) => (
            <li key={String(w.id)} className="space-y-2 rounded-md border border-sky-300 p-3 dark:border-sky-800">
              <p>
                {w.kind === ShiftSwapKind.Swap && w.to
                  ? t("swap.asksYouSwap", { name: w.from_name, mine: slot(w.from), theirs: slot(w.to) })
                  : t("swap.asksYouTake", { name: w.from_name, shift: slot(w.from) })}
              </p>
              {w.note && <p className="text-sm text-slate-700 dark:text-slate-300">“{w.note}”</p>}
              <p className="text-xs text-slate-600 dark:text-slate-400">{t("swap.thenApproval")}</p>
              <div className="flex flex-wrap gap-2">
                <button type="button" className={primary} disabled={busy} onClick={() => answer(w, true)}>
                  {t("swap.accept")}
                </button>
                <button type="button" className={button} disabled={busy} onClick={() => answer(w, false)}>
                  {t("swap.decline")}
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      <ul className="space-y-3">
        {waiting.map((w) => {
          const later = w.remind_from_ns !== undefined && w.remind_from_ns > nowNs;
          return (
            <li key={String(w.id)} className="space-y-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-semibold">{summary(w)}</span>
                <SwapChip status={w.status} />
              </div>
              <p className="text-sm text-slate-700 dark:text-slate-300">
                {w.status === ShiftSwapStatus.Asking
                  ? t("swap.waitingCoworker", { name: w.to_name ?? "" })
                  : w.status === ShiftSwapStatus.Offered
                    ? t("swap.waitingTaker", { place: w.place_name })
                    : t("swap.waitingApprovers", { name: w.to_name ?? "", names: w.waiting_on.join(", ") || t("shiftReq.aManager") })}
              </p>
              <div className="flex flex-wrap gap-2">
                {w.status === ShiftSwapStatus.Pending && (
                  <button
                    type="button"
                    className={button}
                    disabled={busy || later}
                    onClick={() =>
                      run(async () => {
                        const n = ok(await api.remind_shift_swap(w.id));
                        await refresh();
                        return t("shiftReq.reminded", { count: n });
                      })
                    }
                  >
                    {later
                      ? t("shiftReq.remindAt", { time: formatDateTime(lang, Number(w.remind_from_ns! / 1_000_000n), zoneOf(w.place_id)) })
                      : t("shiftReq.remind", { names: w.waiting_on[0] ?? t("shiftReq.aManager") })}
                  </button>
                )}
                <button
                  type="button"
                  className={button}
                  disabled={busy}
                  onClick={() =>
                    run(async () => {
                      ok(await api.cancel_shift_swap(w.id));
                      await refresh();
                      return t("swap.cancelled");
                    })
                  }
                >
                  {t("swap.cancel")}
                </button>
              </div>
            </li>
          );
        })}
      </ul>
      {past.length > 0 && (
        <details>
          <summary className="min-h-11 cursor-pointer py-2 text-sm font-medium text-teal-800 dark:text-teal-300">{t("swap.past", { count: past.length })}</summary>
          <ul className="divide-y divide-slate-200 dark:divide-slate-800">
            {past.map((w) => (
              <li key={String(w.id)} className="flex flex-wrap items-center gap-2 py-2 text-sm">
                <span>{summary(w)}</span>
                <SwapChip status={w.status} />
                {w.answer && <span className="text-slate-600 dark:text-slate-400">{w.answer}</span>}
              </li>
            ))}
          </ul>
        </details>
      )}
      {notes}
    </section>
  );
}

/** The approver's swap cards in the Schedule's Requests panel (board 97). */
export function SwapApprovals({ api, place }: { api: Api; place: string }) {
  const { t } = useT();
  const summary = useSummary();
  const list = useQuery({ queryKey: ["shift_swaps_to_approve"], queryFn: async () => ok(await api.shift_swaps_to_approve()) });
  const { run, busy, notes } = useRun();
  const [backing, setBacking] = useState<bigint>();
  const [why, setWhy] = useState("");
  const here = (list.data ?? []).filter((w) => place === "" || w.place_id.toString() === place);
  if (here.length === 0) return null;
  const decide = (w: ShiftSwapView, decision: Parameters<Api["decide_shift_swap"]>[1], done: MessageKey) =>
    run(async () => {
      const out = ok(await api.decide_shift_swap(w.id, decision));
      setBacking(undefined);
      setWhy("");
      await list.refetch();
      return out === ShiftSwapOutcome.OutOfDate ? t("swap.outOfDate") : t(done);
    });
  return (
    <section aria-labelledby="team-swaps" className={card}>
      <div className="flex items-center gap-2">
        <h2 id="team-swaps" className="text-lg font-semibold">
          {t("swap.teamTitle")}
        </h2>
        <span className="rounded-full bg-amber-100 px-2 text-xs font-semibold text-amber-900 dark:bg-amber-950 dark:text-amber-200">{here.length}</span>
      </div>
      <ul className="space-y-3">
        {here.map((w) => {
          const over = w.sides.some((s) => s.overtime_min > 0);
          return (
            <li key={String(w.id)} className="space-y-2 rounded-md border border-dashed border-sky-500 p-3">
              <p className="font-semibold">{summary(w)}</p>
              <p className="text-sm text-sky-900 dark:text-sky-200">{t("swap.saidYes", { name: w.to_name ?? "" })}</p>
              {w.note && <p className="text-sm text-slate-700 dark:text-slate-300">“{w.note}”</p>}
              <ul className="text-sm">
                {w.sides.map((s) => (
                  <li key={String(s.person_id)} className={s.overtime_min > 0 ? "font-medium text-amber-800 dark:text-amber-300" : ""}>
                    {s.overtime_min > 0 ? t("swap.overtime", { name: s.name, hours: hours(s.week_min), over: hours(s.overtime_min) }) : t("swap.weekAfter", { name: s.name, hours: hours(s.week_min) })}
                  </li>
                ))}
              </ul>
              {backing === w.id ? (
                <div className="flex flex-wrap items-end gap-2">
                  <label className="flex flex-1 flex-col gap-1 text-sm">
                    {t("shiftReq.why")}
                    <input className={input} value={why} maxLength={500} onChange={(e) => setWhy(e.target.value)} />
                  </label>
                  <button type="button" className={button} disabled={busy || !why.trim()} onClick={() => decide(w, { __kind__: "SendBack", SendBack: why }, "swap.sentBack")}>
                    {t("shiftReq.sendBack")}
                  </button>
                </div>
              ) : (
                <div className="flex flex-wrap gap-2">
                  <button type="button" className={primary} disabled={busy} onClick={() => decide(w, { __kind__: "Approve", Approve: null }, "swap.approved")}>
                    {t(over ? "swap.approveAnyway" : "shiftReq.approve")}
                  </button>
                  <button type="button" className={button} disabled={busy} onClick={() => setBacking(w.id)}>
                    {t("shiftReq.sendBack")}
                  </button>
                  <button type="button" className={button} disabled={busy} onClick={() => decide(w, { __kind__: "OfferToOthers", OfferToOthers: null }, "swap.offered")}>
                    {t("swap.offerOthers")}
                  </button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {notes}
    </section>
  );
}
