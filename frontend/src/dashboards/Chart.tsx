// Small SVG charts for dashboard widgets (#101). One look across the app:
// a color-blind-safe palette (Okabe-Ito) for series; red, amber and green only
// for status. At most 12 bars or 4 lines (the canister folds the rest into
// "Other"). Every chart has a table view for screen readers and a click on a
// bar or tile narrows the dashboard to that place or client.
import { forwardRef } from "react";
import { MeasureKey, type WidgetDataView, type WidgetRowView } from "../bindings/organization/organization";
import { fmt } from "./format";
import { getLang, translate, type MessageKey, localizeDates } from "../i18n";

export const PALETTE = ["#0072B2", "#E69F00", "#009E73", "#CC79A7"];
const STATUS = ["#94a3b8", "#16a34a", "#d97706", "#dc2626"];
const STATUS_WORD: (MessageKey | "")[] = ["", "dash.status.onTrack", "dash.status.look", "dash.status.trouble"];

export type Pick = (row: WidgetRowView) => void;

const W = 320;

function maxOf(rows: readonly WidgetRowView[], cols: number[]): number {
  let m = 0;
  for (const r of rows) for (const i of cols) m = Math.max(m, Math.abs(Number(r.values[i] ?? 0n)));
  return m || 1;
}

/** About how wide a text is in the chart's font (Inter): 0.56 of the size per character. */
export function textWidth(text: string, size: number): number {
  return text.length * size * 0.56;
}

/** Splits a name into at most two lines that fit, ending the second with "…" if it must. */
export function wrap(text: string, width: number, size: number): string[] {
  if (textWidth(text, size) <= width) return [text];
  const words = text.split(" ");
  let first = words.shift() ?? "";
  while (words.length > 0 && textWidth(`${first} ${words[0]}`, size) <= width) first = `${first} ${words.shift()}`;
  let second = words.join(" ");
  const fit = Math.max(Math.floor(width / (size * 0.56)), 2);
  if (second.length > fit) second = second.slice(0, fit - 1) + "…";
  return second ? [first, second] : [first];
}

const total = (r: WidgetRowView) => Array.from(r.values).reduce((a, v) => a + (v > 0n ? v : 0n), 0n);

/** A value in few characters for a chart label: $12.4k, $184k, 512, 31.2%. */
export function fmtShort(v: bigint, w: { measure: MeasureKey }): string {
  if (w.measure === MeasureKey.Money) {
    const d = Number(v) / 100;
    return Math.abs(d) >= 1000 ? `$${(d / 1000).toFixed(Math.abs(d) >= 100_000 ? 0 : 1)}k` : `$${Math.round(d)}`;
  }
  return fmt(v, w.measure);
}

/** True when a chart has rows but every value is zero: drawn, it would be an empty frame. */
export function allZero(w: { rows: readonly WidgetRowView[] }): boolean {
  return w.rows.length > 0 && w.rows.every((r) => Array.from(r.values).every((v) => v === 0n));
}

function clickable(r: WidgetRowView, onPick?: Pick) {
  return onPick && (r.node_id !== undefined || r.client_id !== undefined) ? { onClick: () => onPick(r), style: { cursor: "pointer" } } : {};
}

