// The owner's desktop Home (#515, board 7): filter bar, key numbers, Needs you
// with its items beside the cash outlook. Phones keep the stacked Home.
import { expect, test } from "@playwright/test";

test("the owner's desktop Home is a dashboard", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "desktop only");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  const needs = page.getByRole("region", { name: "Needs you" });
  await expect(needs).toBeVisible();
  await expect(needs.getByRole("link", { name: "Open the full list" })).toBeVisible();
  // The filter bar sits above the numbers.
  await expect(page.getByRole("group", { name: "Filters" })).toBeVisible();
});

test("phones keep the stacked Home", async ({ page }, info) => {
  test.skip(info.project.name !== "phone", "phone only");
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  await expect(page.getByRole("link", { name: "Open the full list" })).toHaveCount(0);
});
