// The staff Today screen (#395; decision 0046 Q3, mockup board 51). One phone
// screen for what staff check most: clock in or out with one tap, the hours this
// week as bars, the next payday with an estimate that stays hidden until asked
// for, coming time off, and what is waiting for them. Everything links to the
// screen where it is done (decision 0037).
import { MyAnnouncementsCard } from "../people/MyAnnouncements";
import { MyTrainingCard } from "../people/MyTraining";
import { ClockInButtons } from "../time/ClockInButtons";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  TimeOffRequestStatus,
  type MyTimeView,
  type NodeView,
  type PayStubView,
  type TaskView,
  type TimeEntryView,
  type TimeOffRequestView,
  type TimesheetWeekView,
} from "../bindings/organization/organization";
import { realVault, type Vault } from "../people/Sensitive";
import type { SensitiveFields } from "../people/vault";
import { AppLink } from "../nav/AppLink";
import { useNodes } from "../shell/data";
import { dateLocale, useT } from "../i18n";
import { WorkSwitch, isTop } from "../home/WorkSwitch";
import { useRoles } from "../shell/Shell";
import { UndoBar } from "../time/UndoBar";
import { MyShifts, NearWork } from "../time/Schedule";
import { ClockCheckMode } from "../bindings/organization/enums";
import { clockText, hoursText as elapsedText, msOf, nsOf, useClock, type ClockActions } from "./TimePage";
import { KIND, STATUS } from "./TimeOffScreens";
import { minutesText, mondayOf } from "./TimesheetScreens";
import { groupReviewReminders, localToday } from "../tasks/reviewReminders";

const card = "space-y-3 rounded-2xl border border-slate-200 p-4 dark:border-slate-800";
const big = "min-h-14 w-full rounded-xl bg-teal-600 px-4 text-lg font-semibold text-white hover:bg-teal-700 disabled:opacity-60";
const quiet = "min-h-11 rounded-lg border border-slate-300 px-3 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const link = "text-sm font-medium text-teal-700 underline-offset-2 hover:underline dark:text-teal-400";

const DAY_MS = 24 * 3600 * 1000;
const WEEK_HOURS = 40;
const pad = (n: number) => String(n).padStart(2, "0");
/** Local calendar date, "2026-12-17". */
export const ymd = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
};
/** Days since 1970 for a "YYYY-MM-DD" date (UTC, so no clock changes). */
const dayNo = (date: string) => Math.round(Date.parse(`${date}T00:00:00Z`) / DAY_MS);
const dateOf = (day: number) => new Date(day * DAY_MS).toISOString().slice(0, 10);

/** Minutes worked on each day of the week, Monday first. Open entries run to now. */
export function minutesByDay(entries: readonly TimeEntryView[], nowMs: number): number[] {
  const days = [0, 0, 0, 0, 0, 0, 0];
  for (const e of entries) {
    const start = msOf(e.started_at_ns);
    const end = e.ended_at_ns === undefined ? nowMs : msOf(e.ended_at_ns);
    if (end <= start) continue;
    days[(new Date(start).getDay() + 6) % 7] += Math.round((end - start) / 60000);
  }
  return days;
}

export interface Payday {
  payDate: string;
  periodStart: string;
  periodEnd: string;
  /** Days in the pay period. */
  days: number;
  companyId: bigint;
}

/**
 * The next payday, worked out from the latest pay stub: the same period length
 * and the same gap between the period's end and payday, repeated until payday
 * is today or later. None before the first pay stub. Months of unequal length
 * make it a day off now and then, so the screen says "about".
 */
