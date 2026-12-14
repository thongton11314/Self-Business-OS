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

export const EXAMPLES = ["How did we do last month?", "What is waiting for my approval?", "Which location has the best margin this year?"];

/** The newest what-if draft in the conversation: a follow-up changes it (#332). */
export function lastScenario(turns: readonly { reply?: AskReply }[]): ScenarioDraftView | undefined {
  for (let i = turns.length - 1; i >= 0; i--) {
    const s = turns[i].reply?.scenarios;
    if (s && s.length > 0) return s[s.length - 1].draft;
  }
  return undefined;
}

export function AskScreen({ api }: { api: Pick<Api, "ask" | "save_scenario"> }) {
  const navigate = useNavigate();
  const [question, setQuestion] = useState("");
  const [turns, setTurns] = useState<Turn[]>([]);
  const m = useMutation({
    mutationFn: async ({ q, follow_up }: { q: string; follow_up?: ScenarioDraftView }) => ok(await api.ask({ question: q, follow_up })),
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
    <section className="mx-auto max-w-3xl space-y-4">
      <h1 className="text-2xl font-semibold">Ask Business OS</h1>
      <p className="text-sm text-slate-600 dark:text-slate-400">
        Ask in plain words. Answers use only what your access lets you see, and every screen still works without Ask. Names and contact details are hidden from the AI service and shown again here.
      </p>
      {turns.length === 0 && (
        <div className="flex flex-wrap gap-2">
          {EXAMPLES.map((x) => (
            <button key={x} type="button" className={button} onClick={() => void submit(undefined, x)}>
              {x}
            </button>
          ))}
        </div>
      )}
      <ol className="space-y-4" aria-label="Questions and answers">
        {turns.map((t, i) => (
          <li key={i} className="space-y-2">
            <p className="ml-auto w-fit max-w-[85%] rounded-xl bg-teal-50 px-3 py-2 text-sm dark:bg-teal-950">{t.question}</p>
            {!t.reply && !t.error && <p className="text-sm text-slate-500">Working it out…</p>}
            {t.error && (
              <p role="alert" className="text-sm text-red-700">
                {t.error}
              </p>
            )}
            {t.reply && (
              <div
                className={`max-w-[85%] rounded-xl border px-3 py-2 text-sm ${t.reply.outcome === AskOutcome.Answered ? "border-slate-200 dark:border-slate-800" : "border-amber-300 bg-amber-50 dark:bg-amber-950"}`}
              >
                <p className="whitespace-pre-wrap">{restore(t.reply.answer, t.reply.placeholders)}</p>
                {t.reply.scenarios.map((d, k) => (
                  <ScenarioDraftCard key={k} d={d} api={api} />
                ))}
                {t.reply.links.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-2">
                    {t.reply.links.map((l) => (
                      <button key={l.path} type="button" className={button} onClick={() => open(l, t.reply!)}>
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
      <form onSubmit={submit} className="flex gap-2">
        <label className="sr-only" htmlFor="ask-question">
          Your question
        </label>
        <input
          id="ask-question"
          className={`${input} flex-1`}
          autoFocus
          maxLength={2000}
          value={question}
          placeholder="Ask about money, people, time or documents"
          onChange={(e) => setQuestion(e.target.value)}
        />
        <button type="submit" className={button} disabled={m.isPending || !question.trim()}>
          {m.isPending ? "Asking…" : "Ask"}
        </button>
      </form>
    </section>
  );
}

export function AskPage() {
  const { api } = useAuth();
  if (!api) return <p>Loading…</p>;
  return <AskScreen api={api} />;
}
