// Admin > Invitations > From a spreadsheet (#325; board 37, decision 0038). The
// file is read here and only its rows are sent; the canister resolves every
// place, role and date and runs each row through the same rules as a single
// invite. Check first (nothing is kept), then Send.
import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import type { BulkInviteResult, BulkInviteRow } from "../bindings/organization/organization";
import { MAX_FILE_BYTES, readRows } from "../imports/bankfile";
import type { Row } from "../imports/batch";
import { useT } from "../i18n";

export const MAX_ROWS = 200;
export const TEMPLATE = "Email,Role,Place,Mode,Ends\nmia.tran@example.com,Location manager,Bellevue,,\ncpa@example.com,CPA,Bloom Spa LLC,Oversee,2027-04-30\n";

export type BulkActions = {
  check: (rows: BulkInviteRow[]) => Promise<BulkInviteResult[]>;
  send: (rows: BulkInviteRow[], needsApproval: boolean) => Promise<BulkInviteResult[]>;
};

/** An Excel date serial (days since 1899-12-30) → YYYY-MM-DD; other text unchanged. */
export function excelDate(text: string): string {
  const t = text.trim();
  if (!/^\d{5}(\.\d+)?$/.test(t)) return t;
  const d = new Date(Date.UTC(1899, 11, 30) + Math.floor(Number(t)) * 86_400_000);
  return d.toISOString().slice(0, 10);
}

/** File rows → request rows: headers matched ignoring case, blank lines dropped, line numbers kept (header is line 1). */
export function toRows(rows: Row[]): BulkInviteRow[] {
  const pick = (r: Row, name: string) => {
    const key = Object.keys(r).find((k) => k.trim().toLowerCase() === name);
    return key ? (r[key] ?? "").trim() : "";
  };
  return rows
    .map((r, i) => ({
      line: i + 2,
      email: pick(r, "email"),
      role: pick(r, "role"),
      place: pick(r, "place"),
      mode: pick(r, "mode"),
      ends: excelDate(pick(r, "ends")),
    }))
    .filter((r) => r.email || r.role || r.place);
}

