// Record money in plain words (#640, decision 0084, boards 123 and 124): money
// out, money in and moves between accounts as who, how much, from where and
// what for. The canister writes the journal; "What it records" shows it, and
// "Show debits and credits" turns on the accountant's view.
import { useEffect, useState } from "react";
import { shortDate, useT } from "../i18n";
import { FIELD, PRIMARY, SECONDARY } from "../ui/controls";
import {
  AccountTypeKey,
  AskOutcome,
  RecordMoneyKind,
  type AccountView,
  type BankAccountView,
  type NodeView,
  type ReceiptDraft,
  type RecordedMoney,
  type RecordMoneyInput,
  type RecordMoneyLine,
} from "../bindings/organization/organization";
import { centsOf } from "./BankMatch";
import { dollars } from "./AdminPage";

export interface RecordActions {
  preview: (input: RecordMoneyInput) => Promise<RecordMoneyLine[]>;
  record: (input: RecordMoneyInput) => Promise<RecordedMoney>;
  /** Uploads a receipt; returns the file id. */
  upload?: (f: File) => Promise<bigint>;
  /** Reads payee, amount and date from a receipt photo, as claims do. */
  readReceipt?: (f: File, unit: bigint) => Promise<ReceiptDraft>;
}

type Via = { kind: "bank"; id: bigint } | { kind: "pocket" };
const today = () => new Date().toISOString().slice(0, 10);
/** Categories shown as chips before "Something else…". */
const CHIPS = 8;

