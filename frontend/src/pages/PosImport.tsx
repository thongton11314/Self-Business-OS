// Point-of-sale file import (#91; decision 0014, mockup board 18): for a place
// whose point of sale is "File import", read a CSV or Excel export, map its
// columns once (saved per place), preview, and send whole sales in calls. The
// same file twice adds nothing; days post like Square days.
import { useEffect, useState } from "react";
import type { PosConnectionView, PosFileResult, PosFileRow } from "../bindings/organization/organization";
import { DATE_FORMATS, MAX_FILE_BYTES, readRows } from "../imports/bankfile";
import type { Row } from "../imports/batch";
import { applyPosMapping, guessPosMapping, posCalls, type PosMapping } from "../imports/posfile";
import { FIELD, PRIMARY } from "../ui/controls";

const input = FIELD;
const primary = PRIMARY;

export type PosImportActions = {
  mapping: (unit: bigint) => Promise<string | undefined>;
  saveMapping: (unit: bigint, json: string) => Promise<unknown>;
  importLines: (unit: bigint, rows: PosFileRow[]) => Promise<PosFileResult>;
};

const FIELDS: [keyof PosMapping, string, boolean][] = [
  ["sale_id", "Sale or ticket id", true],
  ["date", "Date", true],
  ["item", "Item or service", true],
  ["net", "Sale before tax", true],
  ["tax", "Sales tax", false],
  ["tip", "Tip", false],
  ["tender", "Paid by (card, cash...)", false],
  ["fee", "Card fee", false],
  ["refund", "Refund", false],
  ["customer_ref", "Customer id", false],
  ["customer_name", "Customer name", false],
  ["customer_email", "Customer email", false],
  ["customer_phone", "Customer phone", false],
];

export function PosImport({ places, actions }: { places: PosConnectionView[]; actions: PosImportActions }) {
  const [unit, setUnit] = useState(places[0]?.unit_id);
  const [rows, setRows] = useState<Row[]>();
  const [fileName, setFileName] = useState("");
  const [m, setM] = useState<PosMapping>();
  const [saved, setSaved] = useState<PosMapping>();
  const [status, setStatus] = useState<string>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (unit === undefined) return;
    let live = true;
    actions
      .mapping(unit)
      .then((j) => live && setSaved(j ? (JSON.parse(j) as PosMapping) : undefined))
      .catch(() => live && setSaved(undefined));
    return () => {
      live = false;
    };
  }, [unit, actions]);

  if (places.length === 0) {
    return <p className="text-sm text-slate-500">No place imports files. An admin sets a place's point of sale to File import on the Point of sale tab.</p>;
  }
  const headers = rows?.length ? Object.keys(rows[0]) : [];
  const mapped = rows && m ? applyPosMapping(rows, m) : undefined;
  const ready = !!m && FIELDS.every(([k, , req]) => !req || !!m[k]);

  const pick = async (f: File | undefined) => {
    setError(undefined);
    setStatus(undefined);
    if (!f) return;
    if (f.size > MAX_FILE_BYTES) return setError("Files over 20 MB are refused. Split the file by month.");
    try {
      const { rows: r } = await readRows(f.name, await f.arrayBuffer());
      setRows(r);
      setFileName(f.name);
      const hs = r.length ? Object.keys(r[0]) : [];
      setM(saved && hs.includes(saved.sale_id) ? saved : guessPosMapping(hs));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const send = async () => {
    if (!mapped || unit === undefined || !m) return;
    setBusy(true);
    setError(undefined);
    try {
      await actions.saveMapping(unit, JSON.stringify(m));
      const calls = posCalls(mapped.rows);
      let seen = 0;
      let added = 0;
      let people = 0;
      for (let i = 0; i < calls.length; i++) {
        setStatus(`Sending part ${i + 1} of ${calls.length}…`);
        const r = await actions.importLines(unit, calls[i]);
        seen += r.sales_seen;
        added += r.sales_new;
        people += r.customers_added + r.customers_matched;
      }
      const who = people ? ` ${people} customer${people === 1 ? "" : "s"} linked to their visits.` : "";
      setStatus(`Done: ${seen} sales read, ${added} new${seen > added ? `, ${seen - added} already imported` : ""}.${who} Each day posts to the books after it closes.`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section aria-label="Import a sales file" className="space-y-3 text-sm">
      <div className="flex flex-wrap items-end gap-3">
        <label>
          Place{" "}
          <select className={input} value={unit?.toString()} onChange={(e) => (setUnit(BigInt(e.target.value)), setRows(undefined))}>
            {places.map((p) => (
              <option key={p.unit_id.toString()} value={p.unit_id.toString()}>
                {p.unit_name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Sales file (CSV or Excel) <input type="file" accept=".csv,.xlsx" onChange={(e) => pick(e.target.files?.[0])} />
        </label>
      </div>
      {error && (
        <p role="alert" className="text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {rows && m && (
        <>
          <p className="text-slate-500">
            {fileName}: {rows.length} lines. Match the columns once; they are saved for this place.
          </p>
          <div className="grid gap-2 sm:grid-cols-3">
            {FIELDS.map(([k, label, req]) => (
              <label key={k}>
                {label}
                {req ? "" : " (optional)"}
                <select className={`${input} ml-1`} value={(m[k] as string | undefined) ?? ""} onChange={(e) => setM({ ...m, [k]: e.target.value || undefined })}>
                  <option value="">{req ? "Pick a column" : "None"}</option>
                  {headers.map((h) => (
                    <option key={h} value={h}>
                      {h}
                    </option>
                  ))}
                </select>
              </label>
            ))}
            <label>
              Date format
              <select className={`${input} ml-1`} value={m.date_format} onChange={(e) => setM({ ...m, date_format: e.target.value })}>
                {DATE_FORMATS.map((f) => (
                  <option key={f}>{f}</option>
                ))}
              </select>
            </label>
          </div>
          {mapped && (
            <div>
              <p>
                {mapped.rows.length} lines ready, {new Set(mapped.rows.map((r) => r.sale_id)).size} sales
                {mapped.bad.length > 0 && `, ${mapped.bad.length} skipped`}.
              </p>
              {mapped.bad.length > 0 && (
                <ul aria-label="Skipped lines" className="mt-1 text-amber-800 dark:text-amber-300">
                  {mapped.bad.slice(0, 10).map((b) => (
                    <li key={b.line}>
                      Line {b.line}: {b.reason}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          )}
          <button type="button" className={primary} disabled={!ready || busy || !mapped?.rows.length} onClick={send}>
            Import sales
          </button>
        </>
      )}
      {status && <p role="status">{status}</p>}
    </section>
  );
}
