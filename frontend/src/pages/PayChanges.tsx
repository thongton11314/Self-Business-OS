// "Changes this period" on the payroll dashboard (#276; decision 0031, mockup
// board 25): jobs that started or ended, and pay changes, old and new. Pay is
// sealed with vetKeys, so the canister returns ciphertext and the browser of
// the owner or an HR manager opens it with the company's HR key. Loading is a
// button, not automatic, because each person's pay that is opened is logged.
import { useMutation } from "@tanstack/react-query";
import { JobChangeKind, type PayDetailsView, type PayrollDashboardView } from "../bindings/organization/organization";
import { payText, realVault, type Vault } from "../people/Sensitive";
import type { SensitiveFields, VaultApi } from "../people/vault";

const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

/** The details with each copy opened (undefined when it couldn't be). */
export interface OpenedPay {
  details: PayDetailsView;
  /** Per person, per copy, in the same order as `details`. */
  opened: (SensitiveFields | undefined)[][];
}

/** Opens every copy with the company's HR key for its version. A copy that fails to open stays undefined. */
export async function openPayDetails(api: VaultApi, company: bigint, details: PayDetailsView, vault: Vault = realVault): Promise<OpenedPay> {
  if (!details.can_open) return { details, opened: details.people.map(() => []) };
  const keys = new Map<number, unknown>();
  const opened: (SensitiveFields | undefined)[][] = [];
  for (const p of details.people) {
    const row: (SensitiveFields | undefined)[] = [];
    for (const c of p.copies) {
      try {
        if (!keys.has(c.hr_version)) keys.set(c.hr_version, (await vault.key(api, { company, version: c.hr_version })).vetKey);
        row.push(await vault.open(keys.get(c.hr_version) as never, c.hr_ciphertext as Uint8Array));
      } catch {
        row.push(undefined);
      }
    }
    opened.push(row);
  }
  return { details, opened };
}

export interface PayChangeRow {
  personId: bigint;
  name: string;
  date: string;
  /** Undefined when the copies couldn't be opened (no HR key). */
  before?: SensitiveFields;
  after?: SensitiveFields;
  /** True when this is the first pay on file. */
  first: boolean;
}

const samePay = (a?: SensitiveFields, b?: SensitiveFields) => a?.pay_cents === b?.pay_cents && (a?.pay_per ?? "hour") === (b?.pay_per ?? "hour");

/** Pay changes saved during the period. A save that changed only other private details is left out. */
export function payChanges(o: OpenedPay, start: string, end: string): PayChangeRow[] {
  const rows: PayChangeRow[] = [];
  o.details.people.forEach((p, i) => {
    if (!o.details.can_open) {
      if (p.changed_in_period) rows.push({ personId: p.person_id, name: p.person_name, date: "", first: false });
      return;
    }
    p.copies.forEach((c, j) => {
      if (c.saved_on < start || c.saved_on > end) return;
      const before = j > 0 ? o.opened[i]?.[j - 1] : undefined;
      const after = o.opened[i]?.[j];
      if (j > 0 && samePay(before, after)) return;
      if (after?.pay_cents === undefined && before?.pay_cents === undefined) return;
      rows.push({ personId: p.person_id, name: p.person_name, date: c.saved_on, before, after, first: j === 0 });
    });
  });
  return rows;
}

export function PeriodChanges({ dash, load }: { dash: PayrollDashboardView; load: () => Promise<OpenedPay> }) {
  const q = useMutation({ mutationFn: load });
  const o = q.data;
  const pay = o ? payChanges(o, dash.start, dash.end) : [];
  return (
    <section aria-label="Changes this period" className="space-y-2">
      <h3 className="font-semibold">Changes this period</h3>
      {!o && (
        <div className="space-y-1">
          <button type="button" className={button} disabled={q.isPending} onClick={() => q.mutate()}>
            {q.isPending ? "Opening…" : "Show pay and job changes"}
          </button>
          <p className="text-xs text-slate-500">Opens pay in your browser with the HR key. Each person whose pay is opened is logged.</p>
        </div>
      )}
      {q.error && (
        <p role="alert" className="text-sm text-red-700">
          {q.error.message}
        </p>
      )}
      {o && (
        <>
          {o.details.job_changes.length === 0 && pay.length === 0 && <p className="text-sm text-slate-500">No pay or job changes in this period.</p>}
          <ul className="space-y-1 text-sm">
            {o.details.job_changes.map((j) => (
              <li key={`j-${j.person_id}-${j.kind}-${j.date}`}>
                {j.person_name}: {j.kind === JobChangeKind.Started ? "started" : "last day"} {j.date}
                {j.place_name ? ` at ${j.place_name}` : ""}
              </li>
            ))}
            {pay.map((r, k) =>
              !o.details.can_open ? (
                <li key={`p-${r.personId}-${k}`}>{r.name}: private details changed (you can't open pay)</li>
              ) : (
                <li key={`p-${r.personId}-${k}`}>
                  {r.name}: {r.first ? "pay set to" : "pay changed from"} {r.first ? "" : `${r.before ? payText(r.before) : "unknown"} to `}
                  <span className="font-medium">{r.after ? payText(r.after) : "unknown"}</span> on {r.date}
                </li>
              ),
            )}
          </ul>
          <p className="text-xs text-slate-500">Check that your payroll provider has these changes before you submit payroll.</p>
        </>
      )}
    </section>
  );
}
