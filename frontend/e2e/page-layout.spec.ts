// Every screen has the same heading and width (#512): a 24 px semibold h1, and the
// content starts at the same left edge with the same 1320 px cap (board 7).
import { expect, test } from "@playwright/test";

const SCREENS = ["/home", "/tasks", "/today", "/insights", "/oversight", "/plans", "/sales", "/bank", "/bills", "/books", "/reports", "/admin", "/admin/access-review"];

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
      if (box.width > 1321) misses.push(`${path}: content is ${Math.round(box.width)}px wide`);
    }
  }
  expect(misses).toEqual([]);
});
