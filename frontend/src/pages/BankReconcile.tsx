// Monthly bank reconciliation (#89; design doc "Bank review" step 4): the
// accountant agrees a month to the statement and attaches it; the finance
// controller or the owner signs it off, and the month's lines lock.
import { useEffect, useState } from "react";
import type { BankAccountView, BankReconcileWorkView, BankReconciliationView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { centsOf } from "./BankMatch";
import { AppLink } from "../nav/AppLink";
import { dateLocale, shortDate, useT } from "../i18n";
import { signed as signedMoney } from "./BankPage";
import { Button, Field, FIELD, FileDrop, Select } from "../ui/controls";

export type ReconcileActions = {
  load: (accountId: bigint, month: string) => Promise<BankReconciliationView>;
  prepare: (accountId: bigint, month: string, statementEndCents: bigint, fileId: bigint | null) => Promise<BankReconciliationView>;
  signOff: (accountId: bigint, month: string) => Promise<BankReconciliationView>;
  /** Uploads the statement; undefined when files aren't available here. */
  upload?: (f: File) => Promise<bigint>;
  /** The tick list, reasons and changes since the last sign-off (#641). */
  work?: (accountId: bigint, month: string) => Promise<BankReconcileWorkView>;
  tick?: (accountId: bigint, month: string, journalId: bigint, on: boolean) => Promise<BankReconcileWorkView>;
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
  const [work, setWork] = useState<BankReconcileWorkView>();
  const { load, work: loadWork } = p.actions;

  useEffect(() => {
    if (!account || !/^\d{4}-\d{2}$/.test(month)) return;
    let live = true;
    load(BigInt(account), month).then(
      (v) => live && setView(v),
      (e: Error) => live && setError(e.message),
    );
    loadWork?.(BigInt(account), month).then(
      (w) => live && setWork(w),
      () => live && setWork(undefined),
    );
    return () => {
      live = false;
    };
  }, [account, month, load, loadWork]);

  async function run(f: () => Promise<BankReconciliationView>) {
    setError(undefined);
    try {
      setView(await f());
      if (loadWork) setWork(await loadWork(BigInt(account), month));
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function tick(journalId: bigint, on: boolean) {
    if (!p.actions.tick) return;
    setError(undefined);
    try {
      const w = await p.actions.tick(BigInt(account), month, journalId, on);
      setWork(w);
      setView(w.month);
    } catch (e) {
      setError((e as Error).message);
    }
  }

  const cents = signedCents(statement);
  const signed = view?.signed_off_by !== undefined;
  const statementCents = cents ?? view?.statement_end_cents;
  const cleared = view ? view.book_end_cents - (view.outstanding_cents ?? 0n) : undefined;
  const difference = statementCents !== undefined && cleared !== undefined ? statementCents - cleared : undefined;
  const waiting = work?.items.filter((i) => !i.by_line && !i.ticked) ?? [];
  const monthName = new Date(Number(month.slice(0, 4)), Number(month.slice(5)) - 1, 1).toLocaleDateString(dateLocale(), { month: "long" });
  const card = "rounded-md border border-slate-200 p-3 dark:border-slate-800";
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
      {view && work && (
        <div className="mt-3 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <div className={card}>
            <p className="text-sm text-slate-500">{t("rec.statementSays")}</p>
            <p className="text-2xl font-semibold tabular-nums">{statementCents !== undefined ? dollars(statementCents) : "—"}</p>
          </div>
          <div className={card}>
            <p className="text-sm text-slate-500">{t("rec.booksCleared")}</p>
            <p className="text-2xl font-semibold tabular-nums">{cleared !== undefined ? dollars(cleared) : "—"}</p>
          </div>
          <div className={card}>
            <p className="text-sm text-slate-500">{t("rec.notYet")}</p>
            <p className="text-2xl font-semibold tabular-nums">{waiting.length}</p>
            {waiting.length > 0 && <p className="text-sm text-slate-500">{dollars(view.outstanding_cents ?? 0n)}</p>}
          </div>
          <div className={`${card} ${difference !== undefined && difference !== 0n ? "border-amber-500" : ""}`} aria-live="polite">
            <p className="text-sm text-slate-500">{t("rec.difference")}</p>
            <p className={`text-2xl font-semibold tabular-nums ${difference !== undefined && difference !== 0n ? "text-amber-700 dark:text-amber-400" : "text-teal-700 dark:text-teal-400"}`}>
              {difference !== undefined ? dollars(difference) : "—"}
            </p>
            <p className="text-sm text-slate-500">{difference === 0n ? t("rec.agrees") : t("rec.mustReach")}</p>
          </div>
        </div>
      )}
      {view && work && (
        <div className="mt-4 grid gap-4 lg:grid-cols-[1fr_22rem]">
          <div className={card}>
            <div className="flex flex-wrap items-baseline justify-between gap-2">
              <h3 className="font-medium">{t("rec.tickTitle")}</h3>
              <p className="text-sm text-slate-500">{t("rec.ticked", { n: work.items.length - waiting.length, total: work.items.length })}</p>
            </div>
            <table className="mt-2 w-full text-sm">
              <thead className="text-slate-500">
                <tr>
                  <th className="w-8 font-normal">
                    <span className="sr-only">{t("rec.onStatement")}</span>
                  </th>
                  <th className="py-1 text-left font-normal">{t("bank.col.date")}</th>
                  <th className="py-1 text-left font-normal">{t("rec.what")}</th>
                  <th className="py-1 text-right font-normal">{t("bank.col.amount")}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
                {work.items.map((i) => (
                  <tr key={i.journal_id.toString()}>
                    <td className="py-1.5">
                      <input
                        type="checkbox"
                        aria-label={`${t("rec.onStatement")}: ${i.label}`}
                        checked={i.by_line || i.ticked}
                        disabled={i.by_line || signed || !p.canPrepare || !p.actions.tick}
                        onChange={(e) => tick(i.journal_id, e.target.checked)}
                      />
                    </td>
                    <td className="whitespace-nowrap py-1.5 pr-3">{shortDate(i.date)}</td>
                    <td className="py-1.5 pr-3">{i.check_number !== undefined ? t("rec.check", { n: i.check_number.toString(), label: i.label }) : i.label}</td>
                    <td className="whitespace-nowrap py-1.5 text-right tabular-nums">{signedMoney(i.amount_cents)}</td>
                  </tr>
                ))}
                {work.items.length === 0 && (
                  <tr>
                    <td colSpan={4} className="py-3 text-slate-500">
                      {t("rec.noItems")}
                    </td>
                  </tr>
                )}
              </tbody>
            </table>
            <p className="mt-2 text-sm text-slate-500">{t("rec.tickHelp")}</p>
          </div>
          <div className="space-y-4">
            {difference !== undefined && difference !== 0n && (
              <div className={card}>
                <h3 className="font-medium">{t("rec.why", { amount: dollars(difference < 0n ? -difference : difference) })}</h3>
                <ul className="mt-2 space-y-2 text-sm">
                  {work.reasons.map((r, n) => (
                    <li key={n} className="rounded bg-amber-50 p-2 dark:bg-amber-950">
                      {r.__kind__ === "NotInBooks" ? (
                        <>
                          <strong>{t("rec.notInBooks")}</strong> {shortDate(r.NotInBooks.date)}, {r.NotInBooks.description}, {signedMoney(r.NotInBooks.amount_cents)}.{" "}
                          <AppLink className="text-teal-700 underline dark:text-teal-400" path="/bank?tab=inbox">
                            {t("rec.fixInInbox")}
                          </AppLink>
                        </>
                      ) : (
                        <>
                          <strong>{t("rec.differs")}</strong>{" "}
                          {t("rec.differsText", { date: shortDate(r.AmountDiffers.date), bank: dollars(r.AmountDiffers.line_cents), books: dollars(r.AmountDiffers.book_cents) })}{" "}
                          <AppLink className="text-teal-700 underline dark:text-teal-400" path="/bank?tab=inbox">
                            {t("rec.openIt")}
                          </AppLink>
                        </>
                      )}
                    </li>
                  ))}
                  {work.reasons.length === 0 && <li className="text-slate-500">{t("rec.noReasons")}</li>}
                </ul>
              </div>
            )}
            {work.previous && (
              <div className={card}>
                <h3 className="font-medium">
                  {t("rec.changedSince", { month: new Date(Number(work.previous.slice(0, 4)), Number(work.previous.slice(5)) - 1, 1).toLocaleDateString(dateLocale(), { month: "long" }) })}
                </h3>
                <ul className="mt-2 space-y-2 text-sm">
                  {work.changes.map((c) => (
                    <li key={c.journal_id.toString()}>
                      <p>{t("rec.changeLine", { label: c.label, date: shortDate(c.date), amount: signedMoney(c.amount_cents) })}</p>
                      <p className="text-slate-500">
                        {c.who} · {new Date(Number(c.at_ns / 1_000_000n)).toLocaleString(dateLocale())}
                      </p>
                    </li>
                  ))}
                  {work.changes.length === 0 && <li className="text-slate-500">{t("rec.nothingChanged")}</li>}
                </ul>
                <p className="mt-2 text-xs text-slate-500">{t("rec.fromAudit")}</p>
              </div>
            )}
          </div>
        </div>
      )}
      {view && !work && (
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
            <Button type="submit" variant="primary" disabledReason={cents === undefined ? t("bank.rec.needBalance") : work && difference !== 0n ? t("rec.mustReach") : undefined}>
              {t("bank.reconcile")}
            </Button>
          </div>
        </form>
      )}
      {view && !signed && view.prepared_by !== undefined && view.prepared_by !== p.me && (
        <Button className="mt-3" onClick={() => run(() => p.actions.signOff(BigInt(account), month))}>
          {work ? t("rec.signOffMonth", { month: monthName }) : t("bank.rec.signOff", { month })}
        </Button>
      )}
    </section>
  );
}