export function RecordMoney(p: { company: bigint; accounts: BankAccountView[]; ledgerAccounts: AccountView[]; units: NodeView[]; actions: RecordActions }) {
  const { t } = useT();
  const banks = p.accounts.filter((a) => !a.archived);
  const [kind, setKind] = useState<RecordMoneyKind>(RecordMoneyKind.MoneyOut);
  const [payee, setPayee] = useState("");
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState(today());
  const [via, setVia] = useState<Via | undefined>(banks[0] ? { kind: "bank", id: banks[0].id } : undefined);
  const [to, setTo] = useState<bigint>();
  const [account, setAccount] = useState<bigint>();
  const [unit, setUnit] = useState<bigint | undefined>(p.units[0]?.id);
  const [note, setNote] = useState("");
  const [receipt, setReceipt] = useState<bigint>();
  const [readNote, setReadNote] = useState<string>();
  const [lines, setLines] = useState<RecordMoneyLine[]>([]);
  const [showDc, setShowDc] = useState(false);
  const [error, setError] = useState<string>();
  const [saved, setSaved] = useState<string>();
  const [busy, setBusy] = useState(false);

  const own = new Set(p.accounts.map((a) => a.ledger_account_id));
  const wanted = kind === RecordMoneyKind.MoneyIn ? AccountTypeKey.Revenue : AccountTypeKey.Expense;
  const categories = p.ledgerAccounts.filter((a) => !a.archived && !own.has(a.id));
  const usual = categories.filter((a) => a.account_type === wanted);
  const chips = usual.slice(0, CHIPS);
  const chosen = categories.find((a) => a.id === account);
  const cents = centsOf(amount);

  const input: RecordMoneyInput | undefined =
    cents && via && unit !== undefined && (kind === RecordMoneyKind.Move ? to !== undefined : account !== undefined)
      ? {
          legal_entity_id: p.company,
          kind,
          date,
          amount_cents: cents,
          payee: payee.trim(),
          via: via.kind === "bank" ? { __kind__: "Bank", Bank: via.id } : { __kind__: "Pocket", Pocket: null },
          account_id: kind === RecordMoneyKind.Move ? undefined : account,
          to_bank_account_id: kind === RecordMoneyKind.Move ? to : undefined,
          unit_id: unit,
          note: note.trim(),
          receipt_file_id: receipt,
        }
      : undefined;
  const key = input ? JSON.stringify(input, (_, v) => (typeof v === "bigint" ? v.toString() : v)) : "";

  useEffect(() => {
    let live = true;
    if (!input) return;
    p.actions
      .preview(input)
      .then((l) => live && setLines(l))
      .catch(() => live && setLines([]));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  function reset() {
    setPayee("");
    setAmount("");
    setNote("");
    setReceipt(undefined);
    setReadNote(undefined);
  }

  async function pickReceipt(f: File | undefined) {
    if (!f || !p.actions.upload) return;
    setError(undefined);
    try {
      setReceipt(await p.actions.upload(f));
      if (p.actions.readReceipt && unit !== undefined) {
        const d = await p.actions.readReceipt(f, unit);
        if (d.outcome === AskOutcome.Answered) {
          if (d.vendor) setPayee(d.vendor);
          if (d.amount_cents !== undefined) setAmount((Number(d.amount_cents) / 100).toFixed(2));
          if (d.spent_on) setDate(d.spent_on);
          if (d.account_id !== undefined && categories.some((a) => a.id === d.account_id)) setAccount(d.account_id);
          setReadNote(t("record.read"));
        } else {
          setReadNote(d.message || t("record.unread"));
        }
      }
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function save(e: { preventDefault(): void }) {
    e.preventDefault();
    if (!input) return;
    setBusy(true);
    setError(undefined);
    setSaved(undefined);
    try {
      const r = await p.actions.record(input);
      setSaved(r.posted ? t("record.posted") : t("record.waits"));
      reset();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  const chip = (on: boolean) =>
    `rounded-full border px-3 py-1 text-sm ${on ? "border-teal-700 bg-teal-50 font-medium text-teal-800 dark:bg-teal-950 dark:text-teal-200" : "border-slate-300 dark:border-slate-700"}`;
  const bankName = (b: BankAccountView) => (b.last4 ? `${b.name} ··${b.last4}` : b.name);
  const KINDS: [RecordMoneyKind, string][] = [
    [RecordMoneyKind.MoneyOut, t("record.out")],
    [RecordMoneyKind.MoneyIn, t("record.in")],
    [RecordMoneyKind.Move, t("record.move")],
  ];

  if (banks.length === 0) return <p className="text-sm text-slate-500">{t("bank.addABankAccount")}</p>;
  return (
    <section aria-label={t("record.title")} className="grid gap-4 lg:grid-cols-[1fr_20rem]">
      <form onSubmit={save} className="space-y-4 rounded-md border border-slate-200 p-4 dark:border-slate-800">
        <div role="group" aria-label={t("record.kind")} className="flex flex-wrap gap-1">
          {KINDS.map(([k, label]) => (
            <button
              key={k}
              type="button"
              aria-pressed={kind === k}
              className={chip(kind === k)}
              onClick={() => {
                setKind(k);
                setAccount(undefined);
                if (k !== RecordMoneyKind.MoneyOut && via?.kind === "pocket" && banks[0]) setVia({ kind: "bank", id: banks[0].id });
              }}
            >
              {label}
            </button>
          ))}
        </div>
        {readNote && (
          <p role="status" className="rounded bg-teal-50 px-3 py-2 text-sm text-teal-900 dark:bg-teal-950 dark:text-teal-100">
            {readNote}
          </p>
        )}
        <div className="grid gap-3 sm:grid-cols-3">
          {kind !== RecordMoneyKind.Move && (
            <label className="block text-sm">
              {kind === RecordMoneyKind.MoneyIn ? t("record.from") : t("record.paidTo")}
              <input className={`${FIELD} mt-1 block w-full`} value={payee} onChange={(e) => setPayee(e.target.value)} maxLength={120} />
            </label>
          )}
          <label className="block text-sm">
            {t("record.amount")}
            <input className={`${FIELD} mt-1 block w-full`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} placeholder="$0.00" required />
          </label>
          <label className="block text-sm">
            {t("record.date")}
            <input type="date" className={`${FIELD} mt-1 block w-full`} value={date} onChange={(e) => setDate(e.target.value)} required />
          </label>
        </div>
        <fieldset>
          <legend className="text-sm font-medium">{kind === RecordMoneyKind.MoneyIn ? t("record.into") : t("record.paidFrom")}</legend>
          <div className="mt-1 flex flex-wrap gap-2">
            {banks.map((b) => (
              <button
                key={b.id.toString()}
                type="button"
                aria-pressed={via?.kind === "bank" && via.id === b.id}
                className={chip(via?.kind === "bank" && via.id === b.id)}
                onClick={() => setVia({ kind: "bank", id: b.id })}
              >
                {bankName(b)}
              </button>
            ))}
            {kind === RecordMoneyKind.MoneyOut && (
              <button type="button" aria-pressed={via?.kind === "pocket"} className={chip(via?.kind === "pocket")} onClick={() => setVia({ kind: "pocket" })}>
                {t("record.pocket")}
              </button>
            )}
          </div>
        </fieldset>
        {kind === RecordMoneyKind.Move ? (
          <fieldset>
            <legend className="text-sm font-medium">{t("record.to")}</legend>
            <div className="mt-1 flex flex-wrap gap-2">
              {banks
                .filter((b) => via?.kind !== "bank" || b.id !== via.id)
                .map((b) => (
                  <button key={b.id.toString()} type="button" aria-pressed={to === b.id} className={chip(to === b.id)} onClick={() => setTo(b.id)}>
                    {bankName(b)}
                  </button>
                ))}
            </div>
          </fieldset>
        ) : (
          <fieldset>
            <legend className="text-sm font-medium">{t("record.for")}</legend>
            <div className="mt-1 flex flex-wrap gap-2">
              {chips.map((a) => (
                <button key={a.id.toString()} type="button" aria-pressed={account === a.id} className={chip(account === a.id)} onClick={() => setAccount(a.id)}>
                  {a.name}
                </button>
              ))}
              <select
                aria-label={t("record.else")}
                className={FIELD}
                value={account !== undefined && !chips.some((c) => c.id === account) ? account.toString() : ""}
                onChange={(e) => e.target.value && setAccount(BigInt(e.target.value))}
              >
                <option value="">{t("record.else")}</option>
                {categories.map((a) => (
                  <option key={a.id.toString()} value={a.id.toString()}>
                    {a.name} ({a.code})
                  </option>
                ))}
              </select>
            </div>
            {chosen && <p className="mt-1 text-sm text-slate-500">{t("record.inTheBooks", { name: chosen.name, code: chosen.code })}</p>}
          </fieldset>
        )}
        <div className="grid gap-3 sm:grid-cols-2">
          <label className="block text-sm">
            {t("record.place")}
            <select className={`${FIELD} mt-1 block w-full`} value={unit?.toString() ?? ""} onChange={(e) => setUnit(e.target.value ? BigInt(e.target.value) : undefined)}>
              {p.units.map((u) => (
                <option key={u.id.toString()} value={u.id.toString()}>
                  {u.name}
                </option>
              ))}
            </select>
          </label>
          <label className="block text-sm">
            {t("record.note")}
            <input className={`${FIELD} mt-1 block w-full`} value={note} onChange={(e) => setNote(e.target.value)} maxLength={200} />
          </label>
        </div>
        {p.actions.upload && (
          <label className="block rounded-md border border-dashed border-slate-300 p-3 text-sm dark:border-slate-700">
            <span className="font-medium">{receipt ? t("record.receiptAdded") : t("record.receipt")}</span>
            <span className="block text-slate-500">{t("record.receiptHelp")}</span>
            <input
              type="file"
              accept="image/*,application/pdf"
              capture="environment"
              className="mt-2 block text-sm"
              aria-label={t("record.receipt")}
              onChange={(e) => pickReceipt(e.target.files?.[0])}
            />
          </label>
        )}
        {error && (
          <p role="alert" className="text-sm text-red-700 dark:text-red-400">
            {error}
          </p>
        )}
        {saved && (
          <p role="status" className="text-sm text-teal-800 dark:text-teal-300">
            {saved}
          </p>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <button type="button" className={SECONDARY} disabled={!input || busy} onClick={save}>
            {t("record.saveAnother")}
          </button>
          <button type="submit" className={`${PRIMARY} w-full sm:w-auto`} disabled={!input || busy}>
            {t("record.save")}
          </button>
        </div>
      </form>
      <aside className="space-y-4">
        <div className="rounded-md border border-slate-200 p-4 text-sm dark:border-slate-800">
          <h2 className="font-medium">{t("record.arrives")}</h2>
          <p className="mt-1 text-slate-500">{t("record.arrivesHelp")}</p>
        </div>
        <div className="rounded-md border border-slate-200 p-4 text-sm dark:border-slate-800" aria-live="polite">
          <h2 className="font-medium">{t("record.records")}</h2>
          {!input || lines.length === 0 ? (
            <p className="mt-1 text-slate-500">{t("record.recordsEmpty")}</p>
          ) : (
            <table className="mt-2 w-full">
              {showDc && (
                <thead className="text-slate-500">
                  <tr>
                    <th className="text-left font-normal">{t("record.account")}</th>
                    <th className="text-right font-normal">{t("record.debit")}</th>
                    <th className="text-right font-normal">{t("record.credit")}</th>
                  </tr>
                </thead>
              )}
              <tbody>
                {lines.map((l, i) => (
                  <tr key={i}>
                    <td className="py-1">{l.label}</td>
                    {showDc ? (
                      <>
                        <td className="py-1 text-right tabular-nums">{l.cents > 0n ? dollars(l.cents) : ""}</td>
                        <td className="py-1 text-right tabular-nums">{l.cents < 0n ? dollars(-l.cents) : ""}</td>
                      </>
                    ) : (
                      <td className="py-1 text-right tabular-nums">{l.cents < 0n ? `−${dollars(-l.cents)}` : dollars(l.cents)}</td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <label className="mt-2 flex items-center gap-2 text-slate-500">
            <input type="checkbox" checked={showDc} onChange={(e) => setShowDc(e.target.checked)} />
            {t("record.showDc")}
          </label>
          {date && <p className="mt-1 text-xs text-slate-500">{t("record.dated", { date: shortDate(date) })}</p>}
        </div>
      </aside>
    </section>
  );
}
