// Can't reach Business OS (#516): when the gateway answers 5xx or the network
// is down, a call fails with the agent's raw text ("HTTP request failed: Status:
// 502 (Bad Gateway) Headers: [[…"). Calls go through `watchMaintenance`, which
// hands such failures here: the error is replaced by one plain sentence, and a
// banner with Try again shows until a call gets through. A screen still loading
// after 20 s gets the same banner, so "Loading…" never stays without an end.
// A stopped canister (an upgrade) is the maintenance notice's, not this.
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useState, useSyncExternalStore } from "react";
import { getLang, translate, useT } from "../i18n";

/** How long a screen may stay on "Loading…" before the banner shows. */
export const SLOW_MS = 20_000;

const NETWORK = /failed to fetch|networkerror|network error|load failed|fetch failed|err_network|err_internet_disconnected/i;

/** Whether a failed call means the app couldn't reach the canister at all. */
export function isUnreachableError(e: unknown): boolean {
  if (!e) return false;
  const text = e instanceof Error ? `${e.name} ${e.message}` : typeof e === "object" ? String((e as { message?: unknown }).message ?? "") : String(e);
  if (NETWORK.test(text)) return true;
  return /HTTP request failed/i.test(text) && /Status:\s*5\d\d\b/.test(text);
}

/** The plain sentence shown in place of the agent's text. */
export function unreachableMessage(): string {
  return translate(getLang(), "net.unreachable");
}

let down = false;
const listeners = new Set<() => void>();
function set(value: boolean) {
  if (down === value) return;
  down = value;
  listeners.forEach((l) => l());
}

/** Test hook and the banner's "Try again". */
export function setUnreachable(value: boolean) {
  set(value);
}

/** A call got through: the banner can go. */
export function noteReached() {
  set(false);
}

/** A call failed: shows the banner and returns the error to throw instead. */
export function noteFailure(e: unknown): unknown {
  if (!isUnreachableError(e)) return e;
  set(true);
  return new Error(unreachableMessage(), { cause: e });
}

function useUnreachable(): boolean {
  return useSyncExternalStore(
    (l) => (listeners.add(l), () => listeners.delete(l)),
    () => down,
    () => down,
  );
}

/** Whether any query with no data yet has been fetching for longer than SLOW_MS. */
export function useSlowLoading(client: QueryClient, ms: number = SLOW_MS): boolean {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const started = new Map<string, number>();
    const check = () => {
      const now = Date.now();
      for (const q of client.getQueryCache().getAll()) {
        const waiting = q.state.fetchStatus === "fetching" && q.state.status === "pending";
        if (!waiting) started.delete(q.queryHash);
        else if (!started.has(q.queryHash)) started.set(q.queryHash, now);
      }
      for (const hash of started.keys()) if (!client.getQueryCache().get(hash)) started.delete(hash);
      setSlow([...started.values()].some((t) => now - t >= ms));
    };
    const unsubscribe = client.getQueryCache().subscribe(check);
    const timer = setInterval(check, 1_000);
    check();
    return () => {
      unsubscribe();
      clearInterval(timer);
    };
  }, [client, ms]);
  return slow;
}

export function UnreachableBanner() {
  const client = useQueryClient();
  const isDown = useUnreachable();
  const slow = useSlowLoading(client);
  const { t } = useT();
  if (!isDown && !slow) return null;
  return (
    <div
      role="alert"
      className="fixed inset-x-0 bottom-4 z-40 mx-auto flex w-fit max-w-[calc(100%-2rem)] flex-wrap items-center gap-3 rounded-lg border border-amber-300 bg-amber-50 px-4 py-3 text-sm text-amber-950 shadow-lg dark:border-amber-700 dark:bg-amber-950 dark:text-amber-100"
    >
      <span>{t("net.unreachable")}</span>
      <button
        type="button"
        className="min-h-11 rounded-md bg-slate-900 px-4 text-sm font-medium text-white dark:bg-slate-100 dark:text-slate-900"
        onClick={() => {
          set(false);
          void client.refetchQueries({ type: "active" });
        }}
      >
        {t("net.tryAgain")}
      </button>
    </div>
  );
}
