// Business-client invoices (#86): clients, drafts, send with a private link,
// payments, credits (over $500 waits for the owner), reminders, aging, and a
// print view that saves as a PDF.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { peekDraft, PREPARED, takeDraft } from "../assistant/drafts";
import { useState, type ReactNode } from "react";
import type { FilesApi } from "../api/files";
import { ApiFailure, ok, type Api } from "../api/organization";
import { Attachments } from "../shares/Attachments";
import {
  BillingMethod,
  CreditOutcome,
  CreditStatus,
  InvoiceDelivery,
  InvoiceStatus,
  RecordKind,
  type ClientView,
  type InvoiceDraft,
  type InvoiceLineInput,
  type InvoiceView,
  type NodeView,
} from "../bindings/organization/organization";
import { money, parseMoney, today } from "../books/money";
import { button, input, primary, table, th } from "../books/style";
import { daysBetween, lineAmount, parseQty, qtyText } from "./math";
import { RetainerPanel, type RetainerActions } from "./Retainer";
import { JobSitesPanel, type JobSiteActions } from "./JobSites";
import { dateLocale, formatDate, getLang, translate, useT, type MessageKey, shortDate } from "../i18n";
import { withRequestKey } from "../api/requestKey";
import { StatusChip } from "../ui/StatusChip";
import { SidePanel } from "../ui/SidePanel";
import { PHONE, useMedia } from "../ui/useMedia";

export type Rights = { work: boolean; approveCredits: boolean };

type Props = {
  api: Api;
  /** The files canister as the signed-in person, for attachment downloads. */
  files?: (id: string) => FilesApi;
  principal: string | undefined;
  company: NodeView;
  units: NodeView[];
  rights: Rights;
};

const STATUS_LABEL: Record<InvoiceStatus, MessageKey> = {
  [InvoiceStatus.Draft]: "bill.status.draft",
  [InvoiceStatus.Sent]: "bill.status.sent",
  [InvoiceStatus.Paid]: "bill.status.paid",
  [InvoiceStatus.Void]: "bill.status.void",
};

function errText(e: unknown): string {
  return e instanceof ApiFailure ? e.message : translate(getLang(), "bill.unreachable");
}

/** Overdue: sent, unpaid and past its due date. */
export function isOverdue(inv: InvoiceView, on: string): boolean {
  return inv.status === InvoiceStatus.Sent && !!inv.due_date && daysBetween(inv.due_date, on) > 0;
}

/** Link views the canister returns (#212). */
const MAX_VIEWS = 20;
const dateOf = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleDateString(dateLocale());

type Show = "open" | "drafts" | "paid" | "all" | "byClient";
type Due = "overdue" | "week" | "later";
const SHOWS: [Show, MessageKey][] = [
  ["open", "inv.show.open"],
  ["drafts", "inv.show.drafts"],
  ["paid", "inv.show.paid"],
  ["all", "bill.all"],
  ["byClient", "inv.show.byClient"],
];
const DUE: Record<Due, MessageKey> = { overdue: "inv.group.overdue", week: "inv.group.week", later: "inv.group.later" };

/** Open: sent and something still owed. */
const isOpen = (i: InvoiceView) => i.status === InvoiceStatus.Sent && i.balance_cents > 0n;

/** Overdue, due in the next 7 days, or later (board 148). An open invoice without a due date is Later. */
export function dueGroup(inv: Pick<InvoiceView, "due_date">, on: string): Due {
  if (!inv.due_date) return "later";
  const days = daysBetween(on, inv.due_date);
  return days < 0 ? "overdue" : days <= 7 ? "week" : "later";
}

/** The tiles above the list: overdue, due soon, drafts not sent, and payments received this month. */
export function invoiceTiles(invoices: readonly InvoiceView[], on: string) {
  const sum = (l: InvoiceView[]) => l.reduce((n, i) => n + i.balance_cents, 0n);
  const open = invoices.filter(isOpen);
  const overdue = open.filter((i) => dueGroup(i, on) === "overdue");
  const week = open.filter((i) => dueGroup(i, on) === "week");
  const drafts = invoices.filter((i) => i.status === InvoiceStatus.Draft);
  const month = on.slice(0, 7);
  const paidNow = invoices.flatMap((i) => i.payments.filter((p) => p.paid_on.slice(0, 7) === month).map(() => i.id));
  return {
    overdue: { cents: sum(overdue), count: overdue.length },
    week: { cents: sum(week), count: week.length },
    drafts: { cents: drafts.reduce((n, i) => n + i.total_cents, 0n), count: drafts.length },
    paid: {
      cents: invoices.reduce((n, i) => n + i.payments.filter((p) => p.paid_on.slice(0, 7) === month).reduce((m, p) => m + p.amount_cents, 0n), 0n),
      count: new Set(paidNow).size,
    },
  };
}

/** An invoice's status as a chip: how late, opened or not, paid. */
export function invoiceChip(inv: InvoiceView, on: string, t: ReturnType<typeof useT>["t"]) {
  if (isOpen(inv) && inv.due_date) {
    const days = daysBetween(on, inv.due_date);
    if (days < 0) return <StatusChip tone="bad">{t("bill.chip.late", { days: -days })}</StatusChip>;
  }
  if (inv.status === InvoiceStatus.Sent) {
    if (inv.link_views_ns.length > 0)
      return <StatusChip tone="wait">{t("inv.chip.opened", { date: shortDate(new Date(Number(inv.link_views_ns[0] / 1_000_000n)).toISOString().slice(0, 10)) })}</StatusChip>;
    if (inv.has_link) return <StatusChip>{t("inv.chip.notOpened")}</StatusChip>;
  }
  const tone = inv.status === InvoiceStatus.Paid ? "good" : "neutral";
  return <StatusChip tone={tone}>{t(STATUS_LABEL[inv.status])}</StatusChip>;
}

