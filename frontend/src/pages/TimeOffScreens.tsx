// Asking for time off (#396; decision 0046 Q4, mockup board 51). A person asks
// their manager for days off; the manager, HR or the owner approves or sends it
// back with a reason. Approved vacation and sick days go into payroll time off
// for the pay periods they fall in (weekdays only); unpaid days are only recorded.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { TimeOffRequestKind, TimeOffRequestStatus, type TimeOffRequestView } from "../bindings/organization/organization";
import { useT, type MessageKey } from "../i18n";

const input = "min-h-11 rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-12 rounded-xl bg-teal-600 px-4 font-semibold text-white hover:bg-teal-700 disabled:opacity-60";

export const KIND: Record<TimeOffRequestKind, MessageKey> = {
  [TimeOffRequestKind.Vacation]: "timeOff.kind.vacation",
  [TimeOffRequestKind.Sick]: "timeOff.kind.sick",
  [TimeOffRequestKind.Unpaid]: "timeOff.kind.unpaid",
};

export const STATUS: Record<TimeOffRequestStatus, [MessageKey, string]> = {
  [TimeOffRequestStatus.Waiting]: ["timeOff.status.waiting", "bg-amber-100 text-amber-900 dark:bg-amber-900 dark:text-amber-100"],
  [TimeOffRequestStatus.Approved]: ["timeOff.status.approved", "bg-green-100 text-green-900 dark:bg-green-900 dark:text-green-100"],
  [TimeOffRequestStatus.SentBack]: ["timeOff.status.sentBack", "bg-red-100 text-red-900 dark:bg-red-900 dark:text-red-100"],
  [TimeOffRequestStatus.Cancelled]: ["timeOff.status.cancelled", "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"],
};

/** "8 h" or "7.5 h" from minutes. */
export function hoursText(minutes: number): string {
  const h = Math.round((minutes / 60) * 100) / 100;
  return `${h} h`;
}

/** The Time screen's time-off part: the person's own requests, and what they may decide. */
export function TimeOffSection({ inDirectory }: { inDirectory: boolean }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const ref = useRef<HTMLDivElement>(null);
  const mine = useQuery({ queryKey: ["my_time_off_requests", principal], enabled: !!api && inDirectory, queryFn: async () => ok(await api!.my_time_off_requests()) });
  const toDecide = useQuery({ queryKey: ["time_off_requests_to_decide", principal], enabled: !!api, queryFn: async () => ok(await api!.time_off_requests_to_decide()) });
  const refresh = () => qc.invalidateQueries({ predicate: (q) => ["my_time_off_requests", "time_off_requests_to_decide", "tasks"].includes(q.queryKey[0] as string) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSettled: refresh });
  // A task links here (/time?tab=time-off): bring the section into view.
  useEffect(() => {
    if (new URLSearchParams(window.location.search).get("tab") === "time-off") ref.current?.scrollIntoView?.({ block: "start" });
  }, []);
  return (
    <div ref={ref} id="time-off" className="space-y-8">
      {inDirectory && mine.data && (
        <MyTimeOff
          requests={mine.data}
          onAsk={(r) => m.mutateAsync(async () => ok(await api!.request_time_off(r)))}
          onCancel={(id) => m.mutateAsync(async () => ok(await api!.cancel_time_off_request(id)))}
        />
      )}
      {toDecide.data && toDecide.data.length > 0 && (
        <DecideTimeOff requests={toDecide.data} onDecide={(id, approve, reason) => m.mutateAsync(async () => ok(await api!.decide_time_off_request(id, approve, reason)))} />
      )}
    </div>
  );
}

export interface AskInput {
  first_day: string;
  last_day: string;
  kind: TimeOffRequestKind;
  minutes_per_day: number;
  note: string;
}

export function MyTimeOff({ requests, onAsk, onCancel }: { requests: readonly TimeOffRequestView[]; onAsk: (r: AskInput) => Promise<unknown>; onCancel: (id: bigint) => Promise<unknown> }) {
  const { t } = useT();
  const [asking, setAsking] = useState(false);
  return (
    <section aria-labelledby="my-time-off" className="space-y-3">
      <h2 id="my-time-off" className="text-lg font-semibold">
        {t("timeOff.title")}
      </h2>
      {requests.length === 0 && !asking && <p className="text-sm text-slate-600 dark:text-slate-400">{t("timeOff.none")}</p>}
      <ul className="space-y-2">
        {requests.map((r) => (
          <RequestRow key={String(r.id)} r={r} onCancel={onCancel} />
        ))}
      </ul>
      {asking ? (
        <AskForm onAsk={onAsk} onDone={() => setAsking(false)} />
      ) : (
        <button type="button" className={primary + " w-full sm:w-auto"} onClick={() => setAsking(true)}>
          {t("timeOff.ask")}
        </button>
      )}
    </section>
  );
}

