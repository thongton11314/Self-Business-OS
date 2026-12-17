// Needs you (Tasks until 0078, #607; at Home › Needs you, and as Home's card): one inbox per person of approvals waiting for them, their
// reminders and mentions, with due dates (design doc module 13, mockup board 2).
// Approvals come from the approval queues under the caller's current grants, so
// one decided by another approver leaves every inbox on the next load.
// Approvals are decided right here (#387, boards 44 and 45): Approve, or Send
// back with a note, through the same core rules as each item's own screen.
// The decision waits a few seconds behind an Undo; on a phone, swipe right to
// approve and left to send back.
import { AppLink } from "../nav/AppLink";
import { Link } from "@tanstack/react-router";
import { useTabParam } from "../nav/tabs";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type PointerEvent } from "react";
import { ok, type Api } from "../api/organization";
import { useOptimisticSave } from "../api/optimistic";
import { useAuth } from "../auth/auth";
import { TaskKindKey, type TaskView } from "../bindings/organization/organization";
import { dateLocale, getLang, translate, useT, type MessageKey, localizeDates } from "../i18n";
import { blobToDataUrl, downloadFile } from "../api/files";
import { groupReviewReminders, localToday, type ShownTask } from "../tasks/reviewReminders";

const TASK_PAGE = 20;

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";

const KIND: Record<TaskKindKey, { label: MessageKey }> = {
  [TaskKindKey.Claim]: { label: "tasks.kind.claim" },
  [TaskKindKey.Timesheet]: { label: "tasks.kind.timesheet" },
  [TaskKindKey.Bill]: { label: "tasks.kind.bill" },
  [TaskKindKey.InvoiceCredit]: { label: "tasks.kind.invoiceCredit" },
  [TaskKindKey.Budget]: { label: "tasks.kind.budget" },
  [TaskKindKey.Reminder]: { label: "tasks.kind.reminder" },
  [TaskKindKey.Mention]: { label: "tasks.kind.mention" },
};

/** "Due Tue, Dec 15" from a local YYYY-MM-DD date. */
export function dueLabel(date: string): string {
  const [y, m, d] = date.split("-").map(Number);
  const day = new Date(Date.UTC(y, m - 1, d));
  return translate(getLang(), "tasks.due", { date: day.toLocaleDateString(dateLocale(), { weekday: "short", month: "short", day: "numeric", timeZone: "UTC" }) });
}

const APPROVALS = new Set<TaskKindKey>([TaskKindKey.Claim, TaskKindKey.Timesheet, TaskKindKey.Bill, TaskKindKey.InvoiceCredit, TaskKindKey.Budget]);

/** The filter chips over the list (board 102): every item belongs to one group. */
export const KIND_GROUPS = ["all", "approvals", "requests", "reminders"] as const;
export type KindGroup = (typeof KIND_GROUPS)[number];
const GROUP_LABEL: Record<KindGroup, MessageKey> = { all: "needs.all", approvals: "needs.approvals", requests: "needs.requests", reminders: "needs.reminders" };
/** The shift request an approver's item stands for (#595, #617), from its record. */
export function shiftRequestOf(record?: string): bigint | null {
  const m = /^shift_review:(\d+)$/.exec(record ?? "");
  return m ? BigInt(m[1]) : null;
}
export function groupOf(kind: TaskKindKey, record?: string): Exclude<KindGroup, "all"> {
  if (APPROVALS.has(kind)) return "approvals";
  return shiftRequestOf(record) !== null ? "requests" : "reminders";
}
/** Rows that may be approved together (board 104): timesheets, each still decided on its own by the canister. */
/** Only timesheets that match the published schedule with no overtime (board 104, #617). */
export function bulkable(task: TaskView): boolean {
  return task.kind === TaskKindKey.Timesheet && !!task.sheet?.matches;
}
const hoursOf = (min: number) => String(Math.round((min / 60) * 100) / 100);
/** "38.5 h · matches the schedule", or how far off it is. */
export function sheetLine(sheet: NonNullable<TaskView["sheet"]>, t: ReturnType<typeof useT>["t"]): string {
  const worked = t("needs.sheet.hours", { hours: hoursOf(sheet.worked_min) });
  if (sheet.scheduled_min === 0) return `${worked} · ${t("needs.sheet.noSchedule")}`;
  const diff = sheet.worked_min - sheet.scheduled_min;
  if (Math.abs(diff) <= SCHEDULE_TOLERANCE_MIN) return `${worked} · ${t("needs.sheet.matches")}`;
  return `${worked} · ${t(diff > 0 ? "needs.sheet.over" : "needs.sheet.under", { hours: hoursOf(Math.abs(diff)) })}`;
}
/** Same as the canister's `MATCH_TOLERANCE_MIN`. */
const SCHEDULE_TOLERANCE_MIN = 15;
/** How long a decision waits behind its Undo before it is saved. */
export const UNDO_MS = 5_000;
/** How far a card is swiped before it counts. */
const SWIPE_PX = 96;

