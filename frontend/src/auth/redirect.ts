// Sign-in on phones without a second tab (#416). Internet Identity's popup opens
// as a new tab on a phone, and an in-app browser can't close it, which leaves
// the person on "you may close this page". On a phone the app goes to Internet
// Identity and comes back instead (the ICRC-167 URL transport): to a return
// page per way, `/auth/<way>`, that Internet Identity only sends people to if
// this address lists it in /.well-known/ii-auth-callbacks. The list names only
// the app's own icp0.io address, so anywhere else (ic0.app, a custom domain,
// local and CI builds) keeps the window.
import { isWay, type SignInWay } from "./ways";

export type ReturnMode = "sign-in" | "join" | "email";

const MODES: readonly ReturnMode[] = ["sign-in", "join", "email"];

export const returnPath = (way: SignInWay) => `/auth/${way}`;

let returnPages: ReadonlySet<string> = new Set();

/** Reads which return pages Internet Identity may send people to here. */
export async function loadReturnPages(fetcher: typeof fetch = fetch): Promise<void> {
  try {
    const r = await fetcher("/.well-known/ii-auth-callbacks", { cache: "no-store" });
    const body: unknown = r.ok ? await r.json() : undefined;
    const list = (body as { callbacks?: unknown } | undefined)?.callbacks;
    returnPages = new Set(Array.isArray(list) ? list.filter((c): c is string => typeof c === "string") : []);
  } catch {
    returnPages = new Set();
  }
}

/** A phone or tablet: touch first, where a second tab is easy to get stuck in. */
export function onPhone(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(pointer: coarse)").matches;
}

/** A path inside this app to return to; anything else goes home. */
export function safeNext(next: string | null | undefined): string {
  return next && next.startsWith("/") && !next.startsWith("//") && !next.startsWith("/\\") && !next.startsWith("/auth/") ? next : "/";
}

export const isMode = (v: unknown): v is ReturnMode => typeof v === "string" && (MODES as readonly string[]).includes(v);

/**
 * Where to send a phone to sign in with `way`, or nothing to use the window.
 * The return page comes back to where the person is now. The join code stays
 * in session storage (JoinPage), never in this address.
 */
export function redirectTo(way: SignInWay, mode: ReturnMode, here: Location = window.location): string | undefined {
  if (!isWay(way) || !onPhone() || !returnPages.has(`${here.origin}${returnPath(way)}`)) return undefined;
  const q = new URLSearchParams({ mode, next: safeNext(here.pathname + here.search) });
  return `${returnPath(way)}?${q}`;
}

const NOTICE = "bos.signInNotice";

/** Leaves a sentence for the sign-in screen after a full-page return. */
export function leaveNotice(text: string): void {
  sessionStorage.setItem(NOTICE, text);
}

/** The sentence a return page left, once. */
export function takeNotice(): string | undefined {
  const v = sessionStorage.getItem(NOTICE) ?? undefined;
  sessionStorage.removeItem(NOTICE);
  return v;
}

/** For tests. */
export function setReturnPages(pages: readonly string[]): void {
  returnPages = new Set(pages);
}
