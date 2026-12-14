// Check register (#302; board 30): paper checks written on a bank account.
// Recording one posts the payment at once (a bill, or an account and place);
// the bank line that clears it later matches without posting again. Voiding
// reverses the payment and reopens the bill. The canister decides who may.
import { useEffect, useState, type FormEvent } from "react";
import { BankCheckStatus, BillStatus, type AccountView, type BankAccountView, type BankCheckView, type BillView, type NewBankCheck, type NodeView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

export type CheckActions = {
  list: (accountId: bigint) => Promise<BankCheckView[]>;
  record: (c: NewBankCheck) => Promise<unknown>;
  void: (id: bigint, on: string) => Promise<unknown>;
  /** Open bills of the company, to pay by check. */
  openBills: () => Promise<BillView[]>;
};

const today = () => new Date().toISOString().slice(0, 10);

/** Dollars typed by a person ("640", "1,212.50") as cents; undefined when not a positive amount. */
export function parseCents(s: string): bigint | undefined {
  const t = s.replace(/[$,\s]/g, "");
  if (!/^\d+(\.\d{1,2})?$/.test(t)) return undefined;
  const [whole, frac = ""] = t.split(".");
  const c = BigInt(whole) * 100n + BigInt(frac.padEnd(2, "0"));
  return c > 0n ? c : undefined;
}

export function statusText(c: BankCheckView): string {
  if (c.status === BankCheckStatus.Voided) return c.voided_on ? `Voided ${c.voided_on}` : "Voided";
  if (c.status === BankCheckStatus.Cleared) return "Cleared";
  return c.stale ? "Stale, over 180 days" : "Outstanding";
}

export function Checks(p: { accounts: BankAccountView[]; ledgerAccounts: AccountView[]; units: NodeView[]; canOperate: boolean; actions: CheckActions }) {
  const [account, setAccount] = useState(p.accounts[0]?.id.toString() ?? "");
  const [checks, setChecks] = useState<BankCheckView[]>();
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string>();
  const [stamp, setStamp] = useState(0);
  const { list } = p.actions;
  useEffect(() => {
    if (!account) return;
    setError(undefined);
    list(BigInt(account)).then(setChecks, (e: Error) => setError(e.message));
  }, [account, list, stamp]);
  const reload = () => setStamp((s) => s + 1);
  const accountName = (id: bigint) => {
    const a = p.ledgerAccounts.find((x) => x.id === id);
    return a ? `${a.code} ${a.name}` : "Account";
  };
  const unitName = (id: bigint) => p.units.find((u) => u.id === id)?.name ?? "";
  const outstanding = (checks ?? []).filter((c) => c.status === BankCheckStatus.Outstanding);
  const owed = outstanding.reduce((n, c) => n + c.amount_cents, 0n);
  async function voidIt(c: BankCheckView) {
    setError(undefined);
    try {
      await p.actions.void(c.id, today());
      reload();
    } catch (e) {
      setError((e as Error).message);
    }
  }
  return (
    <section aria-label="Check register">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <select aria-label="Bank account" className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
          {p.accounts.map((a) => (
            <option key={a.id.toString()} value={a.id.toString()}>
              {a.name}
            </option>
          ))}
        </select>
        {p.canOperate && !adding && (
          <button type="button" className={button} onClick={() => setAdding(true)}>
            + Record a check
          </button>
        )}
      </div>
      <p className="mt-2 text-sm text-slate-500">Recording a check posts the payment right away. Check numbers can't repeat on one account. Voiding reverses the payment and reopens the bill.</p>
      {adding && account && (
        <CheckForm
          account={BigInt(account)}
          next={checks?.length ? checks[0].number + 1n : undefined}
          categories={p.ledgerAccounts.filter((a) => !a.archived && !a.bank)}
          units={p.units}
          actions={p.actions}
          done={(saved) => {
            setAdding(false);
            if (saved) reload();
          }}
        />
      )}
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {outstanding.length > 0 && (
        <p className="mt-2 text-sm">
          {outstanding.length} outstanding, {dollars(owed)} not yet cleared by the bank.
        </p>
      )}
      <div className="mt-3 overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="text-slate-500">
            <tr>
              {["No.", "Date", "Payee", "For", "Amount", "Status", ""].map((h, i) => (
                <th key={i} className={`py-1 pr-3 font-normal ${h === "Amount" ? "text-right" : ""}`}>
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
            {(checks ?? []).map((c) => (
              <tr key={c.id.toString()} className={c.status === BankCheckStatus.Voided ? "text-slate-500 line-through" : ""}>
                <td className="py-2 pr-3 tabular-nums">{c.number.toString()}</td>
                <td className="whitespace-nowrap py-2 pr-3">{c.issued_on}</td>
                <td className="py-2 pr-3">{c.payee}</td>
                <td className="py-2 pr-3">{c.pays.__kind__ === "Bill" ? `Bill #${c.pays.Bill}` : `${accountName(c.pays.Account.account_id)} · ${unitName(c.pays.Account.unit_id)}`}</td>
                <td className="whitespace-nowrap py-2 pr-3 text-right tabular-nums">{dollars(c.amount_cents)}</td>
                <td className={`py-2 pr-3 ${c.stale && c.status === BankCheckStatus.Outstanding ? "text-amber-700 dark:text-amber-400" : ""}`}>{statusText(c)}</td>
                <td className="py-2">
                  {p.canOperate && c.status === BankCheckStatus.Outstanding && (
                    <button type="button" className={button} aria-label={`Void check ${c.number}`} onClick={() => voidIt(c)}>
                      Void
                    </button>
                  )}
                </td>
              </tr>
            ))}
            {checks?.length === 0 && (
              <tr>
                <td colSpan={7} className="py-3 text-slate-500">
                  No checks recorded on this account.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}

function CheckForm(p: { account: bigint; next?: bigint; categories: AccountView[]; units: NodeView[]; actions: CheckActions; done: (saved: boolean) => void }) {
  const [number, setNumber] = useState(p.next?.toString() ?? "");
  const [date, setDate] = useState(today());
  const [kind, setKind] = useState<"bill" | "account">("bill");
  const [bills, setBills] = useState<BillView[]>([]);
  const [bill, setBill] = useState("");
  const [category, setCategory] = useState(p.categories[0]?.id.toString() ?? "");
  const [unit, setUnit] = useState(p.units[0]?.id.toString() ?? "");
  const [payee, setPayee] = useState("");
  const [amount, setAmount] = useState("");
  const [memo, setMemo] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const { openBills } = p.actions;
  useEffect(() => {
    openBills().then(
      (b) => setBills(b.filter((x) => x.status === BillStatus.Posted && x.total_cents > x.paid_cents)),
      () => setBills([]),
    );
  }, [openBills]);
  const picked = bills.find((b) => b.id.toString() === bill);
  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(undefined);
    const cents = parseCents(amount) ?? (kind === "bill" && picked && amount === "" ? picked.total_cents - picked.paid_cents : undefined);
    if (!/^\d+$/.test(number) || number === "0") return setError("Enter the check number.");
    if (cents === undefined) return setError("Enter the amount.");
    if (kind === "bill" && !picked) return setError("Pick the bill this check pays.");
    if (kind === "account" && (!category || !unit || !payee.trim())) return setError("Enter the payee, account and place.");
    setBusy(true);
    try {
      await p.actions.record({
        bank_account_id: p.account,
        number: BigInt(number),
        issued_on: date,
        payee: kind === "bill" ? "" : payee.trim(),
        amount_cents: cents,
        memo,
        pays: kind === "bill" ? { __kind__: "Bill", Bill: picked!.id } : { __kind__: "Account", Account: { account_id: BigInt(category), unit_id: BigInt(unit) } },
      });
      p.done(true);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <form onSubmit={submit} aria-label="Record a check" className="mt-3 grid gap-2 rounded-md border border-slate-200 p-3 sm:grid-cols-3 dark:border-slate-800">
      <label className="text-sm">
        Check number
        <input className={`${input} mt-1 block w-full`} inputMode="numeric" value={number} onChange={(e) => setNumber(e.target.value.trim())} />
      </label>
      <label className="text-sm">
        Date
        <input type="date" className={`${input} mt-1 block w-full`} value={date} onChange={(e) => setDate(e.target.value)} required />
      </label>
      <label className="text-sm">
        Pays
        <select className={`${input} mt-1 block w-full`} value={kind} onChange={(e) => setKind(e.target.value as "bill" | "account")}>
          <option value="bill">A bill</option>
          <option value="account">Something else</option>
        </select>
      </label>
      {kind === "bill" ? (
        <label className="text-sm sm:col-span-2">
          Bill
          <select className={`${input} mt-1 block w-full`} value={bill} onChange={(e) => setBill(e.target.value)}>
            <option value="">Pick a bill</option>
            {bills.map((b) => (
              <option key={b.id.toString()} value={b.id.toString()}>
                {b.vendor_name} {b.vendor_ref ? `#${b.vendor_ref}` : ""} · {dollars(b.total_cents - b.paid_cents)} due {b.due_date}
              </option>
            ))}
          </select>
        </label>
      ) : (
        <>
          <label className="text-sm">
            Payee
            <input className={`${input} mt-1 block w-full`} value={payee} onChange={(e) => setPayee(e.target.value)} />
          </label>
          <label className="text-sm">
            Account
            <select className={`${input} mt-1 block w-full`} value={category} onChange={(e) => setCategory(e.target.value)}>
              {p.categories.map((a) => (
                <option key={a.id.toString()} value={a.id.toString()}>
                  {a.code} {a.name}
                </option>
              ))}
            </select>
          </label>
          <label className="text-sm">
            Location or office
            <select className={`${input} mt-1 block w-full`} value={unit} onChange={(e) => setUnit(e.target.value)}>
              {p.units.map((u) => (
                <option key={u.id.toString()} value={u.id.toString()}>
                  {u.name}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      <label className="text-sm">
        Amount
        <input
          className={`${input} mt-1 block w-full`}
          inputMode="decimal"
          placeholder={picked ? dollars(picked.total_cents - picked.paid_cents) : ""}
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
        />
      </label>
      <label className="text-sm sm:col-span-2">
        Memo
        <input className={`${input} mt-1 block w-full`} value={memo} onChange={(e) => setMemo(e.target.value)} />
      </label>
      <div className="flex items-end gap-2">
        <button type="submit" className={primary} disabled={busy}>
          Record
        </button>
        <button type="button" className={button} onClick={() => p.done(false)}>
          Cancel
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-3 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}
