// Ask Business OS (#105; decision 0015, mockup boards 22 and 23): a question in
// plain words, an answer with how the numbers were worked out, and "Open this"
// links to the normal screens. The canister replaces personal details with
// placeholders such as [P1] before the question leaves Business OS; they are put
// back here, in the browser, and never stored.
import { useMutation, useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AskOutcome, type AskLink, type AskReply, type AskStep, type Placeholder, type ScenarioDraftView } from "../bindings/organization/organization";
import { periodLabel } from "../books/money";
import { Markdown } from "./Markdown";
import { button, primary } from "../books/style";
import { draftForLink, putDraft, putScenario } from "./drafts";
import { ScenarioDraftCard } from "./ScenarioDraftCard";
import { useT, type MessageKey } from "../i18n";

/** Puts personal details back where the canister left placeholders. */
export function restore(text: string, placeholders: readonly Placeholder[]): string {
  return text.replace(/\[P\d+\]/g, (t) => placeholders.find((p) => p.token === t)?.value ?? t);
}

/** A link path split for the router: "/reports?kind=pnl" → to "/reports", search {kind: "pnl"}. */
export function route(path: string): { to: string; search: Record<string, string> } {
  const [to, query = ""] = path.split("?", 2);
  return { to: to || "/", search: Object.fromEntries(new URLSearchParams(query)) };
}

type Turn = { question: string; reply?: AskReply; error?: string };

export const EXAMPLES: MessageKey[] = ["ask.example.lastMonth", "ask.example.waiting", "ask.example.margin"];

/** The newest what-if draft in the conversation: a follow-up changes it (#332). */
export function lastScenario(turns: readonly { reply?: AskReply }[]): ScenarioDraftView | undefined {
  for (let i = turns.length - 1; i >= 0; i--) {
    const s = turns[i].reply?.scenarios;
    if (s && s.length > 0) return s[s.length - 1].draft;
  }
  return undefined;
}

type AskApi = Pick<Api, "ask" | "save_scenario"> & Partial<Pick<Api, "ask_steps" | "rate_ask_answer">>;

/** One tool step in the person's words: "Read the profit and loss, Oct 2026 to Nov 2026". */
export function stepText(s: AskStep, t: ReturnType<typeof useT>["t"]): string {
  const from = s.from_period;
  const to = s.to_period;
  const months =
    from !== undefined && to !== undefined ? (from === to ? periodLabel(from) : t("ask.step.months", { from: periodLabel(from), to: periodLabel(to) })) : to !== undefined ? periodLabel(to) : "";
  const statement = s.tool === "financial_statement" && s.kind && Object.hasOwn(STATEMENT_KEYS, s.kind) ? STATEMENT_KEYS[s.kind] : undefined;
  const key = statement ?? (Object.hasOwn(STEP_KEYS, s.tool) ? STEP_KEYS[s.tool] : "ask.step.other");
  const text = t(key, { months }).replace(/,\s*$/, "");
  return s.failed ? t("ask.step.failed", { step: text }) : text;
}

/** The words for each tool Ask can run; anything else is "another tool". */
const STATEMENT_KEYS: Record<string, MessageKey> = {
  pnl: "ask.step.financial_statement.pnl",
  balance_sheet: "ask.step.financial_statement.balance_sheet",
  cash_flow: "ask.step.financial_statement.cash_flow",
};
const STEP_KEYS: Record<string, MessageKey> = {
  financial_statement: "ask.step.financial_statement",
  list_places: "ask.step.list_places",
  home_summary: "ask.step.home_summary",
  job_sites: "ask.step.job_sites",
  team_by_state: "ask.step.team_by_state",
  my_tasks: "ask.step.my_tasks",
  who_worked_when: "ask.step.who_worked_when",
  team_hours: "ask.step.team_hours",
  shift_requests: "ask.step.shift_requests",
  joining_and_leaving: "ask.step.joining_and_leaving",
  training_progress: "ask.step.training_progress",
  bills_and_invoices_due: "ask.step.bills_and_invoices_due",
  bank_inbox: "ask.step.bank_inbox",
  budget_vs_actual: "ask.step.budget_vs_actual",
  cash_forecast: "ask.step.cash_forecast",
  draft_journal: "ask.step.draft_journal",
  draft_invoice: "ask.step.draft_invoice",
  draft_scenario: "ask.step.draft_scenario",
  plan_move: "ask.step.plan_move",
};

