// People › Training (#625, decision 0081, boards 107 to 109): programs people do
// on their phone, and announcements they confirm they've read (#628). The
// Programs tab lists programs with done and late counts and starter templates;
// a program opens in the builder (steps, who it's for, when it's due), and
// Publish asks whether it's a small fix or everyone does it again. Who can
// build what is checked by the canister; the screen only hides what it refuses.
import { ProgressTab, type ProgressApi } from "./TrainingProgress";
import { useMutation, useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { HrDocView, JobTitleView, NodeView, TrainingPlanView, TrainingStepView, TrainingSummaryView } from "../bindings/organization/organization";
import { HrDocKind, NodeKindKey, TrainingStepKind } from "../bindings/organization/enums";
import { useAuth } from "../auth/auth";
import { useNodes } from "../shell/data";
import { shortDate, useT, type MessageKey } from "../i18n";
import { button, input, primary } from "../books/style";
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { AnnouncementsScreen, Picks, type AnnouncementApi } from "./Announcements";

export type TrainingApi = Pick<
  Api,
  | "training_programs"
  | "training_program"
  | "training_reach"
  | "training_publish_preview"
  | "training_templates"
  | "save_training_program"
  | "publish_training_program"
  | "archive_training_program"
  | "training_from_template"
  | "hr_docs"
>;

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const muted = "text-sm text-slate-600 dark:text-slate-400";
const DAY_MS = 86_400_000;

function isoDay(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export function blankPlan(): TrainingPlanView {
  return { title: "", audience: { companies: new BigUint64Array(), places: new BigUint64Array(), job_titles: new BigUint64Array() }, due_new_days: 14, steps: [] };
}

/** A Sign step (#645) goes over the wire as Read with a document: a new kind
 * would break existing clients. `0n` marks one whose document isn't picked yet. */
export const SIGN = "Sign" as const;
export type StepKindUi = TrainingStepKind | typeof SIGN;
export function kindOf(s: TrainingStepView): StepKindUi {
  return s.doc_id !== undefined ? SIGN : s.kind;
}

export function blankStep(kind: StepKindUi): TrainingStepView {
  if (kind === SIGN) return { kind: TrainingStepKind.Read, title: "", body: "", minutes: 2, pass_mark: 0, max_tries: 0, questions: [], doc_id: 0n };
  const base: TrainingStepView = { kind, title: "", body: "", minutes: 5, pass_mark: 0, max_tries: 0, questions: [] };
  if (kind === TrainingStepKind.Quiz) return { ...base, minutes: 3, pass_mark: 1, max_tries: 3, questions: [{ prompt: "", answers: ["", ""], right: 0 }] };
  if (kind === TrainingStepKind.Watch) return { ...base, url: "" };
  return base;
}

/** Only YouTube and Vimeo links, over https (the canister checks the same). */
export function videoLinkOk(url: string): boolean {
  const m = /^https:\/\/([^/?#]+)/.exec(url.trim());
  if (!m) return false;
  const host = m[1].replace(/^www\./, "").replace(/^m\./, "");
  return ["youtube.com", "youtu.be", "vimeo.com", "player.vimeo.com"].includes(host);
}

export function totalMinutes(steps: readonly TrainingStepView[]): number {
  return steps.reduce((n, s) => n + s.minutes, 0);
}

/** The address that opens one program in the builder. */
export function programPath(id: bigint | "new"): string {
  return `/people/training?tab=programs&program=${String(id)}`;
}

function programFromAddress(): bigint | "new" | null {
  const p = new URLSearchParams(window.location.search).get("program");
  if (p === "new") return "new";
  return p && /^\d+$/.test(p) ? BigInt(p) : null;
}

function setProgramInAddress(id: bigint | "new" | null) {
  const url = new URL(window.location.href);
  if (id === null) url.searchParams.delete("program");
  else url.searchParams.set("program", String(id));
  window.history.replaceState(window.history.state, "", url);
}

// --- Programs list (board 107) ---------------------------------------------

function DueText({ s }: { s: Pick<TrainingSummaryView, "due_new_days" | "due_fixed" | "repeat_months"> }) {
  const { t } = useT();
  const parts = [t("train.dueAfterStart", { n: s.due_new_days ?? 14 })];
  if (s.due_fixed) parts.push(t("train.dueBy", { date: shortDate(s.due_fixed) }));
  if (s.repeat_months) parts.push(t("train.repeatEvery", { n: s.repeat_months }));
  return <>{parts.join(" · ")}</>;
}

function DoneBar({ s }: { s: TrainingSummaryView }) {
  const { t } = useT();
  if (s.status === "draft") return <span className={muted}>{t("train.notPublished")}</span>;
  const pct = s.assigned === 0 ? 0 : Math.round((s.done / s.assigned) * 100);
  return (
    <div className="min-w-32">
      <div className="flex items-center gap-2">
        <div className="h-2 flex-1 rounded-full bg-slate-200 dark:bg-slate-800" aria-hidden="true">
          <div className="h-2 rounded-full bg-teal-700" style={{ width: `${pct}%` }} />
        </div>
        <span className="text-sm font-semibold tabular-nums">{t("train.doneOf", { done: s.done, total: s.assigned })}</span>
      </div>
      {s.late > 0 && <p className="text-xs text-red-700 dark:text-red-400">{t("train.lateN", { n: s.late })}</p>}
    </div>
  );
}

function StatusChip({ s }: { s: TrainingSummaryView }) {
  const { t } = useT();
  const published = s.status === "published";
  return (
    <div>
      <span
        className={`rounded-full px-2 py-0.5 text-xs font-semibold ${published ? "bg-green-50 text-green-800 dark:bg-green-950 dark:text-green-300" : "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"}`}
      >
        {published ? t("train.published") : t("train.draft")}
      </span>
      {s.has_draft && <p className="mt-1 text-xs text-amber-800 dark:text-amber-300">{t("train.unpublishedChanges")}</p>}
      {s.made_by_manager && <p className="mt-1 text-xs text-slate-500">{t("train.byManager", { name: s.made_by_manager })}</p>}
    </div>
  );
}

export function ProgramsTab({ api, principal, onOpen }: { api: TrainingApi; principal?: string; onOpen: (id: bigint) => void }) {
  const { t } = useT();
  const list = useQuery({ queryKey: ["training_programs", principal], queryFn: async () => ok(await api.training_programs()) });
  const templates = useQuery({ queryKey: ["training_templates"], queryFn: async () => ok(await api.training_templates()), staleTime: Infinity });
  const [error, setError] = useState("");
  const use = useMutation({
    mutationFn: async (key: string) => ok(await api.training_from_template(key)),
    onSuccess: (id) => onOpen(id),
    onError: (e: Error) => setError(e.message),
  });
  const rows = list.data ?? [];
  const published = rows.filter((r) => r.status === "published").length;
  const drafts = rows.length - published;
  const late = rows.reduce((n, r) => n + r.late, 0);
  const working = rows.reduce((n, r) => n + (r.assigned - r.done), 0);
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-3">
        <div className={card}>
          <p className={muted}>{t("train.tilePublished")}</p>
          <p className="text-2xl font-semibold tabular-nums">{published}</p>
          <p className={muted}>{t("train.tileDrafts", { n: drafts })}</p>
        </div>
        <div className={card}>
          <p className={muted}>{t("train.tileLate")}</p>
          <p className={`text-2xl font-semibold tabular-nums ${late > 0 ? "text-red-700 dark:text-red-400" : ""}`}>{late}</p>
          <p className={muted}>{t("train.tileLateSub")}</p>
        </div>
        <div className={card}>
          <p className={muted}>{t("train.tileWorking")}</p>
          <p className="text-2xl font-semibold tabular-nums">{working}</p>
          <p className={muted}>{t("train.tileWorkingSub")}</p>
        </div>
      </div>
      <div className="grid gap-4 lg:grid-cols-[1fr_20rem]">
        <div className={`${card} overflow-x-auto p-0`}>
          {list.isLoading && <p className="p-4">{t("train.loading")}</p>}
          {list.error && (
            <p role="alert" className="p-4">
              {list.error.message}
            </p>
          )}
          {list.data && rows.length === 0 && <p className={`p-4 ${muted}`}>{t("train.empty")}</p>}
          {rows.length > 0 && (
            <table className="w-full text-sm" aria-label={t("train.programs")}>
              <thead>
                <tr className="text-left text-xs text-slate-500">
                  <th scope="col" className="px-4 py-2">
                    {t("train.colProgram")}
                  </th>
                  <th scope="col" className="py-2 pr-3">
                    {t("train.colWho")}
                  </th>
                  <th scope="col" className="py-2 pr-3">
                    {t("train.colSteps")}
                  </th>
                  <th scope="col" className="py-2 pr-3">
                    {t("train.colStatus")}
                  </th>
                  <th scope="col" className="py-2 pr-3">
                    {t("train.colDone")}
                  </th>
                  <th scope="col" className="py-2 pr-3">
                    {t("train.colDue")}
                  </th>
                  <th scope="col" className="py-2 pr-4">
                    <span className="sr-only">{t("train.colActions")}</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {rows.map((s) => (
                  <tr key={String(s.id)} className="border-t border-slate-200 align-top dark:border-slate-800">
                    <th scope="row" className="px-4 py-3 text-left font-semibold">
                      {s.title}
                      {s.live_version > 0 && (
                        <span className="ml-2 rounded border border-slate-300 px-1 text-xs font-normal text-slate-600 dark:border-slate-700">{t("train.version", { n: s.live_version })}</span>
                      )}
                    </th>
                    <td className="py-3 pr-3">{s.audience_label}</td>
                    <td className="py-3 pr-3">{t("train.stepsMinutes", { n: s.steps, minutes: s.minutes })}</td>
                    <td className="py-3 pr-3">
                      <StatusChip s={s} />
                    </td>
                    <td className="py-3 pr-3">
                      <DoneBar s={s} />
                    </td>
                    <td className="py-3 pr-3">
                      <DueText s={s} />
                    </td>
                    <td className="py-3 pr-4">
                      <button type="button" className={button} onClick={() => onOpen(s.id)}>
                        {s.can_edit ? t("train.edit") : t("train.view")}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className={`border-t border-slate-200 px-4 py-3 text-xs dark:border-slate-800 ${muted}`}>{t("train.autoAssignNote")}</p>
        </div>
        <div className="space-y-4">
          <section className={card} aria-labelledby="train-templates">
            <h2 id="train-templates" className="mb-2 font-semibold">
              {t("train.templates")}
            </h2>
            <ul className="divide-y divide-slate-200 dark:divide-slate-800">
              {(templates.data ?? []).map((tp) => (
                <li key={tp.key} className="flex items-center justify-between gap-2 py-2 text-sm">
                  <span>{tp.title}</span>
                  <button type="button" className={button} disabled={use.isPending} onClick={() => use.mutate(tp.key)} aria-label={t("train.useTemplate", { name: tp.title })}>
                    {t("train.use")}
                  </button>
                </li>
              ))}
            </ul>
            <p className={`mt-2 text-xs ${muted}`}>{t("train.templatesNote")}</p>
            {error && (
              <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
                {error}
              </p>
            )}
          </section>
          <section className={card} aria-labelledby="train-who">
            <h2 id="train-who" className="mb-2 font-semibold">
              {t("train.whoCanPublish")}
            </h2>
            <dl className="space-y-2 text-sm">
              {(
                [
                  [t("train.whoAdmin"), t("train.whoAdminText")],
                  [t("train.whoHr"), t("train.whoHrText")],
                  [t("train.whoManager"), t("train.whoManagerText")],
                  [t("train.whoStaff"), t("train.whoStaffText")],
                ] as const
              ).map(([who, what]) => (
                <div key={who} className="grid grid-cols-[7rem_1fr] gap-2">
                  <dt className="font-semibold">{who}</dt>
                  <dd className={muted}>{what}</dd>
                </div>
              ))}
            </dl>
          </section>
        </div>
      </div>
    </div>
  );
}

// --- Builder (board 108) ---------------------------------------------------

const KIND_KEY: Record<StepKindUi, MessageKey> = {
  [TrainingStepKind.Read]: "train.kindRead",
  [TrainingStepKind.Watch]: "train.kindWatch",
  [TrainingStepKind.Quiz]: "train.kindQuiz",
  [TrainingStepKind.Show]: "train.kindShow",
  [SIGN]: "train.kindSign",
};

const KIND_STYLE: Record<StepKindUi, string> = {
  [TrainingStepKind.Read]: "bg-sky-50 text-sky-800 dark:bg-sky-950 dark:text-sky-300",
  [TrainingStepKind.Watch]: "bg-violet-50 text-violet-800 dark:bg-violet-950 dark:text-violet-300",
  [TrainingStepKind.Quiz]: "bg-amber-50 text-amber-800 dark:bg-amber-950 dark:text-amber-300",
  [TrainingStepKind.Show]: "bg-green-50 text-green-800 dark:bg-green-950 dark:text-green-300",
  [SIGN]: "bg-rose-50 text-rose-800 dark:bg-rose-950 dark:text-rose-300",
};

/** Published onboarding documents to sign (#588) at the companies the caller
 * runs; a company they can't read gives none. */
function useSignDocs(api: TrainingApi, companies: readonly NodeView[]): HrDocView[] {
  const qs = useQueries({
    queries: companies.map((c) => ({
      queryKey: ["training", "sign-docs", String(c.id)],
      retry: false,
      queryFn: async () => {
        const r = await api.hr_docs(c.id);
        return "Ok" in r ? r.Ok : [];
      },
    })),
  });
  return qs.flatMap((q) => q.data ?? []).filter((d) => d.kind === HrDocKind.Sign && !d.archived && d.latest);
}

function StepEditor({ step, n, docs, onChange }: { step: TrainingStepView; n: number; docs: readonly HrDocView[]; onChange: (s: TrainingStepView) => void }) {
  const { t } = useT();
  const field = "block space-y-1 text-sm";
  const set = (p: Partial<TrainingStepView>) => onChange({ ...step, ...p });
  const kind = kindOf(step);
  return (
    <div className="space-y-3 border-t border-slate-200 pt-3 dark:border-slate-800">
      <label className={field}>
        <span className="font-medium">{t("train.stepTitle")}</span>
        <input className={`${input} w-full`} value={step.title} maxLength={120} onChange={(e) => set({ title: e.target.value })} />
      </label>
      {step.kind === TrainingStepKind.Watch && (
        <label className={field}>
          <span className="font-medium">{t("train.videoLink")}</span>
          <input className={`${input} w-full`} type="url" value={step.url ?? ""} placeholder="https://www.youtube.com/watch?v=…" onChange={(e) => set({ url: e.target.value })} />
          {step.url && !videoLinkOk(step.url) && <span className="text-xs text-red-700 dark:text-red-400">{t("train.videoOnly")}</span>}
        </label>
      )}
      {kind === SIGN && (
        <div className="space-y-2">
          <label className={field}>
            <span className="font-medium">{t("train.signDoc")}</span>
            <select
              className={`${input} w-full`}
              value={step.doc_id ? String(step.doc_id) : ""}
              onChange={(e) => {
                const d = docs.find((x) => String(x.id) === e.target.value);
                set({ doc_id: d ? d.id : 0n, title: step.title || (d ? t("train.signTitle", { name: d.name }) : "") });
              }}
            >
              <option value="">{t("train.pickDoc")}</option>
              {docs.map((d) => (
                <option key={String(d.id)} value={String(d.id)}>
                  {d.name}
                </option>
              ))}
            </select>
          </label>
          {docs.length === 0 && <p className="text-xs text-slate-600 dark:text-slate-400">{t("train.noSignDocs")}</p>}
          {(() => {
            const d = docs.find((x) => x.id === step.doc_id);
            return d?.latest ? <p className="max-h-32 overflow-y-auto whitespace-pre-wrap rounded-md bg-slate-50 p-2 text-xs dark:bg-slate-900">{d.latest.body}</p> : null;
          })()}
          <p className="text-xs text-slate-600 dark:text-slate-400">{t("train.signHelp")}</p>
        </div>
      )}
      {kind !== TrainingStepKind.Quiz && kind !== SIGN && (
        <label className={field}>
          <span className="font-medium">{step.kind === TrainingStepKind.Show ? t("train.whatToShow") : step.kind === TrainingStepKind.Read ? t("train.text") : t("train.note")}</span>
          <textarea className={`${input} h-28 w-full`} value={step.body} maxLength={20000} onChange={(e) => set({ body: e.target.value })} />
        </label>
      )}
      {step.kind === TrainingStepKind.Quiz && (
        <div className="space-y-3">
          {step.questions.map((q, qi) => (
            <fieldset key={qi} className="space-y-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
              <legend className="px-1 text-sm font-medium">{t("train.questionN", { n: qi + 1, total: step.questions.length })}</legend>
              <input
                className={`${input} w-full`}
                aria-label={t("train.questionText", { n: qi + 1 })}
                value={q.prompt}
                maxLength={300}
                onChange={(e) => set({ questions: step.questions.map((x, i) => (i === qi ? { ...x, prompt: e.target.value } : x)) })}
              />
              {q.answers.map((a, ai) => (
                <div key={ai} className="flex items-center gap-2">
                  <input
                    type="radio"
                    name={`right-${n}-${qi}`}
                    checked={q.right === ai}
                    aria-label={t("train.rightAnswer", { n: ai + 1 })}
                    onChange={() => set({ questions: step.questions.map((x, i) => (i === qi ? { ...x, right: ai } : x)) })}
                  />
                  <input
                    className={`${input} flex-1`}
                    aria-label={t("train.answerN", { n: ai + 1 })}
                    value={a}
                    maxLength={300}
                    onChange={(e) => set({ questions: step.questions.map((x, i) => (i === qi ? { ...x, answers: x.answers.map((y, j) => (j === ai ? e.target.value : y)) } : x)) })}
                  />
                  {q.answers.length > 2 && (
                    <button
                      type="button"
                      className={button}
                      aria-label={t("train.removeAnswer", { n: ai + 1 })}
                      onClick={() =>
                        set({
                          questions: step.questions.map((x, i) =>
                            i === qi ? { ...x, answers: x.answers.filter((_, j) => j !== ai), right: x.right >= ai && x.right > 0 ? x.right - 1 : x.right } : x,
                          ),
                        })
                      }
                    >
                      ×
                    </button>
                  )}
                </div>
              ))}
              <div className="flex flex-wrap gap-2">
                {q.answers.length < 6 && (
                  <button type="button" className={button} onClick={() => set({ questions: step.questions.map((x, i) => (i === qi ? { ...x, answers: [...x.answers, ""] } : x)) })}>
                    {t("train.addAnswer")}
                  </button>
                )}
                {step.questions.length > 1 && (
                  <button
                    type="button"
                    className={button}
                    onClick={() => set({ questions: step.questions.filter((_, i) => i !== qi), pass_mark: Math.min(step.pass_mark, step.questions.length - 1) })}
                  >
                    {t("train.removeQuestion")}
                  </button>
                )}
              </div>
            </fieldset>
          ))}
          {step.questions.length < 20 && (
            <button type="button" className={button} onClick={() => set({ questions: [...step.questions, { prompt: "", answers: ["", ""], right: 0 }] })}>
              {t("train.addQuestion")}
            </button>
          )}
          <div className="flex flex-wrap gap-4">
            <label className={field}>
              <span className="font-medium">{t("train.passMark")}</span>
              <input className={`${input} w-24`} type="number" min={1} max={step.questions.length} value={step.pass_mark} onChange={(e) => set({ pass_mark: Number(e.target.value) })} />
            </label>
            <label className={field}>
              <span className="font-medium">{t("train.maxTries")}</span>
              <input className={`${input} w-24`} type="number" min={0} max={10} value={step.max_tries} onChange={(e) => set({ max_tries: Number(e.target.value) })} />
            </label>
          </div>
        </div>
      )}
      <label className={field}>
        <span className="font-medium">{t("train.minutes")}</span>
        <input className={`${input} w-24`} type="number" min={0} max={240} value={step.minutes} onChange={(e) => set({ minutes: Number(e.target.value) })} />
      </label>
    </div>
  );
}

function stepSub(s: TrainingStepView, t: ReturnType<typeof useT>["t"]): string {
  if (s.kind === TrainingStepKind.Quiz) return t("train.quizSub", { n: s.questions.length, pass: s.pass_mark, tries: s.max_tries });
  if (s.kind === TrainingStepKind.Watch) return t("train.watchSub", { minutes: s.minutes });
  if (kindOf(s) === SIGN) return s.doc_id ? t("train.signSub") : t("train.pickDoc");
  return t("train.minutesN", { n: s.minutes });
}

export function ProgramBuilder({
  api,
  id,
  nodes,
  titles,
  nowMs,
  onSaved,
  onClose,
  autoPublish = false,
}: {
  api: TrainingApi;
  id: bigint | null;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  nowMs: number;
  /** After saving; `publish` when Publish was pressed (a new program opens its dialog once it has an id). */
  onSaved: (id: bigint, publish: boolean) => void;
  onClose: () => void;
  /** Open the publish dialog straight away (a new program just saved by Publish). */
  autoPublish?: boolean;
}) {
  const { t } = useT();
  const qc = useQueryClient();
  const loaded = useQuery({ queryKey: ["training_program", id === null ? "new" : String(id)], enabled: id !== null, queryFn: async () => ok(await api.training_program(id!)) });
  const [edited, setPlan] = useState<TrainingPlanView | null>(id === null ? blankPlan() : null);
  const plan = edited ?? loaded.data?.plan ?? null;
  const [open, setOpen] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState("");
  const [publishing, setPublishing] = useState(autoPublish);
  const p = plan;
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const signDocs = useSignDocs(api, companies);
  const reach = useQuery({
    queryKey: ["training_reach", p?.audience.companies.join(), p?.audience.places.join(), p?.audience.job_titles.join()],
    enabled: !!p,
    retry: false,
    queryFn: async () => ok(await api.training_reach(p!.audience)),
  });
  const save = useMutation({
    mutationFn: async (thenPublish: boolean) => ({ newId: ok(await api.save_training_program(id, p!)), thenPublish }),
    onSuccess: ({ newId, thenPublish }) => {
      setSaved(t("train.savedDraft"));
      void qc.invalidateQueries({ queryKey: ["training_programs"] });
      void qc.invalidateQueries({ queryKey: ["training_program"] });
      if (thenPublish && id !== null) setPublishing(true);
      onSaved(newId, thenPublish);
    },
    onError: (e: Error) => setError(e.message),
  });
  if (id !== null && loaded.isLoading) return <p>{t("train.loading")}</p>;
  if (loaded.error) return <p role="alert">{loaded.error.message}</p>;
  if (!p) return null;
  const canEdit = id === null || !!loaded.data?.can_edit;
  const set = (x: Partial<TrainingPlanView>) => setPlan({ ...p, ...x });
  const setStep = (i: number, s: TrainingStepView) => set({ steps: p.steps.map((x, j) => (j === i ? s : x)) });
  const move = (i: number, by: number) => {
    const steps = [...p.steps];
    const [s] = steps.splice(i, 1);
    steps.splice(i + by, 0, s);
    set({ steps });
    setOpen(i + by);
  };
  const places = nodes.filter((n) => n.kind === NodeKindKey.Location && !n.archived);
  const live = loaded.data?.live_version ?? 0;
  return (
    <section className="space-y-4" aria-label={t("train.builder")}>
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <button type="button" className="text-sm text-teal-700 underline dark:text-teal-300" onClick={onClose}>
            {t("train.backToPrograms")}
          </button>
          <h2 className="text-xl font-semibold">{p.title || t("train.newProgram")}</h2>
          <p className={muted}>{live > 0 ? t("train.draftOfLive", { next: live + 1, live, n: loaded.data?.reach ?? 0 }) : t("train.notYetPublished")}</p>
        </div>
        {canEdit && (
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              className={button}
              disabled={save.isPending}
              onClick={() => {
                setError("");
                save.mutate(false);
              }}
            >
              {t("train.saveDraft")}
            </button>
            <button
              type="button"
              className={primary}
              disabled={save.isPending || p.steps.length === 0}
              onClick={() => {
                setError("");
                save.mutate(true);
              }}
            >
              {t("train.publishDots")}
            </button>
          </div>
        )}
      </header>
      {!canEdit && <p className="rounded-md bg-slate-100 p-2 text-sm dark:bg-slate-800">{t("train.readOnly")}</p>}
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {saved && !error && (
        <p role="status" className={muted}>
          {saved}
        </p>
      )}
      <div className="grid gap-4 lg:grid-cols-[1fr_22rem]">
        <div className="space-y-3">
          <label className="block space-y-1 text-sm">
            <span className="font-medium">{t("train.programTitle")}</span>
            <input className={`${input} w-full`} value={p.title} maxLength={120} disabled={!canEdit} onChange={(e) => set({ title: e.target.value })} />
          </label>
          <div className="flex items-baseline justify-between">
            <h3 className="font-semibold">{t("train.stepsHeading")}</h3>
            <span className={muted}>{t("train.aboutMinutes", { n: totalMinutes(p.steps) })}</span>
          </div>
          <ol className="space-y-2">
            {p.steps.map((s, i) => (
              <li key={i} className={`${card} ${open === i ? "border-teal-600" : ""}`}>
                <div className="flex items-center gap-3">
                  <span className="flex h-7 w-7 items-center justify-center rounded-full border border-slate-300 text-sm dark:border-slate-700">{i + 1}</span>
                  <span className={`rounded px-2 py-0.5 text-xs font-semibold ${KIND_STYLE[kindOf(s)]}`}>{t(KIND_KEY[kindOf(s)])}</span>
                  <button type="button" className="flex-1 text-left" aria-expanded={open === i} onClick={() => setOpen(open === i ? null : i)}>
                    <span className="block font-semibold">{s.title || t("train.untitledStep")}</span>
                    <span className="block text-xs text-slate-500">{stepSub(s, t)}</span>
                  </button>
                  {canEdit && (
                    <div className="flex gap-1">
                      <button type="button" className={button} disabled={i === 0} aria-label={t("train.moveUp", { n: i + 1 })} onClick={() => move(i, -1)}>
                        ↑
                      </button>
                      <button type="button" className={button} disabled={i === p.steps.length - 1} aria-label={t("train.moveDown", { n: i + 1 })} onClick={() => move(i, 1)}>
                        ↓
                      </button>
                      <button
                        type="button"
                        className={button}
                        aria-label={t("train.removeStep", { n: i + 1 })}
                        onClick={() => {
                          set({ steps: p.steps.filter((_, j) => j !== i) });
                          setOpen(null);
                        }}
                      >
                        ×
                      </button>
                    </div>
                  )}
                </div>
                {open === i && canEdit && <StepEditor step={s} n={i} docs={signDocs} onChange={(x) => setStep(i, x)} />}
              </li>
            ))}
          </ol>
          {canEdit && (
            <div className={card}>
              <p className="mb-2 text-sm">{t("train.addStep")}</p>
              <div className="flex flex-wrap gap-2">
                {[TrainingStepKind.Read, TrainingStepKind.Watch, TrainingStepKind.Quiz, TrainingStepKind.Show, SIGN].map((k) => (
                  <button
                    key={k}
                    type="button"
                    className={button}
                    disabled={p.steps.length >= 30}
                    onClick={() => {
                      set({ steps: [...p.steps, blankStep(k)] });
                      setOpen(p.steps.length);
                    }}
                  >
                    {t(KIND_KEY[k])}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
        <div className="space-y-4">
          <section className={`${card} space-y-3`} aria-labelledby="train-for">
            <h3 id="train-for" className="font-semibold">
              {t("train.whoFor")}
            </h3>
            <fieldset disabled={!canEdit} className="space-y-3">
              <Picks legend={t("ann.companies")} items={companies} picked={p.audience.companies} onChange={(ids) => set({ audience: { ...p.audience, companies: ids } })} />
              <Picks legend={t("ann.places")} items={places} picked={p.audience.places} onChange={(ids) => set({ audience: { ...p.audience, places: ids } })} />
              <Picks
                legend={t("ann.titles")}
                items={titles.filter((x) => !x.archived && x.id !== undefined).map((x) => ({ id: x.id!, name: x.name }))}
                picked={p.audience.job_titles}
                onChange={(ids) => set({ audience: { ...p.audience, job_titles: ids } })}
              />
            </fieldset>
            <p className="text-sm">
              {reach.data !== undefined ? (
                <strong>{t("train.peopleToday", { n: reach.data })}</strong>
              ) : reach.error ? (
                <span className="text-red-700 dark:text-red-400">{reach.error.message}</span>
              ) : null}{" "}
              {t("train.whoForNote")}
            </p>
          </section>
          <section className={`${card} space-y-3`} aria-labelledby="train-due">
            <h3 id="train-due" className="font-semibold">
              {t("train.whenDue")}
            </h3>
            <fieldset disabled={!canEdit} className="space-y-3">
              <label className="block space-y-1 text-sm">
                <span className="font-medium">{t("train.newPeopleDays")}</span>
                <input className={`${input} w-24`} type="number" min={0} max={365} value={p.due_new_days ?? 14} onChange={(e) => set({ due_new_days: Number(e.target.value) })} />
              </label>
              <label className="block space-y-1 text-sm">
                <span className="font-medium">{t("train.peopleHereNow")}</span>
                <input
                  className={`${input} w-44`}
                  type="date"
                  min={isoDay(nowMs)}
                  max={isoDay(nowMs + 365 * DAY_MS)}
                  value={p.due_fixed ?? ""}
                  onChange={(e) => set({ due_fixed: e.target.value || undefined })}
                />
              </label>
              <label className="block space-y-1 text-sm">
                <span className="font-medium">{t("train.repeatMonths")}</span>
                <input
                  className={`${input} w-24`}
                  type="number"
                  min={0}
                  max={60}
                  value={p.repeat_months ?? 0}
                  onChange={(e) => {
                    const n = Number(e.target.value);
                    set({ repeat_months: n > 0 ? n : undefined });
                  }}
                />
              </label>
            </fieldset>
          </section>
          <section className={`${card} space-y-2`}>
            <h3 className="font-semibold">{t("train.ifNotDone")}</h3>
            <p className={muted}>{t("train.ifNotDoneText")}</p>
          </section>
        </div>
      </div>
      {publishing && id !== null && <PublishDialog api={api} id={id} title={p.title} onClose={() => setPublishing(false)} onPublished={onClose} />}
    </section>
  );
}

// --- Publish (board 109) ---------------------------------------------------

export function PublishDialog({ api, id, title, onClose, onPublished }: { api: TrainingApi; id: bigint; title: string; onClose: () => void; onPublished: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const preview = useQuery({ queryKey: ["training_publish_preview", String(id)], queryFn: async () => ok(await api.training_publish_preview(id)), gcTime: 0 });
  const [again, setAgain] = useState(false);
  const [notify, setNotify] = useState(true);
  const [error, setError] = useState("");
  const publish = useMutation({
    mutationFn: async () => ok(await api.publish_training_program(id, again, notify)),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["training_programs"] });
      void qc.invalidateQueries({ queryKey: ["training_program"] });
      onPublished();
    },
    onError: (e: Error) => setError(e.message),
  });
  const v = preview.data;
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-slate-900/40 p-4">
      <div role="dialog" aria-modal="true" aria-labelledby="publish-title" className="max-h-full w-full max-w-xl space-y-4 overflow-y-auto rounded-xl bg-white p-6 shadow-xl dark:bg-slate-950">
        <div>
          <p className={muted}>{title}</p>
          <h2 id="publish-title" className="text-xl font-semibold">
            {v ? t("train.publishVersion", { n: v.version }) : t("train.publish")}
          </h2>
        </div>
        {preview.isLoading && <p>{t("train.loading")}</p>}
        {preview.error && <p role="alert">{preview.error.message}</p>}
        {v && (
          <>
            <div>
              <p className="text-sm font-semibold">{t("train.goesTo", { n: v.reach })}</p>
              <div className="mt-1 flex flex-wrap gap-1">
                {v.groups.map((g) => (
                  <span key={g.label} className="rounded border border-slate-200 px-2 py-0.5 text-xs dark:border-slate-700">
                    {g.label} · {g.count}
                  </span>
                ))}
              </div>
            </div>
            {!v.first && (
              <fieldset className="space-y-2">
                <legend className="text-sm font-semibold">{t("train.whatChanged", { n: v.version - 1 })}</legend>
                <label className={`grid grid-cols-[auto_1fr] gap-x-3 rounded-lg border p-3 ${!again ? "border-teal-600 bg-teal-50 dark:bg-teal-950" : "border-slate-200 dark:border-slate-800"}`}>
                  <input type="radio" name="publish-mode" className="row-span-2 mt-1" checked={!again} onChange={() => setAgain(false)} />
                  <span className="font-medium">{t("train.smallFix")}</span>
                  <span className={muted}>{t("train.smallFixText", { done: v.finished, working: v.working })}</span>
                </label>
                <label className={`grid grid-cols-[auto_1fr] gap-x-3 rounded-lg border p-3 ${again ? "border-teal-600 bg-teal-50 dark:bg-teal-950" : "border-slate-200 dark:border-slate-800"}`}>
                  <input type="radio" name="publish-mode" className="row-span-2 mt-1" checked={again} onChange={() => setAgain(true)} />
                  <span className="font-medium">{t("train.everyoneAgain")}</span>
                  <span className={muted}>{t("train.everyoneAgainText", { n: v.reach, date: shortDate(v.due_now) })}</span>
                </label>
              </fieldset>
            )}
            {v.first && <p className={muted}>{t("train.firstDue", { date: shortDate(v.due_now) })}</p>}
            <fieldset className="space-y-2">
              <legend className="text-sm font-semibold">{t("train.howTheyHear")}</legend>
              <label className="flex min-h-11 items-center gap-2 text-sm">
                <input type="checkbox" checked={notify} onChange={(e) => setNotify(e.target.checked)} />
                {t("train.notifyEmailPhone")}
              </label>
              <p className={`text-xs ${muted}`}>{t("train.todayCardNote")}</p>
            </fieldset>
            <div>
              <p className="text-sm font-semibold">{t("train.timeSpent")}</p>
              <p className={muted}>{t("train.timeSpentText")}</p>
            </div>
          </>
        )}
        {error && (
          <p role="alert" className="text-sm text-red-700 dark:text-red-400">
            {error}
          </p>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={button} onClick={onClose}>
            {t("ann.cancel")}
          </button>
          <button
            type="button"
            className={primary}
            disabled={!v || v.reach === 0 || publish.isPending}
            onClick={() => {
              setError("");
              publish.mutate();
            }}
          >
            {t("train.publishTo", { n: v?.reach ?? 0 })}
          </button>
        </div>
      </div>
    </div>
  );
}

// --- The page ----------------------------------------------------------------

type Tab = "programs" | "progress" | "announcements";
const TABS: readonly Tab[] = ["programs", "progress", "announcements"];

export function TrainingScreen({
  api,
  nodes,
  titles,
  nowMs,
  principal,
}: {
  api: TrainingApi & AnnouncementApi & ProgressApi;
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  nowMs: number;
  principal?: string;
}) {
  const { t } = useT();
  const [tab, setTab] = useTabParam(TABS, "programs");
  const [program, setProgram] = useState<bigint | "new" | null>(() => programFromAddress());
  const [autoPublish, setAutoPublish] = useState(false);
  const openProgram = (id: bigint | "new" | null, publish = false) => {
    setAutoPublish(publish);
    setProgram(id);
    setProgramInAddress(id);
  };
  return (
    <section className="space-y-4">
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className={muted}>{t("ann.crumb")}</p>
          <h1 className="text-2xl font-semibold">{t("menu.sub.training")}</h1>
          <p className={muted}>{t("train.sub")}</p>
        </div>
        {tab === "programs" && program === null && (
          <button type="button" className={primary} onClick={() => openProgram("new")}>
            {t("train.newProgram")}
          </button>
        )}
      </header>
      <Tabs
        label={t("menu.sub.training")}
        tabs={[
          ["programs", t("train.programs")],
          ["progress", t("prog.tab")],
          ["announcements", t("ann.heading")],
        ]}
        value={tab}
        onChange={(x) => {
          openProgram(null);
          setTab(x);
        }}
      />
      {tab === "programs" &&
        (program === null ? (
          <ProgramsTab api={api} principal={principal} onOpen={(id) => openProgram(id)} />
        ) : (
          <ProgramBuilder
            key={String(program)}
            api={api}
            id={program === "new" ? null : program}
            nodes={nodes}
            titles={titles}
            nowMs={nowMs}
            autoPublish={autoPublish}
            onSaved={(id, publish) => {
              if (program === "new") openProgram(id, publish);
            }}
            onClose={() => openProgram(null)}
          />
        ))}
      {tab === "progress" && <ProgressTab api={api} nodes={nodes} principal={principal} />}
      {tab === "announcements" && <AnnouncementsScreen api={api} nodes={nodes} titles={titles} nowMs={nowMs} principal={principal} />}
    </section>
  );
}

export function TrainingPage() {
  const { api, principal } = useAuth();
  const nodes = useNodes(true);
  const [nowMs] = useState(() => Date.now());
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, retry: false, queryFn: async () => ok(await api!.list_catalogs()) });
  if (!api) return null;
  return <TrainingScreen api={api} nodes={nodes.data ?? []} titles={catalogs.data?.job_titles ?? []} nowMs={nowMs} principal={principal} />;
}