export function nextPayday(stubs: readonly PayStubView[], today: string): Payday | undefined {
  const last = [...stubs].sort((a, b) => (a.pay_date < b.pay_date ? 1 : -1))[0];
  if (!last) return undefined;
  const days = dayNo(last.period_end) - dayNo(last.period_start) + 1;
  const gap = dayNo(last.pay_date) - dayNo(last.period_end);
  if (!(days >= 1 && days <= 31) || gap < 0) return undefined;
  // Start from the stub's own period: its payday may still be ahead.
  let end = dayNo(last.period_end) - days;
  const now = dayNo(today);
  for (let i = 0; i < 400; i++) {
    end += days;
    if (end + gap >= now) return { payDate: dateOf(end + gap), periodStart: dateOf(end - days + 1), periodEnd: dateOf(end), days, companyId: last.company_id };
  }
  return undefined;
}

/** Pay before taxes for the period so far: hours × the hourly rate, or the salary's share of the year. */
export function estimateCents(f: SensitiveFields, minutes: number, periodDays: number): number | undefined {
  if (f.pay_cents === undefined) return undefined;
  if (f.pay_per === "year") return Math.round((f.pay_cents * periodDays) / 365);
  return Math.round((f.pay_cents * minutes) / 60);
}

const moneyText = (cents: number) => (cents / 100).toLocaleString("en-US", { style: "currency", currency: "USD" });
const dayText = (date: string, opts: Intl.DateTimeFormatOptions) => new Date(`${date}T12:00:00`).toLocaleDateString(dateLocale(), opts);

export function TodayPage({ vault = realVault }: { vault?: Vault }) {
  const { api, principal } = useAuth();
  const nodes = useNodes(true);
  const [now] = useState(() => Date.now());
  const { t } = useT();
  const today = ymd(now);
  const profile = useQuery({ queryKey: ["my_profile", principal], enabled: !!api, queryFn: async () => ok(await api!.my_profile()) });
  const mine = useQuery({ queryKey: ["my_time", principal], enabled: !!api, queryFn: async () => ok(await api!.my_time(nsOf(now - 7 * DAY_MS), nsOf(now + DAY_MS))) });
  const inDir = !!mine.data?.in_directory;
  const week = useQuery({ queryKey: ["my_timesheet_week", principal, mondayOf(now)], enabled: !!api && inDir, queryFn: async () => ok(await api!.my_timesheet_week(mondayOf(now))) });
  const stubs = useQuery({ queryKey: ["my_pay_stubs", principal], enabled: !!api && inDir, queryFn: async () => ok(await api!.my_pay_stubs()), retry: false });
  const off = useQuery({ queryKey: ["my_time_off_requests", principal], enabled: !!api && inDir, queryFn: async () => ok(await api!.my_time_off_requests()) });
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api, queryFn: async () => ok(await api!.task_inbox()), retry: false });
  const shifts = useQuery({ queryKey: ["my_schedule", principal], enabled: !!api && inDir, queryFn: async () => ok(await api!.my_schedule()), retry: false });
  const { actions, queued } = useClock();
  const roles = useRoles();

  if (mine.isLoading || nodes.isLoading) return <p>{t("time.loading")}</p>;
  if (mine.error) return <p role="alert">{mine.error.message}</p>;
  const person = profile.data?.person;
  const hour = new Date(now).getHours();
  const hello = hour < 12 ? "today.morning" : hour < 18 ? "today.afternoon" : "today.evening";
  return (
    <section className="space-y-4">
      <WorkSwitch side="mine" />
      <header>
        <p className="text-sm text-slate-600 dark:text-slate-400">{dayText(today, { weekday: "long", month: "short", day: "numeric" })}</p>
        <h1 className="text-2xl font-semibold">{person ? t(hello, { name: person.display_name.split(" ")[0] }) : t("menu.today")}</h1>
      </header>
      {queued > 0 && (
        <p role="status" className="rounded-md bg-amber-50 p-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {t("today.queued")}
        </p>
      )}
      {shifts.data && <MyShifts data={shifts.data} nodes={nodes.data ?? []} nowMs={now} />}
      {shifts.data && (
        <NearWork
          pins={shifts.data.pins}
          clockedIn={!!mine.data!.open}
          placeName={(id) => (nodes.data ?? []).find((n) => n.id === id)?.name ?? ""}
          onClockIn={(place) => {
            const p = mine.data!.places.find((x) => x.place_id === place);
            return p && p.check === ClockCheckMode.Off ? () => void actions.clockIn(p.job_id) : undefined;
          }}
        />
      )}
      <ClockCard my={mine.data!} nodes={nodes.data ?? []} actions={actions} nowMs={now} addJob={isTop(roles) && person ? `/admin/people?person=${person.id}` : undefined} />
      {inDir && week.data && <WeekCard week={week.data} nowMs={now} />}
      {inDir && stubs.data && api && person && <PaydayCard api={api} vault={vault} personId={person.id} stubs={stubs.data} nowMs={now} />}
      {inDir && off.data && <TimeOffCard requests={off.data} today={today} />}
      {api && <MyTrainingCard api={api} principal={principal} />}
      {api && <MyAnnouncementsCard api={api} principal={principal} />}
      {tasks.data && <ForYouCard tasks={tasks.data} />}
    </section>
  );
}