/** Copy, thumbs up or down, Ask again (board 129, from Claude's apps). */
function AnswerActions({ text, api, again }: { text: string; api: AskApi; again: () => void }) {
  const { t } = useT();
  const [copied, setCopied] = useState(false);
  const rate = useMutation({ mutationFn: async (up: boolean) => ok(await api.rate_ask_answer!(up)) });
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  };
  const act = "inline-flex min-h-11 items-center gap-1 rounded-md px-2 text-xs text-slate-600 hover:bg-slate-100 disabled:opacity-60 dark:text-slate-300 dark:hover:bg-slate-800";
  return (
    <div className="-ml-2 flex flex-wrap items-center gap-1">
      <button type="button" className={act} onClick={() => void copy()}>
        <span aria-hidden>⧉</span> {copied ? t("ask.copied") : t("ask.copy")}
      </button>
      {api.rate_ask_answer && (
        <>
          <button
            type="button"
            className={act}
            aria-label={t("ask.good")}
            aria-pressed={rate.variables === true && rate.isSuccess}
            disabled={rate.isPending || rate.isSuccess}
            onClick={() => rate.mutate(true)}
          >
            <span aria-hidden>👍</span>
          </button>
          <button
            type="button"
            className={act}
            aria-label={t("ask.bad")}
            aria-pressed={rate.variables === false && rate.isSuccess}
            disabled={rate.isPending || rate.isSuccess}
            onClick={() => rate.mutate(false)}
          >
            <span aria-hidden>👎</span>
          </button>
        </>
      )}
      <button type="button" className={act} onClick={again}>
        <span aria-hidden>↻</span> {t("ask.again")}
      </button>
      {rate.isSuccess && <span className="text-xs text-slate-500">{t("ask.thanks")}</span>}
      {rate.isError && (
        <span role="alert" className="text-xs text-red-700">
          {rate.error instanceof Error ? rate.error.message : String(rate.error)}
        </span>
      )}
    </div>
  );
}

/** "How I worked this out": the tools Ask ran, closed until opened (from Claude's apps). */
function HowWorked({ steps }: { steps: readonly AskStep[] }) {
  const { t, tn } = useT();
  if (steps.length === 0) return null;
  return (
    <details className="rounded-lg border border-slate-200 px-3 py-2 text-sm text-slate-600 dark:border-slate-800 dark:text-slate-300">
      <summary className="cursor-pointer select-none">
        {t("ask.howWorked")} · {tn("ask.steps", steps.length)}
      </summary>
      <ol className="mt-2 list-decimal space-y-1 pl-5 text-slate-700 dark:text-slate-200">
        {steps.map((s, i) => (
          <li key={i}>{stepText(s, t)}</li>
        ))}
      </ol>
    </details>
  );
}

/** While Ask works: the tools it has run so far, from `ask_steps`. */
function Working({ api }: { api: AskApi }) {
  const { t } = useT();
  const q = useQuery({
    queryKey: ["ask_steps"],
    queryFn: async () => ok(await api.ask_steps!()),
    enabled: !!api.ask_steps,
    refetchInterval: 1500,
    gcTime: 0,
  });
  return (
    <div className="space-y-1 text-sm text-slate-600 dark:text-slate-300" role="status">
      {(q.data ?? []).map((s, i) => (
        <p key={i}>
          <span className="text-emerald-700" aria-hidden>
            ✓
          </span>{" "}
          {stepText(s, t)}
        </p>
      ))}
      <p className="flex items-center gap-2">
        <span className="inline-flex gap-1" aria-hidden>
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-teal-700" />
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-teal-700 [animation-delay:150ms]" />
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-teal-700 [animation-delay:300ms]" />
        </span>
        {t("ask.workingItOut")}
      </p>
    </div>
  );
}

