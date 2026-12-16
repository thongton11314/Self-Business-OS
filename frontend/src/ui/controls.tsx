// One style for controls (#576, decision 0074, board 85): 40 px tall (44 px on
// a touch screen), labels above, a teal focus ring, disabled buttons that say
// why, and a drop zone in place of the browser's file input.
import { useId, useRef, useState, type ButtonHTMLAttributes, type ReactNode, type SelectHTMLAttributes } from "react";
import { useT } from "../i18n";

/** Height and focus shared by every control. */
export const CONTROL =
  "min-h-10 pointer-coarse:min-h-11 rounded-md text-sm focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-teal-500 focus-visible:ring-offset-1 dark:focus-visible:ring-offset-slate-950";
export const FIELD = `${CONTROL} border border-slate-300 bg-white px-3 py-1.5 dark:border-slate-700 dark:bg-slate-900`;
export const SECONDARY = `${CONTROL} inline-flex items-center justify-center gap-1 border border-slate-300 px-3 py-1.5 hover:bg-slate-100 disabled:cursor-not-allowed disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800`;
export const PRIMARY = `${CONTROL} inline-flex items-center justify-center gap-1 bg-teal-600 px-4 py-1.5 font-medium text-white hover:bg-teal-700 disabled:cursor-not-allowed disabled:bg-slate-300 disabled:text-slate-600 dark:disabled:bg-slate-700 dark:disabled:text-slate-300`;

/** A label above its control. */
export function Field({ label, children, className = "" }: { label: string; children: (id: string) => ReactNode; className?: string }) {
  const id = useId();
  return (
    <div className={`flex flex-col gap-1 ${className}`}>
      <label htmlFor={id} className="text-xs font-medium text-slate-600 dark:text-slate-300">
        {label}
      </label>
      {children(id)}
    </div>
  );
}

/** A labelled dropdown. */
export function Select({ label, className = "", ...rest }: SelectHTMLAttributes<HTMLSelectElement> & { label: string }) {
  return <Field label={label}>{(id) => <select id={id} className={`${FIELD} ${className}`} {...rest} />}</Field>;
}

/**
 * A button. `variant` picks the filled (primary) or outlined look; `disabledReason`
 * disables it and says why beside it, so nobody wonders what is missing.
 */
export function Button({
  variant = "secondary",
  disabledReason,
  className = "",
  disabled,
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: "primary" | "secondary"; disabledReason?: string }) {
  const reasonId = useId();
  const off = disabled || !!disabledReason;
  const button = <button type="button" className={`${variant === "primary" ? PRIMARY : SECONDARY} ${className}`} disabled={off} aria-describedby={disabledReason ? reasonId : undefined} {...rest} />;
  // The same button element either way, so focus and references survive the reason going away.
  return (
    <>
      {button}
      {disabledReason && (
        <span id={reasonId} className="ml-2 text-sm text-slate-500 dark:text-slate-400">
          {disabledReason}
        </span>
      )}
    </>
  );
}

/** A drop zone for one file: drop it in, or click (or press Enter) to choose. */
export function FileDrop({ label, hint, accept, onFile, fileName }: { label: string; hint?: string; accept?: string; onFile: (f: File) => void; fileName?: string }) {
  const { t } = useT();
  const inputRef = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const id = useId();
  return (
    <div className="flex flex-col gap-1">
      <span id={id} className="text-xs font-medium text-slate-600 dark:text-slate-300">
        {label}
      </span>
      <button
        type="button"
        aria-labelledby={id}
        aria-describedby={`${id}-hint`}
        onClick={() => inputRef.current?.click()}
        onDragOver={(e) => {
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setOver(false);
          const f = e.dataTransfer.files?.[0];
          if (f) onFile(f);
        }}
        className={`${CONTROL} flex min-h-20 w-full flex-col items-center justify-center gap-1 border-2 border-dashed px-4 py-3 text-center ${
          over ? "border-teal-500 bg-teal-50 dark:bg-teal-950" : "border-slate-300 hover:border-teal-400 dark:border-slate-700"
        }`}
      >
        <span className="font-medium text-teal-700 dark:text-teal-300">{fileName ?? t("controls.dropOrChoose")}</span>
        <span id={`${id}-hint`} className="text-xs text-slate-500">
          {fileName ? t("controls.chooseAnother") : (hint ?? "")}
        </span>
      </button>
      <input
        ref={inputRef}
        type="file"
        accept={accept}
        className="hidden"
        tabIndex={-1}
        aria-hidden="true"
        onChange={(e) => {
          const f = e.target.files?.[0];
          if (f) onFile(f);
          e.target.value = "";
        }}
      />
    </div>
  );
}
