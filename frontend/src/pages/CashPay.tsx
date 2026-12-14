// Cash or split pay (#278; decision 0014, mockup board 21). The owner or HR
// sets how each person is paid; a change waits 24 hours and the person is told.
// After a payroll is posted, each cash part is a receipt the person signs on
// their phone, or the owner records a paper signature.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { CashReceiptStatus, PayMethod, type CashReceiptView, type PersonPayMethodView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { shortDate } from "./PayrollPage";

const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const input = "rounded-md border border-slate-300 bg-white px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";

export function methodText(m: PayMethod, cash: bigint): string {
  if (m === PayMethod.Cash) return "Cash";
  if (m === PayMethod.Split) return `${dollars(cash)} cash, rest by deposit`;
  return "Direct deposit";
}

const when = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleString("en-US", { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

/** Cents typed as "200" or "150.50"; undefined when not a positive amount up to $10,000. */
export function cashCents(text: string): bigint | undefined {
  const t = text.trim();
  if (!/^\d{1,5}(\.\d{1,2})?$/.test(t)) return undefined;
  const c = BigInt(Math.round(Number(t) * 100));
  return c > 0n && c <= 1_000_000n ? c : undefined;
}

function MethodRow({ m, onSet, onCancel }: { m: PersonPayMethodView; onSet: (method: PayMethod, cash: bigint) => Promise<unknown>; onCancel: () => Promise<unknown> }) {
  const [editing, setEditing] = useState(false);
  const [method, setMethod] = useState<PayMethod>(m.method);
  const [cash, setCash] = useState(m.cash_cents > 0n ? (Number(m.cash_cents) / 100).toFixed(2) : "");
  const [error, setError] = useState<string>();
  const cents = method === PayMethod.Split ? cashCents(cash) : 0n;
  const save = useMutation({
    mutationFn: () => onSet(method, cents!),
    onSuccess: () => {
      setEditing(false);
      setError(undefined);
    },
    onError: (e) => setError(e.message),
  });
  const cancel = useMutation({ mutationFn: onCancel, onError: (e) => setError(e.message) });
  return (
    <li className="space-y-1 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <span className="w-40 font-medium">{m.person_name}</span>
        <span>{methodText(m.method, m.cash_cents)}</span>
        {m.pending && (
          <span className="rounded bg-amber-100 px-1 text-xs text-amber-900">
            Changes to {methodText(m.pending.method, m.pending.cash_cents).toLowerCase()} on {when(m.pending.effective_ns)}
          </span>
        )}
        {!editing && (
          <button type="button" className={button} onClick={() => setEditing(true)} aria-label={`Change how ${m.person_name} is paid`}>
            Change
          </button>
        )}
        {m.pending && (
          <button type="button" className={button} disabled={cancel.isPending} onClick={() => cancel.mutate()} aria-label={`Cancel the change for ${m.person_name}`}>
            Cancel change
          </button>
        )}
      </div>
      {editing && (
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate();
          }}
        >
          <label className="flex flex-col">
            Paid by
            <select className={input} value={method} onChange={(e) => setMethod(e.target.value as PayMethod)}>
              <option value={PayMethod.Deposit}>Direct deposit</option>
              <option value={PayMethod.Cash}>Cash</option>
              <option value={PayMethod.Split}>Split</option>
            </select>
          </label>
          {method === PayMethod.Split && (
            <label className="flex flex-col">
              Cash each payroll ($)
              <input className={`${input} w-28`} inputMode="decimal" value={cash} onChange={(e) => setCash(e.target.value)} />
            </label>
          )}
          <button type="submit" className={button} disabled={cents === undefined || save.isPending}>
            Save
          </button>
          <button type="button" className={button} onClick={() => setEditing(false)}>
            Close
          </button>
        </form>
      )}
      {error && (
        <p role="alert" className="text-red-700">
          {error}
        </p>
      )}
    </li>
  );
}

/** How each person is paid, for the owner and HR managers. */
export function PayMethodsScreen({
  methods,
  onSet,
  onCancel,
}: {
  methods: PersonPayMethodView[];
  onSet: (person: bigint, m: PayMethod, cash: bigint) => Promise<unknown>;
  onCancel: (person: bigint) => Promise<unknown>;
}) {
  return (
    <section aria-label="How people are paid" className="space-y-2">
      <h3 className="font-semibold">How people are paid</h3>
      {methods.length === 0 ? (
        <p className="text-sm text-slate-500">No one works at this company yet.</p>
      ) : (
        <ul className="space-y-2">
          {methods.map((m) => (
            <MethodRow key={m.person_id.toString()} m={m} onSet={(method, cash) => onSet(m.person_id, method, cash)} onCancel={() => onCancel(m.person_id)} />
          ))}
        </ul>
      )}
      <p className="text-xs text-slate-500">
        Every dollar still runs through payroll, so taxes are withheld. A change applies after 24 hours and the person is told. The cash part is handed over from the location&apos;s safe and signed
        for.
      </p>
    </section>
  );
}

