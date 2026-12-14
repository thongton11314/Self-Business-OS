// Banks connected through Plaid Link (#88; decision 0020 #2), on the Integrations
// page under the Plaid cards. Plaid's script is loaded only here, only when the
// owner or an admin presses "Connect a bank" (decision 0003 #17); the page's
// security headers allow it from cdn.plaid.com and nowhere else.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { PlaidBankView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { dateLocale, getLang, translate, useT } from "../i18n";

const PLAID_SCRIPT = "https://cdn.plaid.com/link/v2/stable/link-initialize.js";

type LinkMeta = { institution?: { name?: string } | null };
type PlaidGlobal = {
  create: (o: { token: string; onSuccess: (publicToken: string, meta: LinkMeta) => void; onExit: (err: { display_message?: string | null; error_message?: string } | null) => void }) => {
    open: () => void;
  };
};

let loading: Promise<PlaidGlobal> | undefined;

/** Loads Plaid Link's script once. */
export function loadPlaid(): Promise<PlaidGlobal> {
  const w = window as unknown as { Plaid?: PlaidGlobal };
  if (w.Plaid) return Promise.resolve(w.Plaid);
  loading ??= new Promise((resolve, reject) => {
    const s = document.createElement("script");
    s.src = PLAID_SCRIPT;
    s.async = true;
    s.onload = () => (w.Plaid ? resolve(w.Plaid) : reject(new Error(translate(getLang(), "bank.plaid.noLoad"))));
    s.onerror = () => {
      loading = undefined;
      reject(new Error(translate(getLang(), "bank.plaid.couldNot")));
    };
    document.head.appendChild(s);
  });
  return loading;
}

/** Opens Plaid Link with a link token; resolves with the public token and bank name, or undefined if closed. */
export async function openLink(token: string): Promise<{ publicToken: string; institution: string } | undefined> {
  const plaid = await loadPlaid();
  return new Promise((resolve, reject) => {
    plaid
      .create({
        token,
        onSuccess: (publicToken, meta) => resolve({ publicToken, institution: meta.institution?.name ?? "" }),
        onExit: (err) => (err ? reject(new Error(err.display_message || err.error_message || translate(getLang(), "bank.plaid.stopped"))) : resolve(undefined)),
      })
      .open();
  });
}

export type PlaidActions = {
  /** Gets a link token, opens Plaid Link and saves the bank; false if closed. */
  connect: () => Promise<boolean>;
  remove: (itemId: string) => Promise<unknown>;
};

function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
}

export function PlaidBanksList({ banks, actions }: { banks: PlaidBankView[]; actions: PlaidActions }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setError(undefined);
    try {
      await f();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label={t("bank.banksConnectedThroughPlaid")} className="rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <h2 className="font-medium">{t("bank.banksConnectedThroughPlaid")}</h2>
      <p className="mt-1 text-sm text-slate-500">{t("bank.signInToEach")}</p>
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {banks.map((b) => (
          <li key={b.item_id} className="flex flex-wrap items-start justify-between gap-2 py-2 text-sm">
            <span>
              <span className="font-medium">{b.institution}</span>
              {b.sandbox && <span className="ml-2 rounded-full bg-amber-100 px-2 text-xs text-amber-800 dark:bg-amber-950 dark:text-amber-300">{t("bank.testData")}</span>}
              <span className="block text-slate-500">
                {b.accounts.map((a) => [a.name, a.balance_cents !== undefined ? dollars(a.balance_cents) : ""].filter(Boolean).join(" ")).join(" · ") || t("bank.noAccounts")}
              </span>
              <span className="block text-slate-500">
                {b.starts_at_ns !== undefined
                  ? t("bank.plaid.starts", { when: when(b.starts_at_ns) })
                  : b.last_read_ns !== undefined
                    ? t("bank.lastRead", { when: when(b.last_read_ns) })
                    : t("bank.plaid.readsOnce")}
              </span>
              {b.last_error && (
                <span role="alert" className="block text-red-700 dark:text-red-400">
                  {b.last_error}
                </span>
              )}
            </span>
            <button
              type="button"
              disabled={busy}
              aria-label={`Remove ${b.institution}`}
              onClick={() => run(() => actions.remove(b.item_id))}
              className="rounded-md border border-red-300 px-3 py-1 text-sm text-red-700 dark:border-red-900 dark:text-red-400"
            >
              {t("bank.remove")}
            </button>
          </li>
        ))}
        {banks.length === 0 && <li className="py-2 text-sm text-slate-500">{t("bank.noBanksYet")}</li>}
      </ul>
      <button
        type="button"
        disabled={busy}
        onClick={() => run(actions.connect)}
        className="mt-2 rounded-md bg-slate-900 px-3 py-1.5 text-sm text-white disabled:opacity-50 dark:bg-slate-100 dark:text-slate-900"
      >
        {busy ? t("bank.working") : t("bank.connect")}
      </button>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </section>
  );
}

/** Loads the banks and wires the actions to the canister and Plaid Link. */
export function PlaidBanks() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["plaid-banks", principal];
  const banks = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.list_plaid_banks()) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: () => qc.invalidateQueries({ queryKey: key }) });
  const actions: PlaidActions = {
    connect: async () => {
      const token = ok(await api!.plaid_link_token());
      const got = await openLink(token);
      if (!got) return false;
      await m.mutateAsync(async () => ok(await api!.connect_plaid_bank(got.publicToken, got.institution)));
      return true;
    },
    remove: (id) => m.mutateAsync(async () => ok(await api!.remove_plaid_bank(id))),
  };
  if (banks.isPending) return null;
  if (banks.isError) {
    return (
      <p role="alert" className="text-sm text-red-700 dark:text-red-400">
        {banks.error.message}
      </p>
    );
  }
  return <PlaidBanksList banks={banks.data} actions={actions} />;
}
