// Recent and pinned screens (#391): the owner pins Reports from the top bar,
// finds it under Pinned on Home and opens it, then unpins it so the replica
// ends as it started.
import { expect, test } from "@playwright/test";

test("pin a screen, open it from Home, unpin it", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Use my phone's face or fingerprint/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  await page.goto("/reports");
  await page.getByRole("button", { name: "Pin Reports" }).click();
  await expect(page.getByRole("button", { name: "Unpin Reports" })).toHaveAttribute("aria-pressed", "true");

  await page.goto("/home");
  const pinned = page.getByRole("region", { name: "Pinned" });
  await pinned.getByRole("link", { name: "Reports" }).click();
  await expect(page).toHaveURL(/\/reports$/);
  await page.getByRole("button", { name: "Unpin Reports" }).click();
  await expect(page.getByRole("button", { name: "Pin Reports" })).toBeVisible();
});
