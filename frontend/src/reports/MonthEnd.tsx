// Month-end versions, the CPA package and the sales tax report (#98). A version
// is frozen when a month is signed off (hard closed) and never changes; the
// package is built from it as a PDF and an Excel workbook. Sharing by link
// stores the two files with the company and makes a 7-day share link (#80).
import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { uploadFile, type FilesApi } from "../api/files";
import { ok, type Api } from "../api/organization";
import { FileKind, PackageFormat, ReportSheet, type ReportVersionView, type SalesTaxRow } from "../bindings/organization/organization";
import { money, periodLabel } from "../books/money";
import { button, primary, table, th } from "../books/style";
import { saveBlob } from "../shares/save";

type MonthEndApi = Pick<Api, "list_report_versions" | "get_report_version" | "cpa_package" | "sales_tax_report">;
type ShareApi = Pick<Api, "request_file_upload" | "request_file_download" | "create_share_link">;

const SHEETS: [ReportSheet, string][] = [
  [ReportSheet.Pnl, "Profit and loss"],
  [ReportSheet.PnlYtd, "Profit and loss, year to date"],
  [ReportSheet.BalanceSheet, "Balance sheet"],
  [ReportSheet.CashFlow, "Cash flow"],
];

const TOTAL_LABEL: Record<string, string> = {
  revenue: "Revenue",
  expenses: "Expenses",
  net_income: "Net income",
  assets: "Assets",
  liabilities: "Liabilities",
  equity: "Equity",
  operating: "Operating",
  investing: "Investing",
  financing: "Financing",
  net_change: "Net change in cash",
  cash_start: "Cash at start",
  cash_end: "Cash at end",
};

function errText(e: unknown) {
  return e instanceof Error ? e.message : String(e);
}

const hex = (b: Uint8Array | number[]) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

/** Fetches every part of a package and checks it against its SHA-256. */
export async function fetchPackage(api: Pick<Api, "cpa_package">, versionId: bigint, format: PackageFormat): Promise<File> {
  const first = ok(await api.cpa_package(versionId, format, 0));
  const parts: Uint8Array[] = [new Uint8Array(first.bytes)];
  for (let i = 1; i < first.chunks; i++) parts.push(new Uint8Array(ok(await api.cpa_package(versionId, format, i)).bytes));
  const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    all.set(p, at);
    at += p.length;
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", all as BufferSource));
  if (hex(digest) !== hex(first.sha256)) throw new Error("The package didn't arrive whole. Try again.");
  return new File([all], first.name, { type: first.mime });
}

/** Sales tax collected by state and location, with a total per state. */
export function SalesTaxTable({ rows }: { rows: readonly SalesTaxRow[] }) {
  if (!rows.length) return <p className="text-sm text-slate-500">No point-of-sale sales this month.</p>;
  const states = [...new Set(rows.map((r) => r.state))];
  return (
    <table className={table}>
      <thead>
        <tr>
          <th className={th}>State</th>
          <th className={th}>Location</th>
          <th className={`${th} text-right`}>Net sales</th>
          <th className={`${th} text-right`}>Tax collected</th>
        </tr>
      </thead>
      <tbody>
        {states.map((s) => {
          const here = rows.filter((r) => r.state === s);
          const sales = here.reduce((n, r) => n + r.sales_cents, 0n);
          const tax = here.reduce((n, r) => n + r.tax_cents, 0n);
          return [
            ...here.map((r) => (
              <tr key={String(r.unit_id)}>
                <td>{s || "No state"}</td>
                <td>{r.unit_name}</td>
                <td className="text-right tabular-nums">{money(r.sales_cents)}</td>
                <td className="text-right tabular-nums">{money(r.tax_cents)}</td>
              </tr>
            )),
            <tr key={`total-${s}`} className="font-medium">
              <td>{s || "No state"}</td>
              <td>State total</td>
              <td className="text-right tabular-nums">{money(sales)}</td>
              <td className="text-right tabular-nums">{money(tax)}</td>
            </tr>,
          ];
        })}
      </tbody>
    </table>
  );
}

export function SalesTaxReport({ api, entity, period }: { api: MonthEndApi; entity: bigint; period: number }) {
  const q = useQuery({ queryKey: ["sales_tax", String(entity), period], queryFn: async () => ok(await api.sales_tax_report(entity, period)) });
  return (
    <section aria-label="Sales tax" className="space-y-2">
      <h2 className="text-lg font-semibold">Sales tax collected, {periodLabel(period)}</h2>
      <p className="text-sm text-slate-500">From point-of-sale data. The state comes from each location's address; filing stays with the CPA.</p>
      {q.error && (
        <p role="alert" className="text-sm text-red-700">
          {errText(q.error)}
        </p>
      )}
      {q.data && <SalesTaxTable rows={q.data} />}
    </section>
  );
}

