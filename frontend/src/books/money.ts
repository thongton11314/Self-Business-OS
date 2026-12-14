import { csvCell } from "../search/csv";
// Money and month helpers for the books screens. Amounts are integer cents (bigint).
import { splitCsv } from "../pages/OwnerMoneySections";
import { getLang, translate, type MessageKey, type Vars } from "../i18n";

const tr = (key: MessageKey, vars?: Vars) => translate(getLang(), key, vars);
import type { AccountView, JournalLine, NodeView } from "../bindings/organization/organization";

/** "$1,234.56", or "($1,234.56)" for negatives when `parens` is set. */
export function money(cents: bigint, parens = false): string {
  const neg = cents < 0n;
  const abs = neg ? -cents : cents;
  const dollars = (abs / 100n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const text = `$${dollars}.${(abs % 100n).toString().padStart(2, "0")}`;
  if (!neg) return text;
  return parens ? `(${text})` : `-${text}`;
}

/** Parses "1,234.5" or "$12" into cents. Blank is 0; anything else is null. */
export function parseMoney(text: string): bigint | null {
  const t = text.replace(/[$,\s]/g, "");
  if (t === "") return 0n;
  const m = /^(\d{1,12})(?:\.(\d{0,2}))?$/.exec(t);
  if (!m) return null;
  return BigInt(m[1]) * 100n + BigInt((m[2] ?? "").padEnd(2, "0") || "0");
}

/** 202611 → "Nov 2026", or "11/2026" in Vietnamese. */
export function periodLabel(p: number): string {
  if (getLang() === "vi") return `${String(p % 100).padStart(2, "0")}/${Math.floor(p / 100)}`;
  const months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
  return `${months[(p % 100) - 1]} ${Math.floor(p / 100)}`;
}

/** The YYYYMM of a date, in the browser's time zone. */
export function periodOfDate(d: Date): number {
  return d.getFullYear() * 100 + d.getMonth() + 1;
}

/** "2026-11-15" → 202611, or null if it isn't a date. */
export function periodOf(date: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  return m ? Number(m[1]) * 100 + Number(m[2]) : null;
}

/** Today as YYYY-MM-DD in the browser's time zone. */
export function today(d = new Date()): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** The first month of the fiscal year holding `period`. */
export function fiscalYearStart(period: number, startMonth: number): number {
  const y = Math.floor(period / 100);
  const m = period % 100;
  return (m >= startMonth ? y : y - 1) * 100 + startMonth;
}

/** A line being typed on the journal form. */
export type DraftLine = {
  accountId: string;
  unitId: string;
  debit: string;
  credit: string;
  memo: string;
};

export const blankLine = (unitId = ""): DraftLine => ({ accountId: "", unitId, debit: "", credit: "", memo: "" });

export type DraftCheck = {
  debits: bigint;
  credits: bigint;
  /** Debits minus credits. */
  difference: bigint;
  /** Per line problems, by index (1-based in the text). */
  problems: string[];
  ready: boolean;
};

/** Totals and problems of a draft: Save stays off until it balances and every line is complete. */
export function checkDraft(lines: readonly DraftLine[]): DraftCheck {
  let debits = 0n;
  let credits = 0n;
  const problems: string[] = [];
  let used = 0;
  lines.forEach((l, i) => {
    const blank = !l.accountId && !l.debit.trim() && !l.credit.trim() && !l.memo.trim();
    if (blank) return;
    used++;
    const d = parseMoney(l.debit);
    const c = parseMoney(l.credit);
    const n = i + 1;
    if (d === null || c === null) problems.push(tr("books.err.lineNumbers", { n }));
    else if (d > 0n === c > 0n) problems.push(tr("books.err.lineOne", { n }));
    if (!l.accountId) problems.push(tr("books.err.lineAccount", { n }));
    if (!l.unitId) problems.push(tr("books.err.lineLocation", { n }));
    debits += d ?? 0n;
    credits += c ?? 0n;
  });
  if (used < 2) problems.push("A journal needs at least two lines");
  const difference = debits - credits;
  return { debits, credits, difference, problems, ready: problems.length === 0 && difference === 0n && debits > 0n };
}

/** The lines to send: blank lines dropped. Call only when `checkDraft(...).ready`. */
export function toJournalLines(lines: readonly DraftLine[]): JournalLine[] {
  return lines
    .filter((l) => l.accountId)
    .map((l) => ({
      account_id: BigInt(l.accountId),
      unit_id: BigInt(l.unitId),
      debit_cents: parseMoney(l.debit) ?? 0n,
      credit_cents: parseMoney(l.credit) ?? 0n,
      memo: l.memo.trim(),
    }));
}

/** Result of reading a trial balance file for opening balances. */
export type OpeningFile = { lines: JournalLine[]; errors: string[]; debits: bigint; credits: bigint };

/**
 * Reads a trial balance CSV: columns "account" (code), "location" (name),
 * "debit", "credit"; a header row is required. Rows with both amounts blank are skipped.
 */
export function readTrialBalanceCsv(text: string, accounts: readonly AccountView[], units: readonly NodeView[]): OpeningFile {
  const rows = splitCsv(text.replace(/^﻿/, "")).filter((r) => r.some((f) => f.trim()));
  const errors: string[] = [];
  const lines: JournalLine[] = [];
  let debits = 0n;
  let credits = 0n;
  if (rows.length === 0) return { lines, errors: [tr("books.err.empty")], debits, credits };
  const header = rows[0].map((h) => h.trim().toLowerCase());
  const col = (name: string) => header.indexOf(name);
  const [ai, li, di, ci] = [col("account"), col("location"), col("debit"), col("credit")];
  if ([ai, li, di, ci].some((i) => i < 0)) {
    return { lines, errors: [tr("books.err.header")], debits, credits };
  }
  const byCode = new Map(accounts.filter((a) => !a.archived).map((a) => [a.code, a]));
  const byName = new Map(units.filter((u) => !u.archived).map((u) => [u.name.trim().toLowerCase(), u]));
  rows.slice(1).forEach((r, i) => {
    const n = i + 2;
    const d = parseMoney(r[di] ?? "");
    const c = parseMoney(r[ci] ?? "");
    if (d === null || c === null) return errors.push(tr("books.err.rowNumbers", { n }));
    if (d === 0n && c === 0n) return;
    if (d > 0n && c > 0n) return errors.push(tr("books.err.rowBoth", { n }));
    const account = byCode.get((r[ai] ?? "").trim());
    if (!account) return errors.push(tr("books.err.rowAccount", { n, code: (r[ai] ?? "").trim() }));
    const unit = byName.get((r[li] ?? "").trim().toLowerCase());
    if (!unit) return errors.push(tr("books.err.rowLocation", { n, name: (r[li] ?? "").trim() }));
    lines.push({ account_id: account.id, unit_id: unit.id, debit_cents: d, credit_cents: c, memo: "" });
    debits += d;
    credits += c;
  });
  if (!errors.length && debits !== credits) errors.push(tr("books.err.differ", { amount: money(debits - credits) }));
  if (!errors.length && lines.length < 2) errors.push(tr("books.err.twoAmounts"));
  return { lines, errors, debits, credits };
}

/** A CSV template listing every active account for the first location. */
export function trialBalanceTemplate(accounts: readonly AccountView[], firstUnit: string): string {
  // Names are neutralised so a spreadsheet never runs them as formulas (#202).
  const q = csvCell;
  const rows = accounts.filter((a) => !a.archived).map((a) => [a.code, q(a.name), q(firstUnit), "", ""].join(","));
  return ["account,name,location,debit,credit", ...rows].join("\n") + "\n";
}
