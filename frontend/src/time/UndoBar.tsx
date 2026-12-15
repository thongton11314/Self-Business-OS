// Undo for a mistap (#459, board 58): for one minute after a clock-in or
// clock-out, Undo takes it back as if it never happened.
import { useEffect, useState } from "react";
import { useT } from "../i18n";

export type LastTap = { kind: "in" | "out"; atMs: number };
export const UNDO_MS = 60_000;

export function UndoBar({ tap, undo, nowMs }: { tap: LastTap; undo: () => Promise<unknown>; nowMs?: number }) {
  const { t } = useT();
  const [now, setNow] = useState(() => nowMs ?? Date.now());
  const [error, setError] = useState("");
  useEffect(() => {
    if (nowMs !== undefined) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [nowMs]);
  const left = Math.ceil((tap.atMs + UNDO_MS - (nowMs ?? now)) / 1000);
  if (left <= 0) return null;
  return (
    <div role="status" className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-slate-800 px-3 py-2 text-sm text-white">
      <span>{t(tap.kind === "in" ? "undo.clockedIn" : "undo.clockedOut")}</span>
      <button
        type="button"
        className="min-h-11 px-2 font-semibold text-teal-300 hover:underline"
        onClick={() =>
          undo().catch((e: Error) => {
            setError(e.message);
          })
        }
      >
        {t("undo.button", { seconds: `0:${String(left).padStart(2, "0")}` })}
      </button>
      {error && <span className="w-full text-amber-200">{error}</span>}
    </div>
  );
}
