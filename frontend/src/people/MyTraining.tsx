// Staff doing training (#626; decision 0081; boards 110 and 111). Today shows a
// "Training due" card with Continue and the latest finished programs; Me ›
// Training lists every copy and plays one step at a time. Quiz questions come
// without their right answers: the canister scores each try.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { TrainingStepKind, TrainingStepState, type MyTrainingView, type TrainingCopyView, type TrainingStaffStep } from "../bindings/organization/organization";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { AppLink } from "../nav/AppLink";
import { button, primary } from "../books/style";

export type MyTrainingApi = Pick<Api, "my_training" | "training_copy" | "training_step_done" | "answer_training_quiz" | "sign_training_step" | "signed_hr_doc_pdf">;

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";

/** The address that opens one copy in the player. */
export function copyPath(id: bigint): string {
  return `/me/training?copy=${String(id)}`;
}

/** Open copies, most urgent first. */
export function dueFirst(list: readonly MyTrainingView[]): MyTrainingView[] {
  return list.filter((c) => c.completed_at_ns === undefined).sort((a, b) => b.late_days - a.late_days || a.due_date.localeCompare(b.due_date));
}

/** Finished copies, newest first. */
export function finished(list: readonly MyTrainingView[]): MyTrainingView[] {
  return list.filter((c) => c.completed_at_ns !== undefined).sort((a, b) => Number((b.completed_at_ns ?? 0n) - (a.completed_at_ns ?? 0n)));
}

function shortDate(ns: bigint | undefined): string {
  if (ns === undefined) return "";
  return new Date(Number(ns / 1_000_000n)).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });
}

function dueDate(iso: string): string {
  const [y, m, d] = iso.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString(dateLocale(), { weekday: "short", month: "short", day: "numeric" });
}

/** A Sign step (#645) arrives as Read with its document. */
const SIGN = "Sign" as const;
type StepKindUi = TrainingStepKind | typeof SIGN;
const kindOf = (s: TrainingStaffStep): StepKindUi => (s.doc ? SIGN : s.kind);

const KIND: Record<StepKindUi, MessageKey> = {
  [TrainingStepKind.Read]: "train.kindRead",
  [TrainingStepKind.Watch]: "train.kindWatch",
  [TrainingStepKind.Quiz]: "train.kindQuiz",
  [TrainingStepKind.Show]: "train.kindShow",
  [SIGN]: "train.kindSign",
};

