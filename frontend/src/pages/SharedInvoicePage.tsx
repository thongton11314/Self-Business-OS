// A client's view of their invoice from its private link (/invoice#<code>, #86).
// No sign-in: the code in the fragment is the credential, and the fragment never
// reaches a server log or a Referer header. Print saves it as a PDF.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ok, publicApi, type PublicApi } from "../api/organization";
import { money } from "../books/money";
import { button, table, th } from "../books/style";
import { qtyText } from "../invoices/math";
import { Centered } from "./SignInPage";

export function linkCode(hash: string): string | undefined {
  const c = hash.replace(/^#/, "").trim().toLowerCase();
  return /^[0-9a-f]{64}$/.test(c) ? c : undefined;
}

export function SharedInvoicePage({ api }: { api?: PublicApi }) {
  const [code] = useState(() => linkCode(window.location.hash));
  const invoice = useQuery({
    queryKey: ["shared-invoice", code],
    enabled: !!code,
    retry: false,
    // Each open is recorded (#212): load once per visit.
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    queryFn: async () => ok(await (api ?? publicApi()).open_shared_invoice(code!)),
  });
  if (!code || invoice.isError) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">This invoice link isn't valid</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">Open the whole link from your email, or ask the business to send it again.</p>
      </Centered>
    );
  }
  const inv = invoice.data;
  if (!inv) return <Centered>Loading…</Centered>;
  return (
    <main className="mx-auto max-w-3xl p-6">
      <header className="flex items-start justify-between">
        <div>
          <p className="text-sm text-slate-500">{inv.company_name}</p>
          <h1 className="text-2xl font-semibold">Invoice {String(inv.number)}</h1>
          <p className="text-sm">Billed to {inv.client_name}</p>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            Issued {inv.issue_date} · Due {inv.due_date}
          </p>
        </div>
        <button className={`${button} print:hidden`} onClick={() => window.print()}>
          Print or save as PDF
        </button>
      </header>
      {inv.memo && <p className="mt-3">{inv.memo}</p>}
      <table className={`${table} mt-4`}>
        <thead>
          <tr>
            <th className={th}>Description</th>
            <th className={`${th} text-right`}>Qty</th>
            <th className={`${th} text-right`}>Price</th>
            <th className={`${th} text-right`}>Amount</th>
          </tr>
        </thead>
        <tbody>
          {inv.lines.map((l, i) => (
            <tr key={i} className="border-t border-slate-100 dark:border-slate-800">
              <td className="py-1">{l.description}</td>
              <td className="text-right tabular-nums">{qtyText(l.quantity_milli)}</td>
              <td className="text-right tabular-nums">{money(l.unit_price_cents)}</td>
              <td className="text-right tabular-nums">{money(l.amount_cents)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <dl className="mt-4 ml-auto w-64 space-y-1 text-sm">
        <div className="flex justify-between font-medium">
          <dt>Total</dt>
          <dd className="tabular-nums">{money(inv.total_cents)}</dd>
        </div>
        {inv.paid_cents + inv.credited_cents > 0n && (
          <div className="flex justify-between">
            <dt>Paid and credited</dt>
            <dd className="tabular-nums">{money(-(inv.paid_cents + inv.credited_cents))}</dd>
          </div>
        )}
        <div className="flex justify-between font-semibold">
          <dt>{inv.paid ? "Paid in full" : "Amount due"}</dt>
          <dd className="tabular-nums">{money(inv.total_cents - inv.paid_cents - inv.credited_cents)}</dd>
        </div>
      </dl>
    </main>
  );
}
