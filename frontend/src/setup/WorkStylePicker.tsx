// "How does your team work?" (mockup board 53, decision 0056): setup step 2 and
// Admin, Business setup. Three choices, what each changes, and Save.
import { useState } from "react";
import { useT, type MessageKey } from "../i18n";
import { WorkStyleKey } from "./workStyle";

const CHOICES: readonly { key: WorkStyleKey; id: "places" | "remote" | "mixed"; title: MessageKey; desc: MessageKey; example: MessageKey }[] = [
  { key: WorkStyleKey.Places, id: "places", title: "workStyle.places.title", desc: "workStyle.places.desc", example: "workStyle.places.example" },
  { key: WorkStyleKey.Remote, id: "remote", title: "workStyle.remote.title", desc: "workStyle.remote.desc", example: "workStyle.remote.example" },
  { key: WorkStyleKey.Mixed, id: "mixed", title: "workStyle.mixed.title", desc: "workStyle.mixed.desc", example: "workStyle.mixed.example" },
];

export const STYLE_LABEL: Record<WorkStyleKey, MessageKey> = {
  [WorkStyleKey.Places]: "workStyle.places.title",
  [WorkStyleKey.Remote]: "workStyle.remote.title",
  [WorkStyleKey.Mixed]: "workStyle.mixed.title",
};

const EFFECTS: Record<"places" | "remote" | "mixed", readonly MessageKey[]> = {
  places: ["workStyle.places.e1", "workStyle.places.e2", "workStyle.places.e3"],
  remote: ["workStyle.remote.e1", "workStyle.remote.e2", "workStyle.remote.e3", "workStyle.remote.e4"],
  mixed: ["workStyle.mixed.e1", "workStyle.mixed.e2", "workStyle.mixed.e3"],
};

function Picture({ id }: { id: "places" | "remote" | "mixed" }) {
  const house = (x: number, cls: string) => (
    <g key={x}>
      <path d={`M${x} 60V34l16-12 16 12v26z`} className={cls} />
      <rect x={x + 11} y={44} width={10} height={16} className="fill-white dark:fill-slate-900" />
    </g>
  );
  const laptop = (x: number, y: number, cls: string) => (
    <g key={`${x}-${y}`}>
      <rect x={x} y={y} width={40} height={28} rx={3} className={cls} />
      <rect x={x - 6} y={y + 28} width={52} height={5} rx={2} className="fill-teal-400" />
    </g>
  );
  return (
    <svg viewBox="0 0 200 76" className="h-16 w-full rounded-md bg-slate-100 dark:bg-slate-800" aria-hidden="true">
      {id === "places" && [house(30, "fill-teal-700"), house(86, "fill-teal-500"), house(142, "fill-teal-300")]}
      {id === "remote" && [laptop(26, 22, "fill-teal-700"), laptop(80, 30, "fill-teal-500"), laptop(134, 16, "fill-teal-700")]}
      {id === "mixed" && [house(30, "fill-teal-700"), house(86, "fill-teal-500"), laptop(140, 26, "fill-teal-700")]}
    </svg>
  );
}

export function WorkStylePicker({
  current,
  busy = false,
  error,
  onSave,
  remoteJobs = 0,
}: {
  /** null until picked. */
  current: WorkStyleKey | null;
  /** People with a remote job now: they stay remote if the business switches to places. */
  remoteJobs?: number;
  busy?: boolean;
  error?: string;
  onSave: (s: WorkStyleKey) => Promise<unknown>;
}) {
  const { t } = useT();
  const [picked, setPicked] = useState<WorkStyleKey>(current ?? WorkStyleKey.Places);
  const [saved, setSaved] = useState(false);
  const id = CHOICES.find((c) => c.key === picked)!.id;
  return (
    <div className="space-y-4">
      <div role="radiogroup" aria-label={t("workStyle.title")} className="grid gap-3 sm:grid-cols-3">
        {CHOICES.map((c) => {
          const on = c.key === picked;
          return (
            <button
              key={c.id}
              type="button"
              role="radio"
              aria-checked={on}
              onClick={() => {
                setPicked(c.key);
                setSaved(false);
              }}
              className={`flex flex-col gap-2 rounded-lg border p-3 text-left ${
                on ? "border-2 border-teal-600 bg-white dark:bg-slate-900" : "border-slate-200 hover:bg-slate-50 dark:border-slate-800 dark:hover:bg-slate-800"
              }`}
            >
              <Picture id={c.id} />
              <span className="font-semibold">{t(c.title)}</span>
              <span className="text-sm text-slate-700 dark:text-slate-300">{t(c.desc)}</span>
              <span className="text-xs text-slate-500">{t(c.example)}</span>
            </button>
          );
        })}
      </div>
      <div className="rounded-lg border border-slate-200 p-4 dark:border-slate-800">
        <p className="font-medium">{t("workStyle.changes")}</p>
        <ul className="mt-2 list-disc space-y-1 pl-5 text-sm text-slate-700 dark:text-slate-300">
          {EFFECTS[id].map((k) => (
            <li key={k}>{t(k)}</li>
          ))}
        </ul>
      </div>
      {picked === WorkStyleKey.Places && remoteJobs > 0 && <p className="text-sm text-amber-700 dark:text-amber-400">{t("workStyle.staysRemote", { count: remoteJobs })}</p>}
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="flex items-center gap-3">
        <button
          type="button"
          disabled={busy}
          className="rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60"
          onClick={async () => {
            try {
              await onSave(picked);
              setSaved(true);
            } catch {
              // Shown from `error`.
            }
          }}
        >
          {t("workStyle.save")}
        </button>
        {saved && <span className="text-sm text-teal-700 dark:text-teal-400">{t("workStyle.saved")}</span>}
      </div>
    </div>
  );
}
