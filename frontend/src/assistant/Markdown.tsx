// Ask's answers drawn the way Claude's chat draws them (#672; decision 0090,
// boards 129 to 132). Our own small renderer, no library: it knows headings,
// bold, italics, bullet and numbered lists, tables and a "Worth knowing:" note,
// and builds React text nodes only. It never inserts HTML, so text from a
// receipt or a bank line that reached the answer can't become a button or a
// script. Links go only to Business OS paths; pictures, outside links and code
// show as plain text. Placeholders such as [P1] are put back in the text
// leaves, after parsing, so a name can't add formatting or a link.
import type { ReactNode } from "react";
import type { Placeholder } from "../bindings/organization/organization";

/** The words that open a caveat line (Ask's instructions ask for the English one). */
const NOTE = /^(worth knowing|lưu ý|cần biết)\s*:/i;
/** An app address, the same shape the canister accepts for the Ask side panel. */
const APP_PATH = /^\/(?!\/)[A-Za-z0-9/?&=\-_.,%+:]*$/;

export function isAppPath(path: string): boolean {
  return APP_PATH.test(path);
}

type Inline = { placeholders: readonly Placeholder[]; onLink?: (path: string) => void };

function restoreText(text: string, placeholders: readonly Placeholder[]): string {
  return text.replace(/\[P\d+\]/g, (t) => placeholders.find((p) => p.token === t)?.value ?? t);
}

/** Bold, italics, code (as plain text), links and pictures within one line. */
export function inline(text: string, o: Inline, key = "i"): ReactNode[] {
  const out: ReactNode[] = [];
  // Order matters: pictures before links, ** before *.
  const re = /!\[([^\]]*)\]\(([^)\s]*)\)|\[([^\]]+)\]\(([^)\s]*)\)|\*\*(.+?)\*\*|__(.+?)__|\*(?!\s)(.+?)\*|`([^`]+)`/g;
  let last = 0;
  let n = 0;
  for (let m = re.exec(text); m; m = re.exec(text)) {
    if (m.index > last) out.push(restoreText(text.slice(last, m.index), o.placeholders));
    const k = `${key}.${n++}`;
    if (m[1] !== undefined) {
      out.push(restoreText(m[1], o.placeholders));
    } else if (m[3] !== undefined) {
      const label = inline(m[3], o, k);
      const path = m[4];
      if (o.onLink && isAppPath(path)) {
        out.push(
          <button key={k} type="button" className="font-medium text-teal-800 underline underline-offset-2 hover:text-teal-950 dark:text-teal-300" onClick={() => o.onLink!(path)}>
            {label}
          </button>,
        );
      } else {
        out.push(...label);
      }
    } else if (m[5] !== undefined || m[6] !== undefined) {
      out.push(
        <strong key={k} className="font-semibold">
          {inline(m[5] ?? m[6], o, k)}
        </strong>,
      );
    } else if (m[7] !== undefined) {
      out.push(<em key={k}>{inline(m[7], o, k)}</em>);
    } else if (m[8] !== undefined) {
      out.push(restoreText(m[8], o.placeholders));
    }
    last = re.lastIndex;
  }
  if (last < text.length) out.push(restoreText(text.slice(last), o.placeholders));
  return out;
}

export type Block =
  | { kind: "heading"; level: 3 | 4; text: string }
  | { kind: "paragraph"; lines: string[] }
  | { kind: "note"; lines: string[] }
  | { kind: "list"; ordered: boolean; start: number; items: { text: string; children: string[] }[] }
  | { kind: "table"; head: string[]; align: ("left" | "right" | "center" | undefined)[]; rows: string[][] };

const BULLET = /^(\s*)[-*•+]\s+(.*)$/;
const ORDERED = /^(\s*)(\d{1,3})[.)]\s+(.*)$/;
const TABLE_SEP = /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/;
/** Most columns and rows drawn; the rest is dropped rather than squeezed. */
export const MAX_COLUMNS = 8;
export const MAX_ROWS = 30;

function cells(line: string): string[] {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|")) s = s.slice(0, -1);
  return s.split("|").map((c) => c.trim());
}

const NUMBERISH = /^[+\-−–]?\s*[$€£]?\s*[+\-−]?[\d,.]+\s*[%kKmM]?$/;

/** Splits an answer into blocks. Anything it doesn't know is a paragraph. */
export function parse(text: string): Block[] {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim() || /^\s*(-{3,}|\*{3,}|_{3,})\s*$/.test(line)) {
      i++;
      continue;
    }
    // A code fence: its lines as a plain paragraph.
    if (/^\s*```/.test(line)) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !/^\s*```/.test(lines[i])) body.push(lines[i++]);
      i++;
      if (body.length) blocks.push({ kind: "paragraph", lines: body });
      continue;
    }
    const h = /^\s*(#{1,6})\s+(.*?)\s*#*\s*$/.exec(line);
    if (h) {
      blocks.push({ kind: "heading", level: h[1].length <= 3 ? 3 : 4, text: h[2] });
      i++;
      continue;
    }
    if (line.trim().startsWith("|") && i + 1 < lines.length && TABLE_SEP.test(lines[i + 1])) {
      const head = cells(line).slice(0, MAX_COLUMNS);
      const align = cells(lines[i + 1])
        .slice(0, MAX_COLUMNS)
        .map((c) => (c.startsWith(":") && c.endsWith(":") ? "center" : c.endsWith(":") ? "right" : c.startsWith(":") ? "left" : undefined));
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].trim().startsWith("|")) {
        if (rows.length < MAX_ROWS) {
          const r = cells(lines[i]).slice(0, head.length);
          while (r.length < head.length) r.push("");
          rows.push(r);
        }
        i++;
      }
      // Columns of amounts line up on the right unless the table says otherwise.
      for (let c = 0; c < head.length; c++) {
        if (align[c] === undefined && c > 0 && rows.length > 0 && rows.every((r) => !r[c] || NUMBERISH.test(r[c].replace(/\*/g, "")))) align[c] = "right";
      }
      blocks.push({ kind: "table", head, align, rows });
      continue;
    }
    const b = BULLET.exec(line);
    const o = ORDERED.exec(line);
    if (b || o) {
      const ordered = !b;
      const start = o ? Number(o[2]) : 1;
      const items: { text: string; children: string[] }[] = [];
      const baseIndent = (b ?? o)![1].length;
      while (i < lines.length) {
        const lb = BULLET.exec(lines[i]);
        const lo = ORDERED.exec(lines[i]);
        const m = lb ?? lo;
        if (!m) {
          // A wrapped line belongs to the item above.
          if (lines[i].trim() && /^\s{2,}/.test(lines[i]) && items.length) {
            items[items.length - 1].text += " " + lines[i].trim();
            i++;
            continue;
          }
          break;
        }
        const indent = m[1].length;
        const body = lb ? lb[2] : lo![3];
        if (indent > baseIndent && items.length) {
          items[items.length - 1].children.push(body);
        } else if (!!lb === !ordered) {
          items.push({ text: body, children: [] });
        } else {
          break;
        }
        i++;
      }
      blocks.push({ kind: "list", ordered, start, items });
      continue;
    }
    const para: string[] = [];
    while (i < lines.length && lines[i].trim()) {
      const l = lines[i];
      if (para.length && (/^\s*#{1,6}\s/.test(l) || BULLET.test(l) || ORDERED.test(l) || /^\s*```/.test(l) || (l.trim().startsWith("|") && TABLE_SEP.test(lines[i + 1] ?? "")))) break;
      para.push(l.replace(/^\s*>\s?/, ""));
      i++;
    }
    const quoted = /^\s*>/.test(line);
    blocks.push({ kind: quoted || NOTE.test(para[0].trim()) ? "note" : "paragraph", lines: para });
  }
  return blocks;
}

