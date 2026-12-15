// Time, Timeline (#390): the owner opens who worked when for the day and the
// week, with an accessibility scan. It looks at the day and week before, which
// have no clock entries (clock-check.spec.ts clocks in today), so the screen
// shows its empty state; the bars are covered by the unit tests.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test("the owner opens the timeline for a day and a week", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  await page.goto("/time?tab=timeline");
  await expect(page.getByRole("tab", { name: "Timeline" })).toHaveAttribute("aria-selected", "true");
  await page.getByRole("button", { name: "Earlier" }).click();
  await expect(page.getByText("Nobody clocked in for this period.")).toBeVisible();
  await page.getByLabel("Show").selectOption("week");
  await page.getByRole("button", { name: "Earlier" }).click();
  await expect(page.getByText("Nobody clocked in for this period.")).toBeVisible();

  const { violations } = await new AxeBuilder({ page }).analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help} at ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
});
