// Point-of-sale file import (#91): turns a CSV or Excel export from any point of
// sale into sale lines with a saved column mapping. One line per item; lines of
// one sale share the sale id. The canister stores each sale once (by its id), so
// importing the same file twice adds nothing.
import { PosTender, type PosFileRow } from "../bindings/organization/organization";
import { parseDate, parseMoney } from "./bankfile";
import type { Row } from "./batch";

/** Most lines per call (the canister takes up to 2,000). */
export const LINES_PER_CALL = 1500;

export type PosMapping = {
  sale_id: string;
  date: string;
  date_format: string;
  item: string;
  net: string;
  tax?: string;
  tip?: string;
  tender?: string;
  fee?: string;
  refund?: string;
  /** The customer on the sale (#675): any of id, email or phone links it as a visit. */
  customer_ref?: string;
  customer_name?: string;
  customer_email?: string;
  customer_phone?: string;
};

export type PosMapped = { rows: PosFileRow[]; bad: { line: number; reason: string }[] };

/** Card, cash or other, from a tender column ("Visa", "Cash", "Gift card"...). */
export function tenderOf(text: string | undefined): PosTender {
  const t = (text ?? "").trim().toLowerCase();
  // Gift cards, store credit and vouchers are prepaid: "other" (owed until used).
  if (/gift|store credit|voucher|package|prepaid/.test(t)) return PosTender.Other;
  if (/cash/.test(t)) return PosTender.Cash;
  if (t === "" || /card|visa|master|amex|discover|debit|credit/.test(t)) return PosTender.Card;
  return PosTender.Other;
}

/** A trimmed cell, or nothing when the column isn't mapped or the cell is empty. */
const text = (row: Row, col: string | undefined): string | undefined => {
  const v = col ? (row[col] ?? "").trim() : "";
  return v || undefined;
};

const cents = (row: Row, col: string | undefined): bigint | undefined => {
  if (!col) return 0n;
  const v = (row[col] ?? "").trim();
  return v === "" ? 0n : parseMoney(v);
};

export function applyPosMapping(rows: Row[], m: PosMapping): PosMapped {
  const out: PosFileRow[] = [];
  const bad: PosMapped["bad"] = [];
  rows.forEach((row, i) => {
    const line = i + 2; // the header is line 1
    const sale = (row[m.sale_id] ?? "").trim();
    const day = parseDate(row[m.date] ?? "", m.date_format);
    if (!sale) return bad.push({ line, reason: "no sale id" });
    if (!day) return bad.push({ line, reason: "the date doesn't match the format" });
    const vals = [cents(row, m.net), cents(row, m.tax), cents(row, m.tip), cents(row, m.fee), cents(row, m.refund)];
    if (vals.some((v) => v === undefined)) return bad.push({ line, reason: "an amount isn't a number" });
    const [net, tax, tip, fee, refund] = vals.map((v) => (v! < 0n ? -v! : v!));
    out.push({
      sale_id: sale,
      day,
      item: (row[m.item] ?? "").trim(),
      net_cents: net,
      tax_cents: tax,
      tip_cents: tip,
      tender: tenderOf(m.tender ? row[m.tender] : undefined),
      fee_cents: fee,
      refund_cents: refund,
      customer_ref: text(row, m.customer_ref),
      customer_name: text(row, m.customer_name),
      customer_email: text(row, m.customer_email),
      customer_phone: text(row, m.customer_phone),
    });
  });
  return { rows: out, bad };
}

/** Calls of whole sales, each up to `per` lines (a sale is never split). */
export function posCalls(rows: PosFileRow[], per = LINES_PER_CALL): PosFileRow[][] {
  const bySale = new Map<string, PosFileRow[]>();
  for (const r of rows) bySale.set(r.sale_id, [...(bySale.get(r.sale_id) ?? []), r]);
  const calls: PosFileRow[][] = [];
  let cur: PosFileRow[] = [];
  for (const lines of bySale.values()) {
    if (cur.length && cur.length + lines.length > per) {
      calls.push(cur);
      cur = [];
    }
    cur.push(...lines);
  }
  if (cur.length) calls.push(cur);
  return calls;
}

/** A first guess from the headers. */
export function guessPosMapping(headers: string[]): PosMapping {
  const find = (...words: string[]) => headers.find((h) => words.some((w) => h.toLowerCase().includes(w))) ?? "";
  const opt = (...words: string[]) => find(...words) || undefined;
  return {
    sale_id: find("ticket", "receipt", "order", "transaction", "sale id", "id"),
    date: find("date"),
    date_format: "MM/DD/YYYY",
    item: find("item", "service", "product", "description"),
    net: find("net", "subtotal", "price", "amount"),
    tax: opt("tax"),
    tip: opt("tip", "gratuity"),
    tender: opt("tender", "payment", "method"),
    fee: opt("fee"),
    refund: opt("refund"),
    customer_ref: opt("customer id", "client id", "customer number", "guest id"),
    customer_name: opt("customer name", "client name", "guest name"),
    customer_email: opt("email", "e-mail"),
    customer_phone: opt("phone", "mobile", "cell"),
  };
}