export function InvoicesTab({
  api,
  files,
  principal,
  company,
  rights,
  header,
  onClients,
}: Props & {
  /** The page's title row; the invoice buttons are added to its end. */
  header?: (actions: ReactNode) => ReactNode;
  /** Opens Sales › Clients. */
  onClients?: () => void;
}) {
  const { t, tn } = useT();
  const phone = useMedia(PHONE);
  const qc = useQueryClient();
  const entity = company.id;
  const key = (k: string, ...rest: unknown[]) => [k, principal, String(entity), ...rest.map(String)];
  const [show, setShow] = useState<Show>("open");
  const [focus, setFocus] = useState<Due>();
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<bigint | undefined>();
  // A draft from Ask (#106) for this company opens the draft form once.
  const [aiDraft] = useState(() => (peekDraft("Invoice")?.Invoice.company_id === entity ? takeDraft("Invoice")?.Invoice.draft : undefined));
  const [drafting, setDrafting] = useState(!!aiDraft);
  const [fromTime, setFromTime] = useState(false);
  const on = today();

  const clients = useQuery({ queryKey: key("clients"), queryFn: async () => ok(await api.list_clients(entity)) });
  const invoices = useQuery({
    queryKey: key("invoices", ""),
    queryFn: async () => ok(await api.list_invoices({ legal_entity_id: entity, status: undefined, before_id: undefined, limit: 100 })),
  });
  const aging = useQuery({ queryKey: key("aging", on), queryFn: async () => ok(await api.invoice_aging(entity, on)) });
  const refresh = () => {
    for (const k of ["clients", "invoices", "aging", "invoice"]) qc.invalidateQueries({ queryKey: [k] });
  };
  const all = invoices.data ?? [];
  const current = all.find((i) => i.id === selected);
  const waiting = all.flatMap((i) => i.credits.filter((c) => c.status === CreditStatus.WaitingOwner).map((c) => ({ inv: i, credit: c })));
  const top = invoiceTiles(all, on);
  const q = search.trim().toLowerCase();
  const shown = all
    .filter((i) => (show === "open" ? isOpen(i) : show === "drafts" ? i.status === InvoiceStatus.Draft : show === "paid" ? i.status === InvoiceStatus.Paid : true))
    .filter((i) => !q || i.client_name.toLowerCase().includes(q) || (i.number !== undefined && `#${i.number}`.includes(q.replace(/^#?/, "#"))))
    .filter((i) => show !== "open" || !focus || dueGroup(i, on) === focus)
    .sort((a, b) => (show === "open" ? ((a.due_date ?? "9999") < (b.due_date ?? "9999") ? -1 : 1) : 0));
  const groups: [Due | undefined, InvoiceView[]][] =
    show === "open"
      ? (["overdue", "week", "later"] as Due[]).map((g) => [g, shown.filter((i) => dueGroup(i, on) === g)] as [Due, InvoiceView[]]).filter(([, l]) => l.length > 0)
      : [[undefined, shown]];
  const pick = (s: Show, g?: Due) => {
    setShow(s);
    setFocus(g);
  };
  const tile = (label: string, value: string, sub: string, tone: string, active: boolean, onClick: () => void) => (
    <button type="button" onClick={onClick} aria-pressed={active} className={`min-w-40 flex-1 rounded-xl sm:min-w-0 border p-3 text-left ${tone} ${active ? "ring-2 ring-teal-600" : ""}`}>
      <span className="block text-xs text-slate-600 dark:text-slate-300">{label}</span>
      <span className="block text-xl font-bold tabular-nums">{value}</span>
      <span className="block text-xs text-slate-600 dark:text-slate-300">{sub}</span>
    </button>
  );
  const actions = (
    <>
      {onClients && (
        <button className={button} onClick={onClients}>
          {t("bill.clients")}
        </button>
      )}
      {rights.work && (
        <>
          <button className={button} disabled={!hourlyClients(clients.data ?? []).length} onClick={() => setFromTime(true)}>
            {t("bill.fromApprovedTime")}
          </button>
          <button className={primary} disabled={!clients.data?.some((c) => !c.archived)} onClick={() => setDrafting(true)}>
            {t("inv.newInvoicePlus")}
          </button>
        </>
      )}
    </>
  );

  return (
    <div className="space-y-4">
      {header ? header(actions) : <div className="flex flex-wrap justify-end gap-2 print:hidden">{actions}</div>}
      {rights.approveCredits && waiting.length > 0 && <CreditApprovals api={api} items={waiting} onDone={refresh} />}
      {rights.work && clients.data?.length === 0 && (
        <p className="text-sm text-slate-500 print:hidden">
          {t("inv.addClientFirst")}{" "}
          {onClients && (
            <button className="text-teal-700 underline" onClick={onClients}>
              {t("bill.addClient")}
            </button>
          )}
        </p>
      )}
      <div className={`print:hidden ${phone ? "-mx-1 flex gap-3 overflow-x-auto px-1 pb-1" : "grid grid-cols-2 gap-3 lg:grid-cols-4"}`} role="group" aria-label={t("inv.summary")}>
        {tile(
          t("inv.group.overdue"),
          money(top.overdue.cents),
          top.overdue.count ? tn("inv.tile.count", top.overdue.count) : t("bill.tile.none"),
          "border-rose-200 bg-rose-50 dark:border-rose-900 dark:bg-rose-950",
          show === "open" && focus === "overdue",
          () => pick("open", focus === "overdue" ? undefined : "overdue"),
        )}
        {tile(
          t("inv.group.week"),
          money(top.week.cents),
          top.week.count ? tn("inv.tile.count", top.week.count) : t("bill.tile.none"),
          "border-amber-200 bg-amber-50 dark:border-amber-900 dark:bg-amber-950",
          show === "open" && focus === "week",
          () => pick("open", focus === "week" ? undefined : "week"),
        )}
        {tile(t("inv.tile.drafts"), String(top.drafts.count), money(top.drafts.cents), "border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900", show === "drafts", () => pick("drafts"))}
        {tile(t("inv.tile.paidThisMonth"), money(top.paid.cents), tn("inv.tile.count", top.paid.count), "border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900", show === "paid", () =>
          pick("paid"),
        )}
      </div>
      {fromTime && (
        <FromTimeForm
          api={api}
          clients={hourlyClients(clients.data ?? [])}
          onClose={() => setFromTime(false)}
          onSaved={(id) => {
            setFromTime(false);
            setSelected(id);
            refresh();
          }}
        />
      )}
      {drafting && (
        <DraftForm
          api={api}
          clients={(clients.data ?? []).filter((c) => !c.archived)}
          initial={aiDraft}
          onClose={() => setDrafting(false)}
          onSaved={(id) => {
            setDrafting(false);
            setSelected(id);
            refresh();
          }}
        />
      )}
      <div className="flex flex-wrap items-center gap-2 print:hidden" role="group" aria-label={t("bill.show")}>
        {SHOWS.map(([s, k]) => (
          <button
            key={s}
            type="button"
            aria-pressed={show === s}
            onClick={() => pick(s)}
            className={`min-h-9 rounded-full border px-3 text-sm ${show === s ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 bg-white dark:border-slate-700 dark:bg-slate-900"}`}
          >
            {t(k)}
            {s === "open" ? ` · ${all.filter(isOpen).length}` : s === "drafts" ? ` · ${top.drafts.count}` : ""}
          </button>
        ))}
        {show !== "byClient" && (
          <input
            className={`${input} min-w-48 flex-1 sm:max-w-72`}
            type="search"
            aria-label={t("inv.search")}
            placeholder={t("inv.search")}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        )}
      </div>

      {show === "byClient" ? (
        <section aria-label={t("bill.aging")} className="print:hidden">
          <h2 className="text-lg font-semibold">{t("bill.whoOwesWhat")}</h2>
          <table className={`${table} mt-2`}>
            <thead>
              <tr>
                <th className={th}>{t("bill.client")}</th>
                <th className={`${th} text-right`}>{t("bill.notDue")}</th>
                <th className={`${th} text-right`}>{t("inv.late1to30")}</th>
                <th className={`${th} text-right`}>31–60</th>
                <th className={`${th} text-right`}>{t("inv.over60")}</th>
              </tr>
            </thead>
            <tbody>
              {(aging.data ?? []).map((r) => (
                <tr key={String(r.client_id)} className="border-t border-slate-100 dark:border-slate-800">
                  <td className="py-1">{r.client_name}</td>
                  <td className="text-right tabular-nums">{money(r.current_cents)}</td>
                  <td className="text-right tabular-nums">{money(r.days_1_30_cents)}</td>
                  <td className="text-right tabular-nums">{money(r.days_31_60_cents)}</td>
                  <td className="text-right tabular-nums">{money(r.over_60_cents)}</td>
                </tr>
              ))}
              {aging.data?.length === 0 && (
                <tr>
                  <td colSpan={5} className="py-2 text-slate-500">
                    {t("bill.nothingOwed")}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </section>
      ) : shown.length === 0 ? (
        <p className="text-sm text-slate-500 print:hidden">{show === "open" ? t("inv.nothingOpen") : t("bill.noInvoicesYet")}</p>
      ) : (
        <table aria-label={t("bill.invoices")} className={`${table} overflow-hidden rounded-xl border border-slate-200 print:hidden dark:border-slate-800`}>
          <thead className="bg-slate-50 dark:bg-slate-900">
            <tr>
              <th className={`${th} px-3`}>{t("bill.number")}</th>
              <th className={th}>{t("bill.client")}</th>
              {!phone && <th className={th}>{t("bill.due")}</th>}
              <th className={`${th} text-right`}>{t("bill.owed")}</th>
              <th className={`${th} pl-4`}>{t("bill.status")}</th>
            </tr>
          </thead>
          {groups.map(([g, list]) => (
            <tbody key={g ?? "all"}>
              {g && (
                <tr>
                  <td colSpan={phone ? 4 : 5} className="bg-slate-50 px-3 py-1 text-xs font-semibold uppercase text-slate-500 dark:bg-slate-900">
                    {`${t(DUE[g])} · ${list.length} · ${money(list.reduce((n, i) => n + i.balance_cents, 0n))}`}
                  </td>
                </tr>
              )}
              {list.map((i) => (
                <tr
                  key={String(i.id)}
                  className={`cursor-pointer border-t border-slate-100 hover:bg-slate-50 dark:border-slate-800 dark:hover:bg-slate-900 ${i.id === selected ? "bg-teal-50 dark:bg-teal-950" : ""}`}
                  onClick={() => setSelected(i.id)}
                >
                  <td className="px-3 py-2">
                    <button className="min-h-11 font-medium underline sm:min-h-0" onClick={(e) => (e.stopPropagation(), setSelected(i.id))}>
                      {i.number !== undefined ? `#${i.number}` : t("bill.status.draft")}
                    </button>
                  </td>
                  <td>
                    <span className="block font-medium">{i.client_name}</span>
                    {i.memo && <span className="block text-xs text-slate-500">{i.memo}</span>}
                    {phone && i.due_date && <span className="block text-xs text-slate-500">{t("bill.dueOn", { date: shortDate(i.due_date) })}</span>}
                  </td>
                  {!phone && <td className="whitespace-nowrap">{i.due_date ? shortDate(i.due_date) : ""}</td>}
                  <td className="text-right tabular-nums">{money(i.status === InvoiceStatus.Draft ? i.total_cents : i.balance_cents)}</td>
                  <td className="pl-4">{invoiceChip(i, on, t)}</td>
                </tr>
              ))}
            </tbody>
          ))}
        </table>
      )}

      {current && (
        <SidePanel label={t("bill.invoice")} onClose={() => setSelected(undefined)}>
          <InvoiceDetail api={api} files={files} inv={current} company={company} rights={rights} onChanged={refresh} />
        </SidePanel>
      )}
    </div>
  );
}

/** Sales › Clients (board 148): the client list moved off the invoices page, with retainers and job sites. */
export function ClientsList({ api, principal, company, units, canEdit }: { api: Api; principal: string | undefined; company: NodeView; units: NodeView[]; canEdit: boolean }) {
  const { t } = useT();
  const qc = useQueryClient();
  const entity = company.id;
  const clients = useQuery({ queryKey: ["clients", principal, String(entity)], queryFn: async () => ok(await api.list_clients(entity)) });
  const [editingClient, setEditingClient] = useState<ClientView | undefined>();
  const [retainerFor, setRetainerFor] = useState<ClientView | undefined>();
  const [sitesFor, setSitesFor] = useState<ClientView | undefined>();
  const [siteActions] = useState<JobSiteActions>(() => ({
    list: async (id) => ok(await api.client_sites(id)),
    save: async (s) => ok(await api.save_client_site(s)),
    archive: async (id) => ok(await api.archive_client_site(id)),
  }));
  const [retainerActions] = useState<RetainerActions>(() => ({
    load: async (id) => ok(await api.client_retainer(id)) ?? undefined,
    save: async (id, r) => ok(await api.set_client_retainer(id, r)),
    setState: async (id, a) => ok(await api.set_client_retainer_state(id, a)),
  }));
  const refresh = () => qc.invalidateQueries({ queryKey: ["clients"] });
  return (
    <section aria-label={t("bill.clients")} className="space-y-3">
      {canEdit && (
        <div className="flex justify-end">
          <button className={primary} onClick={() => setEditingClient(blankClient(entity, units[0]?.id))}>
            {t("bill.addClient")}
          </button>
        </div>
      )}
      {editingClient && (
        <ClientForm
          api={api}
          client={editingClient}
          units={units}
          onClose={() => setEditingClient(undefined)}
          onSaved={() => {
            setEditingClient(undefined);
            refresh();
          }}
        />
      )}
      <ul className="divide-y divide-slate-200 rounded-xl border border-slate-200 bg-white text-sm dark:divide-slate-800 dark:border-slate-800 dark:bg-slate-900">
        {(clients.data ?? []).map((c) => (
          <li key={String(c.id)} className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
            <span>
              <span className="font-medium">{c.name}</span>
              {c.archived && <span className="ml-2 text-slate-500">({t("bill.archived")})</span>}
              <span className="block text-xs text-slate-500">
                {c.email || t("bill.linkOnly")} · {t("bill.net", { n: c.terms_days })}
              </span>
            </span>
            <span className="flex flex-wrap gap-1">
              {!c.archived && (c.billing_method === BillingMethod.Retainer || c.billing_method === BillingMethod.Mix) && (
                <button className={button} onClick={() => setRetainerFor(c)} aria-label={t("inv.retainerFor", { name: c.name })}>
                  {t("inv.retainer")}
                </button>
              )}
              {!c.archived && (
                <button className={button} onClick={() => setSitesFor(c)} aria-label={t("inv.sitesFor", { name: c.name })}>
                  {t("inv.jobSites")}
                </button>
              )}
              {canEdit && (
                <button className={button} onClick={() => setEditingClient(c)} aria-label={`Edit ${c.name}`}>
                  {t("bill.edit")}
                </button>
              )}
            </span>
          </li>
        ))}
        {clients.data?.length === 0 && <li className="px-3 py-2 text-slate-500">{t("bill.noClientsYet")}</li>}
      </ul>
      {retainerFor && <RetainerPanel key={String(retainerFor.id)} client={retainerFor} canEdit={canEdit} actions={retainerActions} onClose={() => setRetainerFor(undefined)} />}
      {sitesFor && <JobSitesPanel key={String(sitesFor.id)} client={sitesFor} canEdit={canEdit} actions={siteActions} onClose={() => setSitesFor(undefined)} />}
    </section>
  );
}

/** Clients billed by the hour (hourly or mix), not archived. */
export function hourlyClients(clients: readonly ClientView[]): ClientView[] {
  return clients.filter((c) => !c.archived && (c.billing_method === BillingMethod.Hourly || c.billing_method === BillingMethod.Mix));
}

/** The Monday of last week and the Sunday after it, as YYYY-MM-DD. */
export function lastWeek(d = new Date()): [string, string] {
  const monday = new Date(d);
  monday.setDate(d.getDate() - ((d.getDay() + 6) % 7) - 7);
  const sunday = new Date(monday);
  sunday.setDate(monday.getDate() + 6);
  return [today(monday), today(sunday)];
}

function FromTimeForm({ api, clients, onClose, onSaved }: { api: Api; clients: ClientView[]; onClose: () => void; onSaved: (id: bigint) => void }) {
  const { t } = useT();
  const [week] = useState(lastWeek);
  const [client, setClient] = useState(String(clients[0]?.id ?? ""));
  const [from, setFrom] = useState(week[0]);
  const [to, setTo] = useState(week[1]);
  const [error, setError] = useState<string>();
  const make = useMutation({
    mutationFn: async () => ok(await api.draft_invoice_from_time(BigInt(client), from, to)),
    onSuccess: onSaved,
    onError: (e) => setError(errText(e)),
  });
  return (
    <form
      aria-label={t("bill.invoiceFromApprovedTime")}
      className="mt-2 flex flex-wrap items-end gap-2 rounded-md border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={(e) => {
        e.preventDefault();
        setError(undefined);
        make.mutate();
      }}
    >
      <label className="text-sm">
        Client{" "}
        <select className={input} value={client} onChange={(e) => setClient(e.target.value)}>
          {clients.map((c) => (
            <option key={String(c.id)} value={String(c.id)}>
              {c.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        From <input className={input} type="date" value={from} onChange={(e) => setFrom(e.target.value)} />
      </label>
      <label className="text-sm">
        To <input className={input} type="date" value={to} onChange={(e) => setTo(e.target.value)} />
      </label>
      <button className={primary} disabled={make.isPending}>
        {t("bill.makeDraft")}
      </button>
      <button type="button" className={button} onClick={onClose}>
        {t("bill.cancel")}
      </button>
      {error && (
        <p role="alert" className="w-full text-sm text-red-600">
          {error}
        </p>
      )}
    </form>
  );
}

function blankClient(entity: bigint, unit: bigint | undefined): ClientView {
  return {
    id: 0n,
    legal_entity_id: entity,
    name: "",
    email: "",
    billing_method: BillingMethod.Fixed,
    hourly_rate_cents: 0n,
    terms_days: 30,
    delivery: InvoiceDelivery.Both,
    unit_id: unit ?? 0n,
    business_line_id: undefined,
    archived: false,
  };
}

function ClientForm({ api, client, units, onClose, onSaved }: { api: Api; client: ClientView; units: NodeView[]; onClose: () => void; onSaved: () => void }) {
  const { t } = useT();
  const [c, setC] = useState(client);
  const [rate, setRate] = useState(client.hourly_rate_cents ? money(client.hourly_rate_cents).replace("$", "") : "");
  const [error, setError] = useState<string>();
  const save = useMutation({
    mutationFn: async () => {
      const cents = parseMoney(rate);
      if (cents === null) throw new Error(t("bill.err.rate"));
      return ok(await api.save_client({ ...c, hourly_rate_cents: cents }));
    },
    onSuccess: onSaved,
    onError: (e) => setError(e instanceof Error && !(e instanceof ApiFailure) ? e.message : errText(e)),
  });
  return (
    <form
      className="mt-2 grid gap-2 rounded-md border border-slate-200 p-3 sm:grid-cols-2 dark:border-slate-800"
      onSubmit={(e) => {
        e.preventDefault();
        setError(undefined);
        save.mutate();
      }}
    >
      <label className="text-sm">
        {t("bill.name")}
        <input className={`${input} block w-full`} value={c.name} onChange={(e) => setC({ ...c, name: e.target.value })} required />
      </label>
      <label className="text-sm">
        {t("bill.billingEmailBlankLink")}
        <input className={`${input} block w-full`} type="email" value={c.email} onChange={(e) => setC({ ...c, email: e.target.value })} />
      </label>
      <label className="text-sm">
        {t("bill.billing")}
        <select className={`${input} block w-full`} value={c.billing_method} onChange={(e) => setC({ ...c, billing_method: e.target.value as BillingMethod })}>
          <option value={BillingMethod.Fixed}>{t("bill.fixedFee")}</option>
          <option value={BillingMethod.Hourly}>{t("bill.hourly")}</option>
          <option value={BillingMethod.Retainer}>{t("bill.retainer")}</option>
          <option value={BillingMethod.Mix}>{t("bill.mix")}</option>
        </select>
      </label>
      <label className="text-sm">
        {t("bill.hourlyRate")}
        <input className={`${input} block w-full`} inputMode="decimal" value={rate} onChange={(e) => setRate(e.target.value)} />
      </label>
      <label className="text-sm">
        {t("bill.termsDays")}
        <input className={`${input} block w-full`} type="number" min={0} max={365} value={c.terms_days} onChange={(e) => setC({ ...c, terms_days: Number(e.target.value) })} />
      </label>
      <label className="text-sm">
        {t("bill.sendInvoicesAs")}
        <select className={`${input} block w-full`} value={c.delivery} onChange={(e) => setC({ ...c, delivery: e.target.value as InvoiceDelivery })}>
          <option value={InvoiceDelivery.Both}>{t("bill.emailWithLink")}</option>
          <option value={InvoiceDelivery.Pdf}>{t("bill.pdf")}</option>
          <option value={InvoiceDelivery.Link}>{t("bill.privateLinkOnly")}</option>
        </select>
      </label>
      <label className="text-sm">
        {t("bill.revenueGoesTo")}
        <select className={`${input} block w-full`} value={String(c.unit_id)} onChange={(e) => setC({ ...c, unit_id: BigInt(e.target.value) })}>
          {units.map((u) => (
            <option key={String(u.id)} value={String(u.id)}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      {c.id !== 0n && (
        <label className="flex items-center gap-2 text-sm">
          <input type="checkbox" checked={c.archived} onChange={(e) => setC({ ...c, archived: e.target.checked })} />
          {t("bill.archived")}
        </label>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600 sm:col-span-2">
          {error}
        </p>
      )}
      <div className="flex gap-2 sm:col-span-2">
        <button className={primary} disabled={save.isPending}>
          {t("bill.saveClient")}
        </button>
        <button type="button" className={button} onClick={onClose}>
          {t("bill.cancel")}
        </button>
      </div>
    </form>
  );
}

type LineText = { description: string; qty: string; price: string };

/** The typed lines as canister input, or the first problem. */
export function toInvoiceLines(lines: LineText[]): InvoiceLineInput[] | string {
  const out: InvoiceLineInput[] = [];
  for (const [n, l] of lines.entries()) {
    if (!l.description.trim() && !l.qty.trim() && !l.price.trim()) continue;
    const q = parseQty(l.qty);
    const p = parseMoney(l.price);
    if (!l.description.trim()) return translate(getLang(), "bill.err.lineDescription", { n: n + 1 });
    if (q === null) return translate(getLang(), "bill.err.lineQty", { n: n + 1 });
    if (p === null) return translate(getLang(), "bill.err.linePrice", { n: n + 1 });
    out.push({ description: l.description.trim(), quantity_milli: q, unit_price_cents: p, account_id: undefined });
  }
  return out.length ? out : translate(getLang(), "bill.err.oneLine");
}

function DraftForm({
  api,
  clients,
  existing,
  initial,
  onClose,
  onSaved,
}: {
  api: Api;
  clients: ClientView[];
  existing?: InvoiceView;
  /** A draft from Ask (#106); nothing is stored until Save. */
  initial?: InvoiceDraft;
  onClose: () => void;
  onSaved: (id: bigint) => void;
}) {
  const { t } = useT();
  const [client, setClient] = useState(String(existing?.client_id ?? initial?.client_id ?? clients[0]?.id ?? ""));
  const [memo, setMemo] = useState(existing?.memo ?? initial?.memo ?? "");
  const [lines, setLines] = useState<LineText[]>(
    (existing ?? initial)?.lines.map((l) => ({
      description: l.description,
      qty: qtyText(l.quantity_milli),
      price: money(l.unit_price_cents).replace(/[$,]/g, ""),
    })) ?? [{ description: "", qty: "1", price: "" }],
  );
  const [error, setError] = useState<string>();
  const parsed = toInvoiceLines(lines);
  const total = typeof parsed === "string" ? null : parsed.reduce((s, l) => s + lineAmount(l.quantity_milli, l.unit_price_cents), 0n);
  const save = useMutation({
    mutationFn: async () => {
      if (typeof parsed === "string") throw new Error(parsed);
      const draft = { client_id: BigInt(client), memo, lines: parsed };
      if (existing) {
        ok(await api.update_invoice_draft(existing.id, draft));
        return existing.id;
      }
      return ok(await api.create_invoice(draft));
    },
    onSuccess: onSaved,
    onError: (e) => setError(e instanceof ApiFailure ? e.message : e instanceof Error ? e.message : errText(e)),
  });
  const set = (i: number, patch: Partial<LineText>) => setLines(lines.map((l, j) => (j === i ? { ...l, ...patch } : l)));
  return (
    <form
      className="mt-2 space-y-2 rounded-md border border-slate-200 p-3 dark:border-slate-800"
      onSubmit={(e) => {
        e.preventDefault();
        setError(undefined);
        save.mutate();
      }}
    >
      {initial && !existing && (
        <p role="note" className="rounded-md bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {PREPARED}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <label className="text-sm">
          Client{" "}
          <select className={input} value={client} disabled={!!existing} onChange={(e) => setClient(e.target.value)}>
            {clients.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex-1 text-sm">
          Memo <input className={`${input} w-full`} value={memo} onChange={(e) => setMemo(e.target.value)} />
        </label>
      </div>
      <table className={table}>
        <thead>
          <tr>
            <th className={th}>{t("bill.description")}</th>
            <th className={th}>{t("bill.qty")}</th>
            <th className={th}>{t("bill.price")}</th>
            <th className={`${th} text-right`}>{t("bill.amount")}</th>
          </tr>
        </thead>
        <tbody>
          {lines.map((l, i) => {
            const q = parseQty(l.qty);
            const p = parseMoney(l.price);
            return (
              <tr key={i}>
                <td>
                  <input aria-label={`Line ${i + 1} description`} className={`${input} w-full`} value={l.description} onChange={(e) => set(i, { description: e.target.value })} />
                </td>
                <td>
                  <input aria-label={`Line ${i + 1} quantity`} className={`${input} w-20`} inputMode="decimal" value={l.qty} onChange={(e) => set(i, { qty: e.target.value })} />
                </td>
                <td>
                  <input aria-label={`Line ${i + 1} price`} className={`${input} w-28`} inputMode="decimal" value={l.price} onChange={(e) => set(i, { price: e.target.value })} />
                </td>
                <td className="text-right tabular-nums">{q !== null && p !== null ? money(lineAmount(q, p)) : ""}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <div className="flex items-center gap-2">
        <button type="button" className={button} onClick={() => setLines([...lines, { description: "", qty: "1", price: "" }])}>
          {t("bill.addLine")}
        </button>
        <span className="ml-auto text-sm">Total {total !== null ? money(total) : "—"}</span>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <button className={primary} disabled={save.isPending || total === null}>
          {t("bill.saveDraft")}
        </button>
        <button type="button" className={button} onClick={onClose}>
          {t("bill.cancel")}
        </button>
      </div>
    </form>
  );
}

function InvoiceDetail({ api, files, inv, company, rights, onChanged }: { api: Api; files?: (id: string) => FilesApi; inv: InvoiceView; company: NodeView; rights: Rights; onChanged: () => void }) {
  const { t } = useT();
  const on = today();
  const [issue, setIssue] = useState(on);
  const [link, setLink] = useState<string>();
  const [payAmount, setPayAmount] = useState("");
  const [payDate, setPayDate] = useState(on);
  const [creditAmount, setCreditAmount] = useState("");
  const [creditReason, setCreditReason] = useState("");
  const [message, setMessage] = useState<string>();
  const [error, setError] = useState<string>();
  const [editing, setEditing] = useState(false);
  const run = useMutation({
    mutationFn: async (f: () => Promise<string | undefined>) => f(),
    onSuccess: (m) => {
      setError(undefined);
      setMessage(m);
      onChanged();
    },
    onError: (e) => {
      setMessage(undefined);
      setError(e instanceof ApiFailure ? e.message : e instanceof Error ? e.message : errText(e));
    },
  });
  const amount = (text: string) => {
    const c = parseMoney(text);
    if (c === null || c === 0n) throw new Error(t("bill.err.amount"));
    return c;
  };
  const origin = window.location.origin;

  return (
    <section aria-label={t("bill.invoice")} className="rounded-md border border-slate-200 p-4 print:border-0 print:p-0 dark:border-slate-800">
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <p className="text-sm text-slate-500">{company.name}</p>
          <h2 className="text-xl font-semibold">
            {inv.number !== undefined ? t("bill.invoiceN", { n: inv.number }) : t("bill.draftInvoice")} · {inv.client_name}
          </h2>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {inv.issue_date && t("bill.issued", { date: formatDate(getLang(), inv.issue_date) })} {inv.due_date && `· ${t("bill.dueOn", { date: formatDate(getLang(), inv.due_date) })}`} ·{" "}
            {t(STATUS_LABEL[inv.status])}
          </p>
          {inv.memo && <p className="mt-1 text-sm">{inv.memo}</p>}
        </div>
        <button className={`${button} print:hidden`} onClick={() => window.print()}>
          {t("bill.printOrSaveAs")}
        </button>
      </header>

      {editing ? (
        <DraftForm
          api={api}
          clients={[{ id: inv.client_id, name: inv.client_name } as ClientView]}
          existing={inv}
          onClose={() => setEditing(false)}
          onSaved={() => {
            setEditing(false);
            onChanged();
          }}
        />
      ) : (
        <table className={`${table} mt-3`}>
          <thead>
            <tr>
              <th className={th}>{t("bill.description")}</th>
              <th className={`${th} text-right`}>{t("bill.qty")}</th>
              <th className={`${th} text-right`}>{t("bill.price2")}</th>
              <th className={`${th} text-right`}>{t("bill.amount")}</th>
            </tr>
          </thead>
          <tbody>
            {inv.lines.map((l, i) => (
              <tr key={i} className="border-t border-slate-100 dark:border-slate-800">
                <td className="py-1">{l.description}</td>
                <td className="text-right tabular-nums">{qtyText(l.quantity_milli)}</td>
                <td className="text-right tabular-nums">{money(l.unit_price_cents)}</td>
                <td className="text-right tabular-nums">{money(l.amount_cents)}</td>
              </tr>
            ))}
          </tbody>
          <tfoot className="font-medium">
            <tr>
              <td colSpan={3} className="pt-2 text-right">
                {t("bill.total")}
              </td>
              <td className="pt-2 text-right tabular-nums">{money(inv.total_cents)}</td>
            </tr>
            {inv.paid_cents > 0n && (
              <tr>
                <td colSpan={3} className="text-right">
                  {t("bill.paid")}
                </td>
                <td className="text-right tabular-nums">{money(-inv.paid_cents)}</td>
              </tr>
            )}
            {inv.credited_cents > 0n && (
              <tr>
                <td colSpan={3} className="text-right">
                  {t("bill.credited")}
                </td>
                <td className="text-right tabular-nums">{money(-inv.credited_cents)}</td>
              </tr>
            )}
            <tr>
              <td colSpan={3} className="text-right">
                {t("bill.owed")}
              </td>
              <td className="text-right tabular-nums">{money(inv.balance_cents)}</td>
            </tr>
          </tfoot>
        </table>
      )}

      <Attachments api={api} files={files} kind={RecordKind.Invoice} recordId={inv.id} entity={inv.legal_entity_id} canEdit={rights.work} />
      {(inv.payments.length > 0 || inv.credits.length > 0) && (
        <ul className="mt-3 text-sm text-slate-600 print:hidden dark:text-slate-400">
          {inv.payments.map((p) => (
            <li key={`p${p.id}`}>{t("bill.paymentOn", { amount: money(p.amount_cents), date: formatDate(getLang(), p.paid_on) })}</li>
          ))}
          {inv.credits.map((c) => (
            <li key={`c${c.id}`}>
              {t("bill.creditLine", {
                amount: money(c.amount_cents),
                reason: c.reason,
                status: c.status === CreditStatus.WaitingOwner ? t("bill.credit.waiting") : c.status === CreditStatus.Applied ? t("bill.credit.applied") : t("bill.credit.declined"),
              })}
            </li>
          ))}
        </ul>
      )}

      {rights.work && (
        <div className="mt-4 space-y-3 print:hidden">
          {inv.status === InvoiceStatus.Draft && !editing && (
            <div className="flex flex-wrap items-end gap-2">
              <label className="text-sm">
                Issue date <input className={input} type="date" value={issue} onChange={(e) => setIssue(e.target.value)} />
              </label>
              <button
                className={primary}
                disabled={run.isPending}
                onClick={() =>
                  run.mutate(async () => {
                    const sent = ok(await api.send_invoice({ invoice_id: inv.id, issue_date: issue, app_origin: origin }));
                    setLink(sent.link);
                    return sent.emailed ? t("bill.sentEmailed", { n: sent.number }) : t("bill.sentLink", { n: sent.number });
                  })
                }
              >
                {t("bill.sendInvoice")}
              </button>
              <button className={button} onClick={() => setEditing(true)}>
                {t("bill.editDraft")}
              </button>
              <button
                className={button}
                disabled={run.isPending}
                onClick={() =>
                  run.mutate(async () => {
                    ok(await api.void_invoice_draft(inv.id));
                    return t("bill.done.voided");
                  })
                }
              >
                {t("bill.voidDraft")}
              </button>
            </div>
          )}
          {inv.status === InvoiceStatus.Sent && (
            <>
              <form
                className="flex flex-wrap items-end gap-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  run.mutate(async () => {
                    const req = {
                      invoice_id: inv.id,
                      paid_on: payDate,
                      amount_cents: amount(payAmount),
                      deposit_account_id: undefined,
                    };
                    ok(await withRequestKey("record_invoice_payment", [req], (k) => api.record_invoice_payment(req, k)));
                    setPayAmount("");
                    return t("bill.done.payment");
                  });
                }}
              >
                <label className="text-sm">
                  Payment ($) <input className={`${input} w-28`} inputMode="decimal" value={payAmount} onChange={(e) => setPayAmount(e.target.value)} />
                </label>
                <label className="text-sm">
                  Received <input className={input} type="date" value={payDate} onChange={(e) => setPayDate(e.target.value)} />
                </label>
                <button className={button} disabled={run.isPending}>
                  {t("bill.recordPayment")}
                </button>
              </form>
              <form
                className="flex flex-wrap items-end gap-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  run.mutate(async () => {
                    const out = ok(await api.credit_invoice({ invoice_id: inv.id, amount_cents: amount(creditAmount), reason: creditReason, date: on }));
                    setCreditAmount("");
                    setCreditReason("");
                    return out === CreditOutcome.Applied ? t("bill.done.credit") : t("bill.done.creditOwner");
                  });
                }}
              >
                <label className="text-sm">
                  Credit or write-off ($) <input className={`${input} w-28`} inputMode="decimal" value={creditAmount} onChange={(e) => setCreditAmount(e.target.value)} />
                </label>
                <label className="flex-1 text-sm">
                  Reason <input className={`${input} w-full`} value={creditReason} onChange={(e) => setCreditReason(e.target.value)} />
                </label>
                <button className={button} disabled={run.isPending}>
                  {t("bill.applyCredit")}
                </button>
              </form>
              {isOverdue(inv, on) && (
                <button
                  className={button}
                  disabled={run.isPending}
                  onClick={() =>
                    run.mutate(async () => {
                      ok(await api.send_invoice_reminder(inv.id, on, origin));
                      return t("bill.done.reminder");
                    })
                  }
                >
                  {t("bill.sendReminder")}
                </button>
              )}
            </>
          )}
          {(inv.status === InvoiceStatus.Sent || inv.status === InvoiceStatus.Paid) && (
            <div className="space-y-1 text-sm" aria-label={t("bill.privateLink")}>
              <p>
                {inv.has_link ? (inv.link_ends_at_ns !== undefined ? t("bill.link.onUntil", { date: dateOf(inv.link_ends_at_ns) }) : t("bill.link.on")) : t("bill.link.off")}{" "}
                {inv.link_views_ns.length === 0
                  ? t("bill.link.notOpened")
                  : t("bill.link.opened", { n: inv.link_views_ns.length === MAX_VIEWS ? `${MAX_VIEWS}+` : inv.link_views_ns.length, date: dateOf(inv.link_views_ns[0]) })}
              </p>
              <div className="flex flex-wrap gap-2">
                <button
                  className={button}
                  disabled={run.isPending}
                  onClick={() =>
                    run.mutate(async () => {
                      setLink(ok(await api.replace_invoice_link(inv.id, origin)));
                      return t("bill.link.new");
                    })
                  }
                >
                  {inv.has_link ? t("bill.link.replace") : t("bill.link.make")}
                </button>
                {inv.has_link && (
                  <button
                    className={button}
                    disabled={run.isPending}
                    onClick={() =>
                      run.mutate(async () => {
                        ok(await api.revoke_invoice_link(inv.id));
                        setLink(undefined);
                        return t("bill.link.turnedOff");
                      })
                    }
                  >
                    {t("bill.turnOffLink")}
                  </button>
                )}
              </div>
            </div>
          )}
        </div>
      )}
      {link && (
        <p className="mt-3 break-all text-sm print:hidden">
          Private link (shown once): <code>{link}</code>{" "}
          <button className={button} onClick={() => navigator.clipboard?.writeText(link)}>
            {t("bill.copy")}
          </button>
        </p>
      )}
      {message && (
        <p role="status" className="mt-2 text-sm text-teal-700 print:hidden">
          {message}
        </p>
      )}
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-600 print:hidden">
          {error}
        </p>
      )}
    </section>
  );
}

function CreditApprovals({ api, items, onDone }: { api: Api; items: { inv: InvoiceView; credit: InvoiceView["credits"][number] }[]; onDone: () => void }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  const decide = useMutation({
    mutationFn: async ({ id, approve }: { id: bigint; approve: boolean }) => ok(await api.decide_invoice_credit({ credit_id: id, approve, date: today() })),
    onSuccess: () => {
      setError(undefined);
      onDone();
    },
    onError: (e) => setError(errText(e)),
  });
  return (
    <section aria-label={t("bill.creditsWaitingForYou")} className="rounded-md border border-amber-300 bg-amber-50 p-3 print:hidden dark:border-amber-800 dark:bg-amber-950">
      <h2 className="font-semibold">{t("bill.creditsWaitingForYou")}</h2>
      <ul className="mt-2 space-y-1 text-sm">
        {items.map(({ inv, credit }) => (
          <li key={String(credit.id)} className="flex flex-wrap items-center gap-2">
            <span className="mr-auto">{t("bill.creditApproval", { amount: money(credit.amount_cents), n: String(inv.number), client: inv.client_name, reason: credit.reason })}</span>
            <button className={button} disabled={decide.isPending} onClick={() => decide.mutate({ id: credit.id, approve: true })}>
              {t("bill.approve")}
            </button>
            <button className={button} disabled={decide.isPending} onClick={() => decide.mutate({ id: credit.id, approve: false })}>
              {t("bill.decline")}
            </button>
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="mt-1 text-sm text-red-600">
          {error}
        </p>
      )}
    </section>
  );
}