export function ClockCard({
  my,
  nodes,
  actions,
  nowMs,
  addJob,
}: {
  my: MyTimeView;
  nodes: readonly NodeView[];
  actions: ClockActions;
  nowMs: number;
  /** Owners and Global Admins with no job add their own on Team (#731): where to go. */
  addJob?: string;
}) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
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
  const place = (id: bigint) => nodes.find((n) => n.id === id);
  if (!my.in_directory)
    return (
      <div className={card}>
        <p className="text-slate-600 dark:text-slate-400">{t("time.notInDirectory")}</p>
      </div>
    );
  if (my.places.length === 0 && !my.open && addJob)
    return (
      <div className={card} aria-label={t("today.clock")} role="region">
        <p className="font-medium">{t("today.noJobTitle")}</p>
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("today.noJobWhy")}</p>
        <AppLink path={addJob} className={`${big} flex items-center justify-center`}>
          {t("today.addMyJob")}
        </AppLink>
      </div>
    );
  const open = my.open;
  const openPlace = open && my.places.find((p) => p.job_id === open.job_id);
  // A place that wants a client or project tag: clock out on Time, where it is asked for.
  const needsTag = !!openPlace?.tag_required && !open?.project && !open?.client_id;
  // Clocked out at the place's limit and not fixed yet (#460).
  const autoOut = !open && my.recent.find((r) => r.auto_closed && r.ended_at_ns !== undefined);
  return (
    <div className={card} aria-label={t("today.clock")} role="region">
      {actions.lastTap && actions.undo && <UndoBar tap={actions.lastTap} undo={actions.undo} />}
      {autoOut && (
        <div role="status" className="rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          <p>
            {t("auto.banner", {
              hours: Math.round(Number(autoOut.ended_at_ns! - autoOut.started_at_ns) / 3.6e12),
              time: clockText(autoOut.ended_at_ns!, place(autoOut.place_id)?.time_zone),
            })}
          </p>
          <AppLink path="/time" className="font-medium underline">
            {t("auto.fix")}
          </AppLink>
        </div>
      )}
      {open ? (
        <>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {t("time.clockedInAt", { place: place(open.place_id)?.name ?? "", time: clockText(open.started_at_ns, place(open.place_id)?.time_zone) })}
          </p>
          <p>
            <span className="block text-sm text-slate-600 dark:text-slate-400">{t("today.onClock")}</span>
            <span className="text-4xl font-semibold tabular-nums">{elapsedText(open.started_at_ns, undefined, nowMs)}</span>
          </p>
          {needsTag ? (
            <AppLink path="/time" className={`${big} flex items-center justify-center`}>
              {t("time.clockOut")}
            </AppLink>
          ) : (
            <button type="button" className={big} disabled={busy} onClick={() => run(() => actions.clockOut({ tag: {}, cash_tips_cents: 0n, note: undefined }))}>
              {t("time.clockOut")}
            </button>
          )}
          <AppLink path="/time" className={link}>
            {t("today.tipsOnTime")}
          </AppLink>
        </>
      ) : (
        <>
          <p className="text-slate-600 dark:text-slate-400">{t("today.notClockedIn")}</p>
          {my.places.length === 0 && <p className="text-slate-600 dark:text-slate-400">{t("time.noJob")}</p>}
          <ClockInButtons my={my} placeName={(id) => place(id)?.name ?? ""} clockIn={actions.clockIn} busy={busy} run={run} big={big} />
          {my.places.length > 0 && (
            <AppLink path="/time" className={link}>
              {t("today.fixTime")}
            </AppLink>
          )}
        </>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
      <p className="text-xs text-slate-500">{t("today.offline")}</p>
    </div>
  );
}

export function WeekCard({ week, nowMs }: { week: TimesheetWeekView; nowMs: number }) {
  const { t } = useT();
  const days = minutesByDay(week.entries, nowMs);
  const total = days.reduce((a, b) => a + b, 0);
  const todayIdx = dayNo(ymd(nowMs)) - dayNo(week.week_start);
  const top = Math.max(...days, 8 * 60);
  const names = days.map((_, i) => dayText(dateOf(dayNo(week.week_start) + i), { weekday: "short" }));
  const summary = days.map((m, i) => `${names[i]} ${minutesText(m)}`).join(", ");
  return (
    <div className={card}>
      <div className="flex items-baseline justify-between">
        <h2 className="font-semibold">{t("time.thisWeek")}</h2>
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("today.weekTotal", { hours: minutesText(total), limit: WEEK_HOURS })}</p>
      </div>
      <figure>
        <div role="img" aria-label={t("today.weekChart", { days: summary })} className="flex h-28 items-end gap-2">
          {days.map((m, i) => (
            <div key={i} className="flex flex-1 flex-col items-center gap-1">
              <div className={`w-full rounded-t ${i === todayIdx ? "bg-teal-700 dark:bg-teal-400" : "bg-teal-500/60 dark:bg-teal-700"}`} style={{ height: `${Math.round((m / top) * 88)}px` }} />
              <span className={`text-xs ${i === todayIdx ? "font-semibold" : "text-slate-600 dark:text-slate-400"}`}>{names[i]}</span>
            </div>
          ))}
        </div>
      </figure>
      {total >= (WEEK_HOURS - 8) * 60 && <p className="text-sm text-amber-700 dark:text-amber-400">{t("today.overtime", { limit: WEEK_HOURS })}</p>}
    </div>
  );
}

