// Key screens on Android Chrome and iPhone Safari's engine (#648). Each screen
// is saved as a screenshot (CI uploads them as `phone-screens-<sha>`), and the
// bottom bar is checked: inside the screen, big enough to tap, tapping it moves
// to its screen, and the end of the page scrolls clear of it.
import { expect, test, type Page } from "@playwright/test";

const SCREENS = ["/home", "/tasks", "/time", "/expenses", "/sales", "/bank", "/bills", "/books", "/reports", "/me", "/more", "/admin"];

async function signIn(page: Page) {
  await page.goto("/");
  await page.getByRole("button", { name: "I joined with a passkey" }).click();
  await expect(page.getByRole("heading", { level: 1, name: /Home|Good (morning|afternoon|evening)/ })).toBeVisible();
}

/** What is wrong with the bottom bar on this screen, if anything. */
async function barMisses(page: Page) {
  return page.evaluate(() => {
    const out: string[] = [];
    const bar = document.querySelector('nav[aria-label="Bottom bar"]');
    if (!bar) return ["no bottom bar"];
    const r = bar.getBoundingClientRect();
    const height = window.innerHeight;
    if (r.top < height / 2 || r.bottom > height + 1) out.push(`bar at ${Math.round(r.top)} to ${Math.round(r.bottom)}, screen is ${height} tall`);
    for (const a of Array.from(bar.querySelectorAll("a"))) {
      const b = a.getBoundingClientRect();
      if (b.height < 43.5 || b.width < 43.5) out.push(`bar link "${a.textContent?.trim()}" is ${Math.round(b.width)}x${Math.round(b.height)}`);
    }
    // Scrolled to the end, the last thing on the page sits above the bar.
    window.scrollTo(0, document.documentElement.scrollHeight);
    const top = bar.getBoundingClientRect().top;
    // main grows with its content; its bottom padding is what keeps the end clear.
    const main = document.querySelector("main");
    if (main) {
      const end = main.getBoundingClientRect().bottom - parseFloat(getComputedStyle(main).paddingBottom);
      if (end > top + 1) out.push(`the page's end is ${Math.round(end - top)}px under the bar`);
    }
    window.scrollTo(0, 0);
    return out;
  });
}

test("key screens fit a phone, with a bottom bar you can reach and tap", async ({ page }, info) => {
  test.skip(!info.project.use.isMobile, "phones only");
  test.setTimeout(180_000);
  await signIn(page);

  const misses: string[] = [];
  for (const [i, path] of SCREENS.entries()) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
    await page.waitForLoadState("networkidle");
    const slug = path.slice(1).replaceAll("/", "-") || "root";
    await page.screenshot({ path: `test-results/phone-screens/${info.project.name}/${String(i + 1).padStart(2, "0")}-${slug}.png`, fullPage: true });
    for (const m of await barMisses(page)) misses.push(`${path}: ${m}`);
  }
  expect(misses).toEqual([]);

  // A tap on the bar moves to that screen; the Menu opens with Sign out in it.
  await page.goto("/home");
  const bar = page.getByRole("navigation", { name: "Bottom bar" });
  const links = bar.getByRole("link");
  await expect(links.nth(2)).toBeVisible();
  const target = links.nth(1);
  const href = await target.getAttribute("href");
  await target.tap();
  await expect(page).toHaveURL(new RegExp(`${href}$`));
  await page.getByText("Menu", { exact: true }).tap();
  await expect(page.getByRole("button", { name: "Sign out" })).toBeVisible();
});
