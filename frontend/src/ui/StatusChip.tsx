// A record's status as a small pill (#510), the same look as the other lists.
export type Tone = "neutral" | "good" | "wait" | "bad";

const TONE: Record<Tone, string> = {
  neutral: "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-200",
  good: "bg-teal-50 text-teal-800 dark:bg-teal-950 dark:text-teal-300",
  wait: "bg-amber-50 text-amber-800 dark:bg-amber-950 dark:text-amber-300",
  bad: "bg-rose-50 text-rose-800 dark:bg-rose-950 dark:text-rose-300",
};

export function StatusChip({ children, tone = "neutral" }: { children: string; tone?: Tone }) {
  return <span className={`inline-block whitespace-nowrap rounded-full px-2 py-0.5 text-xs font-semibold ${TONE[tone]}`}>{children}</span>;
}
