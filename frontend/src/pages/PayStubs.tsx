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
import { MyCashReceipts } from "./CashPay";
import { dollars } from "./AdminPage";
import { shortDate } from "./PayrollPage";
import { getLang, translate, useT, type MessageKey } from "../i18n";

const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

const money = (c: bigint) => dollars(c);

/** The stub's lines, in the order a pay stub reads. Zero optional lines are left out. */
export function stubLines(s: PayStubView): [string, bigint][] {
  const lines: [MessageKey, bigint, boolean][] = [
    ["stub.gross", s.gross_cents, true],
    ["stub.cashTips", s.cash_tips_cents, false],
    ["stub.cardTips", s.paycheck_tips_cents, false],
    ["stub.taxes", s.employee_taxes_cents, true],
    ["stub.deductions", s.deductions_cents, false],
    ["stub.reimbursements", s.reimbursement_cents, false],
    ["stub.net", s.net_cents, true],
    ["stub.deposit", s.deposit_cents, true],
    ["stub.cash", s.cash_pay_cents, false],
  ];
  const lang = getLang();
  return lines.filter(([, v, always]) => always || v !== 0n).map(([k, v]) => [translate(lang, k), v]);
}

const escape = (t: string) => t.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

/** Opens a plain page with the stub and the print dialog ("Save as PDF" there). */
export function printStub(s: PayStubView, name: string): void {
  const w = window.open("", "_blank", "width=600,height=800");
  if (!w) return;
  const lang = getLang();
  const t = (k: MessageKey, v?: Record<string, string>) => escape(translate(lang, k, v));
  const rows = stubLines(s)
    .map(([k, v]) => `<tr><td>${escape(k)}</td><td style="text-align:right">${escape(money(v))}</td></tr>`)
    .join("");
  w.document.write(
    `<!doctype html><html lang="${lang}"><title>${t("stub.printTitle", { date: s.pay_date })}</title>` +
      `<body style="font-family:system-ui,sans-serif;max-width:32rem;margin:2rem auto">` +
      `<h1 style="font-size:1.2rem">${t("stub.printHeading", { company: s.company_name })}</h1>` +
      `<p>${escape(name)}<br>${t("stub.period", { from: s.period_start, to: s.period_end })}<br>${t("stub.payDate", { date: s.pay_date })}</p>` +
      (s.corrected ? `<p>${t("stub.correctedNote")}</p>` : "") +
      `<table style="width:100%;border-collapse:collapse">${rows}</table>` +
      `<p style="font-size:.8rem;color:#555">${t("stub.printFooter")}</p>`,
  );
  w.document.close();
  w.focus();
  w.print();
}

export function StubCard({ stub, name }: { stub: PayStubView; name: string }) {
  const { t } = useT();
  return (
    <details className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <summary className="cursor-pointer text-sm">
        <span className="font-medium">{shortDate(stub.pay_date)}</span> · {stub.company_name} · {t("stub.net.short", { amount: money(stub.net_cents) })}
        {stub.corrected && <span className="ml-2 rounded bg-amber-100 px-1 text-xs text-amber-900">{t("stub.corrected")}</span>}
      </summary>
      <div className="mt-2 space-y-2 text-sm">
        <p className="text-slate-500">
          {t("stub.period", { from: shortDate(stub.period_start), to: shortDate(stub.period_end) })}
          {stub.corrected ? t("stub.replaces") : ""}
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
          {t("stub.print")}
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
  const { t } = useT();
  return (
    <section aria-label={t("stub.myPay")} className="space-y-2">
      <h2 className="text-lg font-semibold">{t("stub.myPay")}</h2>
      {q.isLoading && <p className="text-sm">{t("stub.loading")}</p>}
      {q.error && (
        <p role="alert" className="text-sm text-red-700">
          {q.error.message}
        </p>
      )}
      <MyCashReceipts />
      {q.data && <PayStubList stubs={q.data} name={name} empty={t("stub.none")} />}
      <p className="text-xs text-slate-500">{t("stub.taxForms")}</p>
    </section>
  );
}

/** A person's stubs in the team directory, for the owner and HR managers. */
export function PersonPay({ person, nodes }: { person: PersonView; nodes: readonly NodeView[] }) {
  const { api } = useAuth();
  const roles = useRoles();
  const { t } = useT();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && person.jobs.some((j) => j.company_id === n.id));
  const load = useMutation({
    mutationFn: async (company: bigint) => ok(await api!.person_pay_stubs(company, person.id)),
  });
  if (!roles.includes(RoleKey.Owner) && !roles.includes(RoleKey.HrManager)) return null;
  return (
    <section aria-label={t("stub.stubs")} className="space-y-2">
      <h3 className="font-semibold">{t("stub.stubs")}</h3>
      <div className="flex flex-wrap gap-2">
        {companies.map((c) => (
          <button key={c.id.toString()} type="button" className={button} disabled={load.isPending} onClick={() => load.mutate(c.id)}>
            {companies.length > 1 ? t("stub.showAt", { company: c.name }) : t("stub.show")}
          </button>
        ))}
      </div>
      <p className="text-xs text-slate-500">{t("stub.logged")}</p>
      {load.error && (
        <p role="alert" className="text-sm text-red-700">
          {load.error.message}
        </p>
      )}
      {load.data && <PayStubList stubs={load.data} name={person.display_name} empty={t("stub.noneHere")} />}
    </section>
  );
}
