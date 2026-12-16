// Month-end review reminders (#518): the canister writes one reminder per
// location and period when a review is late, so a business with six places
// and three late months gets eighteen rows. Lists show them as one row per
// period instead, with the real age counted from the period's last day, and
// the row opens that period's reviews. Older reminders carried a frozen
// "7 days late" in the title; the period and place are read from either form.
import type { TaskView } from "../bindings/organization/organization";
import { getLang, translate, translateCount, type Lang } from "../i18n";

/** A task as a list shows it: grouped rows carry every task they stand for. */
export type ShownTask = TaskView & { ids?: readonly bigint[] };

const REVIEW = /the (\d{4}-(?:0[1-9]|1[0-2]|Q[1-4])) review of (.+) isn't signed off$/i;

/** The period and place of a late-review reminder, or undefined for any other task. */
export function reviewOf(task: TaskView): { period: string; place: string } | undefined {
  if (!task.record?.startsWith("review:")) return undefined;
  const m = REVIEW.exec(task.title);
  return m ? { period: m[1], place: m[2] } : undefined;
}

/** The last day of a "2026-08" or "2026-Q3" period: when its review was due. */
export function periodEnd(period: string): string {
  const [y, p] = period.split("-");
  const month = p.startsWith("Q") ? Number(p.slice(1)) * 3 : Number(p);
  const last = new Date(Date.UTC(Number(y), month, 0));
  return last.toISOString().slice(0, 10);
}

/** "August 2026" or "Q3 2026". */
export function periodLabel(period: string, lang: Lang = getLang()): string {
  const [y, p] = period.split("-");
  if (p.startsWith("Q")) return `${p} ${y}`;
  const [year, month] = [Number(y), Number(p)];
  return new Date(Date.UTC(year, month - 1, 1)).toLocaleDateString(lang === "vi" ? "vi-VN" : "en-US", { month: "long", year: "numeric", timeZone: "UTC" });
}

/** Whole days from `due` to `today`, both YYYY-MM-DD. */
export function daysBetween(due: string, today: string): number {
  return Math.round((Date.parse(`${today}T00:00:00Z`) - Date.parse(`${due}T00:00:00Z`)) / 86_400_000);
}

/** "12 days late", or "3 months late" from 60 days on. */
export function lateness(days: number, lang: Lang = getLang()): string {
  return days >= 60 ? translateCount(lang, "tasks.reviews.monthsLate", Math.floor(days / 30)) : translateCount(lang, "tasks.reviews.daysLate", days);
}

/**
 * Folds late-review reminders into one row per period, in place of the first
 * one, so the list keeps its order. Other tasks pass through.
 */
export function groupReviewReminders(tasks: readonly TaskView[], today: string, lang: Lang = getLang()): ShownTask[] {
  const groups = new Map<string, { tasks: TaskView[]; places: Set<string> }>();
  for (const task of tasks) {
    const r = reviewOf(task);
    if (!r) continue;
    const g = groups.get(r.period) ?? { tasks: [], places: new Set() };
    g.tasks.push(task);
    g.places.add(r.place);
    groups.set(r.period, g);
  }
  const out: ShownTask[] = [];
  for (const task of tasks) {
    const r = reviewOf(task);
    if (!r) {
      out.push(task);
      continue;
    }
    const g = groups.get(r.period)!;
    if (g.tasks[0] !== task) continue;
    const due = periodEnd(r.period);
    const days = daysBetween(due, today);
    const label = periodLabel(r.period, lang);
    const head = g.places.size === 1 ? translate(lang, "tasks.reviews.one", { period: label, place: r.place }) : translateCount(lang, "tasks.reviews.many", g.places.size, { period: label });
    out.push({
      ...task,
      key: `reviews:${r.period}`,
      title: days > 0 ? `${head} · ${lateness(days, lang)}` : head,
      path: `/oversight?tab=reviews&period=${r.period}`,
      // The age is in the title; a second "due" line would repeat it.
      due_date: undefined,
      late: days > 0,
      ids: g.tasks.map((x) => x.id),
    });
  }
  return out;
}

/** Today on this device, YYYY-MM-DD. */
export function localToday(now: Date = new Date()): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}
