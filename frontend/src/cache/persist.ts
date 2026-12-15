// A copy of screen data for the open tab only (#183, decision 0027). After a
// reload the last data shows at once while fresh data loads. The copy lives in
// sessionStorage, so closing the tab drops it; it is keyed to the signed-in
// person and the release, and wiped at sign-out or when someone else signs in.
// Decrypted private details and anything holding key material are never copied.
import { Principal } from "@icp-sdk/core/principal";
import { dehydrate, hydrate, type DehydratedState, type Query, type QueryClient } from "@tanstack/react-query";

export const STORE_KEY = "bos.screen-data";
/** Queries never copied: sealed or opened private details, key state and pay figures (#300), and receipt previews, whose page-only addresses die with the page (#387), and profile pictures (#389). */
const NEVER = new Set([
  "person_sensitive",
  "sensitive_open",
  "hr_key_version",
  "my_pay_stubs",
  "payroll-register",
  "payroll-people",
  "payroll-dashboard",
  "payroll-overview",
  "task-receipt",
  "picture",
]);
const WRITE_DELAY_MS = 1_000;

type Saved = { who: string; release: string; state: DehydratedState };

/** The release: the hashed name of the app's entry script, which changes with every build. */
export function currentRelease(): string {
  const entry = typeof document === "undefined" ? null : document.querySelector<HTMLScriptElement>('script[type="module"][src]');
  return entry?.getAttribute("src") ?? "dev";
}

function store(): Storage | undefined {
  try {
    return window.sessionStorage;
  } catch {
    return undefined; // blocked (private mode, sandboxed frame): run without the copy
  }
}

// JSON with bigint, byte arrays and sign-in IDs, which the canister's answers use.
// A Principal saves itself as {"__principal__": "<text>"} through its own toJSON;
// it must come back as a Principal, or `.toText()` on restored data fails (#382).
// A Map or Set (people's names by sign-in ID, for one) would otherwise save as
// `{}` and come back without `.get`, which crashed Admin after a reload (#479).
function encode(_: string, v: unknown): unknown {
  if (typeof v === "bigint") return { $big: v.toString() };
  if (v instanceof Uint8Array) return { $bytes: Array.from(v) };
  if (v instanceof Map) return { $map: Array.from(v.entries()) };
  if (v instanceof Set) return { $set: Array.from(v) };
  return v;
}
function decode(_: string, v: unknown): unknown {
  if (v && typeof v === "object" && !Array.isArray(v)) {
    const o = v as Record<string, unknown>;
    if (typeof o.$big === "string" && Object.keys(o).length === 1) return BigInt(o.$big);
    if (Array.isArray(o.$bytes) && Object.keys(o).length === 1) return Uint8Array.from(o.$bytes as number[]);
    if (typeof o.__principal__ === "string" && Object.keys(o).length === 1) return Principal.fromText(o.__principal__);
    if (Array.isArray(o.$map) && Object.keys(o).length === 1) return new Map(o.$map as [unknown, unknown][]);
    if (Array.isArray(o.$set) && Object.keys(o).length === 1) return new Set(o.$set as unknown[]);
  }
  return v;
}

function worthKeeping(q: Query): boolean {
  return q.state.status === "success" && !NEVER.has(String(q.queryKey[0]));
}

export function wipeCopy(): void {
  try {
    store()?.removeItem(STORE_KEY);
  } catch {
    // nothing to wipe
  }
}

/** Puts the saved copy back into the cache if it belongs to this person and release; otherwise drops it. */
export function restoreCopy(qc: QueryClient, who: string, release = currentRelease()): boolean {
  const raw = store()?.getItem(STORE_KEY);
  if (!raw) return false;
  try {
    const saved = JSON.parse(raw, decode) as Saved;
    if (saved.who !== who || saved.release !== release) {
      wipeCopy();
      return false;
    }
    hydrate(qc, saved.state);
    return true;
  } catch {
    wipeCopy();
    return false;
  }
}

/** Saves the cache a moment after it changes. Returns a function that stops saving. */
export function keepCopy(qc: QueryClient, who: string, release = currentRelease()): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const save = () => {
    timer = undefined;
    const s = store();
    if (!s) return;
    try {
      const state = dehydrate(qc, { shouldDehydrateQuery: worthKeeping, shouldDehydrateMutation: () => false });
      s.setItem(STORE_KEY, JSON.stringify({ who, release, state } satisfies Saved, encode));
    } catch {
      wipeCopy(); // storage full or data that can't be saved: run without the copy
    }
  };
  const stop = qc.getQueryCache().subscribe((e) => {
    if (e.type !== "updated" && e.type !== "removed") return;
    if (timer === undefined) timer = setTimeout(save, WRITE_DELAY_MS);
  });
  return () => {
    stop();
    if (timer !== undefined) clearTimeout(timer);
  };
}
