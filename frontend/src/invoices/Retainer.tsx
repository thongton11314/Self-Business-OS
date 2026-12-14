// Retainer invoices (#301; board 29): a retainer client's monthly amount, line
// and day. A draft is prepared on that day for review; nothing is sent by itself.
import { useEffect, useState, type FormEvent } from "react";
import { InvoiceStatus, RetainerAction, RetainerState, type ClientView, type RetainerInput, type RetainerView } from "../bindings/organization/organization";
import { money, parseMoney } from "../books/money";
import { button, input, primary } from "../books/style";

export type RetainerActions = {
  load: (clientId: bigint) => Promise<RetainerView | undefined>;
  save: (clientId: bigint, r: RetainerInput) => Promise<unknown>;
  setState: (clientId: bigint, a: RetainerAction) => Promise<unknown>;
};

const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

export function monthLabel(ym: string): string {
  const [y, m] = ym.split("-").map(Number);
  return `${MONTHS[m - 1] ?? ""} ${y}`;
}

export function draftState(d: RetainerView["drafts"][number]): string {
  switch (d.status) {
    case InvoiceStatus.Draft:
      return `Prepared ${d.prepared_on}`;
    case InvoiceStatus.Sent:
      return "Sent";
    case InvoiceStatus.Paid:
      return "Sent and paid";
    default:
      return "Void";
  }
}

export function RetainerPanel({ client, canEdit, actions, onClose }: { client: ClientView; canEdit: boolean; actions: RetainerActions; onClose: () => void }) {
  const [view, setView] = useState<RetainerView>();
  const [loaded, setLoaded] = useState(false);
  const [amount, setAmount] = useState("");
  const [day, setDay] = useState("1");
  const [description, setDescription] = useState("Monthly retainer");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [stamp, setStamp] = useState(0);
  const { load } = actions;
  useEffect(() => {
    load(client.id).then(
      (v) => {
        setView(v);
        setLoaded(true);
        if (v) {
          setAmount(money(v.amount_cents).replace("$", ""));
          setDay(String(v.day));
          setDescription(v.description);
        }
      },
      (e: Error) => setError(e.message),
    );
  }, [client.id, load, stamp]);
  async function run(f: () => Promise<unknown>) {
    setError(undefined);
    setBusy(true);
    try {
      await f();
      setStamp((s) => s + 1);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }
  function submit(e: FormEvent) {
    e.preventDefault();
    const cents = parseMoney(amount);
    if (cents === null || cents <= 0n) return setError("Enter the monthly amount.");
    const d = Number(day);
    if (!Number.isInteger(d) || d < 1 || d > 31) return setError("The day is 1 to 31.");
    if (!description.trim()) return setError("Enter the line on the invoice.");
    run(() => actions.save(client.id, { amount_cents: cents, day: d, description: description.trim() }));
  }
  return (
    <section aria-label={`Retainer for ${client.name}`} className="mt-2 space-y-2 rounded-md border border-slate-200 p-3 text-sm dark:border-slate-800">
      <div className="flex items-center justify-between">
        <h3 className="font-semibold">Retainer for {client.name}</h3>
        <button type="button" className={button} onClick={onClose}>
          Close
        </button>
      </div>
      {view && (
        <p>
          {view.state === RetainerState.Active && view.next_on && <>Next draft {view.next_on}. </>}
          {view.state === RetainerState.Paused && <span className="text-amber-700 dark:text-amber-300">Paused. </span>}
          {view.state === RetainerState.Stopped && <span className="text-amber-700 dark:text-amber-300">Stopped{view.stopped_reason ? `: ${view.stopped_reason}` : ""}. </span>}
          {canEdit && view.state === RetainerState.Active && (
            <button type="button" className={button} disabled={busy} onClick={() => run(() => actions.setState(client.id, RetainerAction.Pause))}>
              Pause
            </button>
          )}
          {canEdit && view.state === RetainerState.Paused && (
            <button type="button" className={button} disabled={busy} onClick={() => run(() => actions.setState(client.id, RetainerAction.Resume))}>
              Resume
            </button>
          )}
        </p>
      )}
      {loaded && canEdit && (
        <form onSubmit={submit} className="grid gap-2 sm:grid-cols-3" aria-label="Retainer settings">
          <label>
            Monthly amount
            <input className={`${input} block w-full`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <label>
            Prepare on day
            <input className={`${input} block w-full`} inputMode="numeric" value={day} onChange={(e) => setDay(e.target.value)} />
          </label>
          <label>
            Line on the invoice
            <input className={`${input} block w-full`} maxLength={300} value={description} onChange={(e) => setDescription(e.target.value)} />
          </label>
          <div className="sm:col-span-3">
            <button type="submit" className={primary} disabled={busy}>
              {view ? "Save retainer" : "Start retainer"}
            </button>
          </div>
        </form>
      )}
      {error && (
        <p role="alert" className="text-red-700">
          {error}
        </p>
      )}
      {view && view.drafts.length > 0 && (
        <table className="w-full text-left" aria-label="Retainer drafts">
          <thead className="text-slate-500">
            <tr>
              <th className="font-normal">Month</th>
              <th className="text-right font-normal">Amount</th>
              <th className="pl-3 font-normal">State</th>
            </tr>
          </thead>
          <tbody>
            {view.drafts.map((d) => (
              <tr key={d.month}>
                <td>{monthLabel(d.month)}</td>
                <td className="text-right tabular-nums">{money(d.total_cents)}</td>
                <td className="pl-3">{draftState(d)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <p className="text-xs text-slate-500">
        Drafts are never sent by themselves: whoever handles billing reviews and presses Send. Changing the client to another kind of billing or archiving the client stops the retainer. A 29th to 31st
        falls on the last day of shorter months.
      </p>
    </section>
  );
}
