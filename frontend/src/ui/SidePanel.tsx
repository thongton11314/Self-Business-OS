// A record opened beside its list (boards 146 and 148, decision 0098): a panel on
// the right on a desktop, the whole screen on a phone. Escape or ✕ closes it.
import { useEffect, useRef, type ReactNode } from "react";
import { useT } from "../i18n";

export function SidePanel({ label, onClose, children }: { label: string; onClose: () => void; children: ReactNode }) {
  const { t } = useT();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", key);
    ref.current?.focus();
    return () => window.removeEventListener("keydown", key);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-40 print:static">
      <div className="absolute inset-0 bg-slate-900/20 print:hidden" onClick={onClose} aria-hidden="true" />
      <div
        ref={ref}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        tabIndex={-1}
        className="absolute inset-y-0 right-0 flex w-full flex-col overflow-y-auto border-l border-slate-300 bg-white p-5 shadow-2xl outline-none sm:max-w-xl print:static print:max-w-none print:overflow-visible print:border-0 print:p-0 print:shadow-none dark:border-slate-700 dark:bg-slate-950"
      >
        <button
          type="button"
          onClick={onClose}
          aria-label={t("ui.close")}
          className="absolute right-3 top-3 flex h-11 w-11 items-center justify-center rounded-md text-xl text-slate-600 hover:bg-slate-100 print:hidden dark:text-slate-300 dark:hover:bg-slate-800"
        >
          ✕
        </button>
        {children}
      </div>
    </div>
  );
}
