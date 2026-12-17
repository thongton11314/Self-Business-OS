// Accounting › Start here and Accountant tools (#642, board 126, decision 0084).
// An owner lands on four tiles (Inbox, Record money, Reconcile, Month end) and
// the books at a glance; every accountant screen stays one click away under
// Accountant tools, at the same addresses as before (/books?tab=journals,
// /bank?tab=rules), so old links, pins and emails still open them.
import { useQueries, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AccountTypeKey, type AccountView, type BankAccountView, type TrialBalanceRow } from "../bindings/organization/organization";
import { useT, type MessageKey } from "../i18n";
import { AppLink } from "../nav/AppLink";
import { Crumbs } from "../nav/Crumbs";
import { tabSlug } from "../nav/tabs";
import { dollars } from "../pages/AdminPage";
import { lastMonth } from "../pages/BankReconcile";
import { CompanyAsk, useCompany } from "../shell/company";
import { useNodes } from "../shell/data";
import { EmptyPage } from "../shell/EmptyPage";

/** Every accountant screen, in the board's order: the label key and where it opens. */
export const TOOLS: readonly (readonly [MessageKey, string])[] = [
  ["tools.chart", `/books?tab=${tabSlug("Accounts")}`],
  ["tools.newEntry", `/books?tab=${tabSlug("New entry")}`],
  ["tools.journals", `/books?tab=${tabSlug("Journals")}`],
  ["tools.trialBalance", `/books?tab=${tabSlug("Trial balance")}`],
  ["tools.ledger", `/books?tab=${tabSlug("General ledger")}`],
  ["tools.periods", `/books?tab=${tabSlug("Periods")}`],
  ["tools.opening", `/books?tab=${tabSlug("Opening balances")}`],
  ["tools.share", `/books?tab=${tabSlug("Share files")}`],
  ["tools.between", `/books?tab=${tabSlug("Between companies")}`],
  ["tools.rules", "/bank?tab=rules"],
  ["tools.import", "/bank?tab=import"],
  ["tools.checks", "/bank?tab=checks"],
];

/** The figures on Start here; undefined where the caller can't read them or they're still loading. */
export interface Figures {
  /** YYYY-MM: the month the tiles talk about (last month). */
  month: string;
  needYou?: number;
  doneThisWeek?: number;
  reconciled?: { done: number; of: number };
  cashCents?: bigint;
  billsCents?: bigint;
  owedCents?: bigint;
  balanced?: boolean;
}

/** Cash, bills to pay, owed to you and whether debits equal credits, from one trial balance. */
export function figuresFrom(rows: readonly TrialBalanceRow[], accounts: readonly AccountView[]): Pick<Figures, "cashCents" | "billsCents" | "owedCents" | "balanced"> {
  const byId = new Map(accounts.map((a) => [a.id, a]));
  let cash = 0n;
  let bills = 0n;
  let owed = 0n;
  let debits = 0n;
  let credits = 0n;
  for (const r of rows) {
    debits += r.debit_cents;
    credits += r.credit_cents;
    const a = byId.get(r.account_id);
    if (!a) continue;
    const net = r.debit_cents - r.credit_cents;
    if (a.bank && a.account_type === AccountTypeKey.Asset) cash += net;
    if (a.code === "2000") bills -= net;
    if (a.code === "1100") owed += net;
  }
  return { cashCents: cash, billsCents: bills, owedCents: owed, balanced: debits === credits };
}

function monthName(month: string): string {
  const [y, m] = month.split("-").map(Number);
  return new Date(y, m - 1, 1).toLocaleDateString(undefined, { month: "long" });
}

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900";
const link = "text-sm font-medium text-teal-700 underline-offset-2 hover:underline dark:text-teal-400";