function VersionDetail({ v }: { v: ReportVersionView }) {
  return (
    <div className="space-y-4">
      {SHEETS.map(([sheet, title]) => (
        <section key={sheet} aria-label={title}>
          <h3 className="font-semibold">{title}</h3>
          <table className={table}>
            <tbody>
              {v.lines
                .filter((l) => l.sheet === sheet)
                .map((l, i) => (
                  <tr key={i}>
                    <td className="w-20 text-slate-500">{l.code}</td>
                    <td>{l.name}</td>
                    <td className="text-right tabular-nums">{money(l.amount_cents, true)}</td>
                  </tr>
                ))}
              {v.totals
                .filter((t) => t.sheet === sheet)
                .map((t) => (
                  <tr key={t.name} className="font-medium">
                    <td />
                    <td>{TOTAL_LABEL[t.name] ?? t.name}</td>
                    <td className="text-right tabular-nums">{money(t.amount_cents, true)}</td>
                  </tr>
                ))}
            </tbody>
          </table>
        </section>
      ))}
      <section aria-label="Sales tax collected">
        <h3 className="font-semibold">Sales tax collected</h3>
        <SalesTaxTable rows={v.tax} />
      </section>
    </div>
  );
}

export function MonthEndVersions({ api, entity, canShare, files }: { api: MonthEndApi & ShareApi; entity: bigint; canShare: boolean; files?: (canisterId: string) => FilesApi }) {
  const list = useQuery({ queryKey: ["report_versions", String(entity)], queryFn: async () => ok(await api.list_report_versions(entity)) });
  const [open, setOpen] = useState<bigint | undefined>();
  const current = open ?? list.data?.[0]?.id;
  const detail = useQuery({
    queryKey: ["report_version", String(current)],
    enabled: current !== undefined,
    queryFn: async () => ok(await api.get_report_version(current!)),
  });
  const [error, setError] = useState<string>();
  const [link, setLink] = useState<string>();
  const download = useMutation({
    mutationFn: async (format: PackageFormat) => saveFile(await fetchPackage(api, current!, format)),
    onError: (e) => setError(errText(e)),
  });
  const share = useMutation({
    mutationFn: async () => {
      if (!files) throw new Error("The files canister is not set up yet.");
      const v = detail.data!.summary;
      const ids: bigint[] = [];
      for (const f of [PackageFormat.Pdf, PackageFormat.Xlsx]) {
        const file = await fetchPackage(api, v.id, f);
        ids.push((await uploadFile(api, files, file, entity, FileKind.Document)).fileId);
      }
      return ok(
        await api.create_share_link({
          legal_entity_id: entity,
          label: `CPA package ${periodLabel(v.period)} v${v.version_no}`,
          file_ids: BigUint64Array.from(ids),
          days: 7,
          app_origin: window.location.origin,
        }),
      ).link;
    },
    onSuccess: (l) => (setLink(l), setError(undefined)),
    onError: (e) => setError(errText(e)),
  });

  if (list.isLoading) return <p>Loading…</p>;
  if (list.error)
    return (
      <p role="alert" className="text-sm text-red-700">
        {errText(list.error)}
      </p>
    );
  if (!list.data?.length) return <p className="text-sm text-slate-500">No signed-off months yet. A version is frozen when a month is closed.</p>;
  const v = detail.data;
  return (
    <div className="grid gap-4 md:grid-cols-[16rem_1fr]">
      <nav aria-label="Signed-off months" className="space-y-1">
        {list.data.map((s) => (
          <button
            key={String(s.id)}
            type="button"
            aria-pressed={s.id === current}
            className={`${button} w-full text-left ${s.id === current ? "bg-teal-50 font-medium dark:bg-teal-950" : ""}`}
            onClick={() => (setOpen(s.id), setLink(undefined))}
          >
            {periodLabel(s.period)} · v{s.version_no}
            {s.superseded && <span className="ml-1 text-xs text-slate-500">(superseded)</span>}
          </button>
        ))}
      </nav>
      <div className="space-y-3">
        {v && (
          <>
            <header className="space-y-1">
              <h2 className="text-lg font-semibold">
                {v.company_name}: {periodLabel(v.summary.period)}, version {v.summary.version_no}
              </h2>
              <p className="text-sm text-slate-500">
                Signed off by <span className="font-mono">{v.summary.signed_off_by.slice(0, 11)}…</span> on {new Date(Number(v.summary.signed_off_at_ns / 1_000_000n)).toLocaleDateString()}.
                Fingerprint <span className="font-mono">{hex(v.summary.content_sha256).slice(0, 16)}</span>
              </p>
              <div className="flex flex-wrap gap-2">
                <button type="button" className={primary} disabled={download.isPending} onClick={() => download.mutate(PackageFormat.Pdf)}>
                  Download PDF
                </button>
                <button type="button" className={button} disabled={download.isPending} onClick={() => download.mutate(PackageFormat.Xlsx)}>
                  Download Excel
                </button>
                {canShare && (
                  <button type="button" className={button} disabled={share.isPending} onClick={() => share.mutate()}>
                    {share.isPending ? "Sharing…" : "Share by link (7 days)"}
                  </button>
                )}
              </div>
              {link && (
                <p className="text-sm">
                  Link made. It works for 7 days and is shown only now: <span className="break-all font-mono">{link}</span>
                </p>
              )}
              {error && (
                <p role="alert" className="text-sm text-red-700">
                  {error}
                </p>
              )}
            </header>
            <VersionDetail v={v} />
          </>
        )}
      </div>
    </div>
  );
}

function saveFile(f: File) {
  saveBlob(f, f.name);
}
