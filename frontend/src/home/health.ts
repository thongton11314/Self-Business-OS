// What a place's health dot shows (#575, board 83, decision 0074). The canister
// rates every place green, amber or red; green alone can mean "nothing posted",
// so a color shows only when there is data behind it: sales in the period and,
// for green, a margin target to compare with. Otherwise a hollow grey dot says why.
import { HealthKey } from "../bindings/organization/organization";
import type { MessageKey } from "../i18n";

export type Shown = "good" | "watch" | "act" | "nodata" | "notarget";

/**
 * `target` undefined means the place has no target; pass `null` where the view
 * doesn't carry targets, so only the no-sales rule applies.
 */
export function shownHealth(health: HealthKey, revenue: bigint, target: bigint | undefined | null): Shown {
  if (health === HealthKey.Red) return "act";
  if (health === HealthKey.Amber) return "watch";
  if (revenue <= 0n) return "nodata";
  if (target === undefined) return "notarget";
  return "good";
}

export const isColored = (s: Shown) => s === "good" || s === "watch" || s === "act";

/** Tailwind classes for the dot; grey and hollow without data. */
export const DOT_CLASS: Record<Shown, string> = {
  good: "bg-green-600",
  watch: "bg-amber-500",
  act: "bg-red-600",
  nodata: "border-2 border-slate-400 bg-transparent",
  notarget: "border-2 border-slate-400 bg-transparent",
};

/** Map pin fill colors; slate for no data. */
export const PIN_COLOR: Record<Shown, string> = { good: "#16a34a", watch: "#d97706", act: "#dc2626", nodata: "#94a3b8", notarget: "#94a3b8" };

/** The word beside every dot, so it reads without color too. */
export const SHOWN_WORD: Record<Shown, MessageKey> = {
  good: "home.health.green",
  watch: "home.health.amber",
  act: "home.health.red",
  nodata: "home.health.noData",
  notarget: "home.health.noTarget",
};
