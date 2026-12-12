import type { BankMappingView } from "../bindings/organization/organization";
import { applyMapping, bankBatches, fileKind, guessMapping, parseDate, parseMoney, parseOfx, readRows } from "./bankfile";
import { parseXlsx } from "./xlsx";

test("dates follow the bank's format and bad dates are refused", () => {
  expect(parseDate("01/31/2026", "MM/DD/YYYY")).toBe("2026-01-31");
  expect(parseDate("1/5/26", "M/D/YYYY")).toBe("2026-01-05");
  expect(parseDate("31/01/2026", "DD/MM/YYYY")).toBe("2026-01-31");
  expect(parseDate("20260131", "YYYYMMDD")).toBe("2026-01-31");
  expect(parseDate("2026-01-31", "MM/DD/YYYY")).toBe("2026-01-31");
  expect(parseDate("02/30/2026", "MM/DD/YYYY")).toBeUndefined();
  expect(parseDate("hello", "MM/DD/YYYY")).toBeUndefined();
});

test("money in every bank's style", () => {
  expect(parseMoney("$1,250.50")).toBe(125050n);
  expect(parseMoney("-12.5")).toBe(-1250n);
  expect(parseMoney("(12.50)")).toBe(-1250n);
  expect(parseMoney("12.50-")).toBe(-1250n);
  expect(parseMoney("0.29")).toBe(29n);
  expect(parseMoney("")).toBeUndefined();
  expect(parseMoney("abc")).toBeUndefined();
});

const csvMapping: BankMappingView = {
  date_column: "Date",
  description_column: "Description",
  amount_column: "Amount",
  date_format: "MM/DD/YYYY",
  money_out_negative: true,
};

test("identical lines on one day get their own occurrence; bad rows are listed, not sent", () => {
  const rows = [
    { Date: "05/02/2026", Description: "Coffee", Amount: "-4.50" },
    { Date: "05/02/2026", Description: "coffee ", Amount: "-4.50" },
    { Date: "05/02/2026", Description: "Deposit", Amount: "250" },
    { Date: "13/40/2026", Description: "Broken", Amount: "1" },
    { Date: "05/03/2026", Description: "Zero", Amount: "0" },
  ];
  const m = applyMapping(rows, csvMapping);
  expect(m.rows.map((r) => [r.amount_cents, r.occurrence])).toEqual([
    [-450n, 1],
    [-450n, 2],
    [25000n, 1],
  ]);
  expect(m.bad.map((b) => b.line)).toEqual([5, 6]);
});

test("positive money out and separate in and out columns", () => {
  const flipped = applyMapping([{ Date: "05/02/2026", Description: "Fee", Amount: "3.00" }], { ...csvMapping, money_out_negative: false });
  expect(flipped.rows[0].amount_cents).toBe(-300n);
  const split = applyMapping(
    [
      { Date: "05/02/2026", Description: "Rent", Withdrawals: "1,500.00", Deposits: "" },
      { Date: "05/02/2026", Description: "Sales", Withdrawals: "", Deposits: "900" },
    ],
    { ...csvMapping, amount_column: undefined, debit_column: "Withdrawals", credit_column: "Deposits" },
  );
  expect(split.rows.map((r) => r.amount_cents)).toEqual([-150000n, 90000n]);
});

test("OFX lines carry the bank's own id", () => {
  const ofx = `OFXHEADER:100
<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><BANKTRANLIST>
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20260502120000<TRNAMT>-4.50<FITID>A1<NAME>COFFEE SHOP<MEMO>CARD 1234</STMTTRN>
<STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20260503<TRNAMT>250.00<FITID>A2<NAME>DEPOSIT</STMTTRN>
</BANKTRANLIST></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>`;
  const rows = parseOfx(ofx);
  expect(rows).toEqual([
    { Date: "2026-05-02", Description: "COFFEE SHOP CARD 1234", Amount: "-4.50", FITID: "A1" },
    { Date: "2026-05-03", Description: "DEPOSIT", Amount: "250.00", FITID: "A2" },
  ]);
  expect(() => parseOfx("not a statement")).toThrow();
});

