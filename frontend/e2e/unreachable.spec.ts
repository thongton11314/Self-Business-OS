// Can't reach Business OS (#516): a 502 from the gateway shows one plain
// sentence with Try again, never the agent's status line or headers.
import { expect, test } from "@playwright/test";

test("a 502 from the gateway reads as plain words with Try again", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "desktop project only");
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  await page.route("**/api/v*/canister/**", (route) => route.fulfill({ status: 502, contentType: "text/plain", body: "Bad Gateway" }));
  await page.goto("/home/needs-you");
  const banner = page.getByRole("alert").filter({ hasText: "can't be reached right now" });
  await expect(banner).toBeVisible({ timeout: 30_000 });
  await expect(page.locator("body")).not.toContainText("Headers");
  await expect(page.locator("body")).not.toContainText("Bad Gateway");
  await page.unroute("**/api/v*/canister/**");
  await banner.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByRole("heading", { level: 1, name: "Needs you" })).toBeVisible();
  await expect(banner).toHaveCount(0);
});
