// Bills and invoices: vendor bills (#84) and invoices to business clients (#86),
// as two tabs.
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { NodeKindKey, RoleKey } from "../bindings/organization/organization";
import { peekDraft } from "../assistant/drafts";
import { useAuth } from "../auth/auth";
import { InvoicesTab } from "../invoices/InvoicesTab";
import { BillsTab } from "../bills/BillsTab";
import { useNodes } from "../shell/data";
import { useRoles, useScope } from "../shell/Shell";
import { input } from "../books/style";
import { useState } from "react";
import { companyFor, unitsOf } from "./BooksPage";
import { useT } from "../i18n";

export function BillsPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const roles = useRoles();
  const scope = useScope();
  const nodes = useNodes(true).data ?? [];
  const [picked, setPicked] = useState<bigint | undefined>();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const company = picked !== undefined ? nodes.find((n) => n.id === picked) : companyFor(nodes, scope);
  const has = (...r: RoleKey[]) => r.some((x) => roles.includes(x));
  const rights = {
    work: has(RoleKey.Accountant),
    approveCredits: has(RoleKey.Owner),
  };
  const billRights = {
    enter: has(RoleKey.Accountant, RoleKey.FinanceController, RoleKey.Owner),
    approve: has(RoleKey.Accountant, RoleKey.FinanceController, RoleKey.LocationManager, RoleKey.Owner),
    pay: has(RoleKey.Accountant, RoleKey.FinanceController, RoleKey.Owner),
  };
  const [tab, setTab] = useTabParam<"bills" | "invoices">(["bills", "invoices"], peekDraft("Invoice") ? "invoices" : "bills");

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2 print:hidden">
        <h1 className="mr-auto text-2xl font-semibold">{t("bill.billsAndInvoices")}</h1>
        {companies.length > 1 && (
          <label className="text-sm">
            Company{" "}
            <select className={input} value={String(company?.id ?? "")} onChange={(e) => setPicked(BigInt(e.target.value))}>
              {companies.map((c) => (
                <option key={String(c.id)} value={String(c.id)}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      {!api || !company ? (
        <p className="text-slate-500">{t("bill.noCompanyToShow")}</p>
      ) : (
        <>
          <Tabs
            className="print:hidden"
            tabs={[
              ["bills", t("bill.tab.bills")],
              ["invoices", t("bill.invoices")],
            ]}
            value={tab}
            onChange={setTab}
            label={t("bill.billsAndInvoices")}
          />
          {tab === "bills" ? (
            <BillsTab key={String(company.id)} api={api} files={files} company={company} units={unitsOf(nodes, company.id)} rights={billRights} />
          ) : (
            <InvoicesTab key={String(company.id)} api={api} files={files} principal={principal} company={company} units={unitsOf(nodes, company.id)} rights={rights} />
          )}
        </>
      )}
    </div>
  );
}
