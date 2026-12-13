// Pay stubs (#262; mockup board 12, staff profile). Each posted payroll gives
// everyone in it a stub built from the provider's register (#261): gross, taxes
// withheld, deductions, net, the deposit and cash parts, and tips. "My pay" on
// the profile lists the caller's own; the owner and HR managers open anyone's
// from the team directory (each such view is logged by the canister). W-2s and
// other tax forms stay with the payroll provider.
import { useMutation, useQuery } from "@tanstack/react-query";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, RoleKey, type NodeView, type PayStubView, type PersonView } from "../bindings/organization/organization";
import { useRoles } from "../shell/Shell";
import { dollars } from "./AdminPage";
import { shortDate } from "./PayrollPage";

const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

const money = (c: bigint) => dollars(c);

/** The stub's lines, in the order a pay stub reads. Zero optional lines are left out. */
export function stubLines(s: PayStubView): [string, bigint][] {
  const lines: [string, bigint, boolean][] = [
    ["Gross pay", s.gross_cents, true],
    ["Cash tips (already received)", s.cash_tips_cents, false],
    ["Card tips paid in this payroll", s.paycheck_tips_cents, false],
    ["Taxes withheld", s.employee_taxes_cents, true],
    ["Deductions", s.deductions_cents, false],
    ["Reimbursements", s.reimbursement_cents, false],
    ["Net pay", s.net_cents, true],
    ["By direct deposit", s.deposit_cents, true],
    ["In cash", s.cash_pay_cents, false],
  ];
  return lines.filter(([, v, always]) => always || v !== 0n).map(([k, v]) => [k, v]);
}

const escape = (t: string) => t.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** Opens a plain page with the stub and the print dialog ("Save as PDF" there). */
export function printStub(s: PayStubView, name: string): void {
  const w = window.open("", "_blank", "width=600,height=800");
  if (!w) return;
  const rows = stubLines(s)
    .map(([k, v]) => `<tr><td>${escape(k)}</td><td style="text-align:right">${escape(money(v))}</td></tr>`)
    .join("");
  w.document.write(
    `<!doctype html><title>Pay stub ${escape(s.pay_date)}</title>` +
      `<body style="font-family:system-ui,sans-serif;max-width:32rem;margin:2rem auto">` +
      `<h1 style="font-size:1.2rem">${escape(s.company_name)}: pay stub</h1>` +
      `<p>${escape(name)}<br>Pay period ${escape(s.period_start)} to ${escape(s.period_end)}<br>Pay date ${escape(s.pay_date)}</p>` +
      (s.corrected ? `<p><strong>Corrected</strong>: replaces an earlier stub for this period.</p>` : "") +
      `<table style="width:100%;border-collapse:collapse">${rows}</table>` +
      `<p style="font-size:.8rem;color:#555">From the payroll register your employer imported. Tax forms come from the payroll provider.</p>`,
  );
  w.document.close();
  w.focus();
  w.print();
}

export function StubCard({ stub, name }: { stub: PayStubView; name: string }) {
  return (
    <details className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <summary className="cursor-pointer text-sm">
        <span className="font-medium">{shortDate(stub.pay_date)}</span> · {stub.company_name} · net {money(stub.net_cents)}
        {stub.corrected && <span className="ml-2 rounded bg-amber-100 px-1 text-xs text-amber-900">Corrected</span>}
      </summary>
      <div className="mt-2 space-y-2 text-sm">
        <p className="text-slate-500">
          Pay period {shortDate(stub.period_start)} to {shortDate(stub.period_end)}
          {stub.corrected ? ". These figures replace an earlier stub for this period." : ""}
        </p>
        <table className="w-full">
          <tbody>
            {stubLines(stub).map(([k, v]) => (
              <tr key={k}>
                <td className="py-0.5">{k}</td>
                <td className="py-0.5 text-right">{money(v)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        <button type="button" className={button} onClick={() => printStub(stub, name)}>
          Print or save as PDF
        </button>
      </div>
    </details>
  );
}

export function PayStubList({ stubs, name, empty }: { stubs: readonly PayStubView[]; name: string; empty: string }) {
  if (stubs.length === 0) return <p className="text-sm text-slate-500">{empty}</p>;
  return (
    <div className="space-y-2">
      {stubs.map((s) => (
        <StubCard key={`${s.import_id}`} stub={s} name={name} />
      ))}
    </div>
  );
}

/** "My pay" on the profile: the caller's own stubs. */
export function MyPay({ name }: { name: string }) {
  const { api, principal } = useAuth();
  const q = useQuery({ queryKey: ["my_pay_stubs", principal], enabled: !!api, queryFn: async () => ok(await api!.my_pay_stubs()) });
  return (
    <section aria-label="My pay" className="space-y-2">
      <h2 className="text-lg font-semibold">My pay</h2>
      {q.isLoading && <p className="text-sm">Loading…</p>}
      {q.error && (
        <p role="alert" className="text-sm text-red-700">
          {q.error.message}
        </p>
      )}
      {q.data && <PayStubList stubs={q.data} name={name} empty="No pay stubs yet. They appear here after your employer posts a payroll." />}
      <p className="text-xs text-slate-500">W-2s and other tax forms come from your employer&apos;s payroll provider.</p>
    </section>
  );
}

/** A person's stubs in the team directory, for the owner and HR managers. */
export function PersonPay({ person, nodes }: { person: PersonView; nodes: readonly NodeView[] }) {
  const { api } = useAuth();
  const roles = useRoles();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && person.jobs.some((j) => j.company_id === n.id));
  const load = useMutation({
    mutationFn: async (company: bigint) => ok(await api!.person_pay_stubs(company, person.id)),
  });
  if (!roles.includes(RoleKey.Owner) && !roles.includes(RoleKey.HrManager)) return null;
  return (
    <section aria-label="Pay stubs" className="space-y-2">
      <h3 className="font-semibold">Pay stubs</h3>
      <div className="flex flex-wrap gap-2">
        {companies.map((c) => (
          <button key={c.id.toString()} type="button" className={button} disabled={load.isPending} onClick={() => load.mutate(c.id)}>
            Show pay stubs{companies.length > 1 ? ` at ${c.name}` : ""}
          </button>
        ))}
      </div>
      <p className="text-xs text-slate-500">Opening someone&apos;s pay is logged.</p>
      {load.error && (
        <p role="alert" className="text-sm text-red-700">
          {load.error.message}
        </p>
      )}
      {load.data && <PayStubList stubs={load.data} name={person.display_name} empty="No pay stubs at this company." />}
    </section>
  );
}
