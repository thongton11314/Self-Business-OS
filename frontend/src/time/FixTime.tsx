// Fix my time (#459, board 58): a person asks their manager to fix a forgotten
// clock-in or clock-out, or to add a shift they didn't clock; the manager
// approves it or sends it back. The hours change only once approved.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { MyTimeView, NodeView, TimeFixView } from "../bindings/organization/organization";
import { TimeFixStatus } from "../bindings/organization/enums";
import { dateLocale, useT, type MessageKey } from "../i18n";

const input = "min-h-11 w-full min-w-0 max-w-full rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md bg-teal-700 px-4 font-semibold text-white hover:bg-teal-800 disabled:opacity-60";
const plain = "min-h-11 rounded-md border border-slate-300 px-4 hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800";
const NS = 1_000_000n;
const STATUS: Record<TimeFixStatus, MessageKey> = {
  [TimeFixStatus.Pending]: "fix.status.Pending",
  [TimeFixStatus.Approved]: "fix.status.Approved",
  [TimeFixStatus.SentBack]: "fix.status.SentBack",
  [TimeFixStatus.Cancelled]: "fix.status.Cancelled",
};

const when = (ns: bigint) => new Date(Number(ns / NS)).toLocaleString(dateLocale(), { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
const clock = (ns: bigint) => new Date(Number(ns / NS)).toLocaleTimeString(dateLocale(), { hour: "numeric", minute: "2-digit" });
/** "Tue, Dec 15, 9:00 AM to 5:31 PM", or "... to still working". */
export function span(start: bigint | undefined, end: bigint | undefined, open: string): string {
  if (start === undefined) return end === undefined ? "" : `… ${clock(end)}`;
  return `${when(start)} – ${end === undefined ? open : clock(end)}`;
}
/** A `datetime-local` value as nanoseconds, in this phone's time zone. */
export const nsOfLocal = (v: string): bigint | undefined => (v ? BigInt(new Date(v).getTime()) * NS : undefined);
const localOf = (ns: bigint | undefined) => {
  if (ns === undefined) return "";
  const d = new Date(Number(ns / NS));
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
};

export function FixTime({ my, nodes }: { my: MyTimeView; nodes: readonly NodeView[] }) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const fixes = useQuery({ queryKey: ["my_time_fixes", principal], enabled: !!api, queryFn: async () => ok(await api!.my_time_fixes()) });
  // A shift clocked out automatically (#460) is the one to fix first.
  const auto = my.recent.find((r) => r.auto_closed);
  const [which, setWhich] = useState(auto ? auto.id.toString() : "missed");
  const [job, setJob] = useState(my.places[0]?.job_id.toString() ?? "");
  const [start, setStart] = useState(localOf(auto?.started_at_ns));
  const [end, setEnd] = useState(localOf(auto?.ended_at_ns));
  const [reason, setReason] = useState("");
  const [msg, setMsg] = useState("");
  const [error, setError] = useState("");
  const placeName = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? "";
  const pick = (v: string) => {
    setWhich(v);
    const e = my.recent.find((r) => r.id.toString() === v);
    setStart(localOf(e?.started_at_ns));
    setEnd(localOf(e?.ended_at_ns));
  };
  const send = useMutation({
    mutationFn: async () => {
      const entry = which === "missed" ? undefined : my.recent.find((r) => r.id.toString() === which);
      const s = nsOfLocal(start);
      const e = nsOfLocal(end);
      ok(
        await api!.request_time_fix({
          entry_id: entry?.id,
          job_id: entry ? undefined : BigInt(job),
          start_ns: entry && s === entry.started_at_ns ? undefined : s,
          end_ns: entry && e === entry.ended_at_ns ? undefined : e,
          reason,
        }),
      );
    },
    onSuccess: () => {
      setMsg(t("fix.sent"));
      setError("");
      setReason("");
      void qc.invalidateQueries({ queryKey: ["my_time_fixes"] });
    },
    onError: (e: Error) => setError(e.message),
  });
  const cancel = useMutation({
    mutationFn: async (id: bigint) => ok(await api!.cancel_time_fix(id)),
    onSettled: () => qc.invalidateQueries({ queryKey: ["my_time_fixes"] }),
  });
  if (!my.in_directory || my.places.length === 0) return null;
  return (
    <section id="fix" aria-labelledby="fix-title" className="space-y-3">
      <h2 id="fix-title" className="text-lg font-semibold">
        {t("fix.title")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("fix.body")}</p>
      <form
        className="grid gap-3 sm:grid-cols-2"
        onSubmit={(e) => {
          e.preventDefault();
          setMsg("");
          send.mutate();
        }}
      >
        <label className="flex min-w-0 flex-col gap-1 text-sm sm:col-span-2">
          {t("fix.which")}
          <select className={input} value={which} onChange={(e) => pick(e.target.value)}>
            <option value="missed">{t("fix.missedShift")}</option>
            {my.recent.map((r) => (
              <option key={r.id.toString()} value={r.id.toString()}>
                {placeName(r.place_id)} · {span(r.started_at_ns, r.ended_at_ns, t("fix.open"))}
                {r.auto_closed ? ` · ${t("auto.badge")}` : ""}
              </option>
            ))}
          </select>
        </label>
        {which === "missed" && my.places.length > 1 && (
          <label className="flex min-w-0 flex-col gap-1 text-sm sm:col-span-2">
            {t("fix.job")}
            <select className={input} value={job} onChange={(e) => setJob(e.target.value)}>
              {my.places.map((p) => (
                <option key={p.job_id.toString()} value={p.job_id.toString()}>
                  {placeName(p.place_id)}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="flex flex-col gap-1 text-sm">
          {t("fix.start")}
          <input type="datetime-local" className={input} value={start} onChange={(e) => setStart(e.target.value)} required={which === "missed"} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("fix.end")}
          <input type="datetime-local" className={input} value={end} onChange={(e) => setEnd(e.target.value)} />
          <span className="text-xs text-slate-500">{t("fix.endNote")}</span>
        </label>
        <label className="flex min-w-0 flex-col gap-1 text-sm sm:col-span-2">
          {t("fix.reason")}
          <input className={input} value={reason} onChange={(e) => setReason(e.target.value)} required />
          <span className="text-xs text-slate-500">{t("fix.reasonNote")}</span>
        </label>
        <div className="sm:col-span-2">
          <button type="submit" className={button} disabled={send.isPending}>
            {t("fix.send")}
          </button>
        </div>
      </form>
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
      {fixes.data && fixes.data.length > 0 && (
        <div>
          <h3 className="font-semibold">{t("fix.mine")}</h3>
          <ul className="divide-y divide-slate-200 text-sm dark:divide-slate-800">
            {fixes.data.map((f) => (
              <li key={f.id.toString()} className="flex flex-wrap items-center justify-between gap-2 py-2">
                <span>
                  {span(f.start_ns, f.end_ns, t("fix.open"))} · <strong>{t(STATUS[f.status])}</strong>
                  {f.note && <span className="block text-slate-600 dark:text-slate-400">{f.note}</span>}
                </span>
                {f.status === TimeFixStatus.Pending && (
                  <button type="button" className={plain} onClick={() => cancel.mutate(f.id)}>
                    {t("fix.cancel")}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

/** Fixes waiting on a manager, with Approve and Send back (a note is required). */
export function FixApprovals({ fixes, nodes, onDecide }: { fixes: TimeFixView[]; nodes: readonly NodeView[]; onDecide: (id: bigint, approve: boolean, note?: string) => Promise<unknown> }) {
  const { t } = useT();
  const [back, setBack] = useState<bigint>();
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const placeName = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? "";
  const run = (f: () => Promise<unknown>) =>
    f()
      .then(() => {
        setBack(undefined);
        setNote("");
        setError("");
      })
      .catch((e: Error) => setError(e.message));
  return (
    <section aria-labelledby="fixes-title" className="space-y-2">
      <h2 id="fixes-title" className="text-lg font-semibold">
        {t("fix.toApprove")}
      </h2>
      {fixes.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("fix.nothing")}</p>}
      <ul className="space-y-2">
        {fixes.map((f) => (
          <li key={f.id.toString()} className="space-y-2 rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
            <p className="font-semibold">
              {f.person_name} · {placeName(f.place_id)}
            </p>
            {f.entry_id !== undefined && <p className="text-slate-600 dark:text-slate-400">{t("fix.was", { times: span(f.was_start_ns, f.was_end_ns, t("fix.open")) })}</p>}
            <p>{t("fix.asks", { times: span(f.start_ns ?? f.was_start_ns, f.end_ns ?? f.was_end_ns, t("fix.open")) })}</p>
            <p className="italic">“{f.reason}”</p>
            {back === f.id ? (
              <div className="flex flex-wrap items-end gap-2">
                <label className="flex flex-1 flex-col gap-1">
                  {t("fix.backNote")}
                  <input className={input} value={note} onChange={(e) => setNote(e.target.value)} />
                </label>
                <button type="button" className={plain} disabled={!note.trim()} onClick={() => run(() => onDecide(f.id, false, note.trim()))}>
                  {t("fix.sendBack")}
                </button>
              </div>
            ) : (
              <div className="flex flex-wrap gap-2">
                <button type="button" className={button} onClick={() => run(() => onDecide(f.id, true))}>
                  {t("fix.approve")}
                </button>
                <button type="button" className={plain} onClick={() => setBack(f.id)}>
                  {t("fix.sendBack")}
                </button>
              </div>
            )}
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
    </section>
  );
}
