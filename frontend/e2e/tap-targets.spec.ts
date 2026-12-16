// Tap targets on a phone (#514, WCAG 2.5.8): every button, link and picker in the
// main area is at least 44 px tall, or at least 24 px with 8 px clear around it.
// Links inside a sentence are exempt.
import { expect, test } from "@playwright/test";

const SCREENS = ["/home", "/tasks", "/bills", "/bank", "/books", "/sales", "/dashboards", "/admin", "/admin/business", "/admin/roles"];

test("tap targets are big enough on a phone", async ({ page }, info) => {
  test.skip(info.project.name !== "phone", "phone only");
  test.setTimeout(180_000);
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
  const misses: string[] = [];
  for (const path of SCREENS) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
    await page.waitForLoadState("networkidle");
    const small = await page.evaluate(() => {
      const els = Array.from(document.querySelectorAll("main :is(button, a[href], select, summary)")) as HTMLElement[];
      const boxes = els.map((el) => ({ el, r: el.getBoundingClientRect() })).filter(({ r }) => r.width > 0 && r.height > 0);
      const out: string[] = [];
      for (const { el, r } of boxes) {
        if (el.closest("p, label, h1, h2, h3, h4") && el.tagName === "A") continue;
        if (r.height >= 43.5 && r.width >= 43.5) continue;
        // 24 px with room around it also passes.
        const roomy =
          r.height >= 24 &&
          r.width >= 24 &&
          boxes.every(({ el: o, r: q }) => o === el || o.contains(el) || el.contains(o) || q.right + 8 <= r.left || q.left >= r.right + 8 || q.bottom + 8 <= r.top || q.top >= r.bottom + 8);
        if (!roomy) out.push(`${el.tagName.toLowerCase()} "${(el.textContent ?? el.getAttribute("aria-label") ?? "").trim().slice(0, 30)}" ${Math.round(r.width)}x${Math.round(r.height)}`);
      }
      return out;
    });
    if (small.length) misses.push(`${path}: ${small.length} small, e.g. ${small.slice(0, 3).join("; ")}`);
  }
  expect(misses).toEqual([]);
});
