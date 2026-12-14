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
import { dateLocale, getLang, translate, useT, type MessageKey } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";

const KIND: Record<TaskKindKey, { label: MessageKey; to?: string }> = {
  [TaskKindKey.Claim]: { label: "tasks.kind.claim", to: "/expenses" },
  [TaskKindKey.Timesheet]: { label: "tasks.kind.timesheet", to: "/time" },
  [TaskKindKey.Bill]: { label: "tasks.kind.bill", to: "/bills" },
  [TaskKindKey.InvoiceCredit]: { label: "tasks.kind.invoiceCredit", to: "/bills" },
  [TaskKindKey.Budget]: { label: "tasks.kind.budget", to: "/plans" },
  [TaskKindKey.Reminder]: { label: "tasks.kind.reminder" },
  [TaskKindKey.Mention]: { label: "tasks.kind.mention" },
};

/** "Due Tue, Dec 15" from a local YYYY-MM-DD date. */
export function dueLabel(date: string): string {
  const [y, m, d] = date.split("-").map(Number);
  const day = new Date(Date.UTC(y, m - 1, d));
  return translate(getLang(), "tasks.due", { date: day.toLocaleDateString(dateLocale(), { weekday: "short", month: "short", day: "numeric", timeZone: "UTC" }) });
}

export function TasksPage() {
  const { api, principal } = useAuth();
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api, queryFn: async () => ok(await api!.tasks()), retry: false });
  const { t } = useT();
  return (
    <section className="max-w-3xl space-y-6">
      <h1 className="text-2xl font-semibold">{t("tasks.title")}</h1>
      {tasks.isLoading && <p className="text-slate-500">{t("tasks.loading")}</p>}
      {tasks.isError && <p className="text-slate-500">{t("tasks.loadError")}</p>}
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
    apply: (list, id) => list.filter((x) => x.id !== id),
  });
  const { t } = useT();
  if (tasks.length === 0) return <p className={card}>{t("tasks.empty")}</p>;
  const late = tasks.filter((x) => x.late).length;
  return (
    <div className={card}>
      <p className="text-sm text-slate-600 dark:text-slate-400">
        {t("tasks.open", { count: tasks.length })}
        {late > 0 ? ` · ${t("tasks.lateCount", { count: late })}` : ""}
      </p>
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {tasks.map((task) => {
          const k = KIND[task.kind];
          return (
            <li key={task.key} aria-label={task.title} className="flex items-start justify-between gap-3 py-3">
              <div>
                <p className="text-xs uppercase tracking-wide text-slate-500">{t(k.label)}</p>
                {k.to ? (
                  <Link to={k.to} className="font-medium underline-offset-2 hover:underline">
                    {task.title}
                  </Link>
                ) : task.record?.startsWith("handover:") ? (
                  <Link to="/admin/owner" className="font-medium underline-offset-2 hover:underline">
                    {task.title}
                  </Link>
                ) : task.record?.startsWith("directive:") ? (
                  <a href="/oversight?tab=directives" className="font-medium underline-offset-2 hover:underline">
                    {task.title}
                  </a>
                ) : (
                  <p className="font-medium">{task.title}</p>
                )}
                {task.due_date && (
                  <p className={task.late ? "text-sm font-medium text-red-700 dark:text-red-400" : "text-sm text-slate-500"}>
                    {task.late ? t("tasks.late", { due: dueLabel(task.due_date) }) : dueLabel(task.due_date)}
                  </p>
                )}
              </div>
              {(task.kind === TaskKindKey.Reminder || task.kind === TaskKindKey.Mention) && (
                <button type="button" className="rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700" disabled={finish.isPending} onClick={() => finish.mutate(task.id)}>
                  {t("tasks.done")}
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {finish.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700">
          {t("tasks.doneFailed", { error: String(finish.error.message) })}
        </p>
      )}
    </div>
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
