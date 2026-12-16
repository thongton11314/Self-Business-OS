// The top bar on tablets and the Ask shortcut (#508, #528).
import { expect, test, type Page } from "@playwright/test";

async function signIn(page: Page) {
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
}

test("top bar items never overlap and the app name stays on one line", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "desktop project only");
  await signIn(page);
  const misses: string[] = [];
  for (const width of [640, 768, 820, 1024, 1280]) {
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/home");
    const header = page.locator("header").first();
    const picker = await header.getByRole("combobox", { name: "Scope" }).boundingBox();
    const search = await header.getByRole("link", { name: "Search" }).boundingBox();
    if (picker && search && picker.x + picker.width > search.x) misses.push(`${width}px: picker overlaps Search`);
    const name = header.getByText("Business OS", { exact: true });
    if (await name.isVisible()) {
      const box = await name.boundingBox();
      if (box && box.height > 30) misses.push(`${width}px: app name wraps`);
    }
  }
  expect(misses).toEqual([]);
});

test("Ctrl K on the Ask screen focuses its box instead of opening a second one", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "desktop project only");
  await signIn(page);
  await page.goto("/ask");
  await expect(page.locator("#ask-question")).toBeVisible();
  await page.locator("body").click({ position: { x: 5, y: 300 } });
  await page.keyboard.press("Control+k");
  await expect(page.locator("#ask-question")).toBeFocused();
  await expect(page.locator("#ask-panel-question")).toHaveCount(0);
  await expect(page.locator("header kbd").first()).toHaveText("Ctrl K");
});
