// Clock in and out (#81; design doc module 6, decision 0014 cash tips, mockup
// board 5). Staff clock in for one of their jobs, tag the time with one tap and
// add cash tips at clock-out. Managers see who is clocked in, with clock-outs
// forgotten for 16 hours flagged, and fix them with a reason. A phone that is
// offline keeps the clock-in or clock-out and sends it with its own time later;
// the canister flags those entries.
import { UndoBar, type LastTap } from "../time/UndoBar";
import { FixApprovals, FixTime } from "../time/FixTime";
import { ClockRules } from "../time/ClockRules";
import { SchedulePlanner } from "../time/Schedule";
import { MyShiftsTab } from "../time/ShiftRequests";
import { ClockInButtons } from "../time/ClockInButtons";
import { CheckBadge } from "../time/CheckBadge";
import { ClockCheckSettings } from "../time/ClockCheckSettings";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  RoleKey,
  TagRuleScope,
  type ClockOutRequest,
  type ClockProof,
  type MyTimeView,
  type NodeView,
  type TagRuleView,
  type TimeEntryView,
  type TimeTag,
} from "../bindings/organization/organization";
import { useMe, useNodes } from "../shell/data";
import { dollars, parseDollars } from "./AdminPage";
import { TimeOffSection } from "./TimeOffScreens";
import { ApproveScreen, mondayOf, MyWeekScreen } from "./TimesheetScreens";
import { dateLocale, useT } from "../i18n";
import { Tabs } from "../nav/Tabs";
import { NodeKindKey } from "../bindings/organization/enums";
import { useTabParam } from "../nav/tabs";
import { useScope } from "../shell/Shell";
import { TimelineTab } from "../time/Timeline";
import { TeamHoursTab } from "../time/TeamHours";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const big = "w-full rounded-xl bg-teal-600 px-4 py-4 text-lg font-semibold text-white hover:bg-teal-700 disabled:opacity-60 sm:w-auto";

const NS_PER_MS = 1_000_000n;
const DAY_MS = 24 * 3600 * 1000;
export const nsOf = (ms: number): bigint => BigInt(Math.round(ms)) * NS_PER_MS;
export const msOf = (ns: bigint): number => Number(ns / NS_PER_MS);

/** "9:05 AM" in the place's time zone. */
export function clockText(ns: bigint, zone?: string): string {
  return new Date(msOf(ns)).toLocaleTimeString(dateLocale(), { hour: "numeric", minute: "2-digit", timeZone: zone });
}

/** "Fri, Dec 11" in the place's time zone. */
export function dayText(ns: bigint, zone?: string): string {
  return new Date(msOf(ns)).toLocaleDateString(dateLocale(), { weekday: "short", month: "short", day: "numeric", timeZone: zone });
}

/** Hours between two times, one decimal: "7.5 h". */
export function hoursText(start: bigint, end: bigint | undefined, nowMs: number): string {
  const ms = (end === undefined ? nowMs : msOf(end)) - msOf(start);
  return `${(Math.max(0, ms) / 3_600_000).toFixed(1)} h`;
}

const placeOf = (nodes: readonly NodeView[], id: bigint) => nodes.find((n) => n.id === id);

// ---------------------------------------------------------------- offline queue

const QUEUE = "bos.time.queue";
/** `who` is the principal that clocked, so on a shared device the next person never sends someone else's punches (#202). */
export type Queued = ({ kind: "in"; jobId: string; atMs: number } | { kind: "out"; req: Omit<ClockOutRequest, "device_time_ns" | "cash_tips_cents"> & { tips: string }; atMs: number }) & {
  who?: string;
};

/** The queued punches of `who`, oldest first. */
export const queueOf = (q: readonly Queued[], who: string | undefined) => q.filter((i) => who !== undefined && i.who === who);

