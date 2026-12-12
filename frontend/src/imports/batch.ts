// Browser-side file import (#41): the browser reads and parses a file, then sends
// it to the canister in batches that each fit one update call. ICP limits an
// ingress message to 2 MiB; batches stay under 1 MiB so the Candid encoding and
// headers always fit, and each batch is one transaction (resumable by batch index).

/** Default largest batch, in bytes of JSON-encoded rows. */
export const MAX_BATCH_BYTES = 1024 * 1024 - 64 * 1024;

export type Row = Record<string, string>;

/** One batch to send: its position (to resume after a failure) and its rows. */
export type Batch = { index: number; rows: Row[]; bytes: number };

const encoder = new TextEncoder();

function rowBytes(row: Row): number {
  return encoder.encode(JSON.stringify(row)).length;
}

/**
 * Splits rows into batches no bigger than `maxBytes` each, keeping order. A single
 * row bigger than the limit is refused (it could never be sent).
 */
export function toBatches(rows: Row[], maxBytes = MAX_BATCH_BYTES): Batch[] {
  const batches: Batch[] = [];
  let current: Row[] = [];
  let size = 0;
  rows.forEach((row, i) => {
    const n = rowBytes(row);
    if (n > maxBytes) {
      throw new Error(`Row ${i + 1} is too large to import (${n} bytes).`);
    }
    if (size + n > maxBytes && current.length > 0) {
      batches.push({ index: batches.length, rows: current, bytes: size });
      current = [];
      size = 0;
    }
    current.push(row);
    size += n;
  });
  if (current.length > 0) {
    batches.push({ index: batches.length, rows: current, bytes: size });
  }
  return batches;
}

/**
 * Parses CSV text (RFC 4180: quoted fields, doubled quotes, commas and line breaks
 * inside quotes, CRLF or LF) into rows keyed by the header line. Blank lines are
 * skipped. A leading byte-order mark is removed.
 */
export function parseCsv(text: string): Row[] {
  const records: string[][] = [];
  let field = "";
  let record: string[] = [];
  let quoted = false;
  const src = text.replace(/^﻿/, "");
  for (let i = 0; i < src.length; i++) {
    const ch = src[i];
    if (quoted) {
      if (ch === '"') {
        if (src[i + 1] === '"') {
          field += '"';
          i++;
        } else {
          quoted = false;
        }
      } else {
        field += ch;
      }
    } else if (ch === '"' && field === "") {
      quoted = true;
    } else if (ch === ",") {
      record.push(field);
      field = "";
    } else if (ch === "\n" || ch === "\r") {
      if (ch === "\r" && src[i + 1] === "\n") i++;
      record.push(field);
      records.push(record);
      record = [];
      field = "";
    } else {
      field += ch;
    }
  }
  if (quoted) throw new Error("The file ends inside a quoted field.");
  if (field !== "" || record.length > 0) {
    record.push(field);
    records.push(record);
  }
  const lines = records.filter((r) => !(r.length === 1 && r[0].trim() === ""));
  if (lines.length === 0) return [];
  const header = lines[0].map((h) => h.trim());
  return lines.slice(1).map((values, n) => {
    if (values.length !== header.length) {
      throw new Error(
        `Line ${n + 2} has ${values.length} fields; the header has ${header.length}.`,
      );
    }
    const row: Row = {};
    header.forEach((h, i) => (row[h] = values[i]));
    return row;
  });
}
