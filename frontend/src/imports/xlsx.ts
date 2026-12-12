// A small Excel (.xlsx) reader for imports (#87, #91): the first sheet becomes
// rows keyed by the header line, like parseCsv. An .xlsx file is a zip of XML
// files; entries are inflated with the browser's DecompressionStream, so no
// third-party spreadsheet library ships in the app.
import type { Row } from "./batch";

const MAX_ENTRY_BYTES = 50 * 1024 * 1024;

type Entry = { name: string; method: number; offset: number; compressedSize: number };

function u16(b: DataView, at: number) {
  return b.getUint16(at, true);
}
function u32(b: DataView, at: number) {
  return b.getUint32(at, true);
}

/** The zip's central directory: every entry's name, method and data offset. */
function entries(buf: ArrayBuffer): Entry[] {
  const v = new DataView(buf);
  let eocd = -1;
  for (let i = buf.byteLength - 22; i >= Math.max(0, buf.byteLength - 65_557); i--) {
    if (u32(v, i) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) throw new Error("This is not an Excel (.xlsx) file.");
  const count = u16(v, eocd + 10);
  let at = u32(v, eocd + 16);
  const out: Entry[] = [];
  const dec = new TextDecoder();
  for (let n = 0; n < count; n++) {
    if (u32(v, at) !== 0x02014b50) throw new Error("The Excel file is damaged.");
    const method = u16(v, at + 10);
    const compressedSize = u32(v, at + 20);
    const nameLen = u16(v, at + 28);
    const extraLen = u16(v, at + 30);
    const commentLen = u16(v, at + 32);
    const local = u32(v, at + 42);
    const name = dec.decode(new Uint8Array(buf, at + 46, nameLen));
    const localName = u16(v, local + 26);
    const localExtra = u16(v, local + 28);
    out.push({ name, method, compressedSize, offset: local + 30 + localName + localExtra });
    at += 46 + nameLen + extraLen + commentLen;
  }
  return out;
}

async function read(buf: ArrayBuffer, e: Entry): Promise<string> {
  if (e.compressedSize > MAX_ENTRY_BYTES) throw new Error("The Excel file is too large.");
  const data = new Uint8Array(buf, e.offset, e.compressedSize);
  if (e.method === 0) return new TextDecoder().decode(data);
  if (e.method !== 8) throw new Error("The Excel file uses an unsupported compression.");
  const stream = new Blob([data]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  return await new Response(stream).text();
}

/** "B12" → 1 (zero-based column). */
function columnIndex(ref: string): number {
  let n = 0;
  for (const ch of ref.replace(/\d+$/, "")) n = n * 26 + (ch.charCodeAt(0) - 64);
  return n - 1;
}

/** Excel's day number (1900 date system) → YYYY-MM-DD. */
export function excelDate(serial: number): string {
  const ms = Math.round((serial - 25569) * 86_400_000);
  return new Date(ms).toISOString().slice(0, 10);
}

function textOf(el: Element): string {
  return Array.from(el.getElementsByTagName("t"))
    .map((t) => t.textContent ?? "")
    .join("");
}

/**
 * Reads the first sheet. Cells formatted as dates come back as YYYY-MM-DD;
 * numbers as plain text ("-12.5"); text as written.
 */
export async function parseXlsx(buf: ArrayBuffer): Promise<Row[]> {
  const list = entries(buf);
  const find = (n: string) => list.find((e) => e.name === n);
  const parser = new DOMParser();
  const xml = async (n: string) => {
    const e = find(n);
    return e ? parser.parseFromString(await read(buf, e), "application/xml") : undefined;
  };
  const shared = await xml("xl/sharedStrings.xml");
  const strings = shared ? Array.from(shared.getElementsByTagName("si")).map(textOf) : [];
  // Which cell styles are dates: built-in date formats 14 to 22 and custom
  // formats that contain d, m and y.
  const styles = await xml("xl/styles.xml");
  const custom = new Map<number, string>();
  for (const f of Array.from(styles?.getElementsByTagName("numFmt") ?? [])) {
    custom.set(Number(f.getAttribute("numFmtId")), (f.getAttribute("formatCode") ?? "").toLowerCase());
  }
  const xfs = styles?.getElementsByTagName("cellXfs")[0];
  const dateStyle = Array.from(xfs?.getElementsByTagName("xf") ?? []).map((xf) => {
    const id = Number(xf.getAttribute("numFmtId") ?? 0);
    const code = custom.get(id) ?? "";
    return (id >= 14 && id <= 22) || (/d/.test(code) && /y/.test(code));
  });
  const sheetName = list.map((e) => e.name).filter((n) => /^xl\/worksheets\/sheet\d+\.xml$/.test(n)).sort()[0];
  if (!sheetName) throw new Error("The Excel file has no sheet.");
  const sheet = (await xml(sheetName))!;
  const grid: string[][] = [];
  for (const r of Array.from(sheet.getElementsByTagName("row"))) {
    const cells: string[] = [];
    for (const c of Array.from(r.getElementsByTagName("c"))) {
      const i = columnIndex(c.getAttribute("r") ?? "A");
      const type = c.getAttribute("t");
      const v = c.getElementsByTagName("v")[0]?.textContent ?? "";
      let value: string;
      if (type === "s") value = strings[Number(v)] ?? "";
      else if (type === "inlineStr") value = textOf(c);
      else if (type === "b") value = v === "1" ? "TRUE" : "FALSE";
      else if (v !== "" && dateStyle[Number(c.getAttribute("s") ?? -1)]) value = excelDate(Number(v));
      else value = v;
      cells[i] = value;
    }
    grid.push(Array.from(cells, (x) => x ?? ""));
  }
  const lines = grid.filter((r) => r.some((x) => x.trim() !== ""));
  if (lines.length === 0) return [];
  const header = lines[0].map((h) => h.trim());
  return lines.slice(1).map((values) => {
    const row: Row = {};
    header.forEach((h, i) => (row[h] = values[i] ?? ""));
    return row;
  });
}