function RequestRow({ r, onCancel }: { r: TimeOffRequestView; onCancel: (id: bigint) => Promise<unknown> }) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [label, tone] = STATUS[r.status];
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <span className="flex flex-col">
        <span className="font-medium">{t("timeOff.range", { first: r.first_day, last: r.last_day })}</span>
        <span className="text-sm text-slate-600 dark:text-slate-400">
          {t(KIND[r.kind])} · {t("timeOff.daysHours", { days: r.weekdays, hours: hoursText(r.minutes_per_day) })}
        </span>
        {r.reason && <span className="text-sm text-slate-700 dark:text-slate-300">{t("timeOff.reason", { name: r.decided_by_name ?? "", reason: r.reason })}</span>}
      </span>
      <span className="flex items-center gap-2">
        <span className={`rounded-full px-2 py-0.5 text-xs font-semibold ${tone}`}>{t(label)}</span>
        {r.status === TimeOffRequestStatus.Waiting && (
          <button
            type="button"
            disabled={busy}
            className={button}
            onClick={async () => {
              setBusy(true);
              try {
                await onCancel(r.id);
              } finally {
                setBusy(false);
              }
            }}
          >
            {t("timeOff.cancel")}
          </button>
        )}
      </span>
    </li>
  );
}

function AskForm({ onAsk, onDone }: { onAsk: (r: AskInput) => Promise<unknown>; onDone: () => void }) {
  const { t } = useT();
  const [first, setFirst] = useState("");
  const [last, setLast] = useState("");
  const [kind, setKind] = useState(TimeOffRequestKind.Vacation);
  const [hours, setHours] = useState("8");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(undefined);
    const h = Number(hours);
    if (!first || !Number.isFinite(h) || h <= 0) {
      setError(t("timeOff.fillIn"));
      return;
    }
    setBusy(true);
    try {
      await onAsk({ first_day: first, last_day: last || first, kind, minutes_per_day: Math.round(h * 60), note });
      onDone();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} aria-label={t("timeOff.ask")} className="space-y-3 rounded-xl border border-slate-200 p-4 dark:border-slate-800">
      <div className="flex flex-wrap gap-3">
        <label className="flex flex-col gap-1 text-sm">
          {t("timeOff.firstDay")}
          <input type="date" required className={input} value={first} onChange={(e) => setFirst(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("timeOff.lastDay")}
          <input type="date" className={input} value={last} min={first || undefined} onChange={(e) => setLast(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          {t("timeOff.hoursPerDay")}
          <input type="number" min="0.25" max="12" step="0.25" className={input + " w-24"} value={hours} onChange={(e) => setHours(e.target.value)} />
        </label>
      </div>
      <fieldset className="flex flex-wrap gap-2">
        <legend className="mb-1 text-sm">{t("timeOff.type")}</legend>
        {[TimeOffRequestKind.Vacation, TimeOffRequestKind.Sick, TimeOffRequestKind.Unpaid].map((k) => (
          <label key={k} className={`${button} flex cursor-pointer items-center gap-2 ${kind === k ? "border-teal-600 bg-teal-50 dark:bg-teal-950" : ""}`}>
            <input type="radio" name="time-off-kind" checked={kind === k} onChange={() => setKind(k)} />
            {t(KIND[k])}
          </label>
        ))}
      </fieldset>
      <label className="flex flex-col gap-1 text-sm">
        {t("timeOff.note")}
        <input className={input} maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("timeOff.howItWorks")}</p>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <button type="submit" disabled={busy} className={primary}>
          {t("timeOff.send")}
        </button>
        <button type="button" className={button} onClick={onDone}>
          {t("timeOff.cancel")}
        </button>
      </div>
    </form>
  );
}

export function DecideTimeOff({ requests, onDecide }: { requests: readonly TimeOffRequestView[]; onDecide: (id: bigint, approve: boolean, reason: string) => Promise<unknown> }) {
  const { t } = useT();
  return (
    <section aria-labelledby="decide-time-off" className="space-y-3">
      <h2 id="decide-time-off" className="text-lg font-semibold">
        {t("timeOff.toDecide")}
      </h2>
      {requests.map((r) => (
        <DecideCard key={String(r.id)} r={r} onDecide={onDecide} />
      ))}
    </section>
  );
}

function DecideCard({ r, onDecide }: { r: TimeOffRequestView; onDecide: (id: bigint, approve: boolean, reason: string) => Promise<unknown> }) {
  const { t } = useT();
  const [reason, setReason] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const act = async (approve: boolean) => {
    setError(undefined);
    if (!approve && !reason.trim()) {
      setError(t("timeOff.sayWhy"));
      return;
    }
    setBusy(true);
    try {
      await onDecide(r.id, approve, reason);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <article aria-label={t("timeOff.cardLabel", { name: r.person_name, first: r.first_day })} className="space-y-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <p className="font-medium">
        {r.person_name} · {t("timeOff.range", { first: r.first_day, last: r.last_day })}
      </p>
      <p className="text-sm">
        {t(KIND[r.kind])} · {t("timeOff.daysHours", { days: r.weekdays, hours: hoursText(r.minutes_per_day) })}
      </p>
      {r.note && <p className="text-sm text-slate-700 dark:text-slate-300">“{r.note}”</p>}
      <label className="flex flex-col gap-1 text-sm">
        {t("timeOff.reasonLabel")}
        <input className={input} maxLength={200} value={reason} onChange={(e) => setReason(e.target.value)} />
      </label>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <button type="button" disabled={busy} className={primary} onClick={() => act(true)}>
          {t("timeOff.approve")}
        </button>
        <button type="button" disabled={busy} className={button} onClick={() => act(false)}>
          {t("timeOff.sendBack")}
        </button>
      </div>
    </article>
  );
}