export const Chart = forwardRef<SVGSVGElement, { w: WidgetDataView; onPick?: Pick }>(function Chart({ w, onPick }, ref) {
  const rows = w.rows;
  if (w.chart === "list" || w.chart === "tiles") return null;
  if (rows.length === 0) return null;
  if (w.chart === "number") {
    const last = rows[rows.length - 1].values[0];
    const max = maxOf(rows, [0]);
    const min = Math.min(...rows.map((r) => Number(r.values[0])));
    const span = max - min || 1;
    const pts = rows.map((r, i) => `${(i / Math.max(rows.length - 1, 1)) * W},${70 - ((Number(r.values[0]) - min) / span) * 30}`).join(" ");
    return (
      <svg ref={ref} viewBox={`0 0 ${W} 80`} role="img" aria-label={`${w.title}: ${fmt(last, w.measure)}`} className="w-full">
        <text x="0" y="30" fontSize="26" fontWeight="600" fill="currentColor">
          {fmt(last, w.measure)}
        </text>
        {rows.length > 1 && <polyline points={pts} fill="none" stroke={PALETTE[0]} strokeWidth="2" />}
      </svg>
    );
  }
  if (w.chart === "line") {
    // Start, lowest and end labelled with their values (#574, board 82).
    const H = 180;
    const top = 22;
    const bottom = 22;
    const vals = rows.map((r) => Number(r.values[0]));
    const max = Math.max(...vals);
    const lo = Math.min(...vals);
    // A line of positive amounts (cash) starts near its lowest point, not at $0, so its shape shows.
    const min = lo < 0 ? lo : Math.max(0, lo - (max - lo) * 0.5);
    const span = max - min || 1;
    const y = (v: bigint) => H - bottom - ((Number(v) - min) / span) * (H - top - bottom);
    const x = (i: number) => (i / Math.max(rows.length - 1, 1)) * (W - 20) + 10;
    const low = vals.indexOf(Math.min(...vals));
    const marks = [...new Set([0, low, rows.length - 1])];
    return (
      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={w.finding} className="w-full">
        {min < 0 && <line x1="0" x2={W} y1={y(0n)} y2={y(0n)} stroke="#94a3b8" strokeDasharray="4 3" />}
        <polyline points={rows.map((r, i) => `${x(i)},${y(r.values[0])}`).join(" ")} fill="none" stroke={PALETTE[0]} strokeWidth="2" />
        {marks.map((i) => {
          const anchor = i === 0 ? "start" : i === rows.length - 1 ? "end" : "middle";
          const below = i === low && i !== 0 && i !== rows.length - 1;
          const cy = y(rows[i].values[0]);
          return (
            <g key={i}>
              <circle cx={x(i)} cy={cy} r="3" fill="white" stroke={PALETTE[0]} strokeWidth="2" />
              <text x={x(i)} y={below ? cy + 14 : cy - 7} fontSize="10" fontWeight="600" textAnchor={anchor} fill="currentColor">
                {fmtShort(rows[i].values[0], w)}
              </text>
            </g>
          );
        })}
        <text x="0" y={H - 4} fontSize="10" fill="currentColor">
          {localizeDates(rows[0].label)}
        </text>
        <text x={W} y={H - 4} fontSize="10" textAnchor="end" fill="currentColor">
          {localizeDates(rows[rows.length - 1].label)}
        </text>
      </svg>
    );
  }
  if (w.chart === "hbars") {
    // Full names and values that fit (#574, board 82): the label column fits the
    // longest name up to 40% of the width, longer names wrap to two lines, and
    // room is kept after the longest bar for its value.
    const bar = 18;
    const labelW = Math.min(W * 0.4, Math.max(...rows.map((r) => textWidth(r.label, 11))) + 8);
    const lines = rows.map((r) => wrap(r.label, labelW - 8, 11));
    const rowH = (i: number) => Math.max(bar, lines[i].length * 13) + 8;
    const tops: number[] = [];
    let acc = 2;
    for (let i = 0; i < rows.length; i++) {
      tops.push(acc);
      acc += rowH(i);
    }
    const H = acc + 2;
    const max = maxOf(rows, [0]);
    const valueW = Math.max(...rows.map((r) => textWidth(fmt(r.values[0], w.measure), 10))) + 8;
    const room = Math.max(W - labelW - valueW, 40);
    return (
      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={w.finding} className="w-full">
        {rows.map((r, i) => {
          const v = Number(r.values[0]);
          const len = (Math.abs(v) / max) * room;
          const mid = (rowH(i) - 8) / 2;
          return (
            <g key={i} transform={`translate(0 ${tops[i]})`} {...clickable(r, onPick)}>
              <text x="0" y={mid + 4 - (lines[i].length - 1) * 6.5} fontSize="11" fill="currentColor">
                {lines[i].map((l, k) => (
                  <tspan key={k} x="0" dy={k === 0 ? 0 : 13}>
                    {l}
                  </tspan>
                ))}
              </text>
              <rect x={labelW} y={mid - bar / 2} width={room} height={bar} fill="#94a3b8" opacity="0.15" rx="3" />
              <rect x={labelW} y={mid - bar / 2} width={Math.max(len, 1)} height={bar} fill={v < 0 ? STATUS[3] : PALETTE[0]} rx="3" />
              <text x={labelW + len + 4} y={mid + 4} fontSize="10" fontWeight="600" fill="currentColor">
                {fmt(r.values[0], w.measure)}
              </text>
            </g>
          );
        })}
      </svg>
    );
  }
  // Vertical bars: grouped ("bars") or stacked.
  const stacked = w.chart === "stacked";
  const H = 170;
  const cols = w.series.map((_, i) => i);
  const max = stacked ? Math.max(1, ...rows.map((r) => Array.from(r.values).reduce((a, v) => a + Math.max(Number(v), 0), 0))) : maxOf(rows, cols);
  const slot = (W - 10) / rows.length;
  const bw = stacked ? slot * 0.7 : (slot * 0.8) / cols.length;
  return (
    <svg ref={ref} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={w.finding} className="w-full">
      {rows.map((r, i) => {
        let top = H - 20;
        return (
          <g key={i} {...clickable(r, onPick)}>
            {cols.map((c) => {
              const h = (Math.max(Number(r.values[c] ?? 0n), 0) / max) * (H - 40);
              const x = 5 + i * slot + (stacked ? slot * 0.15 : slot * 0.1 + c * bw);
              const yv = stacked ? (top -= h) : H - 20 - h;
              if (!stacked) top = Math.min(top, yv);
              return <rect key={c} x={x} y={yv} width={Math.max(bw - 1, 1)} height={h} fill={PALETTE[c % PALETTE.length]} />;
            })}
            {/* The total on a stacked bar, or a single series' value (#574), where it fits. */}
            {(stacked || cols.length === 1) && textWidth(fmtShort(total(r), w), 9) <= slot && (
              <text x={5 + i * slot + slot / 2} y={top - 4} fontSize="9" fontWeight="600" textAnchor="middle" fill="currentColor">
                {fmtShort(total(r), w)}
              </text>
            )}
            {(rows.length <= 6 || i % 3 === 0) && (
              <text x={5 + i * slot + slot / 2} y={H - 6} fontSize="9" textAnchor="middle" fill="currentColor">
                {textWidth(r.label, 9) <= slot * (rows.length <= 6 ? 1 : 3) ? r.label : r.label.slice(0, 9) + "…"}
              </text>
            )}
          </g>
        );
      })}
    </svg>
  );
});

