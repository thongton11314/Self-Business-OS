// Weekly timesheets and approval (#82; design doc "Suggested approval limits",
// mockup board 2). Staff see their week and submit it; managers approve or send
// back each sheet with a note. More than 10 hours of overtime goes to the owner.
// Nobody approves their own time (the canister refuses it).
import { useState } from "react";
import { TimesheetStatus, type NodeView, type TimesheetDetailView, type TimesheetWeekView } from "../bindings/organization/organization";
import { clockText, dayText } from "./TimePage";
import { longDate, useT, type MessageKey } from "../i18n";

const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-semibold text-white hover:bg-teal-700 disabled:opacity-60";
const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";

const pad = (n: number) => String(n).padStart(2, "0");
const ymd = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** The Monday (YYYY-MM-DD, local) of the week `weeksBack` weeks before `nowMs`. */
export function mondayOf(nowMs: number, weeksBack = 0): string {
  const d = new Date(nowMs);
  d.setHours(12, 0, 0, 0);
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7) - 7 * weeksBack);
  return ymd(d);
}

/** 125 minutes → "2h 05m". */
export function minutesText(m: bigint | number): string {
  const n = Number(m);
  return `${Math.floor(n / 60)}h ${pad(n % 60)}m`;
}

const statusText: Record<TimesheetStatus, MessageKey> = {
  [TimesheetStatus.Submitted]: "timesheet.status.submitted",
  [TimesheetStatus.Approved]: "timesheet.status.approved",
  [TimesheetStatus.SentBack]: "timesheet.status.sentBack",
};

const placeName = (nodes: readonly NodeView[], id: bigint) => nodes.find((n) => n.id === id)?.name ?? `#${id}`;
const zoneOf = (nodes: readonly NodeView[], id: bigint) => nodes.find((n) => n.id === id)?.time_zone;

export function MyWeekScreen({
  week,
  nodes,
  weeksBack,
  onWeek,
  onSubmit,
}: {
  week: TimesheetWeekView;
  nodes: readonly NodeView[];
  weeksBack: number;
  onWeek: (weeksBack: number) => void;
  onSubmit: () => Promise<unknown>;
}) {
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  const open = week.entries.some((e) => e.ended_at_ns === undefined);
  const pending = week.entries.length > 0 && (week.sheets.length === 0 || week.sheets.some((s) => s.status === TimesheetStatus.SentBack));
  const submit = async () => {
    setError(undefined);
    setBusy(true);
    try {
      await onSubmit();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-labelledby="my-week" className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <h2 id="my-week" className="text-lg font-semibold">
          {t("timesheet.myWeek", { date: longDate(week.week_start) })}
        </h2>
        <button className={button} onClick={() => onWeek(weeksBack + 1)}>
          {t("timesheet.earlier")}
        </button>
        <button className={button} disabled={weeksBack === 0} onClick={() => onWeek(weeksBack - 1)}>
          {t("timesheet.later")}
        </button>
      </div>
      <p className="text-sm">
        {t("timesheet.total", { time: minutesText(week.minutes) })}
        {week.overtime_minutes > 0n && <span className="ml-2 font-medium text-amber-700 dark:text-amber-300">{t("timesheet.overtime", { time: minutesText(week.overtime_minutes) })}</span>}
      </p>
      {week.sheets.map((s) => (
        <p key={String(s.id)} className="text-sm">
          {placeName(nodes, s.place_id)}: <strong>{t(statusText[s.status])}</strong>
          {s.needs_owner && s.status === TimesheetStatus.Submitted && t("timesheet.ownerApproves")}
          {s.note && <span className="block text-slate-600 dark:text-slate-400">{t("timesheet.note", { note: s.note })}</span>}
        </p>
      ))}
      {week.entries.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("timesheet.noTime")}</p>
      ) : (
        <ul className="divide-y divide-slate-200 text-sm dark:divide-slate-800">
          {week.entries.map((e) => {
            const zone = zoneOf(nodes, e.place_id);
            return (
              <li key={String(e.id)} className="py-1">
                {dayText(e.started_at_ns, zone)} {clockText(e.started_at_ns, zone)}–{e.ended_at_ns !== undefined ? clockText(e.ended_at_ns, zone) : t("time.now")} · {placeName(nodes, e.place_id)}
                {e.project && ` · ${e.project}`}
              </li>
            );
          })}
        </ul>
      )}
      {pending && (
        <div className="space-y-1">
          <button className={primary} disabled={busy || open} onClick={submit}>
            {t("timesheet.submit")}
          </button>
          {open && <p className="text-sm text-slate-600 dark:text-slate-400">{t("timesheet.clockOutFirst")}</p>}
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </section>
  );
}

export function ApproveScreen({
  sheets,
  nodes,
  onDecide,
}: {
  sheets: readonly TimesheetDetailView[];
  nodes: readonly NodeView[];
  onDecide: (id: bigint, approve: boolean, note: string) => Promise<unknown>;
}) {
  const { t } = useT();
  return (
    <section aria-labelledby="approve-time" className="space-y-3">
      <h2 id="approve-time" className="text-lg font-semibold">
        {t("timesheet.toApprove")}
      </h2>
      {sheets.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("timesheet.nothing")}</p>
      ) : (
        sheets.map((d) => <SheetCard key={String(d.sheet.id)} d={d} nodes={nodes} onDecide={onDecide} />)
      )}
    </section>
  );
}

