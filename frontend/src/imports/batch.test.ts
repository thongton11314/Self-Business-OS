import { describe, expect, it } from "vitest";
import { MAX_BATCH_BYTES, parseCsv, toBatches, type Row } from "./batch";

describe("parseCsv", () => {
  it("reads quoted fields, doubled quotes, line breaks and CRLF", () => {
    const text =
      '﻿date,memo,amount\r\n2026-01-02,"Coffee, beans",12.50\r\n' +
      '2026-01-03,"Said ""hi""\nthen left",-3\n\n';
    expect(parseCsv(text)).toEqual([
      { date: "2026-01-02", memo: "Coffee, beans", amount: "12.50" },
      { date: "2026-01-03", memo: 'Said "hi"\nthen left', amount: "-3" },
    ]);
  });

  it("refuses ragged lines and unclosed quotes with a line number", () => {
    expect(() => parseCsv("a,b\n1,2,3\n")).toThrow(/Line 2/);
    expect(() => parseCsv('a\n"open')).toThrow(/quoted/);
  });

  it("returns nothing for an empty file", () => {
    expect(parseCsv("")).toEqual([]);
  });
});

describe("toBatches", () => {
  const row = (i: number): Row => ({ id: String(i), memo: "x".repeat(100) });

  it("keeps every batch under the limit and every row in order", () => {
    const rows = Array.from({ length: 30_000 }, (_, i) => row(i));
    const batches = toBatches(rows);
    expect(batches.length).toBeGreaterThan(1);
    for (const b of batches) expect(b.bytes).toBeLessThanOrEqual(MAX_BATCH_BYTES);
    expect(batches.flatMap((b) => b.rows)).toEqual(rows);
    expect(batches.map((b) => b.index)).toEqual(batches.map((_, i) => i));
  });

  it("refuses a row that can never fit", () => {
    expect(() => toBatches([{ big: "y".repeat(200) }], 100)).toThrow(/Row 1/);
  });

  it("makes no batch for no rows", () => {
    expect(toBatches([])).toEqual([]);
  });
});