export function loadQueue(): Queued[] {
  try {
    return JSON.parse(localStorage.getItem(QUEUE) ?? "[]") as Queued[];
  } catch {
    return [];
  }
}
function saveQueue(q: Queued[]) {
  if (q.length === 0) localStorage.removeItem(QUEUE);
  else localStorage.setItem(QUEUE, JSON.stringify(q));
}
/** A failure that means the phone could not reach the canister. */
export const isOffline = (e: unknown) => !navigator.onLine || e instanceof TypeError || /fetch|network/i.test(String((e as Error)?.message));

export type ClockActions = {
  /** With the place's check (#444) when it asks for one. */
  clockIn: (jobId: bigint, proof?: ClockProof) => Promise<unknown>;
  tag: (t: TimeTag) => Promise<unknown>;
  clockOut: (r: ClockOutRequest) => Promise<unknown>;
  /** The last clock-in or clock-out tapped on this screen, for Undo (#459). */
  lastTap?: LastTap;
  undo?: () => Promise<unknown>;
};

export function TimePage() {
  const { api, principal } = useAuth();
  const me = useMe();
  const roles = new Set((me.data?.grants ?? []).map((g) => g.role));
  const sees = [RoleKey.Owner, RoleKey.LocationManager, RoleKey.HrManager].some((r) => roles.has(r));
  const manages = [RoleKey.Owner, RoleKey.Admin].some((r) => roles.has(r));
  const nodes = useNodes(true);
  const [now] = useState(() => Date.now());
  const mine = useQuery({
    queryKey: ["my_time", principal],
    enabled: !!api,
    queryFn: async () => ok(await api!.my_time(nsOf(now - 7 * DAY_MS), nsOf(now + DAY_MS))),
  });
  const team = useQuery({ queryKey: ["clocked_in", principal], enabled: !!api && sees, queryFn: async () => ok(await api!.clocked_in()) });
  const rules = useQuery({ queryKey: ["time_tag_rules", principal], enabled: !!api && manages, queryFn: async () => ok(await api!.time_tag_rules()) });
  const checks = useQuery({ queryKey: ["clock_check_settings", principal], enabled: !!api && manages, queryFn: async () => ok(await api!.clock_check_settings()) });
  const approves = [RoleKey.Owner, RoleKey.LocationManager].some((r) => roles.has(r));
  const clockRules = useQuery({ queryKey: ["clock_rules", principal], enabled: !!api && manages, queryFn: async () => ok(await api!.clock_rules()) });
  const fixes = useQuery({ queryKey: ["time_fixes_to_approve", principal], enabled: !!api && approves, queryFn: async () => ok(await api!.time_fixes_to_approve()) });
  const [weeksBack, setWeeksBack] = useState(0);
  const weekStart = mondayOf(now, weeksBack);
  const week = useQuery({
    queryKey: ["my_timesheet_week", principal, weekStart],
    enabled: !!api && !!mine.data?.in_directory,
    queryFn: async () => ok(await api!.my_timesheet_week(weekStart)),
  });
  // An update call, so the hours on the approval cards come back certified.
  const toApprove = useQuery({ queryKey: ["timesheets_to_approve", principal], enabled: !!api && approves, queryFn: async () => ok(await api!.timesheets_to_approve()) });
  const { actions, queued, run } = useClock();
  const { t, tn } = useT();
  const plans = sees || manages;
  // Owners and admins rarely clock in: Team hours opens first for them (#535).
  const leads = [RoleKey.Owner, RoleKey.Admin].some((r) => roles.has(r));
  // Labor cost on Team hours: the roles that read the books (#547).
  const readsBooks = [RoleKey.Owner, RoleKey.FinanceController, RoleKey.Accountant, RoleKey.Cpa].some((r) => roles.has(r));
  const [tab, setTab] = useTabParam(plans ? (["clock", "shifts", "hours", "timeline", "schedule"] as const) : (["clock", "shifts", "timeline"] as const), leads ? "hours" : "clock");
  // Shift requests (#595): for people on the team list.
  const onTeam = !!mine.data?.in_directory;
  const scope = useScope();

  if (mine.isLoading || nodes.isLoading) return <p>{t("time.loading")}</p>;
  if (mine.error) return <p role="alert">{mine.error.message}</p>;
  return (
    <section className="max-w-3xl space-y-8">
      <h1 className="text-2xl font-semibold">{t("time.title")}</h1>
      {queued > 0 && (
        <p role="status" className="rounded-md bg-amber-50 p-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {tn("time.queued", queued)}
        </p>
      )}
      <Tabs
        label={t("time.title")}
        tabs={[
          ["clock", t("timeline.clockTab")],
          ...(onTeam ? [["shifts", t("shiftReq.tab")] as ["shifts", string]] : []),
          ...(plans ? [["hours", t("hours.tab")] as ["hours", string]] : []),
          ["timeline", t("timeline.tab")],
          ...(plans ? [["schedule", t("schedule.tab")] as ["schedule", string]] : []),
        ]}
        value={tab}
        onChange={setTab}
      />
      {tab === "hours" && api && <TeamHoursTab api={api} nodes={(nodes.data ?? []).filter((n) => n.kind !== NodeKindKey.Organization)} scope={sees ? scope : undefined} labor={readsBooks} />}
      {tab === "timeline" && api && <TimelineTab api={api} nodes={(nodes.data ?? []).filter((n) => n.kind !== NodeKindKey.Organization)} scope={sees ? scope : undefined} />}
      {tab === "schedule" && api && <SchedulePlanner api={api} nodes={nodes.data ?? []} />}
      {tab === "shifts" && api && onTeam && <MyShiftsTab api={api} places={mine.data!.places} nodes={nodes.data ?? []} nowMs={now} />}
      {tab === "clock" && (
        <>
          <MyClockScreen my={mine.data!} nodes={nodes.data ?? []} actions={actions} nowMs={now} />
          {week.data && (
            <MyWeekScreen week={week.data} nodes={nodes.data ?? []} weeksBack={weeksBack} onWeek={setWeeksBack} onSubmit={() => run(async () => ok(await api!.submit_timesheet(weekStart)))} />
          )}
          <FixTime my={mine.data!} nodes={nodes.data ?? []} />
          <TimeOffSection inDirectory={!!mine.data?.in_directory} />
          {approves && toApprove.data && (
            <ApproveScreen sheets={toApprove.data} nodes={nodes.data ?? []} onDecide={(id, approve, note) => run(async () => ok(await api!.decide_timesheet(id, approve, note)))} />
          )}
          {approves && fixes.data && (
            <FixApprovals
              fixes={fixes.data}
              nodes={nodes.data ?? []}
              onDecide={(id, approve, note) =>
                run(async () => {
                  ok(await api!.decide_time_fix(id, approve, note ?? null));
                  await fixes.refetch();
                })
              }
            />
          )}
          {sees && team.data && (
            <TeamNowScreen entries={team.data} nodes={nodes.data ?? []} nowMs={now} onFix={(id, start, end, reason) => run(async () => ok(await api!.fix_time_entry(id, start, end, reason)))} />
          )}
          {manages && rules.data && <TagRulesScreen rules={rules.data} nodes={nodes.data ?? []} onSet={(rule, required) => run(async () => ok(await api!.set_time_tag_rule(rule, required)))} />}
          {manages && checks.data && (
            <ClockCheckSettings
              settings={checks.data}
              nodes={nodes.data ?? []}
              onSet={(place, mode) =>
                run(async () => {
                  ok(await api!.set_clock_check(place, mode));
                  await checks.refetch();
                })
              }
            />
          )}
          {manages && clockRules.data && (
            <ClockRules
              rules={clockRules.data}
              nodes={nodes.data ?? []}
              onSave={async (r) => {
                ok(await api!.set_clock_rules(r));
                await clockRules.refetch();
              }}
            />
          )}
        </>
      )}
    </section>
  );
}