function SheetCard({ d, nodes, onDecide }: { d: TimesheetDetailView; nodes: readonly NodeView[]; onDecide: (id: bigint, approve: boolean, note: string) => Promise<unknown> }) {
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const s = d.sheet;
  const { t } = useT();
  const zone = zoneOf(nodes, s.place_id);
  const act = async (approve: boolean) => {
    setError(undefined);
    if (!approve && !note.trim()) {
      setError(t("timesheet.sayWhy"));
      return;
    }
    setBusy(true);
    try {
      await onDecide(s.id, approve, note);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <article aria-label={t("timesheet.cardLabel", { name: s.person_name, date: longDate(s.week_start) })} className="space-y-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <p className="font-medium">
        {s.person_name} · {placeName(nodes, s.place_id)} · {t("timesheet.weekOf", { date: longDate(s.week_start) })}
      </p>
      <p className="text-sm">
        {t("timesheet.here", { time: minutesText(s.minutes) })}
        {s.overtime_minutes > 0n && <span className="ml-2 font-medium text-amber-700 dark:text-amber-300">{t("timesheet.overtimeWeek", { time: minutesText(s.overtime_minutes) })}</span>}
        {s.needs_owner && <span className="ml-2 rounded bg-amber-100 px-1 text-amber-900 dark:bg-amber-900 dark:text-amber-100">{t("timesheet.ownerBadge")}</span>}
      </p>
      <ul className="text-sm text-slate-700 dark:text-slate-300">
        {d.entries.map((e) => (
          <li key={String(e.id)}>
            {dayText(e.started_at_ns, zone)} {clockText(e.started_at_ns, zone)}–{e.ended_at_ns !== undefined ? clockText(e.ended_at_ns, zone) : t("time.now")}
            {e.project && ` · ${e.project}`}
            {e.offline && ` · ${t("timesheet.offline")}`}
            {e.note && ` · ${e.note}`}
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-center gap-2">
        <button className={primary} disabled={busy} onClick={() => act(true)}>
          {t("timesheet.approve")}
        </button>
        <input
          className={input}
          aria-label={t("timesheet.noteFor", { name: s.person_name })}
          placeholder={t("timesheet.notePlaceholder")}
          value={note}
          maxLength={300}
          onChange={(e) => setNote(e.target.value)}
        />
        <button className={button} disabled={busy} onClick={() => act(false)}>
          {t("timesheet.sendBack")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </article>
  );
}