/** Home › Needs you: the whole list, filtered by kind in the address (?tab=approvals). */
export function TasksPage() {
  const { api, files, principal } = useAuth();
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api, queryFn: async () => ok(await api!.task_inbox()), retry: false });
  const { t } = useT();
  const [kind, setKind] = useTabParam<KindGroup>(KIND_GROUPS, "all");
  const [place, setPlace] = usePlaceParam();
  const nodes = useQuery({ queryKey: ["list_nodes_needs"], enabled: !!api, queryFn: async () => ok(await api!.list_nodes()), retry: false });
  const placeName = (id: bigint) => nodes.data?.find((n) => n.id === id)?.name ?? id.toString();
  return (
    <section className="space-y-6">
      <h1 className="text-2xl font-semibold">{t("needs.title")}</h1>
      {tasks.isLoading && <p className="text-slate-500">{t("tasks.loading")}</p>}
      {tasks.isError && <p className="text-slate-500">{t("tasks.loadError")}</p>}
      {tasks.data && api && (
        <TaskList
          api={api}
          tasks={tasks.data}
          place={{ id: place, set: setPlace, name: placeName }}
          kind={kind}
          onKind={setKind}
          bulk
          receipt={files ? async (fileId) => blobToDataUrl(await downloadFile(api, files, fileId)) : undefined}
        />
      )}
      {api && <AddReminder api={api} />}
    </section>
  );
}

