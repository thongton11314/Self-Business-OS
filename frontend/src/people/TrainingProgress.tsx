// Training › Progress (#627; decision 0081; board 112): who has done what at a
// place, the sign-offs waiting for the caller, quizzes to let someone try again,
// and who is late or expired, with Remind. Managers see their own place, HR
// their companies' places, the owner every place. Export CSV for an inspector.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { TrainingCellStatus, type NodeView, type TrainingCellView, type TrainingGridView, type TrainingSignOffView } from "../bindings/organization/organization";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { button, input, primary } from "../books/style";

export type ProgressApi = Pick<Api, "training_places" | "training_progress" | "sign_off_training" | "training_not_yet" | "reset_training_quiz" | "remind_training" | "training_progress_csv">;

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const muted = "text-sm text-slate-600 dark:text-slate-400";

const TONE: Record<TrainingCellStatus, string> = {
  [TrainingCellStatus.Done]: "bg-emerald-100 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-200",
  [TrainingCellStatus.InProgress]: "bg-blue-100 text-blue-900 dark:bg-blue-950 dark:text-blue-200",
  [TrainingCellStatus.SignOff]: "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200",
  [TrainingCellStatus.Locked]: "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200",
  [TrainingCellStatus.Late]: "bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-200",
  [TrainingCellStatus.Expired]: "bg-red-100 text-red-900 dark:bg-red-950 dark:text-red-200",
  [TrainingCellStatus.NotStarted]: "bg-slate-100 text-slate-800 dark:bg-slate-800 dark:text-slate-200",
  [TrainingCellStatus.NotNeeded]: "",
};

function day(iso: string): string {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });
}

/** The words in one grid cell, as on board 112. */
export function cellText(c: TrainingCellView, t: (k: MessageKey, v?: Record<string, string>) => string): string {
  const date = c.date ? day(c.date) : "";
  switch (c.status) {
    case TrainingCellStatus.Done:
      return t("prog.cell.done", { date });
    case TrainingCellStatus.InProgress:
      return t("prog.cell.progress", { done: String(c.steps_done), total: String(c.steps) });
    case TrainingCellStatus.SignOff:
      return t("prog.cell.signOff");
    case TrainingCellStatus.Locked:
      return t("prog.cell.locked");
    case TrainingCellStatus.Late:
      return t("prog.cell.late", { days: String(c.late_days) });
    case TrainingCellStatus.Expired:
      return t("prog.cell.expired", { date });
    case TrainingCellStatus.NotStarted:
      return t("prog.cell.due", { date });
    case TrainingCellStatus.NotNeeded:
      return t("prog.cell.notNeeded");
  }
}

function errText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

