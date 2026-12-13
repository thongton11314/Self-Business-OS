// Formatting and export helpers for dashboard widgets (#101).
import { MeasureKey, type WidgetDataView } from "../bindings/organization/organization";
import { money } from "../books/money";

/** One value as people read it, by what the widget measures. */
export function fmt(v: bigint, m: MeasureKey): string {
  switch (m) {
    case MeasureKey.Money:
      return money(v);
    case MeasureKey.Minutes: {
      const h = Number(v) / 60;
      return `${Number.isInteger(h) ? h : h.toFixed(1)} h`;
    }
    case MeasureKey.Days:
      return `${v} days`;
    case MeasureKey.Percent:
      return `${(Number(v) / 100).toFixed(1)}%`;
    default:
      return v.toLocaleString("en-US");
  }
}

function cell(s: string): string {
  // Quote, and stop spreadsheet formulas (CSV injection).
  const safe = /^[=+\-@\t\r]/.test(s) ? `'${s}` : s;
  return `"${safe.replace(/"/g, '""')}"`;
}

/** The widget as CSV: a label column and one column per series, raw numbers. */
export function toCsv(w: WidgetDataView): string {
  const unit = w.measure === MeasureKey.Money ? " (cents)" : w.measure === MeasureKey.Percent ? " (basis points)" : w.measure === MeasureKey.Minutes ? " (minutes)" : "";
  const head = ["", ...w.series.map((s) => s + unit)].map(cell).join(",");
  const rows = w.rows.map((r) => [cell(r.label), ...Array.from(r.values, String)].join(","));
  return [head, ...rows].join("\r\n") + "\r\n";
}

export function fileName(w: WidgetDataView, ext: string): string {
  return `${w.widget.replace(/_/g, "-")}-${w.period}.${ext}`;
}

function download(blob: Blob, name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

export function downloadCsv(w: WidgetDataView) {
  download(new Blob([toCsv(w)], { type: "text/csv" }), fileName(w, "csv"));
}

/** Draws the widget's chart (an SVG) onto a white canvas and saves it as PNG. */
export function downloadPng(w: WidgetDataView, svg: SVGSVGElement) {
  const xml = new XMLSerializer().serializeToString(svg);
  const img = new Image();
  const box = svg.viewBox.baseVal;
  img.onload = () => {
    const scale = 2;
    const c = document.createElement("canvas");
    c.width = box.width * scale;
    c.height = box.height * scale;
    const g = c.getContext("2d");
    if (!g) return;
    g.fillStyle = "#fff";
    g.fillRect(0, 0, c.width, c.height);
    g.drawImage(img, 0, 0, c.width, c.height);
    c.toBlob((b) => b && download(b, fileName(w, "png")));
  };
  img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(xml);
}