function lines(ls: string[], o: Inline, key: string): ReactNode[] {
  return ls.flatMap((l, k) => (k === 0 ? inline(l.trim(), o, `${key}.${k}`) : [<br key={`${key}.br${k}`} />, ...inline(l.trim(), o, `${key}.${k}`)]));
}

/** An answer, drawn. `onLink` opens an app path; without it links are text. */
export function Markdown({ text, placeholders = [], onLink }: { text: string; placeholders?: readonly Placeholder[]; onLink?: (path: string) => void }) {
  const o: Inline = { placeholders, onLink };
  return (
    <div className="space-y-3 text-[15px] leading-relaxed text-slate-900 dark:text-slate-100">
      {parse(text).map((b, k) => {
        const key = `b${k}`;
        switch (b.kind) {
          case "heading":
            return b.level === 3 ? (
              <h3 key={key} className="text-base font-semibold">
                {inline(b.text, o, key)}
              </h3>
            ) : (
              <h4 key={key} className="font-semibold">
                {inline(b.text, o, key)}
              </h4>
            );
          case "paragraph":
            return <p key={key}>{lines(b.lines, o, key)}</p>;
          case "note":
            return (
              <p key={key} role="note" className="rounded-r-lg border-l-4 border-amber-400 bg-amber-50 px-3 py-2 text-sm text-amber-950 dark:bg-amber-950 dark:text-amber-100">
                {lines(b.lines, o, key)}
              </p>
            );
          case "list": {
            const items = b.items.map((it, j) => (
              <li key={j} className="pl-1">
                {inline(it.text, o, `${key}.${j}`)}
                {it.children.length > 0 && (
                  <ul className="mt-1 list-[circle] space-y-1 pl-5">
                    {it.children.map((c, z) => (
                      <li key={z}>{inline(c, o, `${key}.${j}.${z}`)}</li>
                    ))}
                  </ul>
                )}
              </li>
            ));
            return b.ordered ? (
              <ol key={key} start={b.start} className="list-decimal space-y-1 pl-6">
                {items}
              </ol>
            ) : (
              <ul key={key} className="list-disc space-y-1 pl-6">
                {items}
              </ul>
            );
          }
          case "table":
            return (
              <div key={key} className="-mx-1 overflow-x-auto px-1" role="region" aria-label={b.head.filter(Boolean).join(", ") || undefined}>
                <table className="w-full min-w-max border-collapse text-sm tabular-nums">
                  <thead>
                    <tr>
                      {b.head.map((c, j) => (
                        <th
                          key={j}
                          scope="col"
                          className={`border-b border-slate-300 bg-slate-50 px-2 py-1.5 font-semibold text-slate-600 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 ${j === 0 ? "sticky left-0" : ""}`}
                          style={{ textAlign: b.align[j] ?? "left" }}
                        >
                          {inline(c, o, `${key}.h${j}`)}
                        </th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {b.rows.map((r, z) => (
                      <tr key={z}>
                        {r.map((c, j) => (
                          <td
                            key={j}
                            className={`border-b border-slate-200 px-2 py-1.5 dark:border-slate-800 ${j === 0 ? "sticky left-0 bg-white dark:bg-slate-950" : ""}`}
                            style={{ textAlign: b.align[j] ?? "left" }}
                          >
                            {inline(c, o, `${key}.${z}.${j}`)}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            );
        }
      })}
    </div>
  );
}