export function PayMethods({ company }: { company: bigint }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["pay_methods", principal, company.toString()];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.pay_methods(company)) });
  const refresh = () => qc.invalidateQueries({ queryKey: key });
  if (q.error)
    return (
      <p role="alert" className="text-sm text-red-700">
        {q.error.message}
      </p>
    );
  if (!q.data) return null;
  return (
    <PayMethodsScreen
      methods={q.data}
      onSet={async (person_id, method, cash_cents) => {
        ok(await api!.set_pay_method({ company_id: company, person_id, method, cash_cents }));
        await refresh();
      }}
      onCancel={async (person) => {
        ok(await api!.cancel_pay_method(company, person));
        await refresh();
      }}
    />
  );
}

const STATUS_TEXT: Record<CashReceiptStatus, string> = {
  [CashReceiptStatus.Pending]: "Waiting for a signature",
  [CashReceiptStatus.Signed]: "Signed",
  [CashReceiptStatus.Void]: "Void",
};

/** Receipts with an action per row: the person signs, or the owner records paper. */
export function CashReceiptList({
  receipts,
  showName,
  onSign,
  onPaper,
}: {
  receipts: CashReceiptView[];
  showName?: boolean;
  onSign?: (id: bigint) => Promise<unknown>;
  onPaper?: (id: bigint) => Promise<unknown>;
}) {
  const [error, setError] = useState<string>();
  const act = useMutation({
    mutationFn: ({ id, paper }: { id: bigint; paper: boolean }) => (paper ? onPaper!(id) : onSign!(id)),
    onError: (e) => setError(e.message),
  });
  return (
    <div className="space-y-1">
      <ul className="space-y-1 text-sm">
        {receipts.map((r) => (
          <li key={r.id.toString()} className="flex flex-wrap items-center gap-2">
            <span className="font-medium">{dollars(r.amount_cents)}</span>
            {showName && <span>{r.person_name}</span>}
            <span className="text-slate-500">
              {r.company_name}
              {r.location_name ? `, ${r.location_name}` : ""} · paid {r.pay_date ? shortDate(r.pay_date) : "-"}
            </span>
            <span className={r.status === CashReceiptStatus.Pending ? "text-amber-800" : "text-slate-500"}>
              {STATUS_TEXT[r.status]}
              {r.status === CashReceiptStatus.Signed && r.on_paper ? " on paper" : ""}
              {r.status === CashReceiptStatus.Void && r.void_reason ? ` (${r.void_reason})` : ""}
            </span>
            {r.status === CashReceiptStatus.Pending && onSign && (
              <button type="button" className={button} disabled={act.isPending} onClick={() => act.mutate({ id: r.id, paper: false })}>
                I received this cash
              </button>
            )}
            {r.status === CashReceiptStatus.Pending && onPaper && (
              <button type="button" className={button} disabled={act.isPending} onClick={() => act.mutate({ id: r.id, paper: true })} aria-label={`${r.person_name} signed on paper`}>
                Signed on paper
              </button>
            )}
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

/** "Cash pay" in My pay: only when the person has receipts. */
export function MyCashReceipts() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["my_cash_receipts", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.my_cash_receipts()) });
  if (!q.data || q.data.length === 0) return null;
  return (
    <div className="space-y-1">
      <h3 className="font-semibold">Cash pay</h3>
      <CashReceiptList
        receipts={q.data}
        onSign={async (id) => {
          ok(await api!.sign_cash_receipt(id));
          await qc.invalidateQueries({ queryKey: key });
        }}
      />
      <p className="text-xs text-slate-500">Sign only once you have the cash in hand.</p>
    </div>
  );
}

/** A posted period's cash receipts, for the owner and HR. */
export function PeriodCashReceipts({ company, start, canApprove }: { company: bigint; start: string; canApprove: boolean }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["cash_receipts", principal, company.toString(), start];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.cash_receipts(company, start)) });
  if (!q.data || q.data.length === 0) return null;
  const waiting = q.data.filter((r) => r.status === CashReceiptStatus.Pending).length;
  return (
    <section aria-label="Cash pay receipts" className="space-y-1">
      <h3 className="font-semibold">Cash pay receipts</h3>
      <p className="text-sm">{waiting === 0 ? "Everyone has signed." : `${waiting} waiting for a signature.`}</p>
      <CashReceiptList
        receipts={q.data}
        showName
        onPaper={
          canApprove
            ? async (id) => {
                ok(await api!.sign_cash_receipt_on_paper(id));
                await qc.invalidateQueries({ queryKey: key });
              }
            : undefined
        }
      />
    </section>
  );
}