function savePdf(bytes: Uint8Array | number[], name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([new Uint8Array(bytes) as BlobPart], { type: "application/pdf" }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

const STATE: Record<TrainingStepState, MessageKey> = {
  [TrainingStepState.Done]: "myTrain.state.done",
  [TrainingStepState.Now]: "myTrain.state.now",
  [TrainingStepState.Waiting]: "myTrain.state.waiting",
  [TrainingStepState.Locked]: "myTrain.state.locked",
  [TrainingStepState.Later]: "myTrain.state.later",
};

function Bar({ done, total }: { done: number; total: number }) {
  const pct = total === 0 ? 0 : Math.round((done / total) * 100);
  return (
    <div className="h-2 w-full rounded-full bg-slate-200 dark:bg-slate-800" role="progressbar" aria-valuemin={0} aria-valuemax={total} aria-valuenow={done}>
      <div className="h-2 rounded-full bg-emerald-700" style={{ width: `${pct}%` }} />
    </div>
  );
}

function DueLine({ c }: { c: MyTrainingView | TrainingCopyView }) {
  const { t } = useT();
  const due = dueDate(c.due_date);
  if (c.late_days > 0) return <p className="text-sm font-medium text-red-700 dark:text-red-400">{t("myTrain.late", { date: due, days: String(c.late_days) })}</p>;
  return <p className="text-sm text-slate-600 dark:text-slate-400">{t("myTrain.due", { date: due })}</p>;
}

/** Today: what's due, with Continue, and the latest finished programs (board 110). */
export function MyTrainingCard({ api, principal }: { api: Pick<Api, "my_training">; principal?: string }) {
  const { t } = useT();
  const mine = useQuery({ queryKey: ["my_training", principal], queryFn: async () => ok(await api.my_training()), retry: false });
  const list = mine.data ?? [];
  const open = dueFirst(list);
  const done = finished(list).slice(0, 3);
  const late = open.filter((c) => c.late_days > 0).length;
  return (
    <>
      {open.length > 0 && (
        <section className={`${card} space-y-3`} aria-label={t("myTrain.dueTitle")}>
          <div className="flex items-center justify-between gap-2">
            <h2 className="font-semibold">{t("myTrain.dueTitle")}</h2>
            {late > 0 && <span className="rounded-full bg-red-100 px-2 text-xs font-medium text-red-800 dark:bg-red-950 dark:text-red-300">{t("myTrain.lateCount", { n: String(late) })}</span>}
          </div>
          {open.map((c) => (
            <div key={String(c.id)} className="flex items-center justify-between gap-3">
              <div className="min-w-0 flex-1 space-y-1">
                <p className="font-medium">{c.title}</p>
                <DueLine c={c} />
                <p className="text-sm text-slate-600 dark:text-slate-400">{t("myTrain.stepsDone", { done: String(c.steps_done), total: String(c.steps) })}</p>
                <Bar done={c.steps_done} total={c.steps} />
              </div>
              <AppLink path={copyPath(c.id)} className={`${primary} min-h-11`}>
                {c.steps_done === 0 ? t("myTrain.start") : t("myTrain.continue")}
              </AppLink>
            </div>
          ))}
          <p className="text-xs text-slate-500">{t("myTrain.paid")}</p>
        </section>
      )}
      {done.length > 0 && (
        <section className={`${card} space-y-2`} aria-label={t("myTrain.title")}>
          <div className="flex items-center justify-between gap-2">
            <h2 className="font-semibold">{t("myTrain.title")}</h2>
            <AppLink path="/me/training" className="text-sm font-medium text-emerald-800 underline dark:text-emerald-400">
              {t("myTrain.seeAll")}
            </AppLink>
          </div>
          <ul className="divide-y divide-slate-200 dark:divide-slate-800">
            {done.map((c) => (
              <li key={String(c.id)} className="flex min-h-11 items-center justify-between gap-2 py-2 text-sm">
                <span>✓ {c.title}</span>
                <span className="text-slate-500">{shortDate(c.completed_at_ns)}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

function copyFromAddress(): bigint | null {
  const p = new URLSearchParams(window.location.search).get("copy");
  return p && /^\d+$/.test(p) ? BigInt(p) : null;
}

function setCopyInAddress(id: bigint | null) {
  const url = new URL(window.location.href);
  if (id === null) url.searchParams.delete("copy");
  else url.searchParams.set("copy", String(id));
  window.history.replaceState(window.history.state, "", url);
}

/** Me › Training: every copy, or one copy in the player. */
export function MyTrainingScreen({ api, principal }: { api: MyTrainingApi; principal?: string }) {
  const { t } = useT();
  const [copy, setCopy] = useState<bigint | null>(copyFromAddress);
  const pick = (id: bigint | null) => {
    setCopy(id);
    setCopyInAddress(id);
  };
  const mine = useQuery({ queryKey: ["my_training", principal], queryFn: async () => ok(await api.my_training()), retry: false, enabled: copy === null });
  if (copy !== null) return <Player api={api} id={copy} principal={principal} onBack={() => pick(null)} />;
  const list = mine.data ?? [];
  const open = dueFirst(list);
  const done = finished(list);
  return (
    <section className="max-w-lg space-y-4">
      <h1 className="text-2xl font-semibold">{t("myTrain.title")}</h1>
      {mine.isSuccess && list.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("myTrain.none")}</p>}
      {open.map((c) => (
        <button key={String(c.id)} type="button" className={`${card} block w-full space-y-1 text-left`} onClick={() => pick(c.id)}>
          <span className="block font-medium">{c.title}</span>
          <DueLine c={c} />
          <span className="block text-sm text-slate-600 dark:text-slate-400">{t("myTrain.stepsDone", { done: String(c.steps_done), total: String(c.steps) })}</span>
          <Bar done={c.steps_done} total={c.steps} />
        </button>
      ))}
      {done.length > 0 && (
        <>
          <h2 className="font-semibold">{t("myTrain.finished")}</h2>
          <ul className={`${card} divide-y divide-slate-200 dark:divide-slate-800`}>
            {done.map((c) => (
              <li key={String(c.id)}>
                <button type="button" className="flex min-h-11 w-full items-center justify-between gap-2 py-2 text-left text-sm" onClick={() => pick(c.id)}>
                  <span>✓ {c.title}</span>
                  <span className="text-slate-500">{shortDate(c.completed_at_ns)}</span>
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

/** The first step to do now, or the first one waiting, for the player to show. */
export function currentStep(c: TrainingCopyView): number {
  const now = c.steps.findIndex((s) => s.state === TrainingStepState.Now);
  if (now >= 0) return now;
  const stuck = c.steps.findIndex((s) => s.state === TrainingStepState.Locked || s.state === TrainingStepState.Waiting);
  return stuck >= 0 ? stuck : Math.max(0, c.steps.length - 1);
}

function Player({ api, id, principal, onBack }: { api: MyTrainingApi; id: bigint; principal?: string; onBack: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const key = ["training_copy", principal, String(id)];
  const copy = useQuery({ queryKey: key, queryFn: async () => ok(await api.training_copy(id)), retry: false });
  const [error, setError] = useState("");
  const [result, setResult] = useState("");
  const store = (c: TrainingCopyView) => {
    qc.setQueryData(key, c);
    void qc.invalidateQueries({ queryKey: ["my_training"] });
  };
  const done = useMutation({
    mutationFn: async (step: number) => ok(await api.training_step_done(id, step)),
    onMutate: () => setError(""),
    onSuccess: (c) => {
      setResult("");
      store(c);
    },
    onError: (e) => setError(String((e as Error).message ?? e)),
  });
  const quiz = useMutation({
    mutationFn: async ({ step, answers }: { step: number; answers: number[] }) => ok(await api.answer_training_quiz(id, step, Uint32Array.from(answers))),
    onMutate: () => setError(""),
    onSuccess: (r) => {
      if (r.passed) setResult(t("myTrain.quizPassed", { score: String(r.score) }));
      else if (r.locked) setResult(t("myTrain.quizLocked", { score: String(r.score) }));
      else setResult(r.tries_left === undefined ? t("myTrain.quizAgain", { score: String(r.score) }) : t("myTrain.quizTriesLeft", { score: String(r.score), n: String(r.tries_left) }));
      store(r.copy);
    },
    onError: (e) => setError(String((e as Error).message ?? e)),
  });
  const sign = useMutation({
    mutationFn: async ({ step, name }: { step: number; name: string }) => ok(await api.sign_training_step(id, step, name)),
    onMutate: () => setError(""),
    onSuccess: (c) => {
      setResult(t("myTrain.signed"));
      store(c);
    },
    onError: (e) => setError(String((e as Error).message ?? e)),
  });
  const pdf = useMutation({
    mutationFn: async (s: TrainingStaffStep) => {
      const d = s.doc!;
      savePdf(ok(await api.signed_hr_doc_pdf(d.signature_id!)), `${d.name.replace(/[^\w-]+/g, "-").replace(/^-|-$/g, "") || "document"}-signed.pdf`);
    },
    onError: (e) => setError(String((e as Error).message ?? e)),
  });
  if (copy.isError)
    return (
      <section className="max-w-lg space-y-3">
        <button type="button" className="text-sm text-emerald-800 underline dark:text-emerald-400" onClick={onBack}>
          ‹ {t("myTrain.title")}
        </button>
        <p className="text-sm text-red-700">{t("myTrain.cantOpen")}</p>
      </section>
    );
  const c = copy.data;
  if (!c) return null;
  const at = currentStep(c);
  const step = c.steps[at];
  const doneCount = c.steps.filter((s) => s.state === TrainingStepState.Done).length;
  return (
    <section className="max-w-lg space-y-4">
      <button type="button" className="text-sm text-emerald-800 underline dark:text-emerald-400" onClick={onBack}>
        ‹ {t("myTrain.title")}
      </button>
      <div>
        <h1 className="text-2xl font-semibold">{c.title}</h1>
        {c.completed_at_ns === undefined ? (
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("myTrain.stepOf", { n: String(at + 1), total: String(c.steps.length) })}</p>
        ) : (
          <p className="text-sm font-medium text-emerald-800 dark:text-emerald-400">{t("myTrain.allDone")}</p>
        )}
        {c.completed_at_ns === undefined && <DueLine c={c} />}
      </div>
      <ol className="flex gap-1" aria-label={t("myTrain.stepsDone", { done: String(doneCount), total: String(c.steps.length) })}>
        {c.steps.map((s, i) => (
          <li
            key={i}
            className={`h-2 flex-1 rounded-full ${s.state === TrainingStepState.Done ? "bg-emerald-700" : i === at && c.completed_at_ns === undefined ? "bg-amber-600" : "bg-slate-200 dark:bg-slate-800"}`}
          />
        ))}
      </ol>
      {c.completed_at_ns === undefined && step && (
        <StepCard
          key={`${at}-${step.tries}-${step.state}`}
          step={step}
          signOffBy={c.sign_off_by}
          busy={done.isPending || quiz.isPending || sign.isPending}
          onDone={() => done.mutate(at)}
          onSign={(name) => sign.mutate({ step: at, name })}
          onAnswers={(answers) => quiz.mutate({ step: at, answers })}
        />
      )}
      {result && (
        <p role="status" className="text-sm">
          {result}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {c.completed_at_ns === undefined && <p className="text-xs text-slate-500">{c.on_clock ? t("myTrain.paid") : t("myTrain.paidLater")}</p>}
      <section className={`${card} space-y-2`}>
        <h2 className="font-semibold">{t("myTrain.allSteps")}</h2>
        <ol className="divide-y divide-slate-200 dark:divide-slate-800">
          {c.steps.map((s, i) => (
            <li key={i} className="py-2">
              <p className="font-medium">{s.title}</p>
              <p className="text-sm text-slate-600 dark:text-slate-400">
                {t(KIND[kindOf(s)])} · {t(STATE[s.state])}
                {s.kind === TrainingStepKind.Show && s.state !== TrainingStepState.Done && c.sign_off_by.length > 0 ? ` · ${t("myTrain.signsOff", { names: c.sign_off_by.join(", ") })}` : ""}
                {kindOf(s) === SIGN && s.state === TrainingStepState.Done && s.doc?.signed_at_ns !== undefined ? ` · ${t("myTrain.signedOn", { date: shortDate(s.doc.signed_at_ns) })}` : ""}
              </p>
              {kindOf(s) === SIGN && s.state === TrainingStepState.Done && s.doc?.signature_id !== undefined && (
                <button type="button" className="text-sm text-emerald-800 underline dark:text-emerald-400" disabled={pdf.isPending} onClick={() => pdf.mutate(s)}>
                  {t("myTrain.signedCopy")}
                </button>
              )}
            </li>
          ))}
        </ol>
      </section>
    </section>
  );
}

function StepCard({
  step,
  signOffBy,
  busy,
  onDone,
  onAnswers,
  onSign,
}: {
  step: TrainingStaffStep;
  signOffBy: readonly string[];
  busy: boolean;
  onDone: () => void;
  onAnswers: (a: number[]) => void;
  onSign: (name: string) => void;
}) {
  const { t } = useT();
  return (
    <article className={`${card} space-y-3`} aria-label={step.title}>
      <div className="flex items-center justify-between gap-2">
        <span className="rounded-md bg-amber-100 px-2 text-xs font-medium text-amber-900 dark:bg-amber-950 dark:text-amber-200">{t(KIND[kindOf(step)])}</span>
        {step.minutes > 0 && <span className="text-xs text-slate-500">{t("myTrain.minutes", { n: String(step.minutes) })}</span>}
      </div>
      <h2 className="text-lg font-semibold">{step.title}</h2>
      {step.body && <p className="whitespace-pre-line text-sm text-slate-700 dark:text-slate-300">{step.body}</p>}
      {step.kind === TrainingStepKind.Watch && step.url && (
        <a href={step.url} target="_blank" rel="noopener noreferrer" className="block text-sm font-medium text-emerald-800 underline dark:text-emerald-400">
          {t("myTrain.openVideo")}
        </a>
      )}
      {kindOf(step) === SIGN ? (
        <SignForm step={step} busy={busy} onSign={onSign} />
      ) : step.kind === TrainingStepKind.Quiz ? (
        step.state === TrainingStepState.Locked ? (
          <p className="text-sm text-slate-700 dark:text-slate-300">{t("myTrain.lockedNote")}</p>
        ) : (
          <Quiz step={step} busy={busy} onAnswers={onAnswers} />
        )
      ) : step.state === TrainingStepState.Waiting ? (
        <p className="text-sm text-slate-700 dark:text-slate-300">{t("myTrain.waitingNote", { names: signOffBy.join(", ") || t("myTrain.yourManager") })}</p>
      ) : (
        <button type="button" className={`${primary} min-h-11 w-full`} disabled={busy} onClick={onDone}>
          {step.kind === TrainingStepKind.Show ? t("myTrain.showDone") : t("myTrain.markDone")}
        </button>
      )}
    </article>
  );
}

/** Read the document, tick "I agree", type your name, Sign (the signing from #588). */
function SignForm({ step, busy, onSign }: { step: TrainingStaffStep; busy: boolean; onSign: (name: string) => void }) {
  const { t } = useT();
  const [agree, setAgree] = useState(false);
  const [name, setName] = useState("");
  const d = step.doc;
  if (!d) return <p className="text-sm text-red-700">{t("myTrain.noDoc")}</p>;
  if (d.signed_latest)
    return (
      <div className="space-y-3">
        <p className="text-sm text-slate-700 dark:text-slate-300">{t("myTrain.alreadySigned", { name: d.name, date: shortDate(d.signed_at_ns) })}</p>
        <button type="button" className={`${primary} min-h-11 w-full`} disabled={busy} onClick={() => onSign("")}>
          {t("myTrain.markDone")}
        </button>
      </div>
    );
  return (
    <form
      className="space-y-3"
      onSubmit={(e) => {
        e.preventDefault();
        onSign(name.trim());
      }}
    >
      <p className="text-sm font-medium">
        {d.name} <span className="font-normal text-slate-500">{t("hrDoc.version", { n: d.version })}</span>
      </p>
      <div role="region" aria-label={t("hrDoc.text")} className="max-h-[50vh] overflow-y-auto whitespace-pre-wrap rounded-md border border-slate-200 p-3 text-sm dark:border-slate-800">
        {d.body}
      </div>
      <label className="flex min-h-11 items-start gap-2 text-sm">
        <input type="checkbox" className="mt-1" checked={agree} onChange={(e) => setAgree(e.target.checked)} />
        <span>{t("hrDoc.agree")}</span>
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className="font-medium">{t("hrDoc.typeName")}</span>
        <input
          className="min-h-11 rounded-md border border-slate-300 px-3 dark:border-slate-700 dark:bg-slate-900"
          maxLength={120}
          autoComplete="name"
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
      </label>
      <button type="submit" className={`${primary} min-h-11 w-full`} disabled={busy || !agree || !name.trim()}>
        {t("hrDoc.sign")}
      </button>
      <p className="text-xs text-slate-500">{t("hrDoc.signHelp")}</p>
    </form>
  );
}

function Quiz({ step, busy, onAnswers }: { step: TrainingStaffStep; busy: boolean; onAnswers: (a: number[]) => void }) {
  const { t } = useT();
  const [q, setQ] = useState(0);
  const [answers, setAnswers] = useState<(number | undefined)[]>(() => step.questions.map(() => undefined));
  const question = step.questions[q];
  if (!question) return null;
  const chosen = answers[q];
  const last = q === step.questions.length - 1;
  const choose = (a: number) => setAnswers((xs) => xs.map((x, i) => (i === q ? a : x)));
  return (
    <div className="space-y-3">
      <p className="text-xs text-slate-500">
        {t("myTrain.questionOf", { n: String(q + 1), total: String(step.questions.length) })}
        {step.max_tries > 0 ? ` · ${t("myTrain.tryOf", { n: String(step.tries + 1), total: String(step.max_tries) })}` : ""}
      </p>
      <fieldset className="space-y-2">
        <legend className="font-medium">{question.prompt}</legend>
        {question.answers.map((a, i) => (
          <label
            key={i}
            className={`flex min-h-11 cursor-pointer items-center gap-3 rounded-lg border px-3 py-2 text-sm ${chosen === i ? "border-emerald-700 bg-emerald-50 dark:bg-emerald-950" : "border-slate-200 dark:border-slate-700"}`}
          >
            <input type="radio" name={`q${q}`} checked={chosen === i} onChange={() => choose(i)} />
            {a}
          </label>
        ))}
      </fieldset>
      <div className="flex gap-2">
        {q > 0 && (
          <button type="button" className={`${button} min-h-11`} onClick={() => setQ(q - 1)}>
            {t("myTrain.back")}
          </button>
        )}
        {last ? (
          <button type="button" className={`${primary} min-h-11 flex-1`} disabled={busy || answers.some((x) => x === undefined)} onClick={() => onAnswers(answers.map((x) => x ?? 0))}>
            {t("myTrain.check")}
          </button>
        ) : (
          <button type="button" className={`${primary} min-h-11 flex-1`} disabled={chosen === undefined} onClick={() => setQ(q + 1)}>
            {t("myTrain.next")}
          </button>
        )}
      </div>
      {step.pass_mark > 0 && (
        <p className="text-xs text-slate-500">
          {t("myTrain.passNote", { pass: String(step.pass_mark), total: String(step.questions.length) })}
          {step.max_tries > 0 ? ` ${t("myTrain.triesNote", { n: String(step.max_tries) })}` : ""}
        </p>
      )}
    </div>
  );
}

export function MyTrainingPage() {
  const { api, principal } = useAuth();
  if (!api) return null;
  return <MyTrainingScreen api={api} principal={principal} />;
}