type PaydayApi = Pick<Api, "person_sensitive" | "sensitive_key" | "sensitive_public_key" | "my_time">;

export function PaydayCard({ api, vault, personId, stubs, nowMs }: { api: PaydayApi; vault: Vault; personId: bigint; stubs: readonly PayStubView[]; nowMs: number }) {
  const { t } = useT();
  const [show, setShow] = useState(false);
  const next = nextPayday(stubs, ymd(nowMs));
  // Opening the sealed pay rate is a logged view, so it waits for the tap.
  const estimate = useQuery({
    queryKey: ["sensitive_open", "today", String(personId), next?.periodStart],
    enabled: show && !!next,
    retry: false,
    queryFn: async () => {
      const p = next!;
      const rows = ok(await api.person_sensitive(personId));
      const row = rows.find((r) => r.company_id === p.companyId);
      if (!row?.self_ciphertext) return null;
      const { vetKey } = await vault.key(api, "me");
      const fields = await vault.open(vetKey as never, row.self_ciphertext);
      const from = Date.parse(`${p.periodStart}T00:00:00`);
      const time = ok(await api.my_time(nsOf(from), nsOf(Math.max(nowMs, from + 1))));
      const minutes = time.recent.reduce((a, e) => a + Math.max(0, Math.round(((e.ended_at_ns === undefined ? nowMs : msOf(e.ended_at_ns)) - msOf(e.started_at_ns)) / 60000)), 0);
      return estimateCents(fields, minutes, p.days) ?? null;
    },
  });
  return (
    <div className={card}>
      <h2 className="font-semibold">{t("today.payday")}</h2>
      {!next ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("today.paydayNone")}</p>
      ) : (
        <>
          <p className="text-xl font-semibold">{dayText(next.payDate, { weekday: "long", month: "short", day: "numeric" })}</p>
          {!show ? (
            <button type="button" className={quiet} onClick={() => setShow(true)}>
              {t("today.showEstimate")}
            </button>
          ) : estimate.isLoading ? (
            <p className="text-sm text-slate-500">{t("priv.loading")}</p>
          ) : estimate.isError ? (
            <p className="text-sm text-slate-500">{t("priv.loadFailed", { error: estimate.error.message })}</p>
          ) : estimate.data == null ? (
            <p className="text-sm text-slate-600 dark:text-slate-400">{t("today.noEstimate")}</p>
          ) : (
            <div className="flex items-center justify-between gap-2">
              <p className="text-2xl font-semibold tabular-nums">{t("today.estimate", { amount: moneyText(estimate.data) })}</p>
              <button type="button" className={quiet} onClick={() => setShow(false)}>
                {t("today.hide")}
              </button>
            </div>
          )}
          <p className="text-xs text-slate-500">{t("today.estimateNote")}</p>
        </>
      )}
      <AppLink path="/me" className={link}>
        {t("today.payStubs")}
      </AppLink>
    </div>
  );
}

