// Monthly bank reconciliation (#89; design doc "Bank review" step 4): the
// accountant agrees a month to the statement and attaches it; the finance
// controller or the owner signs it off, and the month's lines lock.
import { useEffect, useState } from "react";
import type { BankAccountView, BankReconciliationView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { centsOf } from "./BankMatch";
import { useT } from "../i18n";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

export type ReconcileActions = {
  load: (accountId: bigint, month: string) => Promise<BankReconciliationView>;
  prepare: (accountId: bigint, month: string, statementEndCents: bigint, fileId: bigint | null) => Promise<BankReconciliationView>;
  signOff: (accountId: bigint, month: string) => Promise<BankReconciliationView>;
  /** Uploads the statement; undefined when files aren't available here. */
  upload?: (f: File) => Promise<bigint>;
};

/** Last month, YYYY-MM. */
export function lastMonth(now = new Date()): string {
  const d = new Date(now.getFullYear(), now.getMonth() - 1, 1);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}

/** Cents from a signed dollars field: a card balance owed is negative. */
function signedCents(text: string): bigint | undefined {
  const t = text.trim();
  if (/^-?\$?0(\.0{1,2})?$/.test(t)) return 0n;
  const neg = t.startsWith("-");
  const c = centsOf(neg ? t.slice(1) : t);
  return c === undefined ? undefined : neg ? -c : c;
}

export function Reconcile(p: { accounts: BankAccountView[]; canPrepare: boolean; actions: ReconcileActions; me?: string }) {
  const { t } = useT();
  const [account, setAccount] = useState(p.accounts[0]?.id.toString() ?? "");
  const [month, setMonth] = useState(lastMonth());
  const [view, setView] = useState<BankReconciliationView>();
  const [statement, setStatement] = useState("");
  const [fileId, setFileId] = useState<bigint>();
  const [error, setError] = useState<string>();
  const { load } = p.actions;

  useEffect(() => {
    if (!account || !/^\d{4}-\d{2}$/.test(month)) return;
    setError(undefined);
    load(BigInt(account), month).then(setView, (e: Error) => setError(e.message));
  }, [account, month, load]);

  async function run(f: () => Promise<BankReconciliationView>) {
    setError(undefined);
    try {
      setView(await f());
    } catch (e) {
      setError((e as Error).message);
    }
  }

  const cents = signedCents(statement);
  const signed = view?.signed_off_by !== undefined;
  return (
    <section aria-label={t("bank.reconcile")}>
      <div className="flex flex-wrap items-end gap-2">
        <select aria-label={t("bank.bankAccount")} className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
          {p.accounts.map((a) => (
            <option key={a.id.toString()} value={a.id.toString()}>
              {a.name}
            </option>
          ))}
        </select>
        <input aria-label={t("bank.month")} type="month" className={input} value={month} onChange={(e) => setMonth(e.target.value)} />
      </div>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {view && (
        <dl className="mt-3 grid max-w-md grid-cols-2 gap-1 text-sm">
          <dt className="text-slate-500">{t("bank.booksAtMonthEnd")}</dt>
          <dd className="tabular-nums">{dollars(view.book_end_cents)}</dd>
          <dt className="text-slate-500">{t("bank.linesToReview")}</dt>
          <dd>{view.lines_to_review}</dd>
          {view.statement_end_cents !== undefined && (
            <>
              <dt className="text-slate-500">{t("bank.statement")}</dt>
              <dd className="tabular-nums">{dollars(view.statement_end_cents)}</dd>
            </>
          )}
          <dt className="text-slate-500">{t("bank.status")}</dt>
          <dd>{signed ? t("bank.rec.signed", { who: view.signed_off_by ?? "" }) : view.prepared_by ? t("bank.rec.prepared", { who: view.prepared_by }) : t("bank.rec.not")}</dd>
        </dl>
      )}
      {view && !signed && p.canPrepare && (
        <form
          className="mt-3 flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (cents !== undefined) run(() => p.actions.prepare(BigInt(account), month, cents, fileId ?? null));
          }}
        >
          <input
            aria-label={t("bank.statementEndingBalance")}
            placeholder={t("bank.statementEndingBalance")}
            inputMode="decimal"
            className={input}
            value={statement}
            onChange={(e) => setStatement(e.target.value)}
          />
          {p.actions.upload && (
            <label className="text-sm">
              Statement file{" "}
              <input
                type="file"
                accept="image/*,application/pdf"
                aria-label={t("bank.statementFile")}
                onChange={async (e) => {
                  const f = e.target.files?.[0];
                  if (!f || !p.actions.upload) return;
                  try {
                    setFileId(await p.actions.upload(f));
                  } catch (err) {
                    setError((err as Error).message);
                  }
                }}
              />
            </label>
          )}
          <button type="submit" className={primary} disabled={cents === undefined}>
            {t("bank.reconcile")}
          </button>
        </form>
      )}
      {view && !signed && view.prepared_by !== undefined && view.prepared_by !== p.me && (
        <button type="button" className={`${button} mt-3`} onClick={() => run(() => p.actions.signOff(BigInt(account), month))}>
          {t("bank.rec.signOff", { month })}
        </button>
      )}
    </section>
  );
}
