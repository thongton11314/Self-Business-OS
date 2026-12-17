import en from "./en.json";
import vi from "./vi.json";
import { formatDate, formatMonth, localizeDates, shortDate, longDate, formatMoney, loadVietnamese, sourceHash, translate, translateCount, type MessageKey, type Translations } from ".";

/** Keys built at run time from a prefix (menus by id, roles by key). */
const DYNAMIC = ["menu.", "role.", "settings."];

/** Every source file outside tests, bindings and this folder. */
const files = import.meta.glob<string>(["../**/*.ts", "../**/*.tsx", "!../**/*.test.ts", "!../**/*.test.tsx", "!../bindings/**", "!./**"], { query: "?raw", import: "default", eager: true });

test("t() falls back to English when Vietnamese is missing or stale", async () => {
  await loadVietnamese({
    "shell.search": { text: "Tìm kiếm", source: sourceHash(en["shell.search"]) },
    "shell.ask": { text: "Hỏi (cũ)", source: "00000000" },
  });
  expect(translate("vi", "shell.search")).toBe("Tìm kiếm");
  expect(translate("vi", "shell.ask")).toBe("Ask");
  expect(translate("vi", "me.title")).toBe("Me");
  expect(translate("en", "shell.search")).toBe("Search");
  expect(translate("en", "shell.accessError", { error: "boom" })).toBe("Couldn't load your access. boom");
  await loadVietnamese(vi as Translations);
});

test("plurals pick one or other in English and one form in Vietnamese", () => {
  // No plural keys in the shell yet; a missing key shows its name rather than breaking the screen.
  expect(translateCount("en", "missing", 1)).toBe("missing.other");
  expect(translateCount("vi", "missing", 2)).toBe("missing.other");
});

test("dates follow the language; money stays US dollars", () => {
  expect(formatDate("en", "2026-12-13")).toBe("Dec 13, 2026");
  expect(formatDate("vi", "2026-12-13")).not.toContain("2026-12-13");
  expect(formatMoney(123456n)).toBe("$1,234.56");
});

test("every key used in code is in en.json, and every key in en.json is used", () => {
  const code = Object.values(files).join("\n");
  expect(code.length).toBeGreaterThan(1000);
  const called = new Set([...code.matchAll(/\btn?\(\s*"([\w.]+)"/g)].map((m) => m[1]));
  const missing = [...called].filter((k) => !(k in en) && !(`${k}.other` in en));
  expect(missing).toEqual([]);
  // A key counts as used where its name appears in quotes (some are picked by a condition).
  const quoted = new Set([...code.matchAll(/"([\w]+\.[\w.]+)"/g)].map((m) => m[1]));
  const unused = Object.keys(en).filter((k) => !quoted.has(k) && !quoted.has(k.replace(/\.(one|other)$/, "")) && !DYNAMIC.some((p) => k.startsWith(p)));
  expect(unused).toEqual([]);
});

test("the Vietnamese catalog has only English keys, and reports what's missing or stale", () => {
  const extra = Object.keys(vi).filter((k) => !(k in en));
  expect(extra).toEqual([]);
  const v = vi as Translations;
  const todo = (Object.keys(en) as MessageKey[]).filter((k) => !v[k] || v[k].source !== sourceHash(en[k]));
  // A warning until the translation Action (#273) keeps vi.json current; then an error.
  if (todo.length > 0) console.warn(`Vietnamese missing or stale for ${todo.length} keys: ${todo.slice(0, 20).join(", ")}`);
});

test("placeholders survive translation", () => {
  const v = vi as Translations;
  for (const k of Object.keys(v)) {
    const want = [...(en as Record<string, string>)[k].matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
    const got = [...v[k].text.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
    expect([k, got]).toEqual([k, want]);
  }
});

test("week dates read like other dates, never 2026-12-14 (#481)", () => {
  expect(longDate("2026-12-14", "en")).toBe("Dec 14, 2026");
  expect(longDate("2026-12-14", "vi")).not.toContain("2026-12-14");
  expect(longDate("not a date", "en")).toBe("not a date");
});

test("one date style in lists, alerts and tasks (#513)", () => {
  const today = new Date(2026, 11, 16);
  expect(shortDate("2026-12-08", "en", today)).toBe("Dec 8");
  expect(shortDate("2025-09-09", "en", today)).toBe("Sep 9, 2025");
  expect(shortDate("2026-12-08", "vi", today)).not.toContain("2026");
  expect(formatMonth("2026-08", "en")).toBe("Aug 2026");
  expect(formatMonth(202608, "en")).toBe("Aug 2026");
  const nb = "\u00a0";
  expect(localizeDates("Acme Supply overdue since 2026-09-09", "en", today)).toBe(`Acme Supply overdue since Sep${nb}9`);
  expect(localizeDates("Do the 2026-08 review", "en", today)).toBe(`Do the Aug${nb}2026 review`);
  expect(localizeDates("Invoice INV-2026-0012 is open", "en", today)).toBe("Invoice INV-2026-0012 is open");
  expect(localizeDates("Thêm 2026-09-09", "vi", today)).not.toContain("2026-09-09");
});