/** The place filter in the address (`?place=<id>`), kept with the kind tab. */
function usePlaceParam(): [string, (id: string) => void] {
  const read = () => new URLSearchParams(window.location.search).get("place") ?? "";
  const [place, set] = useState(read);
  useEffect(() => {
    const onPop = () => set(read());
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, []);
  return [
    place,
    (id: string) => {
      set(id);
      const q = new URLSearchParams(window.location.search);
      if (id) q.set("place", id);
      else q.delete("place");
      const qs = q.toString();
      window.history.replaceState(window.history.state, "", `${window.location.pathname}${qs ? `?${qs}` : ""}${window.location.hash}`);
    },
  ];
}

type Held = { task: TaskView; approve: boolean; note: string };

export function TaskList({
  api,
  tasks,
  receipt,
  kind: kindProp,
  onKind,
  bulk = false,
  compact,
  place,
}: {
  api: Pick<Api, "finish_task" | "decide_task"> & Partial<Pick<Api, "decide_shift_request">>;
  tasks: readonly TaskView[];
  receipt?: (fileId: bigint) => Promise<string>;
  /** The kind chip that is on; kept inside the list when no `onKind` is given. */
  kind?: KindGroup;
  onKind?: (k: KindGroup) => void;
  /** Tick timesheets and approve them together (Home › Needs you). */
  bulk?: boolean;
  /** Home's card: this many rows, no frame, and a link to the full list for the rest. */
  compact?: number;
  /** The place filter (Home › Needs you, board 104): "" for every place. */
  place?: { id: string; set: (id: string) => void; name: (id: bigint) => string };
}) {
  // Done takes the task off the list at once; it comes back if the save fails (#44).
  // A grouped row of late reviews (#518) finishes every reminder it stands for.
  const finish = useOptimisticSave<readonly bigint[], null, readonly TaskView[]>({
    queryKey: ["tasks"],
    save: async (ids) => {
      for (const id of ids) ok(await api.finish_task(id));
      return null;
    },
    apply: (list, ids) => list.filter((x) => !ids.includes(x.id)),
  });
  const decisions = useDecisions(api);
  const { t } = useT();
  const [today] = useState(() => localToday());
  const placeIds = [...new Set(tasks.flatMap((x) => (x.node_id === undefined ? [] : [x.node_id])))];
  const atPlace = place?.id ? tasks.filter((x) => x.node_id?.toString() === place.id) : tasks;
  const all: ShownTask[] = groupReviewReminders(
    atPlace.filter((x) => !decisions.hidden.has(x.key)),
    today,
  );
  const [ownKind, setOwnKind] = useState<KindGroup>("all");
  const kind = kindProp ?? ownKind;
  const pickKind = onKind ?? setOwnKind;
  const counts = { all: all.length, approvals: 0, requests: 0, reminders: 0 };
  for (const x of all) counts[groupOf(x.kind, x.record)]++;
  const shown = kind === "all" ? all : all.filter((x) => groupOf(x.kind, x.record) === kind);
  // Shift requests are answered here with the Schedule's own rules (#595, #617).
  const qc = useQueryClient();
  const [requestError, setRequestError] = useState<string | null>(null);
  const answer = useMutation({
    mutationFn: async ({ id, approve, note }: { id: bigint; approve: boolean; note: string }) => ok(await api.decide_shift_request!(id, approve, note ? note : null)),
    onSuccess: () => {
      setRequestError(null);
      void qc.invalidateQueries({ queryKey: ["tasks"] });
    },
    onError: (e: Error) => setRequestError(e.message),
  });
  // 20 at a time (#509); Home's card shows a few and links to the rest.
  const [limit, setLimit] = useState(compact ?? TASK_PAGE);
  const late = shown.filter((x) => x.late).length;
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const canBulk = bulk ? shown.filter(bulkable) : [];
  const chosen = canBulk.filter((x) => picked.has(x.key));
  const toggle = (key: string) =>
    setPicked((set) => {
      const next = new Set(set);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  const placePicker = place && placeIds.length > 1 && (
    <select
      className="ml-auto min-h-11 rounded border border-slate-300 px-2 text-sm md:min-h-9 dark:border-slate-700 dark:bg-slate-900"
      aria-label={t("needs.place")}
      value={place.id}
      onChange={(e) => place.set(e.target.value)}
    >
      <option value="">{t("needs.allPlaces")}</option>
      {placeIds.map((id) => (
        <option key={id.toString()} value={id.toString()}>
          {place.name(id)}
        </option>
      ))}
    </select>
  );
  const chips = (all.length > 0 || placePicker) && (
    <div role="group" aria-label={t("needs.kinds")} className="flex flex-wrap items-center gap-2">
      {KIND_GROUPS.filter((g) => g === "all" || counts[g] > 0).map((g) => (
        <button
          key={g}
          type="button"
          aria-pressed={kind === g}
          onClick={() => pickKind(g)}
          className={`inline-flex min-h-11 items-center gap-1.5 rounded-full border px-3 text-sm md:min-h-9 ${
            kind === g ? "border-slate-900 bg-slate-900 text-white dark:border-slate-100 dark:bg-slate-100 dark:text-slate-900" : "border-slate-300 dark:border-slate-700"
          }`}
        >
          {t(GROUP_LABEL[g])} <b>{counts[g]}</b>
        </button>
      ))}
      {placePicker}
    </div>
  );
  const rows = (
    <ul className="mt-2 divide-y divide-slate-200 overflow-hidden dark:divide-slate-800">
      {shown.slice(0, limit).map((task) =>
        api.decide_shift_request && shiftRequestOf(task.record) !== null ? (
          <ApprovalRow key={task.key} task={task} onDecide={(approve, note) => answer.mutate({ id: shiftRequestOf(task.record)!, approve, note })} />
        ) : APPROVALS.has(task.kind) ? (
          <ApprovalRow
            key={task.key}
            task={task}
            receipt={receipt}
            onDecide={(approve, note) => decisions.hold({ task, approve, note })}
            pick={bulk && bulkable(task) ? { on: picked.has(task.key), toggle: () => toggle(task.key) } : undefined}
          />
        ) : (
          <li key={task.key} aria-label={task.title} className="flex items-start justify-between gap-3 py-3">
            <TaskText task={task} />
            <button
              type="button"
              className="min-h-11 rounded border border-slate-300 px-3 text-sm md:min-h-9 dark:border-slate-700"
              disabled={finish.isPending}
              onClick={() => finish.mutate(task.ids ?? [task.id])}
            >
              {t("tasks.done")}
            </button>
          </li>
        ),
      )}
    </ul>
  );
  const undoBar = decisions.last && (
    <div role="status" className="flex items-center justify-between gap-3 rounded-lg bg-teal-50 px-4 py-2 text-sm font-medium text-teal-900 dark:bg-teal-950 dark:text-teal-100">
      <span>{decisions.count > 1 ? t("needs.decidedMany", { count: decisions.count }) : t(decisions.last.approve ? "tasks.approved" : "tasks.sentBack", { title: decisions.last.task.title })}</span>
      <button type="button" className="min-h-11 rounded border border-teal-700 px-3 dark:border-teal-300" onClick={() => decisions.undoAll()}>
        {t("tasks.undo")}
      </button>
    </div>
  );
  if (compact !== undefined)
    return (
      <div className="mt-2 space-y-2">
        {undoBar}
        {chips}
        {rows}
        {shown.length > limit && (
          <Link to="/home/needs-you" search={kind === "all" ? {} : { tab: kind }} className="text-sm font-medium text-teal-700 underline-offset-2 hover:underline dark:text-teal-400">
            {t("needs.seeMore", { count: shown.length - limit })}
          </Link>
        )}
      </div>
    );
  return (
    <div className="space-y-3">
      {undoBar}
      {chips}
      {requestError && (
        <p role="alert" className="text-sm text-red-700">
          {t("tasks.decideFailed", { error: requestError })}
        </p>
      )}
      {decisions.error && (
        <p role="alert" className="text-sm text-red-700">
          {t("tasks.decideFailed", { error: decisions.error })}
        </p>
      )}
      {shown.length === 0 ? (
        <p className={card}>{t("tasks.empty")}</p>
      ) : (
        <div className={card}>
          <div className="flex flex-wrap items-center gap-3">
            <p className="text-sm text-slate-600 dark:text-slate-400">
              {t("tasks.open", { count: shown.length })}
              {late > 0 ? ` · ${t("tasks.lateCount", { count: late })}` : ""}
            </p>
            {canBulk.length > 1 && (
              <div className="ml-auto flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  className="min-h-11 rounded border border-slate-300 px-3 text-sm md:min-h-9 dark:border-slate-700"
                  onClick={() => setPicked(new Set(chosen.length === canBulk.length ? [] : canBulk.map((x) => x.key)))}
                >
                  {chosen.length === canBulk.length ? t("needs.selectNone") : t("needs.selectTimesheets", { count: canBulk.length })}
                </button>
                <button
                  type="button"
                  disabled={chosen.length === 0}
                  className="min-h-11 rounded bg-teal-700 px-3 text-sm font-semibold text-white disabled:opacity-50 md:min-h-9"
                  onClick={() => {
                    for (const task of chosen) decisions.hold({ task, approve: true, note: "" });
                    setPicked(new Set());
                  }}
                >
                  {t("needs.approveSelected", { count: chosen.length })}
                </button>
              </div>
            )}
          </div>
          {rows}
          {shown.length > limit && (
            <button type="button" className="mt-2 rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700" onClick={() => setLimit(limit + TASK_PAGE)}>
              {t("ui.showMore")}
            </button>
          )}
          {finish.isError && (
            <p role="alert" className="mt-2 text-sm text-red-700">
              {t("tasks.doneFailed", { error: String(finish.error.message) })}
            </p>
          )}
        </div>
      )}
    </div>
  );
}

function TaskText({ task }: { task: TaskView }) {
  const { t } = useT();
  return (
    <div className="min-w-0">
      <p className="text-xs uppercase tracking-wide text-slate-500">{t(shiftRequestOf(task.record) !== null ? "needs.kind.shift" : KIND[task.kind].label)}</p>
      {task.path ? (
        // The canister names where each task is acted on (#365).
        <AppLink path={task.path} className="font-medium underline-offset-2 hover:underline">
          {localizeDates(task.title)}
        </AppLink>
      ) : (
        <p className="font-medium">{localizeDates(task.title)}</p>
      )}
      {task.due_date && (
        <p className={task.late ? "text-sm font-medium text-red-700 dark:text-red-400" : "text-sm text-slate-500"}>
          {task.late ? t("tasks.late", { due: dueLabel(task.due_date) }) : dueLabel(task.due_date)}
        </p>
      )}
    </div>
  );
}

/**
 * Decisions wait UNDO_MS behind an Undo, then go to `decide_task`. Leaving the
 * page saves any still waiting at once, so nothing decided is lost. An approval
 * sends the card's title as shown: Tasks is a free query, so the canister
 * checks the amount the person saw before it approves (decision 0079).
 */
export function useDecisions(api: Pick<Api, "decide_task">) {
  const qc = useQueryClient();
  const [held, setHeld] = useState<Held[]>([]);
  const [error, setError] = useState<string>();
  const timers = useRef(new Map<string, { h: Held; timer: ReturnType<typeof setTimeout> }>());
  // The latest api and client, so leaving the page (not a re-render) saves what waits.
  const latest = useRef({ api, qc });
  useEffect(() => {
    latest.current = { api, qc };
  });
  const save = async (h: Held) => {
    timers.current.delete(h.task.key);
    try {
      ok(await latest.current.api.decide_task(h.task.key, h.approve, h.note, h.approve ? h.task.title : null));
      await qc.invalidateQueries({ queryKey: ["tasks"] });
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setHeld((list) => list.filter((x) => x.task.key !== h.task.key));
    }
  };
  useEffect(() => {
    const pending = timers.current;
    const now = latest;
    return () => {
      for (const { h, timer } of pending.values()) {
        clearTimeout(timer);
        void now.current.api.decide_task(h.task.key, h.approve, h.note, h.approve ? h.task.title : null).then(() => now.current.qc.invalidateQueries({ queryKey: ["tasks"] }));
      }
      pending.clear();
    };
  }, []);
  return {
    hidden: new Set(held.map((h) => h.task.key)),
    last: held.at(-1),
    count: held.length,
    error,
    hold(h: Held) {
      setError(undefined);
      setHeld((list) => [...list.filter((x) => x.task.key !== h.task.key), h]);
      timers.current.set(h.task.key, { h, timer: setTimeout(() => void save(h), UNDO_MS) });
    },
    /** Undo every decision still waiting (one Undo for a bulk approve). */
    undoAll() {
      for (const p of timers.current.values()) clearTimeout(p.timer);
      timers.current.clear();
      setHeld([]);
    },
    undo(key: string) {
      const p = timers.current.get(key);
      if (p) clearTimeout(p.timer);
      timers.current.delete(key);
      setHeld((list) => list.filter((x) => x.task.key !== key));
    },
  };
}

function ApprovalRow({
  task,
  receipt,
  onDecide,
  pick,
}: {
  task: TaskView;
  receipt?: (fileId: bigint) => Promise<string>;
  onDecide: (approve: boolean, note: string) => void;
  pick?: { on: boolean; toggle: () => void };
}) {
  const { t } = useT();
  const [sending, setSending] = useState(false);
  const [note, setNote] = useState("");
  const [dx, setDx] = useState(0);
  const start = useRef<number | null>(null);
  // A bill is changed or voided on the Bills screen; it has no send-back.
  const canSendBack = task.kind !== TaskKindKey.Bill;
  const thumb = useQuery({
    queryKey: ["task-receipt", task.file_id?.toString()],
    enabled: !!receipt && task.file_id !== undefined,
    staleTime: Infinity,
    retry: false,
    queryFn: () => receipt!(task.file_id!),
  });
  const down = (e: PointerEvent) => {
    if (e.pointerType !== "mouse" && !sending) start.current = e.clientX;
  };
  const move = (e: PointerEvent) => {
    if (start.current !== null) setDx(Math.max(canSendBack ? -160 : 0, Math.min(160, e.clientX - start.current)));
  };
  const up = () => {
    if (start.current === null) return;
    start.current = null;
    if (dx >= SWIPE_PX) onDecide(true, "");
    else if (dx <= -SWIPE_PX && canSendBack) setSending(true);
    setDx(0);
  };
  return (
    <li aria-label={task.title} className="relative py-3">
      {dx !== 0 && (
        <span aria-hidden="true" className={"absolute inset-y-0 flex items-center px-4 text-sm font-semibold text-white " + (dx > 0 ? "left-0 bg-green-700" : "right-0 bg-orange-700")}>
          {dx > 0 ? t("tasks.approve") : t("tasks.sendBack")}
        </span>
      )}
      <div
        className="relative flex touch-pan-y flex-wrap items-start gap-4 bg-white dark:bg-slate-950"
        style={{ transform: dx ? `translateX(${dx}px)` : undefined }}
        onPointerDown={down}
        onPointerMove={move}
        onPointerUp={up}
        onPointerCancel={() => {
          start.current = null;
          setDx(0);
        }}
      >
        {pick && <input type="checkbox" className="mt-1 h-6 w-6 accent-teal-700" checked={pick.on} onChange={pick.toggle} aria-label={t("needs.selectOne", { title: task.title })} />}
        {task.file_id !== undefined && receipt && (
          <div className="h-20 w-16 shrink-0 overflow-hidden rounded border border-slate-200 bg-slate-100 dark:border-slate-800 dark:bg-slate-900">
            {thumb.data && <img src={thumb.data} alt={t("tasks.receipt")} className="h-full w-full object-cover" />}
          </div>
        )}
        <div className="min-w-0 flex-1">
          <TaskText task={task} />
          {task.sheet && <p className={task.sheet.matches ? "text-sm text-slate-600 dark:text-slate-400" : "text-sm font-medium text-amber-800 dark:text-amber-300"}>{sheetLine(task.sheet, t)}</p>}
        </div>
        {sending ? (
          <form
            className="flex w-full flex-col gap-2 sm:w-64"
            onSubmit={(e) => {
              e.preventDefault();
              if (note.trim()) onDecide(false, note.trim());
            }}
          >
            <label className="text-sm font-medium">
              {t("tasks.sendBackWhy")}
              <input
                autoFocus
                className="mt-1 block w-full rounded border border-slate-300 px-2 py-2 dark:border-slate-700 dark:bg-slate-900"
                value={note}
                maxLength={500}
                onChange={(e) => setNote(e.target.value)}
              />
            </label>
            <div className="flex gap-2">
              <button type="submit" className="min-h-11 flex-1 rounded bg-orange-700 px-3 text-sm font-semibold text-white disabled:opacity-50" disabled={!note.trim()}>
                {t("tasks.sendBackConfirm")}
              </button>
              <button type="button" className="min-h-11 rounded border border-slate-300 px-3 text-sm dark:border-slate-700" onClick={() => setSending(false)}>
                {t("tasks.cancel")}
              </button>
            </div>
          </form>
        ) : (
          <div className="flex w-full gap-2 sm:w-auto sm:flex-col">
            <button type="button" className="min-h-11 flex-1 rounded bg-teal-700 px-4 text-sm font-semibold text-white" onClick={() => onDecide(true, "")}>
              {t("tasks.approve")}
            </button>
            {canSendBack && (
              <button type="button" className="min-h-11 flex-1 rounded border border-slate-300 px-4 text-sm dark:border-slate-700" onClick={() => setSending(true)}>
                {t("tasks.sendBack")}
              </button>
            )}
          </div>
        )}
      </div>
    </li>
  );
}

export function AddReminder({ api }: { api: Pick<Api, "add_reminder"> }) {
  const qc = useQueryClient();
  const [title, setTitle] = useState("");
  const [due, setDue] = useState("");
  const { t } = useT();
  const add = useMutation({
    mutationFn: async () => ok(await api.add_reminder({ title, due_date: due || undefined })),
    onSuccess: () => {
      setTitle("");
      setDue("");
      return qc.invalidateQueries({ queryKey: ["tasks"] });
    },
  });
  return (
    <form
      className={card + " space-y-3"}
      onSubmit={(e) => {
        e.preventDefault();
        add.mutate();
      }}
    >
      <h2 className="font-semibold">{t("tasks.addReminder")}</h2>
      <label className="block text-sm">
        {t("tasks.what")}
        <input
          className="mt-1 block w-full rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
          value={title}
          maxLength={200}
          onChange={(e) => setTitle(e.target.value)}
        />
      </label>
      <label className="block text-sm">
        {t("tasks.dueOptional")}
        <input type="date" className="mt-1 block rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" value={due} onChange={(e) => setDue(e.target.value)} />
      </label>
      <button type="submit" className="rounded bg-slate-900 px-3 py-1 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900" disabled={!title.trim() || add.isPending}>
        {t("tasks.add")}
      </button>
      {add.isError && <p className="text-sm text-red-700">{String(add.error.message)}</p>}
    </form>
  );
}
