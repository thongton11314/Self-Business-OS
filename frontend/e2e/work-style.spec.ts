// How the business works (#443, decision 0055): the owner picks Remote or
// virtual office in Business setup, sees it kept after a reload, then puts it
// back to At our places so the replica ends as it started. The job editor and
// Home's team card are covered by the unit tests. The scan covers the
// work-style section; the Business lines table on phones is #451.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test("the owner sets the business to remote and back", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  await page.goto("/admin/business#work-style");
  const picker = page.getByRole("radiogroup", { name: "How does your team work?" });
  await picker.getByRole("radio", { name: /Remote or virtual office/ }).click();
  await page.locator("#work-style").getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Now: Remote or virtual office")).toBeVisible();

  await page.reload();
  await expect(page.getByRole("radiogroup", { name: "How does your team work?" }).getByRole("radio", { name: /Remote or virtual office/ })).toHaveAttribute("aria-checked", "true");

  const { violations } = await new AxeBuilder({ page }).include("#work-style").analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help} at ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);

  await page
    .getByRole("radiogroup", { name: "How does your team work?" })
    .getByRole("radio", { name: /At our places/ })
    .click();
  await page.locator("#work-style").getByRole("button", { name: "Save" }).click();
  await expect(page.getByText("Now: At our places")).toBeVisible();
});
