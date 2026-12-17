// Every screen has the same heading and width (#512): a 24 px semibold h1, the
// content starts at the same left edge and spans the width beside the menu, and
// the menu reaches the bottom of the window (#576, board 84).
import { expect, test } from "@playwright/test";

const SCREENS = ["/home", "/tasks", "/today", "/insights", "/oversight", "/plans", "/sales", "/bank", "/bills", "/books", "/accounting", "/reports", "/admin", "/admin/access-review"];

test("every screen shares one heading style and content width", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "desktop only");
  test.setTimeout(180_000);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  const misses: string[] = [];
  let edge: number | undefined;
  for (const path of SCREENS) {
    await page.goto(path);
    const h1 = page.getByRole("heading", { level: 1 }).first();
    await expect(h1).toBeVisible();
    const style = await h1.evaluate((el) => ({ size: getComputedStyle(el).fontSize, weight: getComputedStyle(el).fontWeight }));
    if (style.size !== "24px" || Number(style.weight) < 600) misses.push(`${path}: h1 is ${style.size} weight ${style.weight}`);
    const box = await page.locator("main > div").first().boundingBox();
    if (box) {
      edge ??= box.x;
      if (Math.abs(box.x - edge) > 1) misses.push(`${path}: content starts at ${Math.round(box.x)}px, not ${Math.round(edge)}px`);
      // 1440 px less the 224 px menu and 32 px padding each side.
      if (box.width < 1440 - 224 - 64 - 2) misses.push(`${path}: content is only ${Math.round(box.width)}px wide`);
    }
    const menu = await page.getByRole("navigation", { name: "Main menu" }).boundingBox();
    if (menu && menu.y + menu.height < 899) misses.push(`${path}: the menu stops at ${Math.round(menu.y + menu.height)}px`);
  }
  expect(misses).toEqual([]);
});
