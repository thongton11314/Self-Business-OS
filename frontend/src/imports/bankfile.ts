// Bank files into bank inbox lines (#87): read CSV, OFX or Excel in the browser,
// apply the bank's saved column mapping, and give each line its occurrence so two
// identical lines on one day stay two. Pure functions, unit tested.
import type { BankImportRow, BankMappingView } from "../bindings/organization/organization";
import { parseCsv, type Row } from "./batch";
import { parseXlsx } from "./xlsx";

/** Largest bank file we read (statements are far smaller). */
export const MAX_FILE_BYTES = 20 * 1024 * 1024;
/** Lines per batch: a 5,000-line file goes in five calls, each well under 1 MiB. */
export const ROWS_PER_BATCH = 1000;

export const DATE_FORMATS = ["MM/DD/YYYY", "M/D/YYYY", "YYYY-MM-DD", "DD/MM/YYYY", "MM-DD-YYYY", "YYYYMMDD"] as const;

/** Columns OFX lines come with (FITID is the bank's own id). */
export const OFX_MAPPING: BankMappingView = {
  date_column: "Date",
  description_column: "Description",
  amount_column: "Amount",
  id_column: "FITID",
  date_format: "YYYY-MM-DD",
  money_out_negative: true,
};

function tag(block: string, name: string): string {
  const m = new RegExp(`<${name}>([^<\\r\\n]*)`, "i").exec(block);
  return (m?.[1] ?? "").trim();
}

/** OFX (SGML or XML) statement transactions → rows with Date, Description, Amount, FITID. */
export function parseOfx(text: string): Row[] {
  const blocks = text.split(/<STMTTRN>/i).slice(1);
  if (blocks.length === 0 && !/<OFX>/i.test(text)) throw new Error("This is not an OFX file.");
  return blocks.map((b) => {
    const block = b.split(/<\/STMTTRN>/i)[0];
    const d = tag(block, "DTPOSTED");
    const name = tag(block, "NAME");
    const memo = tag(block, "MEMO");
    return {
      Date: d.length >= 8 ? `${d.slice(0, 4)}-${d.slice(4, 6)}-${d.slice(6, 8)}` : d,
      Description: (memo && memo !== name ? `${name} ${memo}` : name).trim() || tag(block, "TRNTYPE"),
      Amount: tag(block, "TRNAMT"),
      FITID: tag(block, "FITID"),
    };
  });
}

export type FileKind = "csv" | "ofx" | "xlsx";

export function fileKind(name: string): FileKind | undefined {
  const n = name.toLowerCase();
  if (n.endsWith(".csv") || n.endsWith(".txt")) return "csv";
  if (n.endsWith(".ofx") || n.endsWith(".qfx")) return "ofx";
  if (n.endsWith(".xlsx")) return "xlsx";
  return undefined;
}

/** Reads a file's rows; OFX files also return their fixed mapping. */
export async function readRows(name: string, buf: ArrayBuffer): Promise<{ rows: Row[]; kind: FileKind }> {
  if (buf.byteLength > MAX_FILE_BYTES) throw new Error("The file is larger than 20 MB.");
  const kind = fileKind(name);
  if (!kind) throw new Error("Pick a CSV, OFX, QFX or Excel (.xlsx) file.");
  if (kind === "xlsx") return { rows: await parseXlsx(buf), kind };
  const text = new TextDecoder().decode(buf);
  return { rows: kind === "ofx" ? parseOfx(text) : parseCsv(text), kind };
}

const pad = (n: number) => String(n).padStart(2, "0");

function validDate(y: number, m: number, d: number): string | undefined {
  if (!(y >= 2000 && y <= 2100 && m >= 1 && m <= 12 && d >= 1)) return undefined;
  const days = new Date(Date.UTC(y, m, 0)).getUTCDate();
  return d <= days ? `${y}-${pad(m)}-${pad(d)}` : undefined;
}

/** A date in the given format → YYYY-MM-DD, or undefined. Dates already in ISO form always pass. */
export function parseDate(text: string, format: string): string | undefined {
  const t = text.trim().split(/[ T]/)[0];
  const iso = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(t);
  if (iso) return validDate(+iso[1], +iso[2], +iso[3]);
  if (format === "YYYYMMDD") {
    const m = /^(\d{4})(\d{2})(\d{2})$/.exec(t);
    return m ? validDate(+m[1], +m[2], +m[3]) : undefined;
  }
  const parts = t.split(/[/.-]/).map(Number);
  if (parts.length !== 3 || parts.some((p) => !Number.isInteger(p))) return undefined;
  let [a, b, c] = parts;
  if (c < 100) c += 2000;
  if (format.startsWith("DD")) return validDate(c, b, a);
  return validDate(c, a, b);
}

