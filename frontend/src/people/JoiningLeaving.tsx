// People › Joining and leaving (#590; decision 0075; mockup boards 89 to 91).
// Everyone starting or leaving, how far along each is and whom the next step
// waits on; open a row for that person's steps in order. The canister's
// `joining_leaving` lays the steps out from what the app already records
// (hire request, invite, sign-in, confirmed email, checklists, access dates)
// and decides who sees whom. Checklist items are ticked, reviewed and skipped
// here with the same calls as the person's page (#591); a leaver's access can
// be ended now; other steps link to where they are acted on. Checklist
// templates per job title are edited from here too.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { JoinLeaveStep, JoinLeaveView } from "../bindings/organization/organization";
import { JoinLeaveStatus, StepState, WaitsOn } from "../bindings/organization/enums";
import { useAuth } from "../auth/auth";
import { AppLink } from "../nav/AppLink";
import { formatDateTime, shortDate, useT, type MessageKey } from "../i18n";
import { StatusChip, type Tone } from "../ui/StatusChip";
import { RowActions } from "../ui/RowActions";
import { HandBackActions } from "./HeldItems";
import { Button, FIELD } from "../ui/controls";
import { ChecklistTemplates, type TemplateApi } from "./ChecklistTemplates";

export type JoinApi = Pick<Api, "joining_leaving" | "set_hr_task" | "review_hr_task" | "skip_hr_task" | "end_access_now" | "close_holding">;

const button = "min-h-11 rounded-md border border-slate-300 px-3 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const DAY_MS = 86_400_000;
type T = ReturnType<typeof useT>["t"];

type Filter = "open" | "stuck" | "finished";

/** A row's key in the address and the list. */
export function rowKey(p: JoinLeaveView): string {
  return p.leaving ? `leave-${p.person_id ?? 0n}` : `hire-${p.hire_id ?? 0n}`;
}

export function finished(p: JoinLeaveView): boolean {
  return p.status === JoinLeaveStatus.Done || p.status === JoinLeaveStatus.Cancelled;
}

export function filterRows(rows: readonly JoinLeaveView[], f: Filter, place: string): JoinLeaveView[] {
  return rows.filter((p) => {
    if (place && String(p.place_id) !== place) return false;
    if (f === "finished") return finished(p);
    if (f === "stuck") return p.status === JoinLeaveStatus.Stuck;
    return !finished(p);
  });
}

