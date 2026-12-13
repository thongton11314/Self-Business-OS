// Tasks (#104): one inbox per person of approvals waiting for them, their
// reminders and mentions, with due dates (design doc module 13, mockup board 2).
// Approvals come from the approval queues under the caller's current grants, so
// one decided by another approver leaves every inbox on the next load.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useOptimisticSave } from "../api/optimistic";
import { useAuth } from "../auth/auth";
import { TaskKindKey, type TaskView } from "../bindings/organization/organization";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";

const KIND: Record<TaskKindKey, { label: string; to?: string }> = {
  [TaskKindKey.Claim]: { label: "Expense claim", to: "/expenses" },
  [TaskKindKey.Timesheet]: { label: "Timesheet", to: "/time" },
  [TaskKindKey.Bill]: { label: "Bill", to: "/bills" },
  [TaskKindKey.InvoiceCredit]: { label: "Invoice credit", to: "/bills" },
  [TaskKindKey.Reminder]: { label: "Reminder" },
  [TaskKindKey.Mention]: { label: "Mention" },
};

/** "Due Tue, Dec 15" from a local YYYY-MM-DD date. */
export function dueLabel(date: string): string {
  const [y, m, d] = date.split("-").map(Number);
  const day = new Date(Date.UTC(y, m - 1, d));
  return "Due " + day.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric", timeZone: "UTC" });
}

export function TasksPage() {
  const { api, principal } = useAuth();
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api, queryFn: async () => ok(await api!.tasks()), retry: false });
  return (
    <section className="max-w-3xl space-y-6">
      <h1 className="text-2xl font-semibold">Tasks</h1>
      {tasks.isLoading && <p className="text-slate-500">Loading…</p>}
      {tasks.isError && <p className="text-slate-500">Tasks couldn't load. Try again in a moment.</p>}
      {tasks.data && api && <TaskList api={api} tasks={tasks.data} />}
      {api && <AddReminder api={api} />}
    </section>
  );
}

export function TaskList({ api, tasks }: { api: Pick<Api, "finish_task">; tasks: readonly TaskView[] }) {
  // Done takes the task off the list at once; it comes back if the save fails (#44).
  const finish = useOptimisticSave<bigint, null, readonly TaskView[]>({
    queryKey: ["tasks"],
    save: async (id) => ok(await api.finish_task(id)),
    apply: (list, id) => list.filter((t) => t.id !== id),
  });
  if (tasks.length === 0) return <p className={card}>Nothing waits for you. New approvals, reminders and mentions show up here.</p>;
  const late = tasks.filter((t) => t.late).length;
  return (
    <div className={card}>
      <p className="text-sm text-slate-600 dark:text-slate-400">
        {tasks.length} open{late > 0 ? ` · ${late} late` : ""}
      </p>
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {tasks.map((t) => {
          const k = KIND[t.kind];
          return (
            <li key={t.key} aria-label={t.title} className="flex items-start justify-between gap-3 py-3">
              <div>
                <p className="text-xs uppercase tracking-wide text-slate-500">{k.label}</p>
                {k.to ? (
                  <Link to={k.to} className="font-medium underline-offset-2 hover:underline">
                    {t.title}
                  </Link>
                ) : (
                  <p className="font-medium">{t.title}</p>
                )}
                {t.due_date && (
                  <p className={t.late ? "text-sm font-medium text-red-700 dark:text-red-400" : "text-sm text-slate-500"}>{t.late ? `Late · ${dueLabel(t.due_date)}` : dueLabel(t.due_date)}</p>
                )}
              </div>
              {(t.kind === TaskKindKey.Reminder || t.kind === TaskKindKey.Mention) && (
                <button type="button" className="rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700" disabled={finish.isPending} onClick={() => finish.mutate(t.id)}>
                  Done
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {finish.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700">
          Couldn't mark it done, so it's back on the list. {String(finish.error.message)}
        </p>
      )}
    </div>
  );
}

export function AddReminder({ api }: { api: Pick<Api, "add_reminder"> }) {
  const qc = useQueryClient();
  const [title, setTitle] = useState("");
  const [due, setDue] = useState("");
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
      <h2 className="font-semibold">Add a reminder</h2>
      <label className="block text-sm">
        What
        <input
          className="mt-1 block w-full rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
          value={title}
          maxLength={200}
          onChange={(e) => setTitle(e.target.value)}
        />
      </label>
      <label className="block text-sm">
        Due (optional)
        <input type="date" className="mt-1 block rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" value={due} onChange={(e) => setDue(e.target.value)} />
      </label>
      <button type="submit" className="rounded bg-slate-900 px-3 py-1 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900" disabled={!title.trim() || add.isPending}>
        Add reminder
      </button>
      {add.isError && <p className="text-sm text-red-700">{String(add.error.message)}</p>}
    </form>
  );
}
