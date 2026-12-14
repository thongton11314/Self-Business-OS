// Deep links (#365, decision 0037): a Home alert opens where it is acted on, and
// a screen's tab lives in the address, so links open it and back returns to it.
import { expect, test } from "@playwright/test";

test("alerts open where they are acted on and tabs live in the address", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Sign in with Internet Identity" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  // A new organization's owner is due an access review; the alert opens it.
  await page.getByRole("link", { name: /Access review due/ }).click();
  await expect(page).toHaveURL(/\/admin\/access-review$/);
  await expect(page.getByRole("heading", { level: 1, name: "Access review" })).toBeVisible();

  await page.goto("/plans?tab=forecast");
  await expect(page.getByRole("button", { name: "Cash forecast", pressed: true })).toBeVisible();
  await page.getByRole("button", { name: "What-if" }).click();
  await expect(page).toHaveURL(/\/plans\?tab=whatif$/);
  await page.goBack();
  await expect(page).toHaveURL(/\/plans\?tab=forecast$/);
  await expect(page.getByRole("button", { name: "Cash forecast", pressed: true })).toBeVisible();
});