function Who() {
  const { t } = useT();
  return (
    <p className="flex items-center gap-2 text-xs text-slate-500 dark:text-slate-400">
      <span className="grid h-5 w-5 place-items-center rounded-md bg-teal-700 text-[11px] font-bold text-white" aria-hidden>
        B
      </span>
      {t("ask.askBusinessOs")}
    </p>
  );
}

/**
 * The Ask conversation. On the Ask page it is the whole screen; in the side
 * panel (#388) it is `compact` and sends the `screen` it was opened beside.
 * Answers are drawn like Claude's chat replies (#672, boards 129 to 132).
 */
export function AskScreen({ api, screen, compact }: { api: AskApi; screen?: string; compact?: boolean }) {
  const { t } = useT();
  const navigate = useNavigate();
  const [question, setQuestion] = useState("");
  const [turns, setTurns] = useState<Turn[]>([]);
  const box = useRef<HTMLTextAreaElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const m = useMutation({
    mutationFn: async ({ q, follow_up }: { q: string; follow_up?: ScenarioDraftView }) => ok(await api.ask({ question: q, follow_up, screen })),
  });
  useEffect(() => {
    end.current?.scrollIntoView?.({ block: "nearest", behavior: "smooth" });
  }, [turns]);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
  }, [question]);
  const submit = async (e?: FormEvent, text = question) => {
    e?.preventDefault();
    const q = text.trim();
    if (!q || m.isPending) return;
    if (text === question) setQuestion("");
    const follow_up = lastScenario(turns);
    setTurns((t) => [...t, { question: q }]);
    try {
      const reply = await m.mutateAsync({ q, follow_up });
      setTurns((t) => t.map((x, i) => (i === t.length - 1 ? { ...x, reply } : x)));
    } catch (err) {
      setTurns((t) => t.map((x, i) => (i === t.length - 1 ? { ...x, error: err instanceof Error ? err.message : String(err) } : x)));
    }
  };
  const go = (path: string) => {
    const r = route(path);
    void navigate({ to: r.to, search: r.search as never });
  };
  const open = (l: AskLink, reply: AskReply) => {
    const draft = draftForLink(l.path, reply.drafts);
    if (draft) putDraft(draft);
    const scenario = reply.scenarios.at(-1);
    if (scenario && l.path.startsWith("/plans")) putScenario(scenario.draft);
    go(l.path);
  };
  const id = compact ? "ask-panel-question" : "ask-question";
  return (
    <section className={compact ? "flex flex-1 flex-col space-y-4" : "mx-auto max-w-3xl space-y-4"}>
      {!compact && <h1 className="text-2xl font-semibold">{t("ask.askBusinessOs")}</h1>}
      {!compact && <p className="text-sm text-slate-600 dark:text-slate-400">{t("ask.help")}</p>}
      {turns.length === 0 && (
        <div className="flex flex-wrap gap-2">
          {EXAMPLES.map((x) => (
            <button key={x} type="button" className={button} onClick={() => void submit(undefined, t(x))}>
              {t(x)}
            </button>
          ))}
        </div>
      )}
      <ol className="space-y-6" aria-label={t("ask.questionsAndAnswers")} aria-live="polite">
        {turns.map((turn, i) => {
          const last = i === turns.length - 1;
          return (
            <li key={i} className="space-y-3">
              <p className="ml-auto w-fit max-w-[85%] whitespace-pre-wrap rounded-2xl bg-teal-50 px-3 py-2 text-[15px] dark:bg-teal-950">{turn.question}</p>
              {!turn.reply && !turn.error && (
                <div className="space-y-2">
                  <Who />
                  <Working api={api} />
                </div>
              )}
              {turn.error && (
                <div role="alert" className="space-y-2 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-800 dark:border-red-900 dark:bg-red-950 dark:text-red-200">
                  <p className="font-medium">{t("ask.failedPlain")}</p>
                  <p className="text-xs">{turn.error}</p>
                  <button type="button" className={button} onClick={() => void submit(undefined, turn.question)}>
                    {t("ask.tryAgain")}
                  </button>
                </div>
              )}
              {turn.reply && turn.reply.outcome !== AskOutcome.Answered && (
                <div className="space-y-2 rounded-lg border border-amber-300 bg-amber-50 px-3 py-2 text-sm text-amber-950 dark:bg-amber-950 dark:text-amber-100">
                  <p className="whitespace-pre-wrap">{restore(turn.reply.answer, turn.reply.placeholders)}</p>
                  {turn.reply.outcome === AskOutcome.Failed && (
                    <button type="button" className={button} onClick={() => void submit(undefined, turn.question)}>
                      {t("ask.tryAgain")}
                    </button>
                  )}
                </div>
              )}
              {turn.reply && turn.reply.outcome === AskOutcome.Answered && (
                <div className="space-y-3">
                  <Who />
                  <Markdown text={turn.reply.answer} placeholders={turn.reply.placeholders} onLink={go} />
                  {turn.reply.scenarios.map((d, k) => (
                    <ScenarioDraftCard key={k} d={d} api={api} />
                  ))}
                  <HowWorked steps={turn.reply.steps ?? []} />
                  {turn.reply.links.length > 0 && (
                    <div className="flex flex-wrap gap-2">
                      {turn.reply.links.map((l) => (
                        <button
                          key={l.path}
                          type="button"
                          className="inline-flex min-h-11 items-center gap-1 rounded-lg border border-teal-200 bg-teal-50 px-3 text-sm font-semibold text-teal-900 hover:bg-teal-100 dark:border-teal-800 dark:bg-teal-950 dark:text-teal-100"
                          onClick={() => open(l, turn.reply!)}
                        >
                          {l.label} <span aria-hidden>→</span>
                        </button>
                      ))}
                    </div>
                  )}
                  <AnswerActions text={restore(turn.reply.answer, turn.reply.placeholders)} api={api} again={() => void submit(undefined, turn.question)} />
                  {last && (turn.reply.follow_ups ?? []).length > 0 && (
                    <div className="flex flex-wrap gap-2" aria-label={t("ask.followUps")}>
                      {turn.reply.follow_ups.map((f) => {
                        const text = restore(f, turn.reply!.placeholders);
                        return (
                          <button
                            key={f}
                            type="button"
                            disabled={m.isPending}
                            className="min-h-11 rounded-full border border-slate-200 bg-white px-3 text-sm text-slate-700 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
                            onClick={() => void submit(undefined, text)}
                          >
                            {text}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}
            </li>
          );
        })}
      </ol>
      <div ref={end} />
      <form onSubmit={submit} className={compact ? "mt-auto" : ""}>
        <label className="sr-only" htmlFor={id}>
          {t("ask.yourQuestion")}
        </label>
        <div className="flex items-end gap-2 rounded-xl border border-slate-300 bg-white p-2 focus-within:ring-2 focus-within:ring-teal-600 dark:border-slate-700 dark:bg-slate-900">
          <textarea
            id={id}
            ref={box}
            rows={1}
            className="max-h-[200px] min-h-10 min-w-0 flex-1 resize-none bg-transparent px-2 py-2 text-[15px] outline-none"
            autoFocus
            maxLength={2000}
            value={question}
            placeholder={turns.length ? t("ask.followUpPlaceholder") : t("ask.askAboutMoneyPeople")}
            onChange={(e) => setQuestion(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void submit();
              }
            }}
          />
          <button type="submit" className={primary} disabled={m.isPending || !question.trim()}>
            {m.isPending ? t("ask.asking") : t("ask.ask")}
          </button>
        </div>
        {!compact && <p className="mt-1 text-right text-xs text-slate-500">{t("ask.enterHint")}</p>}
      </form>
    </section>
  );
}

export function AskPage() {
  const { t } = useT();
  const { api } = useAuth();
  if (!api) return <p>{t("ask.loading")}</p>;
  return <AskScreen api={api} />;
}
