// Customers (#93; decisions 0014 and 0017 #1, mockup board 16): first name, last
// initial and visits for everyone who may see customers; managers and the owner
// open full contact details (each view is logged), look a customer up by phone or
// email, add or edit one, and export or delete on request. Consent changes are
// logged with their date and source (#186). The canister decides who may do what.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  ConsentKindKey,
  ConsentSourceKey,
  type ConsentEventView,
  type CustomerContactView,
  type CustomerExport,
  type CustomerSummaryView,
  type CustomerView,
  type NodeView,
  type SaveCustomer,
} from "../bindings/organization/organization";
import { dollars } from "./AdminPage";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

export type CustomerActions = {
  open: (id: bigint) => Promise<CustomerView>;
  contact: (id: bigint) => Promise<CustomerContactView>;
  find: (text: string) => Promise<CustomerSummaryView[]>;
  save: (c: SaveCustomer) => Promise<unknown>;
  exportData: (id: bigint) => Promise<CustomerExport>;
  erase: (id: bigint) => Promise<unknown>;
  consentHistory: (id: bigint) => Promise<ConsentEventView[]>;
  setConsent: (id: bigint, kind: ConsentKindKey, given: boolean) => Promise<unknown>;
};

const SOURCE: Record<ConsentSourceKey, string> = {
  [ConsentSourceKey.Staff]: "recorded by staff",
  [ConsentSourceKey.Booking]: "on the booking page",
  [ConsentSourceKey.StopReply]: "replied STOP",
  [ConsentSourceKey.Unsubscribe]: "unsubscribe link",
  [ConsentSourceKey.DeletedOnRequest]: "deleted on request",
};

function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export function CustomersSection({ units }: { units: NodeView[] }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const [name, setName] = useState("");
  const list = useQuery({
    queryKey: ["customers", principal, name],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.list_customers({ name: name.trim() || undefined, home_unit_id: undefined, limit: 100, offset: 0 })),
  });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: () => qc.invalidateQueries({ queryKey: ["customers"] }) });
  const actions: CustomerActions = {
    open: async (id) => ok(await api!.get_customer(id)),
    contact: async (id) => ok(await api!.open_customer_contact(id)),
    find: async (t) => ok(await api!.find_customers_by_contact(t)),
    save: (c) => m.mutateAsync(async () => ok(await api!.save_customer(c))),
    exportData: async (id) => ok(await api!.export_customer(id)),
    erase: (id) => m.mutateAsync(async () => ok(await api!.erase_customer(id))),
    consentHistory: async (id) => ok(await api!.customer_consent_history(id)),
    setConsent: (id, kind, given) => m.mutateAsync(async () => ok(await api!.set_customer_consent({ customer_id: id, kind, given }))),
  };
  if (list.error) return <p role="alert">{list.error.message}</p>;
  return <CustomersScreen customers={list.data ?? []} units={units} name={name} onName={setName} actions={actions} />;
}

