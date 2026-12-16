// Interface language (#270; design doc "Translation", decisions 0001 and 0005).
// English lives in en.json and is the source; vi.json holds each Vietnamese
// string with the hash of the English it was translated from, so a string whose
// English changed falls back to English until it is translated again. The
// Vietnamese catalog loads only when someone picks Tiếng Việt. The English
// catalog is its own chunk too, loaded once before the app first draws
// (`loadEnglish` in main.tsx and the test setup), so the first page load
// stays within its budget as screens add text.
import { useCallback, useSyncExternalStore } from "react";

type English = typeof import("./en.json");
export type Lang = "en" | "vi";
export type MessageKey = keyof English;
export type Vars = Record<string, string | number | bigint>;
/** A translated catalog: key → Vietnamese text and the hash of its English source. */
export type Translations = Record<string, { text: string; source: string }>;

const KEY = "bos.lang";
const listeners = new Set<() => void>();
let current: Lang | undefined;
let vi: Translations | undefined;
let viLoading: Promise<void> | undefined;
let en = {} as English;
let enLoading: Promise<void> | undefined;

/** Loads the English catalog once; call before the first render. */
export function loadEnglish(): Promise<void> {
  enLoading ??= import("./en.json").then((m) => {
    en = m.default as English;
    notify();
  });
  return enLoading;
}

/** FNV-1a (32-bit) of the English text, as hex. The translation check uses the same. */
export function sourceHash(text: string): string {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return (h >>> 0).toString(16).padStart(8, "0");
}

export function initialLang(): Lang {
  return localStorage.getItem(KEY) === "vi" ? "vi" : "en";
}

let version = 0;
function notify() {
  version++;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

/** Loads the Vietnamese catalog once. Tests can pass one in. */
export function loadVietnamese(given?: Translations): Promise<void> {
  if (given) {
    vi = given;
    notify();
    return Promise.resolve();
  }
  viLoading ??= import("./vi.json").then((m) => {
    vi = m.default as Translations;
    notify();
  });
  return viLoading;
}

/** Shows the interface in this language on this device. */
export function setLanguage(l: Lang): void {
  localStorage.setItem(KEY, l);
  current = l;
  document.documentElement.lang = l;
  if (l === "vi") void loadVietnamese();
  notify();
}

export function getLang(): Lang {
  if (current === undefined) {
    current = initialLang();
    if (current === "vi") void loadVietnamese();
  }
  return current;
}

function fill(text: string, vars?: Vars): string {
  if (!vars) return text;
  return text.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m));
}

/** The text for a key in a language, falling back to English when the
 * Vietnamese is missing or was made from older English. */
export function translate(lang: Lang, key: MessageKey, vars?: Vars): string {
  const source: string | undefined = en[key];
  if (source === undefined) return key;
  if (lang === "vi" && vi) {
    const v = vi[key];
    if (v && v.source === sourceHash(source)) return fill(v.text, vars);
  }
  return fill(source, vars);
}

/** Plural form: `key.one` for a count of 1 in English, else `key.other`
 * (Vietnamese has one form). `{count}` is filled in. */
export function translateCount(lang: Lang, key: string, count: number | bigint, vars?: Vars): string {
  const one = `${key}.one` as MessageKey;
  const other = `${key}.other` as MessageKey;
  const pick = lang === "en" && (count === 1 || count === 1n) && one in en ? one : other;
  return translate(lang, pick, { count, ...vars });
}

export function useLang(): Lang {
  return useSyncExternalStore(subscribe, getLang);
}

/** `t("key", {vars})` and `tn("key", count)` in the current language. */
export function useT() {
  const lang = useLang();
  // Changes when the Vietnamese catalog arrives, so screens redraw.
  const v = useSyncExternalStore(subscribe, () => version);
  const t = useCallback((key: MessageKey, vars?: Vars) => translate(lang, key, vars), [lang, v]); // eslint-disable-line react-hooks/exhaustive-deps
  const tn = useCallback((key: string, count: number | bigint, vars?: Vars) => translateCount(lang, key, count, vars), [lang, v]); // eslint-disable-line react-hooks/exhaustive-deps
  return { t, tn, lang };
}

const DATE_LOCALE: Record<Lang, string> = { en: "en-US", vi: "vi-VN" };

/** The locale for dates and times in the current language ("en-US" or "vi-VN"). */
export function dateLocale(): string {
  return DATE_LOCALE[getLang()];
}

/** A calendar date the way screens show one: "Dec 14, 2026" (en), "14 thg 12, 2026" (vi).
 * For dates the canister sends as "YYYY-MM-DD", such as the start of a week (#481). */
export function longDate(isoDate: string, lang: Lang = getLang()): string {
  const [y, m, d] = isoDate.split("-").map(Number);
  if (!y || !m || !d) return isoDate;
  return new Date(Date.UTC(y, m - 1, d)).toLocaleDateString(DATE_LOCALE[lang], { month: "short", day: "numeric", year: "numeric", timeZone: "UTC" });
}

/** Formats that follow the language: dates in the language's own words; money and
 * numbers stay US style, since the business and its books are US (#269 Q3). One
 * date style everywhere (#513): "Sep 9, 2026", never 2026-09-09 or 09/09/2026. */
export function formatDate(lang: Lang, isoDate: string): string {
  return longDate(isoDate, lang);
}

/** A date in a list, alert or task (#513): "Dec 8" this year, "Sep 9, 2025" otherwise. */
export function shortDate(isoDate: string, lang: Lang = getLang(), today: Date = new Date()): string {
  const [y, m, d] = isoDate.split("-").map(Number);
  if (!y || !m || !d) return isoDate;
  if (y !== today.getFullYear()) return longDate(isoDate, lang);
  return new Date(Date.UTC(y, m - 1, d)).toLocaleDateString(DATE_LOCALE[lang], { month: "short", day: "numeric", timeZone: "UTC" });
}

/** A month (#513): "Aug 2026" from "2026-08" or the 202608 period number. */
export function formatMonth(month: string | number, lang: Lang = getLang()): string {
  const text = String(month);
  const m = /^(\d{4})-?(\d{2})$/.exec(text);
  if (!m) return text;
  return new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, 1)).toLocaleDateString(DATE_LOCALE[lang], { month: "short", year: "numeric", timeZone: "UTC" });
}

/**
 * Rewrites the ISO dates and months inside a sentence the canister wrote, such as
 * "overdue since 2026-09-09" or "the 2026-08 review", into the person's format
 * (#513). Each date is kept on one line with no-break spaces.
 */
export function localizeDates(text: string, lang: Lang = getLang(), today: Date = new Date()): string {
  return text
    .replace(/\b(\d{4}-\d{2}-\d{2})\b/g, (iso) => shortDate(iso, lang, today).replace(/ /g, "\u00a0"))
    .replace(/\b(\d{4}-(0[1-9]|1[0-2]))\b(?!-)/g, (iso) => formatMonth(iso, lang).replace(/ /g, "\u00a0"));
}

export function formatDateTime(lang: Lang, ms: number, timeZone?: string): string {
  return new Date(ms).toLocaleString(DATE_LOCALE[lang], { dateStyle: "short", timeStyle: "short", timeZone });
}

export function formatMoney(cents: bigint | number): string {
  return (Number(cents) / 100).toLocaleString("en-US", { style: "currency", currency: "USD" });
}

export function formatNumber(n: number | bigint): string {
  return Number(n).toLocaleString("en-US");
}