/** The four tiles, the books at a glance and the accountant tools (pure, so it is tested without a canister). */
export function StartHere({ figures, company, canRecord }: { figures: Figures; company?: string; canRecord: boolean }) {
  const { t } = useT();
  const f = figures;
  const month = monthName(f.month);
  const show = (c: bigint | undefined) => (c === undefined ? "—" : dollars(c));
  const tiles: { title: string; text: string; go: string; to: string }[] = [
    {
      title: t("start.inbox"),
      text: f.needYou === undefined ? t("start.inboxText") : t("start.inboxCount", { n: f.needYou, done: f.doneThisWeek ?? 0 }),
      go: t("start.openInbox"),
      to: "/bank?tab=inbox",
    },
    ...(canRecord ? [{ title: t("record.title"), text: t("start.recordText"), go: t("start.recordGo"), to: "/bank?tab=record" }] : []),
    {
      title: t("bank.reconcile"),
      text: f.reconciled ? t("start.reconciled", { month, done: f.reconciled.done, of: f.reconciled.of }) : t("start.reconcileText"),
      go: t("start.reconcileGo"),
      to: "/bank?tab=reconcile",
    },
    { title: t("start.monthEnd"), text: t("start.monthEndText", { month }), go: t("start.checklist"), to: `/books?tab=${tabSlug("Periods")}` },
  ];
  return (
    <div className="space-y-4">
      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        {tiles.map((x) => (
          <div key={x.to} className={`${card} flex flex-col`}>
            <h2 className="font-semibold">{x.title}</h2>
            <p className="mt-1 flex-1 text-sm text-slate-600 dark:text-slate-400">{x.text}</p>
            <AppLink path={x.to} className={`mt-3 ${link}`}>
              {x.go} ›
            </AppLink>
          </div>
        ))}
      </div>
      <section aria-labelledby="glance" className={card}>
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h2 id="glance" className="font-semibold">
            {t("start.glance")}
          </h2>
          {company && <p className="text-sm text-slate-500">{company}</p>}
        </div>
        <dl className="mt-3 grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
          <div>
            <dt className="text-sm text-slate-500">{t("start.cash")}</dt>
            <dd className="text-2xl font-semibold tabular-nums">{show(f.cashCents)}</dd>
          </div>
          <div>
            <dt className="text-sm text-slate-500">{t("start.bills")}</dt>
            <dd className="text-2xl font-semibold tabular-nums">{show(f.billsCents)}</dd>
          </div>
          <div>
            <dt className="text-sm text-slate-500">{t("start.owed")}</dt>
            <dd className="text-2xl font-semibold tabular-nums">{show(f.owedCents)}</dd>
          </div>
          <div>
            <dt className="text-sm text-slate-500">{t("start.balance")}</dt>
            <dd className={`text-2xl font-semibold ${f.balanced === false ? "text-amber-700 dark:text-amber-400" : "text-teal-700 dark:text-teal-400"}`}>
              {f.balanced === undefined ? "—" : f.balanced ? t("start.yes") : t("start.no")}
            </dd>
            <dd className="text-sm text-slate-500">{t("start.checkedHourly")}</dd>
          </div>
        </dl>
      </section>
      <section aria-labelledby="tools" className={card}>
        <h2 id="tools" className="font-semibold">
          {t("menu.sub.accountantTools")}
        </h2>
        <ToolList />
        <p className="mt-3 text-sm text-slate-500">{t("start.toolsNote")}</p>
      </section>
    </div>
  );
}

/** The accountant screens as one row of links. */
export function ToolList() {
  const { t } = useT();
  return (
    <ul className="mt-3 flex flex-wrap gap-2">
      {TOOLS.map(([key, path]) => (
        <li key={path}>
          <AppLink path={path} className="inline-block rounded-md border border-slate-200 px-3 py-1.5 text-sm hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800">
            {t(key)}
          </AppLink>
        </li>
      ))}
    </ul>
  );
}

/** Accounting › Accountant tools: where accountants and the finance controller open Accounting. */
export function AccountantToolsPage() {
  const { t } = useT();
  return (
    <section className="max-w-4xl">
      <Crumbs parent="accounting" />
      <h1 className="text-2xl font-semibold">{t("menu.sub.accountantTools")}</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">{t("tools.intro")}</p>
      <ToolList />
    </section>
  );
}

/** Accounting › Start here, for the chosen company. */
export function AccountingStartPage() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const nodes = useNodes(true).data ?? [];
  const pick = useCompany(nodes);
  const { companies, company } = pick;
  const on = !!api && company !== undefined;
  const key = (k: string, ...rest: unknown[]) => [k, principal, company?.toString(), ...rest.map(String)];
  // Read the clock once per visit, not on every render.
  const [{ month, thisPeriod }] = useState(() => {
    const now = new Date();
    return { month: lastMonth(now), thisPeriod: now.getFullYear() * 100 + now.getMonth() + 1 };
  });
  const accounts = useQuery({ queryKey: ["accounts", principal, company?.toString()], enabled: on, retry: false, queryFn: async () => ok(await api!.list_accounts(company!)) });
  const banks = useQuery({ queryKey: ["bank-accounts", principal, company?.toString()], enabled: on, retry: false, queryFn: async () => ok(await api!.list_bank_accounts(company!)) });
  const tb = useQuery({ queryKey: key("tb-all", thisPeriod), enabled: on, retry: false, queryFn: async () => ok(await api!.trial_balance(company!, null, 0, thisPeriod)) });
  const done = useQuery({ queryKey: key("bank-done-week"), enabled: on, retry: false, queryFn: async () => ok(await api!.bank_done_by_itself(company!, 1)) });
  const active: BankAccountView[] = (banks.data ?? []).filter((a) => !a.archived);
  const recs = useQueries({
    queries: active.map((a) => ({
      queryKey: ["bank-rec", principal, a.id.toString(), month],
      enabled: on,
      retry: false,
      queryFn: async () => ok(await api!.bank_reconciliation(a.id, month)),
    })),
  });
  if (companies.length === 0) return <EmptyPage title={t("menu.accounting")} message={t("bank.noCompanyYetAdd")} setup />;
  const recsReady = active.length > 0 && recs.every((r) => r.data);
  const figures: Figures = {
    month,
    needYou: banks.data ? banks.data.reduce((n, a) => n + Number(a.new_lines), 0) : undefined,
    doneThisWeek: done.data ? done.data.this_week : undefined,
    reconciled: recsReady ? { done: recs.filter((r) => r.data?.signed_off_by !== undefined).length, of: active.length } : undefined,
    ...(tb.data && accounts.data ? figuresFrom(tb.data, accounts.data) : {}),
  };
  const name = companies.find((c) => c.id === company)?.name;
  return (
    <section>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <p className="text-sm text-slate-500">{t("menu.accounting")}</p>
          <h1 className="text-2xl font-semibold">{t("start.title")}</h1>
        </div>
        <CompanyAsk pick={pick} />
      </div>
      <div className="mt-4">
        <StartHere figures={figures} company={name} canRecord={!accounts.error} />
      </div>
    </section>
  );
}
