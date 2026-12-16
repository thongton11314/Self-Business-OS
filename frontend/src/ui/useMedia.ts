// Follows a CSS media query, for layouts that change shape on phones (#507).
// Without `matchMedia` (unit tests, old browsers) the query counts as not matching,
// so the desktop layout shows.
import { useEffect, useState } from "react";

function matches(query: string) {
  return typeof window !== "undefined" && typeof window.matchMedia === "function" && window.matchMedia(query).matches;
}

export function useMedia(query: string) {
  const [on, setOn] = useState(() => matches(query));
  useEffect(() => {
    if (typeof window.matchMedia !== "function") return;
    const list = window.matchMedia(query);
    const update = () => setOn(list.matches);
    update();
    list.addEventListener?.("change", update);
    return () => list.removeEventListener?.("change", update);
  }, [query]);
  return on;
}

/** Under 640 px, Tailwind's `sm` breakpoint. */
export const PHONE = "(max-width: 639px)";

/** From 1024 px, Tailwind's `lg` breakpoint. */
export const DESKTOP = "(min-width: 1024px)";
