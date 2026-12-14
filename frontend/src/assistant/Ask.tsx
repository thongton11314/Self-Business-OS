// Ask Business OS (#105; decision 0015, mockup boards 22 and 23): a question in
// plain words, an answer with how the numbers were worked out, and "Open this"
// links to the normal screens. The canister replaces personal details with
// placeholders such as [P1] before the question leaves Business OS; they are put
// back here, in the browser, and never stored.
import { useMutation } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState, type FormEvent } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AskOutcome, type AskLink, type AskReply, type Placeholder, type ScenarioDraftView } from "../bindings/organization/organization";
import { button, input } from "../books/style";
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

/**
 * The Ask conversation. On the Ask page it is the whole screen; in the side
 * panel (#388) it is `compact` and sends the `screen` it was opened beside.
 */
export function AskScreen({ api, screen, compact }: { api: Pick<Api, "ask" | "save_scenario">; screen?: string; compact?: boolean }) {
  const { t } = useT();
  const navigate = useNavigate();
  const [question, setQuestion] = useState("");
  const [turns, setTurns] = useState<Turn[]>([]);
  const m = useMutation({
    mutationFn: async ({ q, follow_up }: { q: string; follow_up?: ScenarioDraftView }) => ok(await api.ask({ question: q, follow_up, screen })),
  });
  const submit = async (e?: FormEvent, text = question) => {
    e?.preventDefault();
    const q = text.trim();
    if (!q || m.isPending) return;
    setQuestion("");
    const follow_up = lastScenario(turns);
    setTurns((t) => [...t, { question: q }]);
    try {
      const reply = await m.mutateAsync({ q, follow_up });
      setTurns((t) => t.map((x, i) => (i === t.length - 1 ? { ...x, reply } : x)));
    } catch (err) {
      setTurns((t) => t.map((x, i) => (i === t.length - 1 ? { ...x, error: err instanceof Error ? err.message : String(err) } : x)));
    }
  };
  const open = (l: AskLink, reply: AskReply) => {
    const draft = draftForLink(l.path, reply.drafts);
    if (draft) putDraft(draft);
    const scenario = reply.scenarios.at(-1);
    if (scenario && l.path.startsWith("/plans")) putScenario(scenario.draft);
    const r = route(l.path);
    void navigate({ to: r.to, search: r.search as never });
  };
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
      <ol className="space-y-4" aria-label={t("ask.questionsAndAnswers")}>
        {turns.map((turn, i) => (
          <li key={i} className="space-y-2">
            <p className="ml-auto w-fit max-w-[85%] rounded-xl bg-teal-50 px-3 py-2 text-sm dark:bg-teal-950">{turn.question}</p>
            {!turn.reply && !turn.error && <p className="text-sm text-slate-500">{t("ask.workingItOut")}</p>}
            {turn.error && (
              <p role="alert" className="text-sm text-red-700">
                {turn.error}
              </p>
            )}
            {turn.reply && (
              <div
                className={`max-w-[85%] rounded-xl border px-3 py-2 text-sm ${turn.reply.outcome === AskOutcome.Answered ? "border-slate-200 dark:border-slate-800" : "border-amber-300 bg-amber-50 dark:bg-amber-950"}`}
              >
                <p className="whitespace-pre-wrap">{restore(turn.reply.answer, turn.reply.placeholders)}</p>
                {turn.reply.scenarios.map((d, k) => (
                  <ScenarioDraftCard key={k} d={d} api={api} />
                ))}
                {turn.reply.links.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-2">
                    {turn.reply.links.map((l) => (
                      <button key={l.path} type="button" className={button} onClick={() => open(l, turn.reply!)}>
                        {l.label}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            )}
          </li>
        ))}
      </ol>
      <form onSubmit={submit} className={compact ? "mt-auto flex gap-2" : "flex gap-2"}>
        <label className="sr-only" htmlFor={compact ? "ask-panel-question" : "ask-question"}>
          {t("ask.yourQuestion")}
        </label>
        <input
          id={compact ? "ask-panel-question" : "ask-question"}
          className={`${input} min-w-0 flex-1`}
          autoFocus
          maxLength={2000}
          value={question}
          placeholder={t("ask.askAboutMoneyPeople")}
          onChange={(e) => setQuestion(e.target.value)}
        />
        <button type="submit" className={button} disabled={m.isPending || !question.trim()}>
          {m.isPending ? t("ask.asking") : t("ask.ask")}
        </button>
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
