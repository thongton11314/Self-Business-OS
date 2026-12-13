// Payroll register import (#261): turns the provider's payroll register (CSV or
// Excel) into one row per person for the canister, with a column mapping. The
// mapping is guessed from the headers (Gusto's payroll journal names first,
// then common words) and the owner can change any column before importing.
// Totals rows and blank lines are skipped; the canister checks every amount.
import type { PayrollRegisterRow } from "../bindings/organization/organization";
import { parseDate, parseMoney } from "./bankfile";
import type { Row } from "./batch";

/** The canister takes up to 2,000 rows. */
export const MAX_REGISTER_ROWS = 2000;

export type RegisterMapping = {
  provider_id: string;
  gross: string;
  employee_taxes: string;
  employer_taxes: string;
  net: string;
  deductions?: string;
  cash_tips?: string;
  paycheck_tips?: string;
  reimbursements?: string;
  cash_pay?: string;
  hours?: string;
  period_start?: string;
  period_end?: string;
};

/** Field, label, required: the order the mapping form shows them. */
export const REGISTER_FIELDS: [keyof RegisterMapping, string, boolean][] = [
  ["provider_id", "Employee ID", true],
  ["gross", "Gross pay", true],
  ["employee_taxes", "Employee taxes withheld", true],
  ["deductions", "Deductions (benefits, garnishments)", false],
  ["employer_taxes", "Employer taxes", true],
  ["net", "Net pay", true],
  ["cash_tips", "Cash tips", false],
  ["paycheck_tips", "Paycheck (card) tips", false],
  ["reimbursements", "Reimbursements", false],
  ["cash_pay", "Paid in cash", false],
  ["hours", "Hours", false],
  ["period_start", "Pay period start", false],
  ["period_end", "Pay period end", false],
];

const norm = (h: string) =>
  h
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, " ")
    .trim();

/** The mapping guessed from the file's headers. Empty text where none fits. */
export function guessRegisterMapping(headers: string[]): RegisterMapping {
  const used = new Set<string>();
  // Exact names first, then a header containing all the words of one option.
  const pick = (...options: string[][]): string => {
    for (const words of options) {
      const h = headers.find((x) => !used.has(x) && norm(x) === words.join(" "));
      if (h) return (used.add(h), h);
    }
    for (const words of options) {
      const h = headers.find((x) => !used.has(x) && words.every((w) => norm(x).split(" ").includes(w)));
      if (h) return (used.add(h), h);
    }
    return "";
  };
  const opt = (...options: string[][]) => pick(...options) || undefined;
  // Order matters: specific columns claim their header before broad ones.
  const employer_taxes = pick(["employer", "taxes"], ["employer", "tax"], ["company", "taxes"]);
  const employee_taxes = pick(["employee", "taxes"], ["employee", "tax"], ["taxes", "withheld"], ["withholding"]);
  const cash_tips = opt(["cash", "tips"]);
  const paycheck_tips = opt(["paycheck", "tips"], ["card", "tips"], ["tips", "paid"]);
  const cash_pay = opt(["paid", "in", "cash"], ["cash", "pay"], ["cash", "amount"]);
  const net = pick(["net", "pay"], ["net"], ["check", "amount"], ["take", "home"]);
  return {
    provider_id: pick(["gusto", "employee", "id"], ["employee", "id"], ["employee", "number"], ["worker", "id"], ["id"]),
    gross: pick(["gross", "earnings"], ["gross", "pay"], ["gross"], ["total", "earnings"]),
    employee_taxes,
    employer_taxes,
    net,
    deductions: opt(["employee", "deductions"], ["deductions"], ["total", "deductions"]),
    cash_tips,
    paycheck_tips,
    reimbursements: opt(["reimbursements"], ["reimbursement"]),
    cash_pay,
    hours: opt(["total", "hours"], ["hours"]),
    period_start: opt(["pay", "period", "start"], ["period", "start"], ["start", "date"]),
    period_end: opt(["pay", "period", "end"], ["period", "end"], ["end", "date"]),
  };
}

export type RegisterMapped = {
  rows: PayrollRegisterRow[];
  bad: { line: number; reason: string }[];
  /** Totals rows and rows with no employee ID and no pay. */
  skipped: number;
};

/** "40", "40.5", "1,234.25" hours to whole minutes; undefined if not a number. */
export function parseHours(text: string): bigint | undefined {
  const t = text.trim().replace(/,/g, "");
  if (!/^\d+(\.\d+)?$/.test(t)) return undefined;
  return BigInt(Math.round(Number(t) * 60));
}

export function applyRegisterMapping(rows: Row[], m: RegisterMapping): RegisterMapped {
  const out: PayrollRegisterRow[] = [];
  const bad: RegisterMapped["bad"] = [];
  let skipped = 0;
  rows.forEach((row, i) => {
    const line = i + 2; // the header is line 1
    const id = (row[m.provider_id] ?? "").trim();
    const cell = (col: string | undefined) => (col ? (row[col] ?? "").trim() : "");
    const looksLikeTotal = Object.values(row).some((v) => /^(grand )?totals?\b/i.test(v.trim()));
    if (!id || looksLikeTotal) {
      skipped += 1;
      return;
    }
    const money = (col: string | undefined): bigint | undefined | "bad" => {
      const v = cell(col);
      if (v === "") return 0n;
      const c = parseMoney(v);
      if (c === undefined) return "bad";
      return c < 0n ? -c : c;
    };
    const fields = {
      gross: money(m.gross),
      employee_taxes: money(m.employee_taxes),
      employer_taxes: money(m.employer_taxes),
      net: money(m.net),
      deductions: money(m.deductions),
      cash_tips: money(m.cash_tips),
      paycheck_tips: money(m.paycheck_tips),
      reimbursements: money(m.reimbursements),
      cash_pay: money(m.cash_pay),
    };
    const wrong = Object.entries(fields).find(([, v]) => v === "bad" || v === undefined);
    if (wrong) return bad.push({ line, reason: `${wrong[0].replace(/_/g, " ")} isn't an amount` });
    let minutes: bigint | undefined;
    if (m.hours && cell(m.hours) !== "") {
      minutes = parseHours(cell(m.hours));
      if (minutes === undefined) return bad.push({ line, reason: "hours aren't a number" });
    }
    const date = (col: string | undefined) => {
      const v = cell(col);
      if (v === "") return undefined;
      return parseDate(v, "MM/DD/YYYY") ?? "bad";
    };
    const period_start = date(m.period_start);
    const period_end = date(m.period_end);
    if (period_start === "bad" || period_end === "bad") return bad.push({ line, reason: "a pay period date isn't a date" });
    const f = fields as Record<string, bigint>;
    out.push({
      provider_id: id,
      gross_cents: f.gross,
      employee_taxes_cents: f.employee_taxes,
      employer_taxes_cents: f.employer_taxes,
      net_cents: f.net,
      deductions_cents: f.deductions,
      cash_tips_cents: f.cash_tips,
      paycheck_tips_cents: f.paycheck_tips,
      reimbursement_cents: f.reimbursements,
      cash_pay_cents: f.cash_pay,
      minutes,
      period_start,
      period_end,
    });
  });
  return { rows: out, bad, skipped };
}

/** The file's SHA-256 in hex, kept in the audit trail. */
export async function sha256Hex(buf: ArrayBuffer): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", buf));
  return Array.from(d, (b) => b.toString(16).padStart(2, "0")).join("");
}
