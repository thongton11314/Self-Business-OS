// Vendor bills (#84; design doc module 8): vendors with terms, bills and credit
// notes with a receipt, lines by expense account and the location; someone
// else approves within their limit, which posts the bill; payments, partial
// ones too; aging. A repeated vendor invoice number warns.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Fragment, useState, type ReactNode } from "react";
import { uploadFile, type FilesApi } from "../api/files";
import { ApiFailure, ok, type Api } from "../api/organization";
import {
  AccountTypeKey,
  BillKind,
  BillStatus,
  FileKind,
  type AccountView,
  type BillAgingRow,
  type BillInputView,
  type BillView,
  type NodeView,
  type VendorView,
} from "../bindings/organization/organization";
import { money, parseMoney, today } from "../books/money";
import { button, input, primary, table, th } from "../books/style";
import { Comments } from "../search/Comments";
import { RepeatingBills } from "./RepeatingBills";

export type BillRights = { enter: boolean; approve: boolean; pay: boolean };

const STATUS: Record<BillStatus, string> = {
  [BillStatus.Draft]: "Draft",
  [BillStatus.Submitted]: "Waiting for approval",
  [BillStatus.Posted]: "Posted",
  [BillStatus.Paid]: "Paid",
  [BillStatus.Void]: "Void",
};

const errText = (e: unknown) => (e instanceof ApiFailure ? e.message : "Couldn't reach Business OS. Try again.");

export function BillsTab({ api, files, company, units, rights }: { api: Api; files?: (id: string) => FilesApi; company: NodeView; units: NodeView[]; rights: BillRights }) {
  const qc = useQueryClient();
  const entity = company.id;
  const vendors = useQuery({
    queryKey: ["list_vendors", String(entity)],
    queryFn: async () => ok(await api.list_vendors(entity)),
  });
  const bills = useQuery({
    queryKey: ["list_bills", String(entity), false],
    enabled: rights.enter || rights.pay,
    queryFn: async () => ok(await api.list_bills(entity, false)),
  });
  const waiting = useQuery({
    queryKey: ["list_bills", String(entity), true],
    enabled: rights.approve,
    queryFn: async () => ok(await api.list_bills(entity, true)),
  });
  const accounts = useQuery({
    queryKey: ["list_accounts", String(entity)],
    enabled: rights.enter || rights.pay,
    queryFn: async () => ok(await api.list_accounts(entity)),
  });
  const repeats = useQuery({
    queryKey: ["list_bill_repeats", String(entity)],
    enabled: rights.enter,
    queryFn: async () => ok(await api.list_bill_repeats(entity)),
  });
  const aging = useQuery({
    queryKey: ["bill_aging", String(entity)],
    enabled: rights.enter || rights.pay,
    queryFn: async () => ok(await api.bill_aging(entity, today())),
  });
  const refresh = () =>
    qc.invalidateQueries({
      predicate: (q) => ["list_vendors", "list_bills", "bill_aging", "list_bill_repeats"].includes(q.queryKey[0] as string),
    });
  const m = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onSettled: refresh,
  });
  const [entering, setEntering] = useState(false);
  const [error, setError] = useState<string>();
  const run = async (f: () => Promise<unknown>) => {
    setError(undefined);
    try {
      await m.mutateAsync(f);
    } catch (e) {
      setError(errText(e));
    }
  };

  return (
    <div className="space-y-6">
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {rights.approve && (waiting.data?.length ?? 0) > 0 && (
        <section aria-labelledby="bills-waiting" className="space-y-2">
          <h2 id="bills-waiting" className="text-lg font-semibold">
            Bills waiting for your approval
          </h2>
          {waiting.data!.map((b) => (
            <article key={String(b.id)} aria-label={`Bill from ${b.vendor_name}`} className="flex flex-wrap items-center gap-2 rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
              <span className="font-medium">{b.vendor_name}</span>
              <span>{b.kind === BillKind.Credit ? `credit ${money(b.total_cents)}` : money(b.total_cents)}</span>
              <span>
                {b.vendor_ref ? `#${b.vendor_ref} · ` : ""}
                {b.bill_date} · {units.find((u) => u.id === b.unit_id)?.name ?? company.name}
              </span>
              {b.duplicate_of !== undefined && <span className="text-amber-700 dark:text-amber-300">Same invoice number as bill {String(b.duplicate_of)}</span>}
              <button className={primary} onClick={() => run(async () => ok(await api.approve_bill(b.id)))}>
                Approve and post
              </button>
            </article>
          ))}
        </section>
      )}
      {rights.enter && (
        <>
          <Vendors vendors={vendors.data ?? []} onSave={(v) => run(async () => ok(await api.save_vendor({ ...v, legal_entity_id: entity })))} />
          {entering ? (
            <BillForm
              company={company}
              units={units}
              vendors={(vendors.data ?? []).filter((v) => !v.archived)}
              accounts={accounts.data ?? []}
              upload={files ? async (f) => (await uploadFile(api, files, f, entity, FileKind.Document)).fileId : undefined}
              onSave={async (b, submit) => {
                const made = ok(await api.create_bill(b));
                if (submit) ok(await api.submit_bill(made.id));
                setEntering(false);
                await refresh();
                return made;
              }}
              onCancel={() => setEntering(false)}
            />
          ) : (
            <button className={primary} onClick={() => setEntering(true)}>
              Enter a bill
            </button>
          )}
        </>
      )}
      {(rights.enter || rights.pay) && (
        <BillList
          bills={bills.data ?? []}
          accounts={accounts.data ?? []}
          rights={rights}
          onSubmit={(id) => run(async () => ok(await api.submit_bill(id)))}
          onVoid={(id) => run(async () => ok(await api.void_bill(id)))}
          onPay={(id, date, cents, account) => run(async () => ok(await api.record_bill_payment(id, date, cents, account)))}
          comments={(id) => <Comments api={api} record={`bill:${id}`} />}
        />
      )}
      {rights.enter && (
        <RepeatingBills
          company={entity}
          repeats={repeats.data ?? []}
          vendors={vendors.data ?? []}
          accounts={accounts.data ?? []}
          units={units}
          canEdit={rights.enter}
          onSave={async (r) => {
            ok(await api.save_bill_repeat(r));
            await refresh();
          }}
          onAction={(id, a) => run(async () => ok(await api.set_bill_repeat_state(id, a)))}
        />
      )}
      {(aging.data?.length ?? 0) > 0 && <Aging rows={aging.data!} />}
    </div>
  );
}