/** Clocking in and out, shared by Time and Today: punches made offline are kept
 * on the phone and sent, with the phone's times, once it is back online. */
export function useClock() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ predicate: (q) => ["my_time", "clocked_in", "time_tag_rules", "my_timesheet_week", "timesheets_to_approve"].includes(q.queryKey[0] as string) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSettled: refresh });
  const [queued, setQueued] = useState(queueOf(loadQueue(), principal).length);
  const [lastTap, setLastTap] = useState<LastTap>();

  // Send anything kept while offline, oldest first, with the phone's times.
  useEffect(() => {
    if (!api) return;
    const flush = async () => {
      // Only this person's punches; someone else's stay for when they sign in again.
      const all = loadQueue();
      const q = queueOf(all, principal);
      const others = all.filter((i) => !q.includes(i) && i.who !== undefined);
      while (q.length > 0) {
        const item = q[0];
        try {
          if (item.kind === "in") ok(await api.clock_in(BigInt(item.jobId), nsOf(item.atMs)));
          else ok(await api.clock_out({ ...item.req, cash_tips_cents: parseDollars(item.req.tips) ?? 0n, device_time_ns: nsOf(item.atMs) }));
        } catch (e) {
          if (isOffline(e)) break;
          // Refused (say, too old): drop it so the queue doesn't stick; the manager fixes it.
        }
        q.shift();
        saveQueue([...others, ...q]);
      }
      saveQueue([...others, ...q]);
      setQueued(q.length);
      void refresh();
    };
    void flush();
    window.addEventListener("online", flush);
    return () => window.removeEventListener("online", flush);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, principal]);

  const keep = (item: Queued) => {
    const q = [...loadQueue(), { ...item, who: principal }];
    saveQueue(q);
    setQueued(queueOf(q, principal).length);
  };
  const actions: ClockActions = {
    clockIn: (jobId, proof) =>
      m.mutateAsync(async () => {
        try {
          if (proof) ok(await api!.clock_in_checked({ job_id: jobId, proof }));
          else ok(await api!.clock_in(jobId, null));
          setLastTap({ kind: "in", atMs: Date.now() });
        } catch (e) {
          if (!isOffline(e)) throw e;
          keep({ kind: "in", jobId: jobId.toString(), atMs: Date.now() });
        }
      }),
    tag: (t) => m.mutateAsync(async () => ok(await api!.tag_time(t))),
    clockOut: (r) =>
      m.mutateAsync(async () => {
        try {
          ok(await api!.clock_out(r));
          setLastTap({ kind: "out", atMs: Date.now() });
        } catch (e) {
          if (!isOffline(e)) throw e;
          keep({ kind: "out", req: { tag: r.tag, note: r.note, tips: dollars(r.cash_tips_cents).replace(/[$,]/g, "") }, atMs: Date.now() });
        }
      }),
    lastTap,
    undo: () =>
      m.mutateAsync(async () => {
        setLastTap(undefined);
        ok(await api!.undo_punch());
      }),
  };

  return { actions, queued, run: (f: () => Promise<unknown>) => m.mutateAsync(f) };
}

