import { expect, test } from "vitest";
import { TaskKindKey, type TaskView } from "../bindings/organization/organization";
import { daysBetween, groupReviewReminders, lateness, periodEnd, periodLabel, reviewOf } from "./reviewReminders";
import { periodFromAddress } from "../pages/Reviews";

const task = (id: number, title: string, record?: string): TaskView =>
  ({
    id: BigInt(id),
    key: `task:${id}`,
    title,
    kind: TaskKindKey.Reminder,
    late: false,
    record,
    since_ns: 0n,
  }) as TaskView;

const late = (id: number, period: string, place: string, old = false) =>
  task(id, old ? `7 days late: the ${period} review of ${place} isn't signed off` : `The ${period} review of ${place} isn't signed off`, `review:${id}`);

test("six late August reviews become one row that opens August", () => {
  const places = ["Plano", "Frisco", "Allen", "Irving", "Dallas", "Garland"];
  const list = [task(1, "Call the plumber"), ...places.map((p, i) => late(10 + i, "2026-08", p, i % 2 === 0)), task(2, "Order cups")];
  const shown = groupReviewReminders(list, "2026-12-16", "en");
  expect(shown.map((x) => x.key)).toEqual(["task:1", "reviews:2026-08", "task:2"]);
  const row = shown[1];
  expect(row.title).toBe("August 2026 reviews: 6 locations not signed off · 3 months late");
  expect(row.path).toBe("/oversight?tab=reviews&period=2026-08");
  expect(row.ids).toEqual([10n, 11n, 12n, 13n, 14n, 15n]);
  expect(row.late).toBe(true);
});

test("each period gets its own row, and one location names the place", () => {
  const shown = groupReviewReminders([late(1, "2026-11", "Plano"), late(2, "2026-10", "Plano"), late(3, "2026-11", "Allen")], "2026-12-16", "en");
  expect(shown.map((x) => x.title)).toEqual(["November 2026 reviews: 2 locations not signed off · 16 days late", "October 2026 review: Plano isn't signed off · 46 days late"]);
});

test("lateness is counted from the period's last day, in days then months", () => {
  expect(periodEnd("2026-08")).toBe("2026-08-31");
  expect(periodEnd("2026-02")).toBe("2026-02-28");
  expect(periodEnd("2026-Q3")).toBe("2026-09-30");
  expect(periodEnd("2026-Q4")).toBe("2026-12-31");
  expect(daysBetween("2026-08-31", "2026-12-16")).toBe(107);
  expect(lateness(1, "en")).toBe("1 day late");
  expect(lateness(59, "en")).toBe("59 days late");
  expect(lateness(107, "en")).toBe("3 months late");
  expect(periodLabel("2026-Q3", "en")).toBe("Q3 2026");
});

test("only review reminders are grouped", () => {
  expect(reviewOf(task(1, "The 2026-08 review of Plano isn't signed off"))).toBeUndefined();
  expect(reviewOf(late(1, "2026-Q3", "Lotus Petal Plano"))).toEqual({ period: "2026-Q3", place: "Lotus Petal Plano" });
});

test("the reviews screen reads its period from the address", () => {
  expect(periodFromAddress("?tab=reviews&period=2026-08")).toBe("2026-08");
  expect(periodFromAddress("?tab=reviews&period=2026-Q3")).toBe("2026-Q3");
  expect(periodFromAddress("?tab=reviews&period=2026-13")).toBeUndefined();
  expect(periodFromAddress("?tab=reviews")).toBeUndefined();
});