export function TimeOffCard({ requests, today }: { requests: readonly TimeOffRequestView[]; today: string }) {
  const { t } = useT();
  const coming = requests
    .filter((r) => r.last_day >= today && (r.status === TimeOffRequestStatus.Waiting || r.status === TimeOffRequestStatus.Approved))
    .sort((a, b) => (a.first_day < b.first_day ? -1 : 1))
    .slice(0, 3);
  return (
    <div className={card}>
      <h2 className="font-semibold">{t("today.timeOff")}</h2>
      {coming.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("today.timeOffNone")}</p>
      ) : (
        <ul className="divide-y divide-slate-200 dark:divide-slate-800">
          {coming.map((r) => {
            const [label, tone] = STATUS[r.status];
            const range =
              r.first_day === r.last_day
                ? dayText(r.first_day, { month: "short", day: "numeric" })
                : `${dayText(r.first_day, { month: "short", day: "numeric" })} – ${dayText(r.last_day, { month: "short", day: "numeric" })}`;
            return (
              <li key={String(r.id)} className="flex items-center justify-between gap-2 py-2">
                <span className="flex flex-col">
                  <span className="font-medium">{range}</span>
                  <span className="text-sm text-slate-600 dark:text-slate-400">{t(KIND[r.kind])}</span>
                </span>
                <span className={`rounded-full px-2 py-0.5 text-xs font-semibold ${tone}`}>{t(label)}</span>
              </li>
            );
          })}
        </ul>
      )}
      <AppLink path="/time?tab=time-off" className={link}>
        {t("today.askTimeOff")}
      </AppLink>
    </div>
  );
}

export function ForYouCard({ tasks }: { tasks: readonly TaskView[] }) {
  const { t } = useT();
  return (
    <div className={card}>
      <h2 className="font-semibold">{t("today.forYou")}</h2>
      {tasks.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("today.nothingForYou")}</p>
      ) : (
        <ul className="divide-y divide-slate-200 dark:divide-slate-800">
          {groupReviewReminders(tasks, localToday())
            .slice(0, 3)
            .map((x) => (
              <li key={x.key}>
                <AppLink path={x.path ?? "/home/needs-you"} className="flex min-h-11 items-center justify-between gap-2 py-2">
                  <span>
                    {x.title}
                    {x.late && <span className="ml-2 text-xs font-semibold text-red-700 dark:text-red-400">{t("today.late")}</span>}
                  </span>
                  <span aria-hidden="true">›</span>
                </AppLink>
              </li>
            ))}
        </ul>
      )}
      <AppLink path="/home/needs-you" className={link}>
        {t("today.allTasks")}
      </AppLink>
    </div>
  );
}
