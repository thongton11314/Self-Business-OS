// A table row's actions (#507; one menu everywhere since #577, board 86). One action
// shows as its button; two or more fold into one "⋯" menu so rows don't repeat a
// line of buttons. On a desktop the menu floats under the ⋯; on a phone it opens
// below it inside the cell, because the table scrolls in its own box there and
// would clip a floating menu.
import { Children, useEffect, useRef, type ReactNode } from "react";
import { useT } from "../i18n";
import { PHONE, useMedia } from "./useMedia";

export function RowActions({ children, label }: { children: ReactNode; label?: string }) {
  const { t } = useT();
  const phone = useMedia(PHONE);
  const ref = useRef<HTMLDetailsElement>(null);
  // Close the menu once one of its buttons is used.
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const close = (e: Event) => {
      if ((e.target as HTMLElement).closest("button") && !(e.target as HTMLElement).closest("summary")) el.open = false;
    };
    el.addEventListener("click", close);
    return () => el.removeEventListener("click", close);
  }, [phone]);
  const items = Children.toArray(children);
  if (items.length === 0) return null;
  if (items.length === 1) return <div className="flex justify-end">{children}</div>;
  return (
    <details ref={ref} className={`inline-block text-left ${phone ? "" : "relative"}`}>
      <summary
        aria-label={label ?? t("ui.rowActions")}
        className={`flex ${phone ? "h-11 min-w-11" : "h-8 min-w-9"} cursor-pointer list-none items-center justify-center rounded-md border border-transparent px-2 text-lg leading-none text-slate-700 hover:border-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:hover:border-slate-700 dark:hover:bg-slate-900 [&::-webkit-details-marker]:hidden`}
      >
        ⋯
      </summary>
      <div
        className={
          phone
            ? "mt-1 flex min-w-44 flex-col gap-1 [&>button]:min-h-11 [&>button]:text-left"
            : "absolute right-0 z-20 mt-1 flex min-w-48 flex-col gap-0.5 rounded-lg border border-slate-200 bg-white p-1 shadow-lg dark:border-slate-700 dark:bg-slate-900 [&>button]:min-h-9 [&>button]:w-full [&>button]:justify-start [&>button]:border-0 [&>button]:text-left"
        }
      >
        {children}
      </div>
    </details>
  );
}
