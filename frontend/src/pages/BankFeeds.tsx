// Bank feeds (#88; design doc "Bank connections"): link a SimpleFIN or Plaid
// account to a bank account so its lines land in the bank inbox by themselves,
// 3 times a day. The owner connects SimpleFIN, or Plaid and its banks, on the
// Integrations page; accountants link here.
import { useState } from "react";
import type { BankAccountView, BankFeedsView, FeedAccountView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { dateLocale, useT } from "../i18n";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

/** An account a provider sees, with the provider (`simplefin` or `plaid`). */
export type FeedChoice = FeedAccountView & { provider: string };

const PROVIDER: Record<string, string> = { simplefin: "SimpleFIN", plaid: "Plaid" };

export type FeedActions = {
  /** The accounts SimpleFIN (one call) and the Plaid banks show. */
  choices: () => Promise<FeedChoice[]>;
  link: (bankAccountId: bigint, account: FeedChoice) => Promise<unknown>;
  unlink: (bankAccountId: bigint) => Promise<unknown>;
};

function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
}

export function BankFeeds(p: { accounts: BankAccountView[]; view: BankFeedsView; canOperate: boolean; actions: FeedActions }) {
  const { t } = useT();
  const [choices, setChoices] = useState<FeedChoice[]>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const feedOf = (id: bigint) => p.view.feeds.find((f) => f.bank_account_id === id);
  const taken = new Set(p.view.feeds.map((f) => f.provider_account_id));

  async function load() {
    setBusy(true);
    setError(undefined);
    try {
      setChoices(await p.actions.choices());
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function run(f: () => Promise<unknown>) {
    setError(undefined);
    try {
      await f();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  return (
    <section aria-label={t("bank.bankFeeds")}>
      <p className="text-sm text-slate-500">{t("bank.feedsHelp")}</p>
      <p className="mt-2 text-sm">
        {p.view.last_read_ns !== undefined ? t("bank.lastRead", { when: when(p.view.last_read_ns) }) : t("bank.notReadYet")}
        {p.view.last_error && (
          <span role="alert" className="ml-2 text-red-700 dark:text-red-400">
            {p.view.last_error}
          </span>
        )}
      </p>
      {p.view.notes.length > 0 && (
        <ul aria-label={t("bank.messagesFromTheBank")} className="mt-2 list-disc pl-5 text-sm text-amber-700 dark:text-amber-400">
          {p.view.notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {p.canOperate && choices === undefined && (
        <button type="button" className={`${primary} mt-3`} disabled={busy} onClick={load}>
          {busy ? t("bank.asking") : t("bank.linkFromFeed")}
        </button>
      )}
      <ul className="mt-3 divide-y divide-slate-200 dark:divide-slate-800">
        {p.accounts
          .filter((a) => !a.archived)
          .map((a) => {
            const feed = feedOf(a.id);
            return (
              <li key={a.id.toString()} className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
                <span>
                  <span className="font-medium">{a.name}</span>
                  {a.last4 && <span className="ml-1">··{a.last4}</span>}
                  <span className="ml-2 text-slate-500">
                    {feed ? t("bank.feedLine", { provider: PROVIDER[feed.provider] ?? feed.provider, name: feed.provider_name || feed.provider_account_id, n: feed.lines_added }) : t("bank.fileOnly")}
                  </span>
                </span>
                {p.canOperate && feed && (
                  <button type="button" className={button} aria-label={t("bank.stopFeedFor", { name: a.name })} onClick={() => run(() => p.actions.unlink(a.id))}>
                    {t("bank.stopFeed")}
                  </button>
                )}
                {p.canOperate && !feed && choices !== undefined && (
                  <select
                    aria-label={t("bank.feedAccountFor", { name: a.name })}
                    className={input}
                    value=""
                    onChange={(e) => {
                      const pick = choices.find((c) => `${c.provider}:${c.id}` === e.target.value);
                      if (pick) run(() => p.actions.link(a.id, pick));
                    }}
                  >
                    <option value="">{t("bank.pickAnAccount")}</option>
                    {choices
                      .filter((c) => !taken.has(c.id))
                      .map((c) => (
                        <option key={`${c.provider}:${c.id}`} value={`${c.provider}:${c.id}`} disabled={c.currency !== "" && c.currency !== "USD"}>
                          {[PROVIDER[c.provider] ?? c.provider, c.institution, c.name, c.balance_cents !== undefined ? dollars(c.balance_cents) : ""].filter(Boolean).join(" · ")}
                        </option>
                      ))}
                  </select>
                )}
              </li>
            );
          })}
        {p.accounts.length === 0 && <li className="py-3 text-sm text-slate-500">{t("bank.addABankAccount")}</li>}
      </ul>
    </section>
  );
}