test("a first mapping is guessed from common headers", () => {
  expect(guessMapping(["Posting Date", "Description", "Amount", "Transaction ID"])).toMatchObject({
    date_column: "Posting Date",
    description_column: "Description",
    amount_column: "Amount",
    id_column: "Transaction ID",
  });
  expect(guessMapping(["Date", "Payee", "Debit", "Credit"])).toMatchObject({ amount_column: undefined, debit_column: "Debit", credit_column: "Credit" });
});

test("5,000 lines go in five batches", () => {
  const rows = Array.from({ length: 5000 }, (_, i) => ({ posted_on: "2026-01-01", amount_cents: BigInt(i + 1), description: "x", occurrence: 1 }));
  expect(bankBatches(rows).map((b) => b.length)).toEqual([1000, 1000, 1000, 1000, 1000]);
});

test("only bank file types are read", async () => {
  expect(fileKind("Statement.QFX")).toBe("ofx");
  expect(fileKind("export.xlsx")).toBe("xlsx");
  expect(fileKind("photo.png")).toBeUndefined();
  await expect(readRows("photo.png", new ArrayBuffer(4))).rejects.toThrow(/CSV, OFX/);
});

// ---- A tiny .xlsx built by hand (stored, not compressed) ----

function crc32(b: Uint8Array): number {
  let c = ~0;
  for (const x of b) {
    c ^= x;
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
  }
  return ~c >>> 0;
}

function zip(files: Record<string, string>): ArrayBuffer {
  const enc = new TextEncoder();
  const parts: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const [name, text] of Object.entries(files)) {
    const n = enc.encode(name);
    const d = enc.encode(text);
    const crc = crc32(d);
    const local = new DataView(new ArrayBuffer(30));
    local.setUint32(0, 0x04034b50, true);
    local.setUint32(14, crc, true);
    local.setUint32(18, d.length, true);
    local.setUint32(22, d.length, true);
    local.setUint16(26, n.length, true);
    parts.push(new Uint8Array(local.buffer), n, d);
    const c = new DataView(new ArrayBuffer(46));
    c.setUint32(0, 0x02014b50, true);
    c.setUint32(16, crc, true);
    c.setUint32(20, d.length, true);
    c.setUint32(24, d.length, true);
    c.setUint16(28, n.length, true);
    c.setUint32(42, offset, true);
    central.push(new Uint8Array(c.buffer), n);
    offset += 30 + n.length + d.length;
  }
  const size = central.reduce((s, x) => s + x.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, Object.keys(files).length, true);
  end.setUint16(10, Object.keys(files).length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  const all = [...parts, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(all.reduce((s, x) => s + x.length, 0));
  let at = 0;
  for (const x of all) {
    out.set(x, at);
    at += x.length;
  }
  return out.buffer;
}

test("an Excel sheet reads like a CSV, with date cells as dates", async () => {
  const buf = zip({
    "xl/sharedStrings.xml": `<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>Date</t></si><si><t>Description</t></si><si><t>Amount</t></si><si><t>Coffee</t></si></sst>`,
    "xl/styles.xml": `<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellXfs><xf numFmtId="0"/><xf numFmtId="14"/></cellXfs></styleSheet>`,
    "xl/worksheets/sheet1.xml": `<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>
      <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>
      <row r="2"><c r="A2" s="1"><v>46144</v></c><c r="B2" t="s"><v>3</v></c><c r="C2"><v>-4.5</v></c></row>
    </sheetData></worksheet>`,
  });
  expect(await parseXlsx(buf)).toEqual([{ Date: "2026-05-02", Description: "Coffee", Amount: "-4.5" }]);
  await expect(parseXlsx(new ArrayBuffer(10))).rejects.toThrow(/not an Excel/);
});
