// Maintenance notice (#44): while the owner upgrades the app, its canisters are
// stopped for a minute or two and every call is rejected with IC0508 ("stopped")
// or IC0509 ("stopping"). Calls go through `watchMaintenance`, which notes such a
// rejection; the notice then covers the screen until a call gets through again.
import { useSyncExternalStore } from "react";
import { noteFailure, noteReached } from "./unreachable";

const STOPPED_CODES = new Set(["IC0508", "IC0509"]);
const STOPPED_TEXT = /\b(is stopped|is stopping)\b/i;

/** Whether an error from a canister call means the canister is stopped for an upgrade. */
export function isStoppedError(e: unknown): boolean {
  if (!e || typeof e !== "object") return false;
  const code = (e as { code?: { rejectErrorCode?: unknown; rejectMessage?: unknown } }).code;
  if (code && typeof code.rejectErrorCode === "string" && STOPPED_CODES.has(code.rejectErrorCode)) return true;
  const text = [(e as { message?: unknown }).message, code?.rejectMessage].filter((t) => typeof t === "string").join(" ");
  return /\bIC050[89]\b/.test(text) || STOPPED_TEXT.test(text);
}

let down = false;
const listeners = new Set<() => void>();
function set(value: boolean) {
  if (down === value) return;
  down = value;
  listeners.forEach((l) => l());
}

/** Test hook and the notice's "Try again" button. */
export function setMaintenance(value: boolean) {
  set(value);
}

export function useMaintenance(): boolean {
  return useSyncExternalStore(
    (l) => (listeners.add(l), () => listeners.delete(l)),
    () => down,
    () => down,
  );
}

/** Wraps a canister actor so a "canister stopped" rejection shows the notice and a later success clears it. */
export function watchMaintenance<T extends object>(actor: T): T {
  return new Proxy(actor, {
    get(target, prop, receiver) {
      const value = Reflect.get(target, prop, receiver);
      if (typeof value !== "function") return value;
      return (...args: unknown[]) => {
        const result = value.apply(target, args);
        if (!(result instanceof Promise)) return result;
        return result.then(
          (r) => (set(false), noteReached(), r),
          (e: unknown) => {
            if (isStoppedError(e)) set(true);
            // A 5xx or a dropped network gets one plain sentence (#516).
            else throw noteFailure(e);
            throw e;
          },
        );
      };
    },
  });
}

export function MaintenanceNotice({ onRetry }: { onRetry?: () => void }) {
  const isDown = useMaintenance();
  if (!isDown) return null;
  return (
    <div role="alertdialog" aria-modal="true" aria-labelledby="maintenance-title" className="fixed inset-0 z-50 flex items-center justify-center bg-white/90 p-6 dark:bg-slate-950/90">
      <div className="max-w-sm space-y-3 rounded-lg border border-slate-200 bg-white p-6 text-center shadow-lg dark:border-slate-800 dark:bg-slate-900">
        <h2 id="maintenance-title" className="text-lg font-semibold">
          Business OS is being updated
        </h2>
        <p className="text-sm text-slate-600 dark:text-slate-300">This takes a minute or two. Nothing you saved is lost. Try again shortly.</p>
        <button
          type="button"
          className="rounded-md bg-slate-900 px-4 py-2 text-sm font-medium text-white dark:bg-slate-100 dark:text-slate-900"
          onClick={() => {
            set(false);
            onRetry?.();
          }}
        >
          Try again
        </button>
      </div>
    </div>
  );
}