export function BulkInvites({ actions }: { actions: BulkActions }) {
  const { t, tn } = useT();
  const [file, setFile] = useState<{ name: string; rows: BulkInviteRow[] }>();
  const [results, setResults] = useState<BulkInviteResult[]>();
  const [sent, setSent] = useState<BulkInviteResult[]>();
  const [onlyFix, setOnlyFix] = useState(false);
  const [approval, setApproval] = useState(true);
  const [error, setError] = useState<string>();
  const check = useMutation({
    mutationFn: (rows: BulkInviteRow[]) => actions.check(rows),
    onSuccess: setResults,
    onError: (e) => setError(e instanceof Error ? e.message : String(e)),
  });
  const send = useMutation({
    mutationFn: () => actions.send(file!.rows, approval),
    onSuccess: (r) => {
      setSent(r);
      setResults(undefined);
      setFile(undefined);
    },
    onError: (e) => setError(e instanceof Error ? e.message : String(e)),
  });
  const pick = async (f: File | undefined) => {
    setError(undefined);
    setResults(undefined);
    setSent(undefined);
    if (!f) return;
    if (f.size > MAX_FILE_BYTES) return setError(t("bulk.tooBig"));
    try {
      const { rows, kind } = await readRows(f.name, await f.arrayBuffer());
      if (kind === "ofx") return setError(t("bulk.kind"));
      const mapped = toRows(rows);
      if (mapped.length === 0) return setError(t("bulk.empty"));
      if (mapped.length > MAX_ROWS) return setError(t("bulk.tooMany", { max: MAX_ROWS, n: mapped.length }));
      setFile({ name: f.name, rows: mapped });
      check.mutate(mapped);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const ready = results?.filter((r) => !r.problem).length ?? 0;
  const toFix = (results?.length ?? 0) - ready;
  const shown = (results ?? []).filter((r) => !onlyFix || r.problem);
  const template = `data:text/csv;charset=utf-8,${encodeURIComponent(TEMPLATE)}`;
  return (
    <div className="mt-4 flex flex-col gap-4">
      <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-800">
        <h2 className="font-medium">{t("bulk.upload")}</h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("bulk.uploadHelp", { max: MAX_ROWS })}</p>
        <div className="mt-3 flex flex-wrap items-center gap-3">
          <label className="cursor-pointer rounded-md border border-slate-300 px-4 py-2 text-sm font-semibold dark:border-slate-700">
            {t("bulk.choose")}
            <input type="file" accept=".csv,.txt,.xlsx" className="sr-only" aria-label={t("bulk.choose")} onChange={(e) => void pick(e.target.files?.[0])} />
          </label>
          <a href={template} download="invites-template.csv" className="text-sm font-semibold text-teal-700 dark:text-teal-400">
            {t("bulk.template")}
          </a>
        </div>
        {error && (
          <p role="alert" className="mt-2 text-sm text-amber-800 dark:text-amber-300">
            {error}
          </p>
        )}
      </div>

      {check.isPending && <p className="text-sm">{t("bulk.checking")}</p>}

      {file && results && (
        <div className="rounded-xl border border-slate-200 p-4 dark:border-slate-800">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <h2 className="font-medium">{tn("bulk.fileRows", results.length, { name: file.name })}</h2>
            <span className="text-sm text-slate-600 dark:text-slate-400">{t("bulk.summary", { ready, fix: toFix })}</span>
          </div>
          <div className="mt-2 flex gap-2">
            <button
              type="button"
              aria-pressed={!onlyFix}
              className={`rounded-full border px-3 py-1 text-sm ${!onlyFix ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 dark:border-slate-700"}`}
              onClick={() => setOnlyFix(false)}
            >
              {t("bulk.all")}
            </button>
            <button
              type="button"
              aria-pressed={onlyFix}
              className={`rounded-full border px-3 py-1 text-sm ${onlyFix ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 dark:border-slate-700"}`}
              onClick={() => setOnlyFix(true)}
            >
              {tn("bulk.needFix", toFix)}
            </button>
          </div>
          <div className="mt-3 overflow-x-auto">
            <table className="w-full text-sm">
              <thead>
                <tr className="text-left text-xs text-slate-500">
                  <th className="py-1 pr-2">{t("bulk.line")}</th>
                  <th className="py-1 pr-2">{t("invite.email")}</th>
                  <th className="py-1 pr-2">{t("invite.role")}</th>
                  <th className="py-1 pr-2">{t("invite.place")}</th>
                  <th className="py-1">{t("bulk.check")}</th>
                </tr>
              </thead>
              <tbody>
                {shown.map((r) => {
                  const src = file.rows.find((x) => x.line === r.line);
                  return (
                    <tr key={r.line} className="border-t border-slate-200 dark:border-slate-800">
                      <td className="py-2 pr-2 text-slate-500">{r.line}</td>
                      <td className="py-2 pr-2 font-medium">{r.email}</td>
                      <td className="py-2 pr-2">{src?.role}</td>
                      <td className="py-2 pr-2">{src?.place}</td>
                      <td className="py-2">
                        <span
                          className={`rounded-full px-2 py-0.5 text-xs font-bold ${r.problem ? "bg-amber-50 text-amber-800 dark:bg-amber-950 dark:text-amber-300" : "bg-teal-50 text-teal-800 dark:bg-teal-950 dark:text-teal-300"}`}
                        >
                          {r.problem ?? t("bulk.ready")}
                        </span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          <p className="mt-2 text-xs text-slate-500">{t("bulk.fixHelp")}</p>
          <label className="mt-3 flex items-center gap-2 text-sm">
            <input type="checkbox" checked={approval} onChange={(e) => setApproval(e.target.checked)} className="h-5 w-5" />
            {t("bulk.approval")}
          </label>
          <button type="button" disabled={ready === 0 || send.isPending} className="mt-3 rounded-md bg-teal-700 px-4 py-2 font-semibold text-white disabled:opacity-50" onClick={() => send.mutate()}>
            {send.isPending ? t("bulk.sending") : tn("bulk.send", ready)}
          </button>
          <p className="mt-2 text-xs text-slate-500">{t("bulk.sendHelp")}</p>
        </div>
      )}

      {sent && (
        <div role="status" className="rounded-xl border border-teal-200 bg-teal-50 p-4 text-sm dark:border-teal-900 dark:bg-teal-950">
          {tn("bulk.sent", sent.filter((r) => r.invite_id !== undefined).length)}
          {sent.some((r) => r.problem) && <> {tn("bulk.leftOut", sent.filter((r) => r.problem).length)}</>}
        </div>
      )}
    </div>
  );
}