export function MyClockScreen({ my, nodes, actions, nowMs }: { my: MyTimeView; nodes: readonly NodeView[]; actions: ClockActions; nowMs: number }) {
  const [project, setProject] = useState(my.open?.project ?? "");
  const [tips, setTips] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setError("");
    try {
      await f();
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  if (!my.in_directory) {
    return <p className="text-slate-600 dark:text-slate-400">{t("time.notInDirectory")}</p>;
  }
  const open = my.open;
  const openPlace = open && my.places.find((p) => p.job_id === open.job_id);
  const zoneOf = (id: bigint) => placeOf(nodes, id)?.time_zone;
  const nameOf = (id: bigint) => placeOf(nodes, id)?.name ?? `#${id}`;
  return (
    <div className="space-y-6">
      {actions.lastTap && actions.undo && <UndoBar tap={actions.lastTap} undo={actions.undo} />}
      {open ? (
        <div className="space-y-4 rounded-xl border border-teal-200 p-4 dark:border-teal-900">
          <p className="text-lg">
            {t("time.clockedInAt", { place: nameOf(open.place_id), time: clockText(open.started_at_ns, zoneOf(open.place_id)) })} · {hoursText(open.started_at_ns, undefined, nowMs)}
          </p>
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-col gap-1 text-sm">
              <span className="text-slate-600 dark:text-slate-400">{t("time.clientOrProject")}</span>
              <input className={input} value={project} onChange={(e) => setProject(e.target.value)} placeholder={t("time.projectPlaceholder")} />
            </label>
            <button type="button" className={button} disabled={busy || project.trim() === ""} onClick={() => run(() => actions.tag({ project: project.trim() }))}>
              {t("time.tag")}
            </button>
          </div>
          {openPlace?.tag_required && !open.project && !open.client_id && <p className="text-sm text-amber-700 dark:text-amber-400">{t("time.tagRequired")}</p>}
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-col gap-1 text-sm">
              <span className="text-slate-600 dark:text-slate-400">{t("time.cashTips")}</span>
              <input className={`${input} w-28`} inputMode="decimal" value={tips} onChange={(e) => setTips(e.target.value)} placeholder="$0" />
            </label>
            <label className="flex flex-1 flex-col gap-1 text-sm">
              <span className="text-slate-600 dark:text-slate-400">{t("time.note")}</span>
              <input className={input} value={note} onChange={(e) => setNote(e.target.value)} />
            </label>
          </div>
          <button
            type="button"
            className={big}
            disabled={busy}
            onClick={() => {
              const cents = tips.trim() === "" ? 0n : parseDollars(tips);
              if (cents === null || cents === undefined) {
                setError(t("time.tipsInvalid"));
                return;
              }
              void run(() => actions.clockOut({ tag: project.trim() ? { project: project.trim() } : {}, cash_tips_cents: cents, note: note.trim() || undefined }));
            }}
          >
            {t("time.clockOut")}
          </button>
        </div>
      ) : (
        <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap">
          {my.places.length === 0 && <p className="text-slate-600 dark:text-slate-400">{t("time.noJob")}</p>}
          <ClockInButtons my={my} placeName={nameOf} clockIn={actions.clockIn} busy={busy} run={run} big={big} />
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
      <div>
        <h2 className="text-lg font-semibold">{t("time.thisWeek")}</h2>
        {my.recent.length === 0 ? (
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("time.noTime")}</p>
        ) : (
          <ul className="mt-2 divide-y divide-slate-200 text-sm dark:divide-slate-800">
            {my.recent.map((e) => (
              <EntryRow key={e.id.toString()} e={e} zone={zoneOf(e.place_id)} place={nameOf(e.place_id)} nowMs={nowMs} />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function EntryRow({ e, zone, place, nowMs, who }: { e: TimeEntryView; zone?: string; place: string; nowMs: number; who?: boolean }) {
  const { t } = useT();
  return (
    <li className="flex flex-wrap justify-between gap-2 py-2">
      <span>
        {who && <strong>{e.person_name} · </strong>}
        {dayText(e.started_at_ns, zone)} · {clockText(e.started_at_ns, zone)}–{e.ended_at_ns === undefined ? t("time.now") : clockText(e.ended_at_ns, zone)} · {place}
        {e.project && ` · ${e.project}`}
        {e.offline && ` · ${t("time.sentLater")}`}
      </span>
      <span>
        {hoursText(e.started_at_ns, e.ended_at_ns, nowMs)}
        {e.cash_tips_cents > 0n && ` · ${t("time.tips", { amount: dollars(e.cash_tips_cents) })}`}
      </span>
    </li>
  );
}

/** "2026-12-11T17:00" for a datetime-local input, in the browser's zone. */
export function localInput(ns: bigint): string {
  const d = new Date(msOf(ns));
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function TeamNowScreen({
  entries,
  nodes,
  nowMs,
  onFix,
}: {
  entries: readonly TimeEntryView[];
  nodes: readonly NodeView[];
  nowMs: number;
  onFix: (id: bigint, start: bigint, end: bigint | null, reason: string) => Promise<unknown>;
}) {
  const [fixing, setFixing] = useState<TimeEntryView | null>(null);
  const [end, setEnd] = useState("");
  const [reason, setReason] = useState("");
  const [error, setError] = useState("");
  const forgotten = entries.filter((e) => e.forgotten).length;
  const { t, tn } = useT();
  return (
    <div>
      <h2 className="text-lg font-semibold">{t("time.clockedInNow")}</h2>
      {forgotten > 0 && (
        <p role="status" className="mt-1 text-sm text-amber-700 dark:text-amber-400">
          {tn("time.forgotten", forgotten)}
        </p>
      )}
      {entries.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("time.nobodyIn")}</p>
      ) : (
        <ul className="mt-2 divide-y divide-slate-200 text-sm dark:divide-slate-800">
          {entries.map((e) => (
            <li key={e.id.toString()} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <span>
                <strong>{e.person_name}</strong> · {placeOf(nodes, e.place_id)?.name} · {t("time.since", { time: clockText(e.started_at_ns, placeOf(nodes, e.place_id)?.time_zone) })} ·{" "}
                {hoursText(e.started_at_ns, undefined, nowMs)}
                {e.forgotten && <span className="ml-2 rounded bg-amber-100 px-1 text-amber-900 dark:bg-amber-900 dark:text-amber-100">{t("time.forgotBadge")}</span>}
                <CheckBadge entryId={e.id} check={e.check} newDevice={e.check_new_device} reason={e.check_reason} hasPhoto={e.has_photo} />
              </span>
              <button
                type="button"
                className={button}
                onClick={() => {
                  setFixing(e);
                  setEnd(localInput(e.started_at_ns + 8n * 3600n * 1_000_000_000n));
                  setReason(t("time.forgotReason"));
                }}
              >
                {t("time.fix")}
              </button>
            </li>
          ))}
        </ul>
      )}
      {fixing && (
        <form
          aria-label={t("time.fixForm")}
          className="mt-3 flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800"
          onSubmit={async (ev) => {
            ev.preventDefault();
            setError("");
            try {
              await onFix(fixing.id, fixing.started_at_ns, nsOf(new Date(end).getTime()), reason);
              setFixing(null);
            } catch (err) {
              setError((err as Error).message);
            }
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-slate-600 dark:text-slate-400">{t("time.clockOutFor", { name: fixing.person_name })}</span>
            <input type="datetime-local" className={input} required value={end} onChange={(e) => setEnd(e.target.value)} />
          </label>
          <label className="flex flex-1 flex-col gap-1 text-sm">
            <span className="text-slate-600 dark:text-slate-400">{t("time.reason")}</span>
            <input className={input} required value={reason} onChange={(e) => setReason(e.target.value)} />
          </label>
          <button type="submit" className={button}>
            {t("time.save")}
          </button>
          {error && (
            <p role="alert" className="w-full text-sm text-red-600">
              {error}
            </p>
          )}
        </form>
      )}
    </div>
  );
}

export function TagRulesScreen({ rules, nodes, onSet }: { rules: readonly TagRuleView[]; nodes: readonly NodeView[]; onSet: (r: TagRuleView, required: boolean) => Promise<unknown> }) {
  const places = nodes.filter((n) => n.parent_id !== undefined && !n.archived);
  const has = (id: bigint) => rules.some((r) => r.scope === TagRuleScope.Place && r.scope_id === id);
  const { t } = useT();
  return (
    <div>
      <h2 className="text-lg font-semibold">{t("time.tagRulesTitle")}</h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("time.tagRulesBody")}</p>
      <ul className="mt-2 space-y-1 text-sm">
        {places.map((n) => (
          <li key={n.id.toString()}>
            <label className="flex items-center gap-2">
              <input type="checkbox" checked={has(n.id)} onChange={(e) => void onSet({ scope: TagRuleScope.Place, scope_id: n.id }, e.target.checked)} />
              {n.name}
            </label>
          </li>
        ))}
      </ul>
    </div>
  );
}
