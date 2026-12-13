// Bills and invoices. Invoices to business clients (#86) live here; supplier
// bills (#85) join as a second tab.
import { NodeKindKey, RoleKey } from "../bindings/organization/organization";
import { useAuth } from "../auth/auth";
import { InvoicesTab } from "../invoices/InvoicesTab";
import { useNodes } from "../shell/data";
import { useRoles, useScope } from "../shell/Shell";
import { input } from "../books/style";
import { useState } from "react";
import { companyFor, unitsOf } from "./BooksPage";

export function BillsPage() {
  const { api, principal, files } = useAuth();
  const roles = useRoles();
  const scope = useScope();
  const nodes = useNodes(true).data ?? [];
  const [picked, setPicked] = useState<bigint | undefined>();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const company = picked !== undefined ? nodes.find((n) => n.id === picked) : companyFor(nodes, scope);
  const has = (...r: RoleKey[]) => r.some((x) => roles.includes(x));
  const rights = { work: has(RoleKey.Accountant), approveCredits: has(RoleKey.Owner) };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2 print:hidden">
        <h1 className="mr-auto text-2xl font-semibold">Bills and invoices</h1>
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
        <p className="text-slate-500">No company to show yet.</p>
      ) : (
        <InvoicesTab
          key={String(company.id)}
          api={api}
          files={files}
          principal={principal}
          company={company}
          units={unitsOf(nodes, company.id)}
          rights={rights}
        />
      )}
    </div>
  );
}