/** Lists and health tiles, drawn as HTML so they read well on a phone. */
export function ListOrTiles({ w, onPick }: { w: WidgetDataView; onPick?: Pick }) {
  if (w.chart === "tiles")
    return (
      <ul className="grid grid-cols-2 gap-2 sm:grid-cols-3">
        {w.rows.map((r, i) => (
          <li key={i}>
            <button
              type="button"
              className="w-full rounded border border-slate-200 p-2 text-left text-sm dark:border-slate-800"
              aria-label={`${r.label}, ${STATUS_WORD[r.status] ? translate(getLang(), STATUS_WORD[r.status] as MessageKey) : ""}`}
              onClick={() => onPick?.(r)}
            >
              <span className="mr-1 inline-block h-2.5 w-2.5 rounded-full" style={{ background: STATUS[r.status] ?? STATUS[0] }} />
              {r.label}
            </button>
          </li>
        ))}
      </ul>
    );
  if (w.chart !== "list") return null;
  return (
    <ul className="divide-y divide-slate-200 text-sm dark:divide-slate-800">
      {w.rows.map((r, i) => (
        <li key={i} className="flex justify-between gap-2 py-1.5">
          <span>
            {r.status > 1 && <span className="mr-1 inline-block h-2 w-2 rounded-full" style={{ background: STATUS[r.status] }} />}
            {r.label}
          </span>
          {w.widget === "approvals_waiting" && <span className="text-slate-500">{`${r.values[0]} · ${r.values[1]} days`}</span>}
        </li>
      ))}
    </ul>
  );
}

/** The numbers behind a chart, for screen readers and anyone who prefers a table. */
export function DataTable({ w }: { w: WidgetDataView }) {
  return (
    <table className="mt-2 w-full text-left text-xs">
      <thead>
        <tr>
          <th scope="col" className="py-1 font-medium" />
          {w.series.map((s) => (
            <th key={s} scope="col" className="py-1 text-right font-medium">
              {s}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {w.rows.map((r, i) => (
          <tr key={i} className="border-t border-slate-100 dark:border-slate-800">
            <th scope="row" className="py-1 font-normal">
              {r.label}
            </th>
            {Array.from(r.values).map((v, j) => (
              <td key={j} className="py-1 text-right tabular-nums">
                {w.widget === "approvals_waiting" && j === 1 ? String(v) : fmt(v, w.measure)}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
