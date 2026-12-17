// Tabs in the address (#365, decision 0037): a screen's tab lives in `?tab=`, so
// tasks, alerts, emails and Ask can open the exact tab, and back and forward move
// between tabs. A tab the person can't see (or an unknown one) falls back to the
// screen's default; the canister still decides what each tab shows.
import { useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useState } from "react";

/** The `tab` value in the current address, if any. */
export function tabFromAddress(search: string = window.location.search): string | null {
  return new URLSearchParams(search).get("tab");
}

/** The tab to show: the asked-for one when it is among those visible, else the fallback. */
export function pickTab<T extends string>(asked: string | null, visible: readonly T[], fallback: T): T {
  return asked !== null && (visible as readonly string[]).includes(asked) ? (asked as T) : fallback;
}

/** `search` with `tab` set, keeping every other parameter. */
export function withTab(search: string, tab: string): string {
  const q = new URLSearchParams(search);
  q.set("tab", tab);
  return `?${q.toString()}`;
}

/**
 * The screen's current tab and a setter that writes it to the address. Works
 * inside the app's router (a real navigation, so history works) and in tests
 * rendered without one (the address is replaced in place).
 */
export function useTabParam<T extends string>(visible: readonly T[], fallback: T): [T, (tab: T) => void] {
  const router = useRouter({ warn: false });
  const [asked, setAsked] = useState<string | null>(() => tabFromAddress(router ? router.history.location.search : undefined));
  // Follow every change of address, not only back and forward: a menu link to
  // another tab of the screen already open (Bank > Reconcile while on the
  // inbox) keeps the screen mounted, so reading the address once isn't enough.
  // The router's history tells us the new address at once; the browser's own
  // address can lag a moment behind it.
  useEffect(() => {
    if (router) return router.history.subscribe(({ location }: { location: { search: string } }) => setAsked(tabFromAddress(location.search)));
    const onPop = () => setAsked(tabFromAddress());
    window.addEventListener("popstate", onPop);
    return () => window.removeEventListener("popstate", onPop);
  }, [router]);
  const setTab = useCallback(
    (tab: T) => {
      setAsked(tab);
      const { pathname, search, hash } = router ? router.history.location : window.location;
      const next = `${pathname}${withTab(search, tab)}${hash}`;
      if (router) void router.history.push(next);
      else window.history.replaceState(window.history.state, "", next);
    },
    [router],
  );
  return [pickTab(asked, visible, fallback), setTab];
}

/** "General ledger" -> "general-ledger": the address form of a tab named by its label. */
export function tabSlug(label: string): string {
  return label
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
}

/** `useTabParam` for screens whose tabs are named by English labels: the address holds the slug. */
export function useSluggedTabParam<T extends string>(visible: readonly T[], fallback: T): [T, (tab: T) => void] {
  const slugs = visible.map(tabSlug);
  const [slug, setSlug] = useTabParam(slugs, tabSlug(fallback));
  const tab = visible[slugs.indexOf(slug)] ?? fallback;
  const set = useCallback((x: T) => setSlug(tabSlug(x)), [setSlug]);
  return [tab, set];
}

/** A record id named in the address, such as `?bill=7`, if it is a whole number. */
export function recordFromAddress(name: string, search: string = window.location.search): bigint | undefined {
  const v = new URLSearchParams(search).get(name);
  return v !== null && /^\d+$/.test(v) ? BigInt(v) : undefined;
}
