// Monthly bank reconciliation (#89; design doc "Bank review" step 4): the
// accountant agrees a month to the statement and attaches it; the finance
// controller or the owner signs it off, and the month's lines lock.
import { useEffect, useState } from "react";
import type { BankAccountView, BankReconciliationView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { centsOf } from "./BankMatch";
import { dateLocale, useT } from "../i18n";
import { Button, Field, FIELD, FileDrop, Select } from "../ui/controls";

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

/** The last 12 months, newest first, YYYY-MM: the month dropdown's choices. */
export function recentMonths(now = new Date(), count = 12): string[] {
  return Array.from({ length: count }, (_, i) => {
    const d = new Date(now.getFullYear(), now.getMonth() - i, 1);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  });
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
  const [fileName, setFileName] = useState<string>();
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
      <div className="flex flex-wrap items-end gap-3">
        <Select label={t("bank.bankAccount")} value={account} onChange={(e) => setAccount(e.target.value)}>
          {p.accounts.map((a) => (
            <option key={a.id.toString()} value={a.id.toString()}>
              {a.name}
            </option>
          ))}
        </Select>
        <Select label={t("bank.month")} value={month} onChange={(e) => setMonth(e.target.value)}>
          {recentMonths().map((m) => (
            <option key={m} value={m}>
              {new Date(Number(m.slice(0, 4)), Number(m.slice(5)) - 1, 1).toLocaleDateString(dateLocale(), { month: "long", year: "numeric" })}
            </option>
          ))}
        </Select>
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
          className="mt-4 grid max-w-xl gap-3"
          onSubmit={(e) => {
            e.preventDefault();
            if (cents !== undefined) run(() => p.actions.prepare(BigInt(account), month, cents, fileId ?? null));
          }}
        >
          <Field label={t("bank.statementEndingBalance")} className="max-w-xs">
            {(id) => <input id={id} inputMode="decimal" placeholder="$0.00" className={FIELD} value={statement} onChange={(e) => setStatement(e.target.value)} />}
          </Field>
          {p.actions.upload && (
            <FileDrop
              label={t("bank.statementFile")}
              hint={t("bank.statementFileHint")}
              accept="image/*,application/pdf"
              fileName={fileName}
              onFile={async (f) => {
                if (!p.actions.upload) return;
                try {
                  setFileId(await p.actions.upload(f));
                  setFileName(f.name);
                } catch (err) {
                  setError((err as Error).message);
                }
              }}
            />
          )}
          <div>
            <Button type="submit" variant="primary" disabledReason={cents === undefined ? t("bank.rec.needBalance") : undefined}>
              {t("bank.reconcile")}
            </Button>
          </div>
        </form>
      )}
      {view && !signed && view.prepared_by !== undefined && view.prepared_by !== p.me && (
        <Button className="mt-3" onClick={() => run(() => p.actions.signOff(BigInt(account), month))}>
          {t("bank.rec.signOff", { month })}
        </Button>
      )}
    </section>
  );
}