function SignOffCard({ item, api, onDone }: { item: TrainingSignOffView; api: ProgressApi; onDone: () => void }) {
  const { t } = useT();
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const sign = useMutation({
    mutationFn: async () => ok(await api.sign_off_training(item.copy_id, item.step, note.trim() ? note.trim() : null)),
    onSuccess: onDone,
    onError: (e) => setError(errText(e)),
  });
  const back = useMutation({
    mutationFn: async () => ok(await api.training_not_yet(item.copy_id, item.step)),
    onSuccess: onDone,
    onError: (e) => setError(errText(e)),
  });
  return (
    <div className="space-y-2 border-t border-slate-200 pt-3 first:border-t-0 first:pt-0 dark:border-slate-800">
      <p className="font-medium">
        {item.person} · {item.program}
      </p>
      <p className={muted}>
        {t("prog.showSummary", { step: item.step_title, done: String(item.steps_done), total: String(item.steps) })}
        {item.quiz_score !== undefined && item.quiz_questions !== undefined ? ` ${t("prog.quizScore", { score: String(item.quiz_score), total: String(item.quiz_questions) })}` : ""}
      </p>
      {item.can_sign ? (
        <>
          <label className="block text-sm">
            {t("prog.note")}
            <input className={`${input} mt-1 w-full`} value={note} maxLength={500} onChange={(e) => setNote(e.target.value)} />
          </label>
          <div className="flex gap-2">
            <button type="button" className={primary} disabled={sign.isPending} onClick={() => sign.mutate()}>
              {t("prog.signOff")}
            </button>
            <button type="button" className={button} disabled={back.isPending} onClick={() => back.mutate()}>
              {t("prog.notYet")}
            </button>
          </div>
        </>
      ) : (
        <p className={muted}>{t("prog.ownSignOff")}</p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

function SidePanels({ g, api, refresh }: { g: TrainingGridView; api: ProgressApi; refresh: () => void }) {
  const { t } = useT();
  const [error, setError] = useState("");
  const reset = useMutation({ mutationFn: async (x: { copy: bigint; step: number }) => ok(await api.reset_training_quiz(x.copy, x.step)), onSuccess: refresh, onError: (e) => setError(errText(e)) });
  const remind = useMutation({ mutationFn: async (copy: bigint) => ok(await api.remind_training(copy)), onSuccess: refresh, onError: (e) => setError(errText(e)) });
  return (
    <aside className="space-y-4">
      <section className={`${card} space-y-3`} aria-label={t("prog.waiting")}>
        <div className="flex items-center justify-between">
          <h2 className="font-semibold">{t("prog.waiting")}</h2>
          <span className="rounded-full bg-amber-100 px-2 text-xs font-medium text-amber-900">{g.sign_offs.length + g.locked.length}</span>
        </div>
        {g.sign_offs.length === 0 && g.locked.length === 0 && <p className={muted}>{t("prog.nothingWaiting")}</p>}
        {g.sign_offs.map((s) => (
          <SignOffCard key={`${s.copy_id}-${s.step}`} item={s} api={api} onDone={refresh} />
        ))}
        {g.locked.map((l) => (
          <div key={`${l.copy_id}-${l.step}`} className="flex items-center justify-between gap-2 border-t border-slate-200 pt-3 dark:border-slate-800">
            <div>
              <p className="font-medium">
                {l.person} · {l.program}
              </p>
              <p className={muted}>{t("prog.lockedSummary", { n: String(l.tries) })}</p>
            </div>
            <button type="button" className={button} disabled={reset.isPending} onClick={() => reset.mutate({ copy: l.copy_id, step: l.step })}>
              {t("prog.tryAgain")}
            </button>
          </div>
        ))}
        <p className="text-xs text-slate-500">{t("prog.whoSigns")}</p>
      </section>
      <section className={`${card} space-y-3`} aria-label={t("prog.lateTitle")}>
        <div className="flex items-center justify-between">
          <h2 className="font-semibold">{t("prog.lateTitle")}</h2>
          <span className="rounded-full bg-red-100 px-2 text-xs font-medium text-red-900">{g.late.length}</span>
        </div>
        {g.late.length === 0 && <p className={muted}>{t("prog.noneLate")}</p>}
        {g.late.map((l) => (
          <div key={String(l.copy_id)} className="flex items-center justify-between gap-2">
            <div>
              <p className="font-medium">{l.person}</p>
              <p className={muted}>{l.expired ? t("prog.expiredLine", { program: l.program, date: day(l.due_date) }) : t("prog.lateLine", { program: l.program, date: day(l.due_date) })}</p>
            </div>
            <button type="button" className={button} disabled={l.reminded || remind.isPending} onClick={() => remind.mutate(l.copy_id)}>
              {l.reminded ? t("prog.reminded") : t("prog.remind")}
            </button>
          </div>
        ))}
      </section>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </aside>
  );
}

export function ProgressTab({ api, nodes, principal }: { api: ProgressApi; nodes: readonly NodeView[]; principal?: string }) {
  const { t } = useT();
  const qc = useQueryClient();
  const places = useQuery({ queryKey: ["training_places", principal], queryFn: async () => ok(await api.training_places()), retry: false });
  const [picked, setPicked] = useState<bigint | null>(null);
  const place = picked ?? places.data?.[0] ?? null;
  const grid = useQuery({
    queryKey: ["training_progress", principal, String(place)],
    queryFn: async () => ok(await api.training_progress(place!)),
    enabled: place !== null,
    retry: false,
  });
  const [error, setError] = useState("");
  const csv = useMutation({
    mutationFn: async () => ok(await api.training_progress_csv(place!)),
    onSuccess: (text) => {
      const url = URL.createObjectURL(new Blob([text], { type: "text/csv" }));
      const a = document.createElement("a");
      a.href = url;
      a.download = "training-progress.csv";
      a.click();
      URL.revokeObjectURL(url);
    },
    onError: (e) => setError(errText(e)),
  });
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: ["training_progress"] });
    void qc.invalidateQueries({ queryKey: ["training_programs"] });
  };
  const name = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? String(id);
  if (places.isSuccess && places.data.length === 0) return <p className={muted}>{t("prog.noPlaces")}</p>;
  const g = grid.data;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <p className={muted}>{place !== null ? t("prog.sub", { place: name(place) }) : ""}</p>
        <div className="flex gap-2">
          {(places.data?.length ?? 0) > 1 && (
            <label className="text-sm">
              <span className="sr-only">{t("prog.place")}</span>
              <select className={input} value={place === null ? "" : String(place)} onChange={(e) => setPicked(BigInt(e.target.value))}>
                {Array.from(places.data ?? []).map((p) => (
                  <option key={String(p)} value={String(p)}>
                    {name(p)}
                  </option>
                ))}
              </select>
            </label>
          )}
          <button type="button" className={button} disabled={place === null || csv.isPending} onClick={() => csv.mutate()}>
            {t("prog.csv")}
          </button>
        </div>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {g && (
        <div className="grid gap-4 lg:grid-cols-[1fr_22rem]">
          <section className={`${card} overflow-x-auto`}>
            {g.rows.length === 0 || g.columns.length === 0 ? (
              <p className={muted}>{t("prog.empty")}</p>
            ) : (
              <table className="w-full text-sm">
                <thead>
                  <tr>
                    <th className="py-2 pr-3 text-left font-medium text-slate-500">{t("prog.person")}</th>
                    {g.columns.map((c) => (
                      <th key={String(c.program_id)} className="px-2 py-2 text-left font-medium text-slate-500">
                        {c.title}
                        {c.repeat_months !== undefined ? ` ${t("prog.repeats", { n: String(c.repeat_months) })}` : ""}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {g.rows.map((r) => (
                    <tr key={String(r.person_id)} className="border-t border-slate-200 dark:border-slate-800">
                      <th scope="row" className="py-2 pr-3 text-left font-medium">
                        {r.name}
                        <span className="block text-xs font-normal text-slate-500">{[r.job_title, r.starts ? t("prog.starts", { date: day(r.starts) }) : undefined].filter(Boolean).join(" · ")}</span>
                      </th>
                      {r.cells.map((c) => (
                        <td key={String(c.program_id)} className="px-2 py-2">
                          <span className={`whitespace-nowrap rounded-full px-2 py-0.5 text-xs font-medium ${TONE[c.status] || "text-slate-500"}`}>{cellText(c, t)}</span>
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            <p className="mt-3 text-xs text-slate-500">{t("prog.csvNote")}</p>
          </section>
          <SidePanels g={g} api={api} refresh={refresh} />
        </div>
      )}
    </div>
  );
}