function Vendors({ vendors, onSave }: { vendors: VendorView[]; onSave: (v: VendorView) => Promise<unknown> }) {
  const [name, setName] = useState("");
  const [terms, setTerms] = useState("30");
  return (
    <section aria-labelledby="vendors" className="space-y-2">
      <h2 id="vendors" className="text-lg font-semibold">
        Vendors
      </h2>
      <ul className="text-sm">
        {vendors.map((v) => (
          <li key={String(v.id)}>
            {v.name} · {v.terms_days} days{v.archived ? " · archived" : ""}
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-end gap-2">
        <label className="text-sm">
          New vendor
          <input className={`${input} block`} value={name} maxLength={200} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="text-sm">
          Terms (days)
          <input className={`${input} block w-20`} inputMode="numeric" value={terms} onChange={(e) => setTerms(e.target.value.replace(/\D/g, ""))} />
        </label>
        <button
          className={button}
          disabled={!name.trim()}
          onClick={async () => {
            await onSave({
              name: name.trim(),
              terms_days: Number(terms || "0"),
              archived: false,
              legal_entity_id: 0n,
            });
            setName("");
          }}
        >
          Add vendor
        </button>
      </div>
    </section>
  );
}

type LineDraft = { account: string; amount: string };

export function BillForm({
  company,
  units,
  vendors,
  accounts,
  upload,
  onSave,
  onCancel,
}: {
  company: NodeView;
  units: NodeView[];
  vendors: VendorView[];
  accounts: AccountView[];
  upload?: (f: File) => Promise<bigint>;
  onSave: (b: BillInputView, submit: boolean) => Promise<BillView>;
  onCancel: () => void;
}) {
  const [vendor, setVendor] = useState(vendors[0]?.id !== undefined ? String(vendors[0].id) : "");
  const [credit, setCredit] = useState(false);
  const [ref, setRef] = useState("");
  const [date, setDate] = useState(today());
  const [unit, setUnit] = useState(String(units[0]?.id ?? company.id));
  const [lines, setLines] = useState<LineDraft[]>([{ account: "", amount: "" }]);
  const [fileId, setFileId] = useState<bigint>();
  const [warning, setWarning] = useState<string>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const expenseAccounts = accounts.filter((a) => !a.archived && (a.account_type === AccountTypeKey.Expense || a.account_type === AccountTypeKey.Asset));
  const total = lines.reduce((n, l) => n + (parseMoney(l.amount) ?? 0n), 0n);

  const save = async (submit: boolean) => {
    setError(undefined);
    if (!vendor) return setError("Pick a vendor (add one above first).");
    const parsed = lines.map((l) => ({
      account: l.account,
      cents: parseMoney(l.amount),
    }));
    if (parsed.some((l) => !l.account || l.cents === null || l.cents <= 0n)) return setError("Each line needs an account and an amount.");
    setBusy(true);
    try {
      const made = await onSave(
        {
          legal_entity_id: company.id,
          vendor_id: BigInt(vendor),
          kind: credit ? BillKind.Credit : BillKind.Bill,
          vendor_ref: ref.trim() || undefined,
          bill_date: date,
          unit_id: BigInt(unit),
          file_id: fileId,
          lines: parsed.map((l) => ({
            account_id: BigInt(l.account),
            amount_cents: l.cents!,
          })),
        },
        submit,
      );
      if (made.duplicate_of !== undefined) setWarning(`Saved. Bill ${String(made.duplicate_of)} has the same vendor invoice number; check it isn't entered twice.`);
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form aria-label="Bill" className="space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800" onSubmit={(e) => e.preventDefault()}>
      <h2 className="text-lg font-semibold">Enter a bill</h2>
      <div className="flex flex-wrap gap-3">
        <label className="text-sm">
          Vendor
          <select className={`${input} block`} value={vendor} onChange={(e) => setVendor(e.target.value)}>
            {vendors.map((v) => (
              <option key={String(v.id)} value={String(v.id)}>
                {v.name}
              </option>
            ))}
          </select>
        </label>
        <label className="text-sm">
          Vendor invoice number
          <input className={`${input} block`} value={ref} maxLength={200} onChange={(e) => setRef(e.target.value)} />
        </label>
        <label className="text-sm">
          Bill date
          <input className={`${input} block`} type="date" value={date} onChange={(e) => setDate(e.target.value)} />
        </label>
        <label className="text-sm">
          Location
          <select className={`${input} block`} value={unit} onChange={(e) => setUnit(e.target.value)}>
            {[company, ...units].map((u) => (
              <option key={String(u.id)} value={String(u.id)}>
                {u.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-1 self-end text-sm">
          <input type="checkbox" checked={credit} onChange={(e) => setCredit(e.target.checked)} /> Credit note
        </label>
      </div>
      {lines.map((l, i) => (
        <div key={i} className="flex flex-wrap gap-2">
          <select className={input} aria-label={`Account ${i + 1}`} value={l.account} onChange={(e) => setLines(lines.map((x, j) => (j === i ? { ...x, account: e.target.value } : x)))}>
            <option value="">Account</option>
            {expenseAccounts.map((a) => (
              <option key={String(a.id)} value={String(a.id)}>
                {a.code} {a.name}
              </option>
            ))}
          </select>
          <input
            className={input}
            aria-label={`Amount ${i + 1}`}
            inputMode="decimal"
            value={l.amount}
            onChange={(e) => setLines(lines.map((x, j) => (j === i ? { ...x, amount: e.target.value } : x)))}
          />
        </div>
      ))}
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <button type="button" className={button} onClick={() => setLines([...lines, { account: "", amount: "" }])}>
          Add line
        </button>
        <span>Total {money(total)}</span>
        {upload && (
          <label>
            Attach the bill{" "}
            <input
              type="file"
              accept="image/*,application/pdf"
              aria-label="Attach the bill"
              onChange={async (e) => {
                const f = e.target.files?.[0];
                if (!f) return;
                try {
                  setFileId(await upload(f));
                } catch (err) {
                  setError(errText(err));
                }
              }}
            />
          </label>
        )}
        {fileId !== undefined && <span className="text-teal-700">Attached.</span>}
      </div>
      <div className="flex gap-2">
        <button type="button" className={primary} disabled={busy} onClick={() => save(true)}>
          Save and send for approval
        </button>
        <button type="button" className={button} disabled={busy} onClick={() => save(false)}>
          Save draft
        </button>
        <button type="button" className={button} onClick={onCancel}>
          Cancel
        </button>
      </div>
      {warning && (
        <p role="status" className="text-sm text-amber-700">
          {warning}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </form>
  );
}

export function BillList({
  bills,
  accounts,
  rights,
  onSubmit,
  onVoid,
  onPay,
  comments,
}: {
  bills: BillView[];
  accounts: AccountView[];
  rights: BillRights;
  onSubmit: (id: bigint) => Promise<unknown>;
  onVoid: (id: bigint) => Promise<unknown>;
  onPay: (id: bigint, date: string, cents: bigint, account: bigint) => Promise<unknown>;
  /** The comments thread for a bill, when the screen offers one. */
  comments?: (id: bigint) => ReactNode;
}) {
  const [open, setOpen] = useState<bigint>();
  const payFrom = accounts.filter(
    (a) =>
      !a.archived &&
      (a.account_type === AccountTypeKey.Asset ||
        // A card or loan; never accounts payable itself.
        (a.account_type === AccountTypeKey.Liability && a.code !== "2000")),
  );
  const [paying, setPaying] = useState<{
    id: bigint;
    amount: string;
    account: string;
  }>();
  return (
    <section aria-labelledby="bills" className="space-y-2">
      <h2 id="bills" className="text-lg font-semibold">
        Bills
      </h2>
      {bills.length === 0 ? (
        <p className="text-sm text-slate-500">No bills yet.</p>
      ) : (
        <table className={table}>
          <thead>
            <tr>
              <th className={th}>Vendor</th>
              <th className={th}>Due</th>
              <th className={th}>Amount</th>
              <th className={th}>Owed</th>
              <th className={th}>Status</th>
              <th className={th} />
            </tr>
          </thead>
          <tbody>
            {bills.map((b) => (
              <Fragment key={String(b.id)}>
                <tr className="border-t border-slate-100 dark:border-slate-800">
                  <td>
                    {b.vendor_name}
                    {b.vendor_ref && ` #${b.vendor_ref}`}
                    {b.kind === BillKind.Credit && " (credit)"}
                    {b.duplicate_of !== undefined && <span className="ml-1 text-amber-700">duplicate number?</span>}
                  </td>
                  <td>{b.due_date}</td>
                  <td>{money(b.total_cents)}</td>
                  <td>{money(b.total_cents - b.paid_cents)}</td>
                  <td>{STATUS[b.status]}</td>
                  <td className="space-x-1 text-right">
                    {rights.enter && b.status === BillStatus.Draft && (
                      <button className={button} onClick={() => onSubmit(b.id)}>
                        Send for approval
                      </button>
                    )}
                    {rights.enter && (b.status === BillStatus.Draft || b.status === BillStatus.Submitted) && (
                      <button className={button} onClick={() => onVoid(b.id)}>
                        Void
                      </button>
                    )}
                    {rights.pay && b.status === BillStatus.Posted && (
                      <button
                        className={button}
                        onClick={() =>
                          setPaying({
                            id: b.id,
                            amount: (Number(b.total_cents - b.paid_cents) / 100).toFixed(2),
                            account: payFrom[0] ? String(payFrom[0].id) : "",
                          })
                        }
                      >
                        {b.kind === BillKind.Credit ? "Record refund" : "Record payment"}
                      </button>
                    )}
                    {comments && (
                      <button className={button} aria-expanded={open === b.id} onClick={() => setOpen(open === b.id ? undefined : b.id)}>
                        Comments
                      </button>
                    )}
                  </td>
                </tr>
                {comments && open === b.id && (
                  <tr>
                    <td colSpan={6} className="pb-3">
                      {comments(b.id)}
                    </td>
                  </tr>
                )}
              </Fragment>
            ))}
          </tbody>
        </table>
      )}
      {paying && (
        <div className="flex flex-wrap items-end gap-2 text-sm">
          <label>
            Amount
            <input className={`${input} block`} aria-label="Payment amount" value={paying.amount} onChange={(e) => setPaying({ ...paying, amount: e.target.value })} />
          </label>
          <label>
            From
            <select className={`${input} block`} value={paying.account} onChange={(e) => setPaying({ ...paying, account: e.target.value })}>
              {payFrom.map((a) => (
                <option key={String(a.id)} value={String(a.id)}>
                  {a.code} {a.name}
                </option>
              ))}
            </select>
          </label>
          <button
            className={primary}
            onClick={async () => {
              const c = parseMoney(paying.amount);
              if (c === null || c <= 0n || !paying.account) return;
              await onPay(paying.id, today(), c, BigInt(paying.account));
              setPaying(undefined);
            }}
          >
            Save payment
          </button>
          <button className={button} onClick={() => setPaying(undefined)}>
            Cancel
          </button>
        </div>
      )}
    </section>
  );
}

function Aging({ rows }: { rows: BillAgingRow[] }) {
  return (
    <section aria-labelledby="bill-aging" className="space-y-2">
      <h2 id="bill-aging" className="text-lg font-semibold">
        What we owe, by age
      </h2>
      <table className={table}>
        <thead>
          <tr>
            <th className={th}>Vendor</th>
            <th className={th}>Current</th>
            <th className={th}>1–30</th>
            <th className={th}>31–60</th>
            <th className={th}>61–90</th>
            <th className={th}>Over 90</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={String(r.vendor_id)}>
              <td>{r.vendor_name}</td>
              {[r.current_cents, r.days_1_30_cents, r.days_31_60_cents, r.days_61_90_cents, r.over_90_cents].map((c, i) => (
                <td key={i}>{money(c)}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
