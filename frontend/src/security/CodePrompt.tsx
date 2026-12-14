// Asks for an authenticator code when a high-risk change was refused for want
// of one (#288). After a right code, the person repeats the change.
import { useEffect, useState } from "react";
import { Link } from "@tanstack/react-router";
import { useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { useT } from "../i18n";
import { CODE_EVENT, type CodeNeed } from "./codeEvents";

export function CodePrompt() {
  const { api } = useAuth();
  const [need, setNeed] = useState<CodeNeed | null>(null);
  useEffect(() => {
    const on = (e: Event) => setNeed((e as CustomEvent<CodeNeed>).detail);
    window.addEventListener(CODE_EVENT, on);
    return () => window.removeEventListener(CODE_EVENT, on);
  }, []);
  if (!need || !api) return null;
  return <CodePromptView need={need} api={api} onClose={() => setNeed(null)} />;
}

export function CodePromptView({ need, api, onClose }: { need: CodeNeed; api: Pick<Api, "confirm_code">; onClose: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [code, setCode] = useState("");
  const [state, setState] = useState<"idle" | "busy" | "wrong" | "done">("idle");
  const [error, setError] = useState<string | null>(null);
  const submit = async () => {
    setState("busy");
    setError(null);
    try {
      const right = ok(await api.confirm_code(code.trim()));
      setState(right ? "done" : "wrong");
      if (right) void qc.invalidateQueries({ queryKey: ["my_code_status"] });
    } catch (e) {
      setState("idle");
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div role="dialog" aria-modal="true" aria-labelledby="code-prompt" className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4">
      <div className="w-full max-w-sm rounded-lg bg-white p-5 shadow-lg dark:bg-slate-900">
        <h2 id="code-prompt" className="text-lg font-semibold">
          {t("codes.promptTitle")}
        </h2>
        {need === "setup" ? (
          <p className="mt-2 text-sm">
            {t("codes.setupFirst")}{" "}
            <Link to="/me" className="underline" onClick={onClose}>
              {t("codes.goToMe")}
            </Link>
          </p>
        ) : state === "done" ? (
          <p role="status" className="mt-2 text-sm text-teal-700 dark:text-teal-300">
            {t("codes.confirmed")}
          </p>
        ) : (
          <form
            className="mt-2 space-y-2"
            onSubmit={(e) => {
              e.preventDefault();
              void submit();
            }}
          >
            <p className="text-sm text-slate-600 dark:text-slate-400">{t("codes.promptHelp")}</p>
            <input
              aria-label={t("codes.code")}
              inputMode="numeric"
              autoComplete="one-time-code"
              maxLength={6}
              autoFocus
              className="w-32 rounded border border-slate-300 px-2 py-1 tracking-widest dark:border-slate-700 dark:bg-slate-900"
              value={code}
              onChange={(e) => setCode(e.target.value.replace(/\D/g, ""))}
            />
            {state === "wrong" && <p className="text-sm text-red-700">{t("codes.wrong")}</p>}
            {error && <p className="text-sm text-red-700">{error}</p>}
            <button type="submit" className="rounded bg-teal-700 px-3 py-1 text-sm text-white" disabled={code.length !== 6 || state === "busy"}>
              {t("codes.confirm")}
            </button>
          </form>
        )}
        <button type="button" className="mt-4 text-sm underline" onClick={onClose}>
          {t("codes.close")}
        </button>
      </div>
    </div>
  );
}
