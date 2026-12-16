// A table row's buttons (#507). On a desktop or tablet they sit side by side; on a
// phone they fold into one 44 px "More" button so the row isn't cut off. The buttons
// open below it inside the cell, not as a floating menu, because the table scrolls
// in its own box on a phone and would clip one.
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
  if (Children.toArray(children).length === 0) return null;
  if (!phone) return <div className="flex flex-wrap justify-end gap-1">{children}</div>;
  return (
    <details ref={ref} className="inline-block text-left">
      <summary
        aria-label={label ?? t("ui.rowActions")}
        className="flex h-11 min-w-11 cursor-pointer list-none items-center justify-center rounded-md border border-slate-300 px-3 text-lg leading-none dark:border-slate-700 [&::-webkit-details-marker]:hidden"
      >
        ⋯
      </summary>
      <div className="mt-1 flex min-w-44 flex-col gap-1 [&>button]:min-h-11 [&>button]:text-left">{children}</div>
    </details>
  );
}
