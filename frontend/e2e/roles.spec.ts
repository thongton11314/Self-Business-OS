// Roles screen (#246): the owner switches off an everyday permission for a
// role, sees it marked Changed, and resets the role, with an accessibility scan.
// Runs on a phone and a desktop against the same replica, so it ends where it
// started (every role at its defaults).
import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function expectAccessible(page: Page) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  const bad = violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id} (${v.impact}): ${v.help} at ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

test("change a role's everyday permission, then reset it", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Use my phone's face or fingerprint/ }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  await page.goto("/admin/roles");
  await expect(page.getByRole("heading", { level: 1, name: "Roles and permissions" })).toBeVisible();
  const roles = page.getByRole("navigation", { name: "Roles" });
  const manager = roles.getByRole("button", { name: /Location manager/ });
  await manager.click();
  await expectAccessible(page);

  const approve = page.getByRole("checkbox", { name: /Approve timesheets/ });
  await expect(approve).toBeChecked();
  await approve.click();
  await expect(manager).toContainText("Changed");
  await expect(approve).not.toBeChecked();

  await page.getByRole("button", { name: "Reset to default" }).click();
  await expect(page.getByRole("status")).toContainText("back to its defaults");
  await expect(manager).toContainText("Default");
  await expect(approve).toBeChecked();
});