export function CustomersScreen(p: { customers: CustomerSummaryView[]; units: NodeView[]; name: string; onName: (n: string) => void; actions: CustomerActions }) {
  const [found, setFound] = useState<CustomerSummaryView[]>();
  const [lookup, setLookup] = useState("");
  const [open, setOpen] = useState<bigint>();
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState<string>();
  const unitName = (id: bigint | undefined) => p.units.find((u) => u.id === id)?.name ?? "";
  const shown = found ?? p.customers;
  const find = async (e: FormEvent) => {
    e.preventDefault();
    setError(undefined);
    try {
      setFound(await p.actions.find(lookup));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-3">
        <label className="text-sm">
          First name
          <input className={`${input} ml-2`} value={p.name} onChange={(e) => (setFound(undefined), p.onName(e.target.value))} />
        </label>
        <form onSubmit={find} className="flex items-end gap-2">
          <label className="text-sm">
            Phone or email
            <input className={`${input} ml-2`} value={lookup} onChange={(e) => setLookup(e.target.value)} />
          </label>
          <button type="submit" className={button} disabled={!lookup.trim()}>
            Look up
          </button>
        </form>
        {found && (
          <button type="button" className={button} onClick={() => setFound(undefined)}>
            Show all
          </button>
        )}
        <button type="button" className={button} onClick={() => setAdding(true)}>
          Add a customer
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {adding && <CustomerForm units={p.units} onSave={async (c) => (await p.actions.save(c), setAdding(false))} onCancel={() => setAdding(false)} />}
      {shown.length === 0 ? (
        <p className="text-sm text-slate-500">No customers yet. They appear as sales come in from the point of sale, or add one by hand.</p>
      ) : (
        <table className="w-full text-sm" aria-label="Customers">
          <thead>
            <tr className="text-left text-slate-500">
              <th className="py-1">Name</th>
              <th>Home</th>
              <th className="text-right">Visits</th>
              <th className="pl-3">Last visit</th>
            </tr>
          </thead>
          <tbody>
            {shown.map((c) => (
              <tr key={c.id.toString()} className="border-t border-slate-100 dark:border-slate-800">
                <td className="py-1">
                  <button type="button" className="text-teal-700 hover:underline dark:text-teal-400" onClick={() => setOpen(c.id)}>
                    {c.first_name} {c.last_initial && `${c.last_initial}.`}
                  </button>
                </td>
                <td>{unitName(c.home_unit_id)}</td>
                <td className="text-right">{c.visits}</td>
                <td className="pl-3">{c.last_visit ?? ""}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {open !== undefined && <CustomerPanel key={open.toString()} id={open} units={p.units} actions={p.actions} onClose={() => setOpen(undefined)} />}
    </div>
  );
}

function CustomerPanel({ id, units, actions, onClose }: { id: bigint; units: NodeView[]; actions: CustomerActions; onClose: () => void }) {
  const q = useQuery({ queryKey: ["customer", id.toString()], queryFn: () => actions.open(id) });
  const [contact, setContact] = useState<CustomerContactView>();
  const [error, setError] = useState<string>();
  const [confirm, setConfirm] = useState(false);
  const [history, setHistory] = useState<ConsentEventView[]>();
  const run = async (f: () => Promise<unknown>) => {
    setError(undefined);
    try {
      await f();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const unitName = (u: bigint) => units.find((x) => x.id === u)?.name ?? "";
  const download = async () => {
    const data = await actions.exportData(id);
    const text = JSON.stringify(data, (_k, v) => (typeof v === "bigint" ? v.toString() : v), 2);
    const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = `customer-${id}.json`;
    a.click();
    URL.revokeObjectURL(url);
  };
  const s = q.data?.summary;
  return (
    <section aria-label="Customer" className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <div className="flex items-center justify-between">
        <h2 className="font-medium">{s ? `${s.first_name} ${s.last_initial && `${s.last_initial}.`}` : "Loading…"}</h2>
        <button type="button" className={button} onClick={onClose}>
          Close
        </button>
      </div>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {s && (
        <div className="mt-2 space-y-2 text-sm">
          <p>
            {s.visits} visit{s.visits === 1 ? "" : "s"}
            {s.first_visit && `, first on ${s.first_visit}`}. Reminders {s.consent_reminders ? "allowed" : "not allowed"}; marketing {s.consent_marketing ? "allowed" : "not allowed"}.
          </p>
          {!s.erased && (
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                className={button}
                onClick={() => run(async () => (await actions.setConsent(id, ConsentKindKey.Reminders, !s.consent_reminders), await q.refetch(), setHistory(undefined)))}
              >
                {s.consent_reminders ? "Stop reminders" : "Allow reminders"}
              </button>
              <button
                type="button"
                className={button}
                onClick={() => run(async () => (await actions.setConsent(id, ConsentKindKey.Marketing, !s.consent_marketing), await q.refetch(), setHistory(undefined)))}
              >
                {s.consent_marketing ? "Stop marketing" : "Allow marketing"}
              </button>
            </div>
          )}
          {history ? (
            <ul aria-label="Consent history">
              {history.length === 0 && <li className="text-slate-500">No consent recorded yet.</li>}
              {history.map((e, i) => (
                <li key={i} className="border-t border-slate-100 py-1 dark:border-slate-800">
                  {e.kind === ConsentKindKey.Marketing ? "Marketing" : "Reminders"} {e.given ? "given" : "withdrawn"} · {SOURCE[e.source]} · {when(e.at_ns)}
                </li>
              ))}
            </ul>
          ) : (
            <button type="button" className={button} onClick={() => run(async () => setHistory(await actions.consentHistory(id)))}>
              Consent history
            </button>
          )}
          {s.erased ? (
            <p className="text-slate-500">Deleted on request. Visits are kept without a name.</p>
          ) : contact ? (
            <dl className="grid grid-cols-[auto_1fr] gap-x-3">
              <dt className="text-slate-500">Name</dt>
              <dd>
                {contact.first_name} {contact.last_name}
              </dd>
              <dt className="text-slate-500">Phone</dt>
              <dd>{contact.phone ?? "None"}</dd>
              <dt className="text-slate-500">Email</dt>
              <dd>{contact.email ?? "None"}</dd>
            </dl>
          ) : (
            (s.has_phone || s.has_email) && (
              <button type="button" className={button} onClick={() => run(async () => setContact(await actions.contact(id)))}>
                Show contact details (logged)
              </button>
            )
          )}
          {!s.erased && (
            <div className="flex flex-wrap gap-2">
              <button type="button" className={button} onClick={() => run(download)}>
                Export their data
              </button>
              {confirm ? (
                <>
                  <span>Delete name and contact for good? Visits stay.</span>
                  <button type="button" className={button} onClick={() => run(async () => (await actions.erase(id), await q.refetch(), setConfirm(false)))}>
                    Yes, delete
                  </button>
                  <button type="button" className={button} onClick={() => setConfirm(false)}>
                    Keep
                  </button>
                </>
              ) : (
                <button type="button" className={button} onClick={() => setConfirm(true)}>
                  Delete on request
                </button>
              )}
            </div>
          )}
          <ul aria-label="Visits">
            {q.data!.visits.map((v, i) => (
              <li key={i} className="flex justify-between border-t border-slate-100 py-1 dark:border-slate-800">
                <span>
                  {v.day} · {unitName(v.unit_id)}
                </span>
                <span>{dollars(v.total_cents)}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

function CustomerForm({ units, onSave, onCancel }: { units: NodeView[]; onSave: (c: SaveCustomer) => Promise<unknown>; onCancel: () => void }) {
  const [f, setF] = useState({ first: "", last: "", phone: "", email: "", home: units[0]?.id.toString() ?? "", reminders: false, marketing: false });
  const [error, setError] = useState<string>();
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(undefined);
    try {
      await onSave({
        id: undefined,
        first_name: f.first,
        last_name: f.last,
        phone: f.phone.trim() || undefined,
        email: f.email.trim() || undefined,
        home_unit_id: BigInt(f.home),
        consent_reminders: f.reminders,
        consent_marketing: f.marketing,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };
  return (
    <form onSubmit={submit} aria-label="New customer" className="grid gap-2 rounded-lg border border-slate-200 p-3 text-sm sm:grid-cols-2 dark:border-slate-800">
      <label>
        First name <input required className={input} value={f.first} onChange={(e) => setF({ ...f, first: e.target.value })} />
      </label>
      <label>
        Last name <input className={input} value={f.last} onChange={(e) => setF({ ...f, last: e.target.value })} />
      </label>
      <label>
        Phone <input className={input} value={f.phone} onChange={(e) => setF({ ...f, phone: e.target.value })} />
      </label>
      <label>
        Email <input className={input} value={f.email} onChange={(e) => setF({ ...f, email: e.target.value })} />
      </label>
      <label>
        Home location{" "}
        <select className={input} value={f.home} onChange={(e) => setF({ ...f, home: e.target.value })}>
          {units.map((u) => (
            <option key={u.id.toString()} value={u.id.toString()}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      <div className="flex gap-3">
        <label>
          <input type="checkbox" checked={f.reminders} onChange={(e) => setF({ ...f, reminders: e.target.checked })} /> Reminders allowed
        </label>
        <label>
          <input type="checkbox" checked={f.marketing} onChange={(e) => setF({ ...f, marketing: e.target.checked })} /> Marketing allowed
        </label>
      </div>
      {error && (
        <p role="alert" className="text-red-700 sm:col-span-2 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="flex gap-2 sm:col-span-2">
        <button type="submit" className={button}>
          Save customer
        </button>
        <button type="button" className={button} onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  );
}
