// One tab bar for every screen (#371): the same look, `role="tab"` with
// `aria-selected`, and arrow keys, Home and End to move between tabs (the WAI-ARIA
// tabs pattern). The tab itself lives in the address through `useTabParam` (#365).
// The row never wraps (#511): on a phone it scrolls sideways and keeps the current
// tab in view.
import { useEffect, useRef, type KeyboardEvent } from "react";

export function Tabs<T extends string>({
  tabs,
  value,
  onChange,
  label,
  className = "",
}: {
  tabs: readonly (readonly [T, string])[];
  value: T;
  onChange: (tab: T) => void;
  /** Names the tab bar for screen readers. */
  label: string;
  className?: string;
}) {
  const refs = useRef<(HTMLButtonElement | null)[]>([]);
  const at = tabs.findIndex(([id]) => id === value);
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Scroll only the tab row, never the page.
    const el = refs.current[at];
    const box = row.current;
    if (!el || !box) return;
    if (el.offsetLeft < box.scrollLeft) box.scrollLeft = el.offsetLeft;
    else if (el.offsetLeft + el.offsetWidth > box.scrollLeft + box.clientWidth) box.scrollLeft = el.offsetLeft + el.offsetWidth - box.clientWidth;
  }, [at]);
  const onKey = (e: KeyboardEvent<HTMLButtonElement>, i: number) => {
    const last = tabs.length - 1;
    const next = e.key === "ArrowRight" ? (i === last ? 0 : i + 1) : e.key === "ArrowLeft" ? (i === 0 ? last : i - 1) : e.key === "Home" ? 0 : e.key === "End" ? last : -1;
    if (next < 0) return;
    e.preventDefault();
    onChange(tabs[next][0]);
    refs.current[next]?.focus();
  };
  return (
    <div ref={row} role="tablist" aria-label={label} className={`relative flex gap-x-2 overflow-x-auto overflow-y-hidden border-b border-slate-200 dark:border-slate-800 ${className}`}>
      {tabs.map(([id, text], i) => (
        <button
          key={id}
          ref={(el) => {
            refs.current[i] = el;
          }}
          type="button"
          role="tab"
          aria-selected={value === id}
          tabIndex={value === id ? 0 : -1}
          className={`-mb-px shrink-0 whitespace-nowrap border-b-2 px-3 py-2 text-sm ${value === id ? "border-teal-600 font-medium text-slate-900 dark:text-slate-100" : "border-transparent text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"}`}
          onClick={() => onChange(id)}
          onKeyDown={(e) => onKey(e, i)}
        >
          {text}
        </button>
      ))}
    </div>
  );
}
