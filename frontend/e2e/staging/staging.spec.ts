// Staging smoke (#188): after each staging deploy, open the live app read-only
// and check the sign-in screen and its accessibility. Nobody signs in here:
// staging has no test identity, by design.
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

test("the deployed app opens to the sign-in screen", async ({ page }) => {
  // Certified assets can lag a few seconds after upload: retry the first load.
  await expect(async () => {
    const res = await page.goto("/", { waitUntil: "domcontentloaded" });
    expect(res?.status()).toBe(200);
    await expect(page.getByRole("button", { name: "Sign in with Internet Identity" })).toBeVisible({ timeout: 20_000 });
  }).toPass({ timeout: 120_000, intervals: [5_000, 10_000, 20_000] });

  const { violations } = await new AxeBuilder({ page }).analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help}`)).toEqual([]);
});
