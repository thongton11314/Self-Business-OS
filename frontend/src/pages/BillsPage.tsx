// Bills to pay (#84) and invoices to business clients (#86). Since #711
// (decision 0098) they are separate pages on one route: Expenses › Bills opens
// Bills to pay, Expenses › Vendors the vendors, Sales › Invoices the invoices
// (`?tab=invoices`, so old links still work), each with its own title and no
// tab bar between money going out and money coming in.
import type { ReactNode } from "react";
import { useTabParam } from "../nav/tabs";
import { RoleKey } from "../bindings/organization/organization";
import { peekDraft } from "../assistant/drafts";
import { useAuth } from "../auth/auth";
import { InvoicesTab } from "../invoices/InvoicesTab";
import { BillsTab, VendorsList } from "../bills/BillsTab";
import { RepeatingBillsPanel } from "../bills/RepeatingBills";
import { useNodes } from "../shell/data";
import { useRoles } from "../shell/Shell";
import { CompanyAsk, useCompany } from "../shell/company";
import { unitsOf } from "./BooksPage";
import { useT, type MessageKey } from "../i18n";
import { button } from "../books/style";

type Tab = "bills" | "vendors" | "repeating" | "invoices";
const TITLE: Record<Tab, MessageKey> = { bills: "bill.tab.bills", vendors: "bill.vendors", repeating: "bill.repeatingBills", invoices: "bill.invoices" };
const CRUMB: Record<Tab, MessageKey> = { bills: "bill.crumb.expenses", vendors: "bill.crumb.expenses", repeating: "bill.crumb.bills", invoices: "bill.crumb.sales" };

export function BillsPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const roles = useRoles();
  const nodes = useNodes(true).data ?? [];
  const pick = useCompany(nodes);
  const company = pick.companies.find((c) => c.id === pick.company);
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
  const [tab, setTab] = useTabParam<Tab>(["bills", "vendors", "repeating", "invoices"], peekDraft("Invoice") ? "invoices" : "bills");

  const header = (extra: ReactNode) => (
    <div className="flex flex-wrap items-end gap-2 print:hidden">
      <div className="mr-auto">
        <p className="text-xs text-slate-500">{t(CRUMB[tab])}</p>
        <h1 className="text-2xl font-semibold">{t(TITLE[tab])}</h1>
      </div>
      <CompanyAsk pick={pick} />
      {tab === "bills" && billRights.enter && (
        <>
          <button className={button} onClick={() => setTab("repeating")}>
            {t("bill.repeatingBills")}
          </button>
          <button className={button} onClick={() => setTab("vendors")}>
            {t("bill.vendors")}
          </button>
        </>
      )}
      {tab !== "bills" && tab !== "invoices" && (
        <button className={button} onClick={() => setTab("bills")}>
          {t("bill.backToBills")}
        </button>
      )}
      {extra}
    </div>
  );

  if (!api || !company) {
    return (
      <div className="space-y-4">
        {header(null)}
        <p className="text-slate-500">{t("bill.noCompanyToShow")}</p>
      </div>
    );
  }
  const units = unitsOf(nodes, company.id);
  return (
    <div className="space-y-4">
      {tab === "bills" ? (
        <BillsTab key={String(company.id)} api={api} files={files} company={company} units={units} rights={billRights} header={header} />
      ) : (
        <>
          {header(null)}
          {tab === "vendors" && <VendorsList key={String(company.id)} api={api} company={company} canEdit={billRights.enter} />}
          {tab === "repeating" && <RepeatingBillsPanel key={String(company.id)} api={api} company={company} units={units} canEdit={billRights.enter} />}
          {tab === "invoices" && <InvoicesTab key={String(company.id)} api={api} files={files} principal={principal} company={company} units={units} rights={rights} />}
        </>
      )}
    </div>
  );
}
