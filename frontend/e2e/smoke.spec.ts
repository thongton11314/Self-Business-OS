// Smoke flow (#51): open the app, sign in, see Home, with an accessibility scan
// of each screen. One flow per Release 1 area is added as each area lands.
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

/** Fails on serious or critical accessibility issues and names each rule. */
async function expectAccessible(page: Page) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help} at ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

test("open the app, sign in and see Home", async ({ page }) => {
  await page.goto("/");
  const signIn = page.getByRole("button", { name: /Use my phone's face or fingerprint/ });
  await expect(signIn).toBeVisible();
  await expectAccessible(page);

  await signIn.click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  await expectAccessible(page);
});
