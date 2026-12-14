// Bank feed accounts and the company each belongs to (#195), on the Integrations
// page for the owner and admins. An account a company hasn't been given doesn't
// show in any company's feed picker, so one company's accountants can't read
// another company's bank.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, type FeedAccountCompanyView, type NodeView } from "../bindings/organization/organization";
import { useNodes } from "../shell/data";
import { dollars } from "./AdminPage";
import { useT } from "../i18n";

export type AssignFeed = (provider: string, accountId: string, company: bigint | undefined) => Promise<unknown>;

function key(a: FeedAccountCompanyView): string {
  return `${a.provider}:${a.account.id}`;
}

export function FeedAccountsList({ accounts, companies, assign }: { accounts: FeedAccountCompanyView[]; companies: NodeView[]; assign: AssignFeed }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState<string>();
  const change = async (a: FeedAccountCompanyView, value: string) => {
    setBusy(key(a));
    setError(undefined);
    try {
      await assign(a.provider, a.account.id, value === "" ? undefined : BigInt(value));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(undefined);
    }
  };
  return (
    <section aria-label={t("bank.bankFeedAccounts")} className="rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <h2 className="font-medium">{t("bank.bankFeedAccounts")}</h2>
      <p className="mt-1 text-sm text-slate-500">{t("bank.giveEachAccountTo")}</p>
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {accounts.map((a) => {
          const label = [a.account.institution, a.account.name].filter(Boolean).join(" ") || a.account.id;
          return (
            <li key={key(a)} className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
              <span>
                <span className="font-medium">{label}</span>
                <span className="block text-slate-500">
                  {[
                    a.provider === "plaid" ? "Plaid" : "SimpleFIN",
                    a.account.balance_cents !== undefined ? dollars(a.account.balance_cents) : "",
                    a.bank_account_id !== undefined ? t("bank.linked") : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              <select
                aria-label={t("bank.companyFor", { label })}
                disabled={busy !== undefined}
                value={a.legal_entity_id?.toString() ?? ""}
                onChange={(e) => change(a, e.target.value)}
                className="rounded-md border border-slate-300 bg-transparent px-2 py-1 dark:border-slate-700"
              >
                <option value="">{t("bank.noCompanyYet")}</option>
                {companies.map((c) => (
                  <option key={c.id.toString()} value={c.id.toString()}>
                    {c.name}
                  </option>
                ))}
              </select>
            </li>
          );
        })}
        {accounts.length === 0 && <li className="py-2 text-sm text-slate-500">{t("bank.noFeedAccountsYet")}</li>}
      </ul>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </section>
  );
}

/** Loads the feed accounts and companies and wires the change to the canister. */
export function FeedAccounts() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const nodes = useNodes(true).data ?? [];
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const qk = ["feed-accounts", principal];
  const list = useQuery({ queryKey: qk, enabled: !!api, queryFn: async () => ok(await api!.list_feed_accounts()) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: () => qc.invalidateQueries({ queryKey: qk }) });
  const assign: AssignFeed = (provider, accountId, company) => m.mutateAsync(async () => ok(await api!.assign_feed_account({ provider, provider_account_id: accountId, legal_entity_id: company })));
  if (list.isPending) return <p className="text-sm text-slate-500">{t("bank.loadingFeedAccounts")}</p>;
  if (list.isError)
    return (
      <p role="alert" className="text-sm text-red-700 dark:text-red-400">
        {list.error.message}
      </p>
    );
  return <FeedAccountsList accounts={list.data} companies={companies} assign={assign} />;
}
