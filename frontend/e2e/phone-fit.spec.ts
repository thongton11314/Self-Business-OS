// Every screen fits a phone (#426): at iPhone widths no screen scrolls sideways,
// and the top bar stays on one line. Wide tables scroll inside their own box.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = [
  "/home",
  "/tasks",
  "/insights",
  "/dashboards",
  "/oversight",
  "/locations",
  "/plans",
  "/sales",
  "/time",
  "/expenses",
  "/bank",
  "/bills",
  "/books",
  "/accounting",
  "/reports",
  "/ask",
  "/search",
  "/me",
  "/more",
  "/admin",
  "/admin/business",
  "/admin/lists",
  "/admin/access",
  "/admin/approvals",
  "/admin/ask",
  "/admin/alerts",
  "/admin/security",
  "/accounting/loans",
  "/admin/people",
  "/admin/payroll",
  "/admin/integrations",
  "/admin/operations",
  "/admin/audit",
  "/admin/access-review",
];
const WIDTHS = [375, 390, 430];

/** How far the page reaches past the screen's right edge, and what reaches furthest. */
async function overflow(page: Page) {
  return page.evaluate(() => {
    const width = document.documentElement.clientWidth;
    let worst = { by: document.documentElement.scrollWidth - width, what: "page" };
    for (const el of Array.from(document.querySelectorAll("body *"))) {
      const r = el.getBoundingClientRect();
      if (r.width === 0 || r.right <= width + 1 || r.right - width < worst.by) continue;
      // Content inside a box that scrolls on its own doesn't widen the page.
      let inside = false;
      for (let p = el.parentElement; p; p = p.parentElement) {
        const o = getComputedStyle(p).overflowX;
        if (o === "auto" || o === "scroll" || o === "hidden" || o === "clip") {
          inside = true;
          break;
        }
      }
      if (!inside)
        worst = { by: Math.round(r.right - width), what: `${el.tagName.toLowerCase()}.${String(el.className).split(" ").slice(0, 3).join(".")} "${(el.textContent ?? "").trim().slice(0, 40)}"` };
    }
    return worst;
  });
}

test("no screen scrolls sideways on a phone", async ({ page }, info) => {
  test.skip(!info.project.use.isMobile, "phone widths only");
  test.setTimeout(240_000);
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();

  const misses: string[] = [];
  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 800 });
    for (const path of SCREENS) {
      await page.goto(path);
      await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
      await page.waitForLoadState("networkidle");
      const o = await overflow(page);
      if (o.by > 1) misses.push(`${width}px ${path}: ${o.by}px too wide (${o.what})`);
    }
    // The top bar is one line: Sign out and the rest sit in the Menu.
    const bar = await page.locator("header").first().boundingBox();
    if (bar && bar.height > 64) misses.push(`${width}px top bar is ${Math.round(bar.height)}px tall`);
  }
  expect(misses).toEqual([]);

  // Search, Dark/Light and Sign out sit in the phone's Menu.
  await page.goto("/home");
  await page.getByText("Menu", { exact: true }).click();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
  await page.getByRole("link", { name: "Search" }).click();
  await expect(page).toHaveURL(/\/search$/);
});

// Tablets (#507): Access review's table used to push the whole page sideways at 820 px.
test("no screen scrolls sideways on a tablet", async ({ page }, info) => {
  test.skip(info.project.name !== "desktop", "desktop project only");
  test.setTimeout(240_000);
  await page.setViewportSize({ width: 820, height: 1100 });
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  const misses: string[] = [];
  for (const path of SCREENS) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
    await page.waitForLoadState("networkidle");
    const o = await overflow(page);
    if (o.by > 1) misses.push(`820px ${path}: ${o.by}px too wide (${o.what})`);
  }
  expect(misses).toEqual([]);
});

// Tab rows are one line on a phone and scroll sideways (#511).
test("tab rows stay on one line on a phone", async ({ page }, info) => {
  test.skip(!info.project.use.isMobile, "phone widths only");
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  const misses: string[] = [];
  let checked = 0;
  // Screens without a company yet show no tabs; those are passed over.
  for (const path of ["/bank", "/books", "/sales", "/insights", "/reports", "/oversight", "/plans"]) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
    await page.waitForLoadState("networkidle");
    const row = page.getByRole("tablist").first();
    if ((await row.count()) === 0) continue;
    checked++;
    const box = await row.boundingBox();
    if (box && box.height > 48) misses.push(`${path}: tab row is ${Math.round(box.height)}px tall`);
  }
  expect(checked).toBeGreaterThan(0);
  expect(misses).toEqual([]);
});