/** Today as YYYY-MM-DD in the browser's calendar. */
function isoDay(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** The four counts at the top of board 89. */
export function tiles(rows: readonly JoinLeaveView[], nowMs: number) {
  const today = isoDay(nowMs);
  const soon = isoDay(nowMs + 14 * DAY_MS);
  const open = rows.filter((p) => !finished(p));
  return {
    starting: open.filter((p) => !p.leaving && p.date >= today && p.date <= soon).length,
    leaving: open.filter((p) => p.leaving).length,
    stuck: open.filter((p) => p.status === JoinLeaveStatus.Stuck).length,
    finished: rows.filter((p) => p.status === JoinLeaveStatus.Done).length,
  };
}

const STEP_TONE: Record<StepState, string> = {
  [StepState.Done]: "bg-teal-600",
  [StepState.Waiting]: "bg-amber-500",
  [StepState.Late]: "bg-rose-600",
  [StepState.Scheduled]: "bg-sky-400",
  [StepState.NotStarted]: "bg-slate-200 dark:bg-slate-700",
  [StepState.Skipped]: "bg-slate-300 dark:bg-slate-600",
};

const STATE_WORD: Record<StepState, MessageKey> = {
  [StepState.Done]: "join.legend.done",
  [StepState.Waiting]: "join.legend.waiting",
  [StepState.Late]: "join.legend.late",
  [StepState.Scheduled]: "join.legend.scheduled",
  [StepState.NotStarted]: "join.legend.notStarted",
  [StepState.Skipped]: "join.legend.skipped",
};

const WHO: Record<WaitsOn, MessageKey> = {
  [WaitsOn.Person]: "join.who.person",
  [WaitsOn.Manager]: "join.who.manager",
  [WaitsOn.Hr]: "join.who.hr",
  [WaitsOn.Owner]: "join.who.owner",
  [WaitsOn.App]: "join.who.app",
};

const STEP_TITLE: Record<string, MessageKey> = {
  hire_requested: "join.step.hireRequested",
  hire_approved: "join.step.hireApproved",
  invite_sent: "join.step.inviteSent",
  invite_opened: "join.step.inviteOpened",
  let_in: "join.step.letIn",
  email_confirmed: "join.step.emailConfirmed",
  access_starts: "join.step.accessStarts",
  last_day: "join.step.lastDay",
  invites_cancelled: "join.step.invitesCancelled",
  access_ends: "join.step.accessEnds",
  roles_left: "join.step.rolesLeft",
  payroll_id: "join.step.payrollId",
  first_clock_in: "join.step.firstClockIn",
  shifts_removed: "join.step.shiftsRemoved",
  last_timesheet: "join.step.lastTimesheet",
  items_handed: "join.step.itemsHanded",
  license: "join.step.license",
  documents: "join.step.documents",
};

const OUTCOME: Record<string, MessageKey> = {
  returned: "hold.status.returned",
  not_returned: "hold.status.notReturned",
  written_off: "hold.status.writtenOff",
};

const RULE: Record<string, MessageKey> = {
  tx_resigned: "join.rule.txResigned",
  tx_let_go: "join.rule.txLetGo",
  tx_unsure: "join.rule.txUnsure",
  check_state: "join.rule.checkState",
};

function Segments({ p, wide = false }: { p: JoinLeaveView; wide?: boolean }) {
  return (
    <span aria-hidden="true" className={`flex gap-0.5 ${wide ? "w-full" : "w-40"}`}>
      {p.steps.map((s, i) => (
        <span key={i} className={`h-2 flex-1 rounded-sm ${STEP_TONE[s.state]}`} />
      ))}
    </span>
  );
}

function Mark({ state }: { state: StepState }) {
  const base = "inline-flex h-7 w-7 flex-none items-center justify-center rounded-full text-xs font-bold";
  if (state === StepState.Done)
    return (
      <span aria-hidden="true" className={`${base} bg-teal-600 text-white`}>
        ✓
      </span>
    );
  if (state === StepState.Late)
    return (
      <span aria-hidden="true" className={`${base} border-2 border-rose-600 bg-rose-50 text-rose-800 dark:bg-rose-950 dark:text-rose-300`}>
        !
      </span>
    );
  if (state === StepState.Waiting)
    return (
      <span aria-hidden="true" className={`${base} border-2 border-amber-500 bg-amber-50 text-amber-800 dark:bg-amber-950 dark:text-amber-300`}>
        …
      </span>
    );
  if (state === StepState.Scheduled)
    return (
      <span aria-hidden="true" className={`${base} border-2 border-sky-400 bg-sky-50 text-sky-800 dark:bg-sky-950 dark:text-sky-300`}>
        ◷
      </span>
    );
  return <span aria-hidden="true" className={`${base} border-2 border-slate-400`} />;
}

function stepTitle(s: JoinLeaveStep, t: T): string {
  if (s.key === "checklist") return s.item ?? "";
  if (s.key === "hand_back") return t("join.step.handBack", { item: s.item ?? "" });
  const k = STEP_TITLE[s.key];
  return k ? t(k) : s.key;
}

/** Who a step waits on, by name when one person. */
function whoText(s: JoinLeaveStep, t: T): string {
  return s.who ?? t(WHO[s.waits_on]);
}

function statusChip(p: JoinLeaveView, t: T): { text: string; tone: Tone } {
  const next = p.next !== undefined ? p.steps[p.next] : undefined;
  switch (p.status) {
    case JoinLeaveStatus.Stuck:
      return { text: t("join.status.stuck"), tone: "bad" };
    case JoinLeaveStatus.Waiting:
      return { text: next ? t("join.status.waitingOn", { who: whoText(next, t) }) : t("join.status.onTrack"), tone: "wait" };
    case JoinLeaveStatus.OnTrack:
      return { text: t("join.status.onTrack"), tone: "neutral" };
    case JoinLeaveStatus.Done:
      return { text: t("join.status.done"), tone: "good" };
    default:
      return { text: t("join.status.cancelled"), tone: "neutral" };
  }
}

function dateText(p: JoinLeaveView, nowMs: number, t: T): string {
  const past = p.date < isoDay(nowMs);
  const date = shortDate(p.date);
  if (p.leaving) return t(past ? "join.left" : "join.lastDay", { date });
  return t(past ? "join.started" : "join.starts", { date });
}

const doneCount = (p: JoinLeaveView) => p.steps.filter((s) => s.state === StepState.Done).length;

function Table({ rows, title, nowMs, onOpen }: { rows: readonly JoinLeaveView[]; title: string; nowMs: number; onOpen: (p: JoinLeaveView) => void }) {
  const { t } = useT();
  return (
    <section className={`${card} space-y-2 p-0`} aria-label={title}>
      <h2 className="px-4 pt-4 font-semibold">
        {title} <StatusChip>{String(rows.length)}</StatusChip>
      </h2>
      <div className="overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr className="border-b border-slate-200 text-left text-xs text-slate-600 dark:border-slate-800 dark:text-slate-400">
              <th className="px-4 py-2 font-semibold">{t("join.col.person")}</th>
              <th className="px-4 py-2 font-semibold">{t("join.col.date")}</th>
              <th className="px-4 py-2 font-semibold">{t("join.col.progress")}</th>
              <th className="px-4 py-2 font-semibold">{t("join.col.next")}</th>
              <th className="px-4 py-2 font-semibold">{t("join.col.status")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((p) => {
              const next = p.next !== undefined ? p.steps[p.next] : undefined;
              const chip = statusChip(p, t);
              return (
                <tr key={rowKey(p)} className="border-b border-slate-100 last:border-0 dark:border-slate-900">
                  <td className="px-4 py-3">
                    <button type="button" className="min-h-11 text-left font-semibold text-teal-800 underline-offset-2 hover:underline dark:text-teal-300" onClick={() => onOpen(p)}>
                      {p.name}
                    </button>
                    <div className="text-xs text-slate-600 dark:text-slate-400">{[p.job_title, p.place].filter(Boolean).join(" · ")}</div>
                  </td>
                  <td className="whitespace-nowrap px-4 py-3">{dateText(p, nowMs, t)}</td>
                  <td className="px-4 py-3">
                    <span className="flex items-center gap-2">
                      <Segments p={p} />
                      <span className="whitespace-nowrap text-xs text-slate-600 dark:text-slate-400">{t("join.progress", { done: doneCount(p), total: p.steps.length })}</span>
                    </span>
                  </td>
                  <td className="px-4 py-3">
                    {next ? (
                      <>
                        <div>{stepTitle(next, t)}</div>
                        <div className="text-xs text-slate-600 dark:text-slate-400">{whoText(next, t)}</div>
                      </>
                    ) : (
                      "—"
                    )}
                  </td>
                  <td className="px-4 py-3">
                    <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </section>
  );
}

/** Steps grouped as on boards 90 and 91. */
export function phases(p: JoinLeaveView): { title: MessageKey; steps: { s: JoinLeaveStep; i: number }[] }[] {
  const of: Record<string, MessageKey> = p.leaving
    ? {
        last_day: "join.phase.lastDay",
        invites_cancelled: "join.phase.lastDay",
        shifts_removed: "join.phase.lastDay",
        access_ends: "join.phase.access",
        roles_left: "join.phase.access",
        hand_back: "join.phase.handBack",
        checklist: "join.phase.handBack",
        last_timesheet: "join.phase.handBack",
      }
    : {
        hire_requested: "join.phase.approval",
        hire_approved: "join.phase.approval",
        invite_sent: "join.phase.app",
        invite_opened: "join.phase.app",
        let_in: "join.phase.app",
        email_confirmed: "join.phase.app",
        checklist: "join.phase.checklist",
        payroll_id: "join.phase.checklist",
        items_handed: "join.phase.checklist",
        license: "join.phase.checklist",
        documents: "join.phase.checklist",
        access_starts: "join.phase.firstDay",
        first_clock_in: "join.phase.firstDay",
      };
  const out: { title: MessageKey; steps: { s: JoinLeaveStep; i: number }[] }[] = [];
  p.steps.forEach((s, i) => {
    const title = of[s.key] ?? "join.phase.checklist";
    const last = out[out.length - 1];
    if (last && last.title === title) last.steps.push({ s, i });
    else out.push({ title, steps: [{ s, i }] });
  });
  return out;
}

function StepDetail({ s, lang }: { s: JoinLeaveStep; lang: Parameters<typeof formatDateTime>[0] }) {
  const { t } = useT();
  const when = (ns: bigint) => formatDateTime(lang, Number(ns / 1_000_000n));
  const bits: string[] = [];
  if (s.key === "roles_left") bits.push(s.count > 0 ? t("join.detail.rolesLeft", { count: s.count }) : t("join.detail.noRolesLeft"));
  if (s.key === "invite_sent") bits.push(t(s.count > 0 ? "join.detail.byEmail" : "join.detail.byQr"));
  if (s.key === "shifts_removed") bits.push(s.count > 0 ? t("join.detail.shiftsRemoved", { count: s.count }) : t("join.detail.noShifts"));
  if (s.key === "last_timesheet" && s.item) bits.push(t("join.detail.week", { date: shortDate(s.item) }));
  if (s.key === "first_clock_in") bits.push(t("join.detail.firstClockIn"));
  if (s.key === "license" && s.count > 0 && s.state !== StepState.Done) bits.push(t("join.detail.licensesLeft", { count: s.count }));
  if (s.key === "documents" && s.count > 0 && s.state !== StepState.Done) bits.push(t("join.detail.documentsLeft", { count: s.count }));
  if (s.key === "items_handed" && s.count > 0) bits.push(t("join.detail.itemsHanded", { count: s.count }));
  if (s.key === "hand_back" && s.outcome && OUTCOME[s.outcome]) bits.push(t(OUTCOME[s.outcome]));
  if (s.rule && RULE[s.rule]) bits.push(t(RULE[s.rule]));
  if (s.due_date && s.state !== StepState.Done && s.state !== StepState.Skipped) bits.push(t("join.detail.due", { date: shortDate(s.due_date) }));
  if (s.submitted) bits.push(t("join.detail.inReview"));
  else if (s.needs_review && s.state !== StepState.Done && s.state !== StepState.Skipped) bits.push(t("join.detail.needsReview"));
  if (s.skip_reason) bits.push(t("join.detail.skipped", { reason: s.skip_reason }));
  if (s.at_ns !== undefined) bits.push(s.state === StepState.Done ? t("join.detail.doneAt", { when: when(s.at_ns) }) : t("join.detail.happensAt", { when: when(s.at_ns) }));
  if (s.due_ns !== undefined && s.state !== StepState.Done) bits.push(t("join.detail.until", { when: when(s.due_ns) }));
  bits.push(t(STATE_WORD[s.state]));
  return <div className="text-xs text-slate-600 dark:text-slate-400">{bits.join(" · ")}</div>;
}

/** Where a step that isn't ticked here is acted on. */
function stepLink(s: JoinLeaveStep): { path: string; label: MessageKey } | undefined {
  if (s.state === StepState.Done || s.state === StepState.Skipped) return undefined;
  if (s.key === "invite_opened" || s.key === "invite_sent") return { path: "/admin/invitations", label: "join.action.invitations" };
  if (s.key === "let_in" || s.key === "hire_approved") return { path: "/home/needs-you", label: "join.action.tasks" };
  if (s.key === "roles_left" && s.count > 0) return { path: "/admin/access-review", label: "join.action.review" };
  if (s.key === "payroll_id") return { path: "/admin/payroll", label: "join.action.payroll" };
  if (s.key === "last_timesheet") return { path: "/time", label: "join.action.time" };
  if (s.key === "items_handed") return { path: "/people/items", label: "join.action.items" };
  if (s.key === "license") return { path: "/people/licenses", label: "join.action.licenses" };
  if (s.key === "documents") return { path: "/people/documents", label: "join.action.documents" };
  return undefined;
}

/** The actions on one checklist item, folded into the row's ⋯ menu. */
function ItemActions({ s, busy, onTick, onReview, onSkip }: { s: JoinLeaveStep; busy: boolean; onTick: (done: boolean) => void; onReview: (approve: boolean) => void; onSkip: () => void }) {
  const { t } = useT();
  const settled = s.state === StepState.Done || s.state === StepState.Skipped;
  const items = settled
    ? [
        <Button key="undo" disabled={busy} onClick={() => onTick(false)}>
          {t("join.action.undo")}
        </Button>,
      ]
    : s.submitted
      ? [
          <Button key="ok" disabled={busy} onClick={() => onReview(true)}>
            {t("join.action.approve")}
          </Button>,
          <Button key="back" disabled={busy} onClick={() => onReview(false)}>
            {t("join.action.sendBack")}
          </Button>,
        ]
      : [
          <Button key="tick" disabled={busy} onClick={() => onTick(true)}>
            {t(s.needs_review ? "join.action.sendForReview" : "join.action.tick")}
          </Button>,
          <Button key="skip" disabled={busy} onClick={onSkip}>
            {t("join.action.skip")}
          </Button>,
        ];
  return <RowActions label={t("join.action.more", { item: s.item ?? "" })}>{items}</RowActions>;
}

/** End access now (board 91): with a reason, for HR or the owner. */
function EndAccessNow({ p, api }: { p: JoinLeaveView; api: JoinApi }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [open, setOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [done, setDone] = useState<string>();
  const end = useMutation({
    mutationFn: async () => ok(await api.end_access_now(p.person_id!, reason.trim())),
    onSuccess: (left) => {
      setDone(left > 0 ? t("join.end.left", { count: left }) : t("join.end.done"));
      setOpen(false);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: ["joining_leaving"] }),
  });
  const ends = p.steps.find((s) => s.key === "access_ends");
  if (!p.leaving || p.person_id === undefined || !ends || ends.state === StepState.Done) return done ? <p className="text-sm text-teal-800 dark:text-teal-300">{done}</p> : null;
  return (
    <section className={`${card} space-y-2`} aria-label={t("join.end.title")}>
      <h2 className="font-semibold">{t("join.end.title")}</h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("join.end.help")}</p>
      {open ? (
        <form
          className="space-y-2"
          onSubmit={(e) => {
            e.preventDefault();
            end.mutate();
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("join.end.reason")}</span>
            <input className={FIELD} required maxLength={300} value={reason} onChange={(e) => setReason(e.target.value)} />
          </label>
          <div className="flex gap-2">
            <Button type="submit" variant="primary" disabledReason={reason.trim() ? undefined : t("join.end.needReason")} disabled={end.isPending}>
              {t("join.end.confirm")}
            </Button>
            <Button onClick={() => setOpen(false)}>{t("join.end.cancel")}</Button>
          </div>
          {end.error && (
            <p role="alert" className="text-sm text-rose-700 dark:text-rose-300">
              {String((end.error as Error).message ?? end.error)}
            </p>
          )}
        </form>
      ) : (
        <Button onClick={() => setOpen(true)}>{t("join.end.title")}</Button>
      )}
      {done && <p className="text-sm text-teal-800 dark:text-teal-300">{done}</p>}
    </section>
  );
}

export function Detail({ p, api, onBack, nowMs }: { p: JoinLeaveView; api: JoinApi; onBack: () => void; nowMs: number }) {
  const { t, lang } = useT();
  const qc = useQueryClient();
  const [error, setError] = useState<string>();
  const settle = {
    onError: (e: unknown) => setError(String((e as Error).message ?? e)),
    onSettled: () => qc.invalidateQueries({ queryKey: ["joining_leaving"] }),
  };
  const tick = useMutation({ mutationFn: async ({ id, done }: { id: bigint; done: boolean }) => ok(await api.set_hr_task(id, done)), ...settle });
  const review = useMutation({ mutationFn: async ({ id, approve }: { id: bigint; approve: boolean }) => ok(await api.review_hr_task(id, approve)), ...settle });
  const skip = useMutation({
    mutationFn: async ({ id, reason }: { id: bigint; reason: string }) => ok(await api.skip_hr_task(id, reason)),
    ...settle,
    onSuccess: () => setSkipping(undefined),
  });
  const [skipping, setSkipping] = useState<bigint>();
  const [skipReason, setSkipReason] = useState("");
  const busy = tick.isPending || review.isPending || skip.isPending;
  const chip = statusChip(p, t);
  const waiting = new Map<string, number>();
  for (const s of p.steps) {
    if (s.state === StepState.Waiting || s.state === StepState.Late) {
      const who = whoText(s, t);
      waiting.set(who, (waiting.get(who) ?? 0) + 1);
    }
  }
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <button type="button" className={button} onClick={onBack}>
          {t("join.back")}
        </button>
        <span className="flex-1" />
        <AppLink path="/admin/people" className={button + " inline-flex items-center"}>
          {t("join.action.record")}
        </AppLink>
      </div>
      <h1 className="text-2xl font-semibold">{t(p.leaving ? "join.leavingTitle" : "join.joiningTitle", { name: p.name, place: p.place })}</h1>
      {error && (
        <p role="alert" className="rounded-md bg-rose-50 px-3 py-2 text-sm text-rose-800 dark:bg-rose-950 dark:text-rose-300">
          {error}
        </p>
      )}
      <div className="flex flex-col gap-4 lg:flex-row lg:items-start">
        <section className={`${card} flex-1 space-y-1`} aria-label={t("join.steps")}>
          {phases(p).map((ph, n) => (
            <div key={n}>
              <h2 className="pb-1 pt-3 text-xs font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-400">{t(ph.title)}</h2>
              <ol className="divide-y divide-slate-100 dark:divide-slate-900">
                {ph.steps.map(({ s, i }) => {
                  const link = stepLink(s);
                  return (
                    <li key={i} className="flex items-start gap-3 py-3">
                      <Mark state={s.state} />
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-semibold">{stepTitle(s, t)}</span>
                          <span className="rounded border border-slate-200 px-1.5 text-xs text-slate-700 dark:border-slate-800 dark:text-slate-300">{whoText(s, t)}</span>
                        </div>
                        <StepDetail s={s} lang={lang} />
                        {skipping !== undefined && skipping === s.task_id && (
                          <form
                            aria-label={t("join.skip.title")}
                            className="mt-2 flex flex-wrap items-end gap-2"
                            onSubmit={(e) => {
                              e.preventDefault();
                              skip.mutate({ id: s.task_id!, reason: skipReason.trim() });
                            }}
                          >
                            <label className="flex flex-1 flex-col gap-1 text-sm">
                              <span className="text-xs font-medium text-slate-600 dark:text-slate-300">{t("join.skip.reason")}</span>
                              <input className={FIELD} required maxLength={300} value={skipReason} onChange={(e) => setSkipReason(e.target.value)} />
                            </label>
                            <Button type="submit" variant="primary" disabled={busy || !skipReason.trim()}>
                              {t("join.action.skip")}
                            </Button>
                            <Button onClick={() => setSkipping(undefined)}>{t("join.end.cancel")}</Button>
                          </form>
                        )}
                      </div>
                      {s.task_id !== undefined && (
                        <ItemActions
                          s={s}
                          busy={busy}
                          onTick={(done) => tick.mutate({ id: s.task_id!, done })}
                          onReview={(approve) => review.mutate({ id: s.task_id!, approve })}
                          onSkip={() => {
                            setSkipReason("");
                            setSkipping(s.task_id);
                          }}
                        />
                      )}
                      {s.holding_id !== undefined && s.state !== StepState.Done && (
                        <HandBackActions api={api} holdingId={s.holding_id} label={s.item ?? ""} onDone={() => void qc.invalidateQueries({ queryKey: ["joining_leaving"] })} />
                      )}
                      {link && (
                        <AppLink path={link.path} className={button + " inline-flex items-center"}>
                          {t(link.label)}
                        </AppLink>
                      )}
                    </li>
                  );
                })}
              </ol>
            </div>
          ))}
        </section>
        <aside className="flex w-full flex-col gap-4 lg:w-80">
          <EndAccessNow p={p} api={api} />
          <section className={`${card} space-y-2`}>
            <h2 className="text-xs font-semibold text-slate-600 dark:text-slate-400">{t("join.side.progress")}</h2>
            <div className="flex items-center gap-2">
              <span className="text-2xl font-bold">{t("join.progress", { done: doneCount(p), total: p.steps.length })}</span>
              <span className="flex-1" />
              <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
            </div>
            <Segments p={p} wide />
            <p className="text-sm text-slate-600 dark:text-slate-400">{dateText(p, nowMs, t)}</p>
          </section>
          {waiting.size > 0 && (
            <section className={`${card} space-y-2`}>
              <h2 className="font-semibold">{t("join.side.waitingOn")}</h2>
              <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
                {[...waiting].map(([who, n]) => (
                  <li key={who} className="flex items-center gap-2 py-2">
                    <span className="flex-1">{who}</span>
                    <StatusChip tone="wait">{String(n)}</StatusChip>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </aside>
      </div>
    </div>
  );
}

/** The row a Tasks reminder points at (`?item=` is a checklist item's id). */
export function rowOfItem(rows: readonly JoinLeaveView[], item: string | null): string | null {
  if (!item) return null;
  const p = rows.find((r) => r.steps.some((s) => s.task_id !== undefined && String(s.task_id) === item));
  return p ? rowKey(p) : null;
}

export function JoiningLeavingScreen({ api, nowMs, templates }: { api: JoinApi; nowMs: number; templates?: TemplateApi }) {
  const { t } = useT();
  const [filter, setFilter] = useState<Filter>("open");
  const [place, setPlace] = useState("");
  const params = new URLSearchParams(window.location.search);
  const [open, setOpen] = useState<string | null>(() => params.get("open"));
  const [item] = useState<string | null>(() => params.get("item"));
  const [view, setView] = useState<string | null>(() => params.get("view"));
  const q = useQuery({
    queryKey: ["joining_leaving"],
    queryFn: async () => ok(await api.joining_leaving(null)),
  });
  if (q.isLoading) return <p className="text-sm text-slate-600 dark:text-slate-400">{t("join.loading")}</p>;
  if (q.error)
    return (
      <p role="alert" className="text-sm text-rose-700 dark:text-rose-300">
        {String((q.error as Error).message ?? q.error)}
      </p>
    );
  const rows = q.data ?? [];
  const want = open ?? rowOfItem(rows, item);
  const opened = want ? rows.find((p) => rowKey(p) === want) : undefined;
  const address = (name: string, value: string | null) => {
    const u = new URL(window.location.href);
    u.searchParams.delete("item");
    if (value) u.searchParams.set(name, value);
    else u.searchParams.delete(name);
    window.history.replaceState(null, "", u);
  };
  const show = (key: string | null) => {
    setOpen(key);
    address("open", key);
  };
  const showView = (v: string | null) => {
    setView(v);
    address("view", v);
  };
  if (view === "templates" && templates)
    return (
      <div className="space-y-4">
        <Button onClick={() => showView(null)}>{t("join.back")}</Button>
        <ChecklistTemplates api={templates} />
      </div>
    );
  if (opened) return <Detail p={opened} api={api} nowMs={nowMs} onBack={() => show(null)} />;
  const n = tiles(rows, nowMs);
  const shown = filterRows(rows, filter, place);
  const places = [...new Map(rows.map((p) => [String(p.place_id), p.place])).entries()].sort((a, b) => a[1].localeCompare(b[1]));
  const chips: { id: Filter; label: string }[] = [
    { id: "open", label: t("join.filter.open", { count: rows.filter((p) => !finished(p)).length }) },
    { id: "stuck", label: t("join.filter.stuck", { count: n.stuck }) },
    { id: "finished", label: t("join.filter.finished") },
  ];
  const joining = shown.filter((p) => !p.leaving);
  const leaving = shown.filter((p) => p.leaving);
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-auto text-2xl font-semibold">{t("join.title")}</h1>
        {templates && <Button onClick={() => showView("templates")}>{t("join.action.templates")}</Button>}
        <AppLink path="/admin/people" className={button + " inline-flex items-center"}>
          {t("join.action.hire")}
        </AppLink>
      </div>
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        {(
          [
            ["join.tile.starting", n.starting],
            ["join.tile.leaving", n.leaving],
            ["join.tile.stuck", n.stuck],
            ["join.tile.finished", n.finished],
          ] as [MessageKey, number][]
        ).map(([k, v]) => (
          <div key={k} className={card}>
            <div className="text-xs text-slate-600 dark:text-slate-400">{t(k)}</div>
            <div className="text-2xl font-bold">{v}</div>
          </div>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {chips.map((c) => (
          <button
            key={c.id}
            type="button"
            aria-pressed={filter === c.id}
            className={`${button} ${filter === c.id ? "border-teal-700 bg-teal-50 font-semibold text-teal-900 dark:bg-teal-950 dark:text-teal-200" : ""}`}
            onClick={() => setFilter(c.id)}
          >
            {c.label}
          </button>
        ))}
        <span className="flex-1" />
        <label className="flex items-center gap-2 text-sm">
          <span className="sr-only">{t("join.place")}</span>
          <select className="min-h-11 rounded-md border border-slate-300 bg-white px-2 dark:border-slate-700 dark:bg-slate-900" value={place} onChange={(e) => setPlace(e.target.value)}>
            <option value="">{t("join.allPlaces")}</option>
            {places.map(([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
        </label>
      </div>
      {shown.length === 0 ? (
        <p className={`${card} text-sm text-slate-600 dark:text-slate-400`}>{t(filter === "open" ? "join.empty" : "join.emptyFilter")}</p>
      ) : (
        <>
          {joining.length > 0 && <Table rows={joining} title={t("join.joining")} nowMs={nowMs} onOpen={(p) => show(rowKey(p))} />}
          {leaving.length > 0 && <Table rows={leaving} title={t("join.leaving")} nowMs={nowMs} onOpen={(p) => show(rowKey(p))} />}
        </>
      )}
      <p className="flex flex-wrap gap-4 text-xs text-slate-600 dark:text-slate-400">
        {[StepState.Done, StepState.Waiting, StepState.Late, StepState.Scheduled, StepState.NotStarted].map((s) => (
          <span key={s} className="flex items-center gap-1">
            <span aria-hidden="true" className={`inline-block h-2 w-4 rounded-sm ${STEP_TONE[s]}`} />
            {t(STATE_WORD[s])}
          </span>
        ))}
      </p>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("join.note")}</p>
    </div>
  );
}

export function JoiningLeavingPage() {
  const { api } = useAuth();
  const [nowMs] = useState(() => Date.now());
  if (!api) return null;
  return <JoiningLeavingScreen api={api} nowMs={nowMs} templates={api} />;
}