/**
 * Money text → cents. Handles $, commas, spaces, a trailing or leading minus,
 * and accounting parentheses: "(12.50)" is -1250. Returns undefined when it isn't money.
 */
export function parseMoney(text: string): bigint | undefined {
  let t = text.trim().replace(/[$,\s]/g, "").replace(/^USD/i, "");
  if (t === "") return undefined;
  let negative = false;
  if (/^\(.*\)$/.test(t)) {
    negative = true;
    t = t.slice(1, -1);
  }
  if (t.endsWith("-")) {
    negative = !negative;
    t = t.slice(0, -1);
  }
  if (t.startsWith("-")) {
    negative = !negative;
    t = t.slice(1);
  } else if (t.startsWith("+")) t = t.slice(1);
  if (!/^\d+(\.\d+)?$/.test(t)) return undefined;
  const [whole, frac = ""] = t.split(".");
  const cents = BigInt(whole) * 100n + BigInt(Math.round(Number(`0.${frac || "0"}`) * 100));
  return negative ? -cents : cents;
}

export type Mapped = { rows: BankImportRow[]; bad: { line: number; reason: string }[] };

/** Applies a mapping to file rows. Bad rows are listed (line numbers count the header as line 1) and left out. */
export function applyMapping(rows: Row[], m: BankMappingView): Mapped {
  const out: BankImportRow[] = [];
  const bad: Mapped["bad"] = [];
  const seen = new Map<string, number>();
  rows.forEach((r, i) => {
    const line = i + 2;
    const posted = parseDate(r[m.date_column] ?? "", m.date_format);
    if (!posted) return bad.push({ line, reason: `date "${r[m.date_column] ?? ""}" doesn't match ${m.date_format}` });
    let amount: bigint | undefined;
    if (m.amount_column) {
      const a = parseMoney(r[m.amount_column] ?? "");
      amount = a === undefined ? undefined : m.money_out_negative ? a : -a;
    } else {
      const out = parseMoney(r[m.debit_column ?? ""] ?? "") ?? 0n;
      const inn = parseMoney(r[m.credit_column ?? ""] ?? "") ?? 0n;
      amount = (inn < 0n ? -inn : inn) - (out < 0n ? -out : out);
    }
    if (amount === undefined || amount === 0n) return bad.push({ line, reason: "no amount" });
    const description = (r[m.description_column] ?? "").replace(/\s+/g, " ").trim();
    if (!description) return bad.push({ line, reason: "no description" });
    const providerId = m.id_column ? (r[m.id_column] ?? "").trim() : "";
    const key = `${posted}|${amount}|${description.toLowerCase()}`;
    const occurrence = (seen.get(key) ?? 0) + 1;
    seen.set(key, occurrence);
    out.push({
      posted_on: posted,
      amount_cents: amount,
      description: description.slice(0, 300),
      provider_id: providerId ? providerId : undefined,
      occurrence,
    });
  });
  return { rows: out, bad };
}

/** Guesses a mapping from common header names, for the first import from a bank. */
export function guessMapping(headers: string[]): BankMappingView {
  const find = (...names: RegExp[]) => headers.find((h) => names.some((n) => n.test(h)));
  const amount = find(/^amount$/i, /amount/i);
  const debit = find(/debit/i, /withdraw/i, /money out/i);
  const credit = find(/credit/i, /deposit/i, /money in/i);
  return {
    date_column: find(/posted/i, /^date$/i, /date/i) ?? headers[0] ?? "",
    description_column: find(/description/i, /payee/i, /memo/i, /name/i) ?? headers[1] ?? "",
    amount_column: amount ?? (debit && credit ? undefined : headers[2]),
    debit_column: amount ? undefined : debit,
    credit_column: amount ? undefined : credit,
    id_column: find(/transaction id/i, /fitid/i, /reference/i),
    date_format: "MM/DD/YYYY",
    money_out_negative: true,
  };
}

/** SHA-256 of the file, so sending the same file again resumes its import. */
export async function fileDigest(buf: ArrayBuffer): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", buf));
}

/** Splits mapped rows into batches of ROWS_PER_BATCH. */
export function bankBatches(rows: BankImportRow[], per = ROWS_PER_BATCH): BankImportRow[][] {
  const out: BankImportRow[][] = [];
  for (let i = 0; i < rows.length; i += per) out.push(rows.slice(i, i + per));
  return out;
}
