// Bills to pay (#84; redesigned in #711, boards 145 to 147 and 149, decision 0098).
// What's late and due comes first as tiles, bills are grouped by due date, a
// bill opens in a side panel with its lines, file, comments and the payment
// form, several bills can be paid at once, and Enter a bill starts from the
// bill itself. Who may enter, approve and pay is unchanged: someone else
// approves within their limit, which posts the bill; a repeated vendor
// invoice number warns.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { recordFromAddress } from "../nav/tabs";
import { blobToDataUrl, downloadFile, uploadFile, type FilesApi } from "../api/files";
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
import { getLang, translate, useT, type MessageKey, shortDate } from "../i18n";
import { withRequestKey } from "../api/requestKey";
import { StatusChip } from "../ui/StatusChip";
import { SidePanel } from "../ui/SidePanel";
import { FileDrop } from "../ui/controls";
import { PHONE, useMedia } from "../ui/useMedia";
import { namesByPrincipal } from "../people/names";
import { dueFrom, filtered, groupOf, isToPay, narrowed, owed, sameNumber, tiles, type Filter, type Group } from "./grouping";

export type BillRights = { enter: boolean; approve: boolean; pay: boolean };

const STATUS: Record<BillStatus, MessageKey> = {
  [BillStatus.Draft]: "bill.status.draft",
  [BillStatus.Submitted]: "bill.status.submitted",
  [BillStatus.Posted]: "bill.status.posted",
  [BillStatus.Paid]: "bill.status.paid",
  [BillStatus.Void]: "bill.status.void",
};

const GROUP: Record<Group, MessageKey> = { late: "bill.group.late", week: "bill.group.week", later: "bill.group.later" };
const FILTERS: [Filter, MessageKey][] = [
  ["toPay", "bill.filter.toPay"],
  ["waiting", "bill.filter.waiting"],
  ["drafts", "bill.filter.drafts"],
  ["paid", "bill.filter.paid"],
  ["all", "bill.all"],
  ["byVendor", "bill.filter.byVendor"],
];

/** A bill's status as a chip with words (#577, board 86): how late or how soon for one still owed. */
export function billChip(b: Pick<BillView, "status" | "due_date" | "total_cents" | "paid_cents">, on: string, t: ReturnType<typeof useT>["t"]) {
  if (b.status === BillStatus.Posted && b.total_cents > b.paid_cents) {
    const days = Math.round((Date.parse(b.due_date) - Date.parse(on)) / 86_400_000);
    if (days < 0) return <StatusChip tone="bad">{t("bill.chip.late", { days: -days })}</StatusChip>;
    if (days === 0) return <StatusChip tone="wait">{t("bill.chip.dueToday")}</StatusChip>;
    if (days <= 7) return <StatusChip tone="wait">{t("bill.chip.dueIn", { days })}</StatusChip>;
  }
  const tone = b.status === BillStatus.Paid ? "good" : b.status === BillStatus.Submitted ? "wait" : "neutral";
  return <StatusChip tone={tone}>{t(STATUS[b.status])}</StatusChip>;
}

const errText = (e: unknown) => (e instanceof ApiFailure ? e.message : translate(getLang(), "bill.unreachable"));

/** Accounts a bill can be paid from: bank and cash, or a card or loan; never accounts payable itself. */
function payAccounts(accounts: readonly AccountView[]): AccountView[] {
  return accounts.filter((a) => !a.archived && (a.account_type === AccountTypeKey.Asset || (a.account_type === AccountTypeKey.Liability && a.code !== "2000")));
}

const BILL_PAGE = 50;

export function BillsTab({
  api,
  files,
  company,
  units,
  rights,
  header,
}: {
  api: Api;
  files?: (id: string) => FilesApi;
  company: NodeView;
  units: NodeView[];
  rights: BillRights;
  /** The page's title row; Enter a bill is added to its end. */
  header?: (enter: ReactNode) => ReactNode;
}) {
  const { t, tn } = useT();
  // Who entered and approved a bill, by name where the caller may see people (#366).
  const people = useQuery({
    queryKey: ["people", "bill-names", String(company.id)],
    retry: false,
    queryFn: async () => {
      const r = await api.list_people(null);
      return r.__kind__ === "Ok" ? namesByPrincipal(r.Ok) : new Map();
    },
  });
  const names = people.data ?? new Map<string, { name: string }>();
  const qc = useQueryClient();
  const phone = useMedia(PHONE);
  const entity = company.id;
  const on = today();
  const sees = rights.enter || rights.pay;
  const vendors = useQuery({ queryKey: ["list_vendors", String(entity)], queryFn: async () => ok(await api.list_vendors(entity)) });
  const bills = useQuery({ queryKey: ["list_bills", String(entity), false], enabled: sees, queryFn: async () => ok(await api.list_bills(entity, false)) });
  const waiting = useQuery({ queryKey: ["list_bills", String(entity), true], enabled: rights.approve, queryFn: async () => ok(await api.list_bills(entity, true)) });
  const accounts = useQuery({ queryKey: ["list_accounts", String(entity)], enabled: sees, queryFn: async () => ok(await api.list_accounts(entity)) });
  const aging = useQuery({ queryKey: ["bill_aging", String(entity)], enabled: sees, queryFn: async () => ok(await api.bill_aging(entity, on)) });
  const refresh = () => qc.invalidateQueries({ predicate: (q) => ["list_vendors", "list_bills", "bill_aging", "list_bill_repeats"].includes(q.queryKey[0] as string) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSettled: refresh });
  const [error, setError] = useState<string>();
  const run = async (f: () => Promise<unknown>) => {
    setError(undefined);
    try {
      await m.mutateAsync(f);
      return true;
    } catch (e) {
      setError(errText(e));
      return false;
    }
  };

  // A task or link can name a bill (`?bill=7`, #365): its panel opens.
  const [open, setOpen] = useState<bigint | undefined>(() => recordFromAddress("bill"));
  const [entering, setEntering] = useState(false);
  const [filter, setFilter] = useState<Filter | "mine">(sees ? "toPay" : "mine");
  const [focus, setFocus] = useState<Group>();
  const [place, setPlace] = useState<bigint>();
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState<Set<bigint>>(new Set());
  const [limit, setLimit] = useState(BILL_PAGE);

  const all = useMemo(() => bills.data ?? [], [bills.data]);
  const mine = useMemo(() => waiting.data ?? [], [waiting.data]);
  const top = useMemo(() => tiles(all, on), [all, on]);
  const shown = useMemo(() => {
    const base = filter === "mine" ? mine : filter === "byVendor" ? [] : filtered(all, filter);
    const near = narrowed(base, place, search);
    return filter === "toPay" && focus ? near.filter((b) => groupOf(b, on) === focus) : near;
  }, [all, mine, filter, focus, place, search, on]);
  const byId = (id: bigint) => all.find((b) => b.id === id) ?? mine.find((b) => b.id === id);
  const current = open !== undefined ? byId(open) : undefined;
  const chosen = all.filter((b) => picked.has(b.id) && isToPay(b) && b.kind === BillKind.Bill);
  const placeName = (id: bigint) => units.find((u) => u.id === id)?.name ?? company.name;
  // Drop ticks that no longer apply (paid, or filtered away).
  useEffect(() => {
    setPicked((p) => new Set([...p].filter((id) => shown.some((b) => b.id === id && isToPay(b)))));
  }, [shown]);

  const pick = (f: Filter | "mine", g?: Group) => {
    setFilter(f);
    setFocus(g);
    setLimit(BILL_PAGE);
  };
  const tile = (g: Group, tone: string, sub: string) => (
    <button
      type="button"
      onClick={() => pick("toPay", focus === g ? undefined : g)}
      aria-pressed={filter === "toPay" && focus === g}
      className={`min-w-40 flex-1 rounded-xl sm:min-w-0 border p-3 text-left ${tone} ${filter === "toPay" && focus === g ? "ring-2 ring-teal-600" : ""}`}
    >
      <span className="block text-xs text-slate-600 dark:text-slate-300">{t(GROUP[g])}</span>
      <span className="block text-xl font-bold tabular-nums">{money(top[g].cents)}</span>
      <span className="block text-xs text-slate-600 dark:text-slate-300">{sub}</span>
    </button>
  );

  return (
    <div className="space-y-4">
      {(() => {
        const enter = rights.enter ? (
          <button className={primary} onClick={() => setEntering(true)}>
            {t("bill.enterABillPlus")}
          </button>
        ) : null;
        return header ? header(enter) : <div className="flex justify-end print:hidden">{enter}</div>;
      })()}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {sees && (
        <div className={phone ? "-mx-1 flex gap-3 overflow-x-auto px-1 pb-1" : "grid grid-cols-2 gap-3 lg:grid-cols-4"} role="group" aria-label={t("bill.summary")}>
          {tile(
            "late",
            "border-rose-200 bg-rose-50 dark:border-rose-900 dark:bg-rose-950",
            top.late.count ? tn("bill.tile.late", top.late.count, { days: top.late.oldestDays ?? 0 }) : t("bill.tile.none"),
          )}
          {tile(
            "week",
            "border-amber-200 bg-amber-50 dark:border-amber-900 dark:bg-amber-950",
            top.week.count ? tn("bill.tile.week", top.week.count, { date: shortDate(top.week.next!) }) : t("bill.tile.none"),
          )}
          {tile("later", "border-slate-200 bg-white dark:border-slate-800 dark:bg-slate-900", tn("bill.tile.count", top.later.count))}
          <button
            type="button"
            onClick={() => pick("waiting")}
            aria-pressed={filter === "waiting"}
            className={`min-w-40 flex-1 rounded-xl sm:min-w-0 border border-slate-200 bg-white p-3 text-left dark:border-slate-800 dark:bg-slate-900 ${filter === "waiting" ? "ring-2 ring-teal-600" : ""}`}
          >
            <span className="block text-xs text-slate-600 dark:text-slate-300">{t("bill.filter.waiting")}</span>
            <span className="block text-xl font-bold tabular-nums">{top.waiting}</span>
            <span className="block text-xs text-slate-600 dark:text-slate-300">{t("bill.tile.waitingSub")}</span>
          </button>
        </div>
      )}
      {rights.approve && mine.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 px-3 py-2 text-sm dark:border-amber-800 dark:bg-amber-950">
          <span className="font-semibold">{tn("bill.reviewLine", mine.length)}</span>
          <span className="text-slate-600 dark:text-slate-300">
            {mine
              .slice(0, 3)
              .map((b) => `${b.vendor_name} ${money(b.total_cents)}`)
              .join(" · ")}
          </span>
          <button className={`${button} ml-auto`} onClick={() => pick("mine")}>
            {t("bill.review", { n: mine.length })}
          </button>
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2 print:hidden" role="group" aria-label={t("bill.show")}>
        {sees &&
          FILTERS.map(([f, k]) => (
            <button
              key={f}
              type="button"
              aria-pressed={filter === f}
              onClick={() => pick(f)}
              className={`min-h-9 rounded-full border px-3 text-sm ${filter === f ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 bg-white dark:border-slate-700 dark:bg-slate-900"}`}
            >
              {t(k)}
              {f === "toPay" ? ` · ${top.late.count + top.week.count + top.later.count}` : f === "waiting" ? ` · ${top.waiting}` : ""}
            </button>
          ))}
        {rights.approve && sees && filter === "mine" && (
          <button
            type="button"
            aria-pressed={filter === "mine"}
            onClick={() => pick("mine")}
            className={`min-h-9 rounded-full border px-3 text-sm ${filter === "mine" ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 bg-white dark:border-slate-700 dark:bg-slate-900"}`}
          >
            {t("bill.filter.mine")} · {mine.length}
          </button>
        )}
        {filter !== "byVendor" && (
          <>
            {units.length > 0 && (
              <select
                className={input}
                aria-label={t("bill.location")}
                value={place === undefined ? "" : String(place)}
                onChange={(e) => setPlace(e.target.value ? BigInt(e.target.value) : undefined)}
              >
                <option value="">{t("bill.allLocations")}</option>
                {[company, ...units].map((u) => (
                  <option key={String(u.id)} value={String(u.id)}>
                    {u.name}
                  </option>
                ))}
              </select>
            )}
            <input
              className={`${input} min-w-48 flex-1 sm:max-w-72`}
              type="search"
              aria-label={t("bill.searchBills")}
              placeholder={t("bill.searchBills")}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </>
        )}
      </div>

      {filter === "byVendor" ? (
        <Aging rows={aging.data ?? []} />
      ) : (
        <BillRows
          bills={shown.slice(0, limit)}
          grouped={filter === "toPay"}
          on={on}
          phone={phone}
          placeName={placeName}
          canPick={rights.pay && filter === "toPay"}
          picked={picked}
          onPick={(id, yes) =>
            setPicked((p) => {
              const n = new Set(p);
              if (yes) n.add(id);
              else n.delete(id);
              return n;
            })
          }
          onOpen={setOpen}
          empty={filter === "toPay" ? t("bill.nothingToPay") : t("bill.noBillsYet")}
        />
      )}
      {filter !== "byVendor" && shown.length > limit && (
        <button type="button" className={button} onClick={() => setLimit(limit + BILL_PAGE)}>
          {t("ui.showMore")}
        </button>
      )}
      {chosen.length > 0 && (
        <PayMany
          bills={chosen}
          accounts={payAccounts(accounts.data ?? [])}
          onClear={() => setPicked(new Set())}
          onPay={async (date, account) => {
            const done = await run(async () => {
              for (const b of chosen) {
                const cents = owed(b);
                ok(await withRequestKey("record_bill_payment", [b.id, date, cents, account], (k) => api.record_bill_payment(b.id, date, cents, account, k)));
              }
            });
            if (done) setPicked(new Set());
          }}
        />
      )}

      {current && (
        <SidePanel label={t("bill.fromVendor", { name: current.vendor_name })} onClose={() => setOpen(undefined)}>
          <BillPanel
            bill={current}
            on={on}
            place={placeName(current.unit_id)}
            accounts={accounts.data ?? []}
            rights={rights}
            canApprove={rights.approve && mine.some((b) => b.id === current.id)}
            who={(p) => (p ? (names.get(p)?.name ?? `${p.slice(0, 5)}…`) : "")}
            openFile={files ? async (id) => openFile(api, files, id) : undefined}
            onApprove={() => run(async () => ok(await api.approve_bill(current.id)))}
            onSubmit={() => run(async () => ok(await api.submit_bill(current.id)))}
            onVoid={async () => {
              if (await run(async () => ok(await api.void_bill(current.id)))) setOpen(undefined);
            }}
            onPay={(date, cents, account) =>
              run(async () => ok(await withRequestKey("record_bill_payment", [current.id, date, cents, account], (k) => api.record_bill_payment(current.id, date, cents, account, k))))
            }
            comments={<Comments api={api} record={`bill:${current.id}`} />}
          />
        </SidePanel>
      )}
      {entering && (
        <SidePanel label={t("bill.enterABill")} onClose={() => setEntering(false)}>
          <BillForm
            company={company}
            units={units}
            vendors={(vendors.data ?? []).filter((v) => !v.archived)}
            accounts={accounts.data ?? []}
            bills={all}
            upload={files ? async (f) => (await uploadFile(api, files, f, entity, FileKind.Document)).fileId : undefined}
            onAddVendor={async (name, terms) => {
              const id = ok(await api.save_vendor({ name, terms_days: terms, archived: false, legal_entity_id: entity })) as unknown as bigint;
              await refresh();
              return id;
            }}
            onSave={async (b, submit) => {
              const made = ok(await withRequestKey("create_bill", [b], (k) => api.create_bill(b, k)));
              if (submit) ok(await api.submit_bill(made.id));
              setEntering(false);
              await refresh();
              return made;
            }}
            onCancel={() => setEntering(false)}
          />
        </SidePanel>
      )}
    </div>
  );
}

async function openFile(api: Api, files: (id: string) => FilesApi, id: bigint) {
  const blob = await downloadFile(api, files, id);
  const pdf = blob.type === "application/pdf";
  // Photos as data: addresses, which the site's policy lets an <img> show (#424).
  return { url: pdf ? URL.createObjectURL(blob) : await blobToDataUrl(blob), pdf };
}

/** What a row says under the vendor: their number, the place, the memo, what's paid; and its tags. */
function subLine(b: BillView, place: string, t: ReturnType<typeof useT>["t"]): ReactNode {
  const parts = [b.vendor_ref ? `#${b.vendor_ref}` : undefined, place, b.memo, b.paid_cents > 0n && b.status === BillStatus.Posted ? t("bill.paidSoFar", { amount: money(b.paid_cents) }) : undefined];
  return (
    <span className="text-xs text-slate-500 dark:text-slate-400">
      {parts.filter(Boolean).join(" · ")}
      {b.claim_id !== undefined && <Tag>{t("bill.tag.claim")}</Tag>}
      {b.kind === BillKind.Credit && <Tag>{t("bill.tag.credit")}</Tag>}
      {b.duplicate_of !== undefined && <span className="ml-1 text-amber-700 dark:text-amber-300">{t("bill.tag.duplicate")}</span>}
    </span>
  );
}

function Tag({ children }: { children: string }) {
  return <span className="ml-1.5 rounded border border-slate-300 px-1 text-[11px] text-slate-600 dark:border-slate-700 dark:text-slate-300">{children}</span>;
}

function BillRows({
  bills,
  grouped,
  on,
  phone,
  placeName,
  canPick,
  picked,
  onPick,
  onOpen,
  empty,
}: {
  bills: BillView[];
  grouped: boolean;
  on: string;
  phone: boolean;
  placeName: (id: bigint) => string;
  canPick: boolean;
  picked: Set<bigint>;
  onPick: (id: bigint, yes: boolean) => void;
  onOpen: (id: bigint) => void;
  empty: string;
}) {
  const { t } = useT();
  if (bills.length === 0) return <p className="text-sm text-slate-500">{empty}</p>;
  const groups: [Group | undefined, BillView[]][] = grouped
    ? (["late", "week", "later"] as Group[]).map((g) => [g, bills.filter((b) => groupOf(b, on) === g)] as [Group, BillView[]]).filter(([, l]) => l.length > 0)
    : [[undefined, bills]];
  const heading = (g: Group, list: BillView[]) => `${t(GROUP[g])} · ${list.length} · ${money(list.reduce((n, b) => n + (b.kind === BillKind.Credit ? 0n : owed(b)), 0n))}`;
  const pickBox = (b: BillView) =>
    canPick && b.kind === BillKind.Bill ? (
      <input
        type="checkbox"
        className="h-5 w-5 accent-teal-700"
        aria-label={t("bill.pickBill", { name: b.vendor_name })}
        checked={picked.has(b.id)}
        onChange={(e) => onPick(b.id, e.target.checked)}
        onClick={(e) => e.stopPropagation()}
      />
    ) : null;

  if (phone) {
    return (
      <div className="space-y-3">
        {groups.map(([g, list]) => (
          <section key={g ?? "all"} className="space-y-2">
            {g && <h3 className="text-xs font-semibold uppercase text-slate-500">{heading(g, list)}</h3>}
            {list.map((b) => (
              <div key={String(b.id)} id={`bill-${b.id}`} className="flex items-center gap-3 rounded-xl border border-slate-200 bg-white p-3 dark:border-slate-800 dark:bg-slate-900">
                {pickBox(b)}
                <button type="button" className="flex min-h-11 flex-1 items-center justify-between gap-2 text-left" onClick={() => onOpen(b.id)}>
                  <span>
                    <span className="block font-medium">{b.vendor_name}</span>
                    {subLine(b, placeName(b.unit_id), t)}
                    <span className="block text-xs text-slate-500">{t("bill.dueOn", { date: shortDate(b.due_date) })}</span>
                  </span>
                  <span className="text-right">
                    <span className="block font-semibold tabular-nums">{money(b.status === BillStatus.Posted ? owed(b) : b.total_cents)}</span>
                    {billChip(b, on, t)}
                  </span>
                </button>
              </div>
            ))}
          </section>
        ))}
      </div>
    );
  }
  return (
    <table className={`${table} overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800`}>
      <thead className="bg-slate-50 dark:bg-slate-900">
        <tr>
          {canPick && <th className={`${th} w-10 px-3`} />}
          <th className={`${th} px-3`}>{t("bill.whoWePay")}</th>
          <th className={th}>{t("bill.due")}</th>
          <th className={`${th} text-right`}>{t("bill.amount")}</th>
          <th className={`${th} text-right`}>{t("bill.stillOwed")}</th>
          <th className={`${th} pl-4`}>{t("bill.status")}</th>
          <th className={th} />
        </tr>
      </thead>
      {groups.map(([g, list]) => (
        <tbody key={g ?? "all"}>
          {g && (
            <tr>
              <td colSpan={canPick ? 7 : 6} className="bg-slate-50 px-3 py-1 text-xs font-semibold uppercase text-slate-500 dark:bg-slate-900">
                {heading(g, list)}
              </td>
            </tr>
          )}
          {list.map((b) => (
            <tr
              key={String(b.id)}
              id={`bill-${b.id}`}
              onClick={() => onOpen(b.id)}
              className={`cursor-pointer border-t border-slate-100 hover:bg-slate-50 dark:border-slate-800 dark:hover:bg-slate-900 ${picked.has(b.id) ? "bg-teal-50 dark:bg-teal-950" : ""}`}
            >
              {canPick && <td className="px-3">{pickBox(b)}</td>}
              <td className="px-3 py-2">
                <button type="button" className="text-left font-medium hover:underline" onClick={(e) => (e.stopPropagation(), onOpen(b.id))}>
                  {b.vendor_name}
                </button>
                <span className="block">{subLine(b, placeName(b.unit_id), t)}</span>
              </td>
              <td className="whitespace-nowrap">{shortDate(b.due_date)}</td>
              <td className="text-right tabular-nums">{b.kind === BillKind.Credit ? t("bill.creditAmount", { amount: money(b.total_cents) }) : money(b.total_cents)}</td>
              <td className="text-right tabular-nums">{money(b.status === BillStatus.Posted ? owed(b) : 0n)}</td>
              <td className="pl-4">{billChip(b, on, t)}</td>
              <td className="pr-3 text-right text-lg text-slate-400" aria-hidden="true">
                ›
              </td>
            </tr>
          ))}
        </tbody>
      ))}
    </table>
  );
}

function PayMany({ bills, accounts, onPay, onClear }: { bills: BillView[]; accounts: AccountView[]; onPay: (date: string, account: bigint) => Promise<unknown>; onClear: () => void }) {
  const { t, tn } = useT();
  const [date, setDate] = useState(today());
  const [account, setAccount] = useState(accounts[0] ? String(accounts[0].id) : "");
  const [busy, setBusy] = useState(false);
  const total = bills.reduce((n, b) => n + owed(b), 0n);
  const vendors = new Set(bills.map((b) => b.vendor_name));
  return (
    <div
      role="region"
      aria-label={t("bill.payMany")}
      className="sticky bottom-20 z-30 flex flex-wrap items-end gap-3 rounded-xl bg-slate-900 p-3 text-sm text-white shadow-lg sm:bottom-4 dark:bg-slate-800"
    >
      <span className="mr-auto self-center">
        <b>{t("bill.selected", { n: bills.length, amount: money(total) })}</b>
        {vendors.size === 1 && <span className="ml-2 text-slate-300">{t("bill.allTo", { name: [...vendors][0] })}</span>}
      </span>
      <label className="text-xs text-slate-300">
        {t("bill.paidOn")}
        <input className={`${input} block text-slate-900`} type="date" value={date} onChange={(e) => setDate(e.target.value)} />
      </label>
      <label className="text-xs text-slate-300">
        {t("bill.paidFrom")}
        <select className={`${input} block text-slate-900`} value={account} onChange={(e) => setAccount(e.target.value)}>
          {accounts.map((a) => (
            <option key={String(a.id)} value={String(a.id)}>
              {a.name} {a.code}
            </option>
          ))}
        </select>
      </label>
      <button
        className={primary}
        disabled={busy || !account || !date}
        onClick={async () => {
          setBusy(true);
          try {
            await onPay(date, BigInt(account));
          } finally {
            setBusy(false);
          }
        }}
      >
        {tn("bill.payN", bills.length)}
      </button>
      <button className={`${button} text-white`} onClick={onClear}>
        {t("bill.clear")}
      </button>
    </div>
  );
}

function BillPanel({
  bill: b,
  on,
  place,
  accounts,
  rights,
  canApprove,
  who,
  openFile,
  onApprove,
  onSubmit,
  onVoid,
  onPay,
  comments,
}: {
  bill: BillView;
  on: string;
  place: string;
  accounts: AccountView[];
  rights: BillRights;
  canApprove: boolean;
  who: (principal?: string) => string;
  openFile?: (id: bigint) => Promise<{ url: string; pdf: boolean }>;
  onApprove: () => Promise<unknown>;
  onSubmit: () => Promise<unknown>;
  onVoid: () => Promise<unknown>;
  onPay: (date: string, cents: bigint, account: bigint) => Promise<boolean>;
  comments: ReactNode;
}) {
  const { t } = useT();
  const payFrom = payAccounts(accounts);
  const left = owed(b);
  const credit = b.kind === BillKind.Credit;
  const [amount, setAmount] = useState((Number(left) / 100).toFixed(2));
  const [date, setDate] = useState(today());
  const [account, setAccount] = useState(payFrom[0] ? String(payFrom[0].id) : "");
  const [busy, setBusy] = useState(false);
  const [file, setFile] = useState<{ url: string; pdf: boolean }>();
  const [fileError, setFileError] = useState<string>();
  useEffect(() => setAmount((Number(owed(b)) / 100).toFixed(2)), [b]);
  const accountName = (id: bigint) => {
    const a = accounts.find((x) => x.id === id);
    return a ? (
      <>
        {a.name} <span className="text-xs text-slate-500">{a.code}</span>
      </>
    ) : (
      String(id)
    );
  };
  const steps: [string, string, boolean][] = [
    [t("bill.step.entered"), who(b.created_by), true],
    [t("bill.step.approved"), who(b.approved_by), b.status === BillStatus.Posted || b.status === BillStatus.Paid],
    [t("bill.step.partPaid"), b.paid_cents > 0n ? money(b.paid_cents) : "", b.paid_cents > 0n],
    [t("bill.status.paid"), "", b.status === BillStatus.Paid],
  ];
  return (
    <div className="space-y-4 text-sm">
      <div className="pr-10">
        <p className="text-xs text-slate-500">{t("bill.billFrom", { name: b.vendor_name })}</p>
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-2xl font-semibold tabular-nums">{b.status === BillStatus.Posted ? t("bill.stillOwedAmount", { amount: money(left) }) : money(b.total_cents)}</h2>
          {billChip(b, on, t)}
        </div>
        <p className="text-xs text-slate-500">
          {[
            b.status === BillStatus.Posted ? t("bill.ofTotal", { amount: money(b.total_cents) }) : undefined,
            b.vendor_ref ? `#${b.vendor_ref}` : undefined,
            place,
            t("bill.billedOn", { date: shortDate(b.bill_date) }),
            t("bill.dueOn", { date: shortDate(b.due_date) }),
          ]
            .filter(Boolean)
            .join(" · ")}
        </p>
        {b.memo && <p className="mt-1">{b.memo}</p>}
        {b.duplicate_of !== undefined && <p className="mt-1 text-amber-700 dark:text-amber-300">{t("bill.sameNumberAs", { id: String(b.duplicate_of) })}</p>}
      </div>
      {b.status !== BillStatus.Void && b.status !== BillStatus.Draft && (
        <ol className="grid grid-cols-4 gap-1" aria-label={t("bill.path")}>
          {steps.map(([label, detail, done]) => (
            <li key={label} className={`border-t-4 pt-1 text-xs ${done ? "border-teal-600" : "border-slate-200 dark:border-slate-700"}`}>
              <b className="block text-slate-900 dark:text-slate-100">{label}</b>
              <span className="text-slate-500">{done ? detail : "—"}</span>
            </li>
          ))}
        </ol>
      )}
      {canApprove && (
        <div className="flex items-center gap-2 rounded-lg border border-amber-300 bg-amber-50 p-3 dark:border-amber-800 dark:bg-amber-950">
          <span className="mr-auto">{t("bill.waitsForYou")}</span>
          <button className={primary} onClick={onApprove}>
            {t("bill.approveAndPost")}
          </button>
        </div>
      )}
      {rights.pay && b.status === BillStatus.Posted && left > 0n && (
        <form
          aria-label={credit ? t("bill.recordRefund") : t("bill.recordPayment")}
          className="space-y-2 rounded-lg border border-teal-200 bg-teal-50 p-3 dark:border-teal-900 dark:bg-teal-950"
          onSubmit={async (e) => {
            e.preventDefault();
            const c = parseMoney(amount);
            if (c === null || c <= 0n || !account || !date) return;
            setBusy(true);
            try {
              await onPay(date, c, BigInt(account));
            } finally {
              setBusy(false);
            }
          }}
        >
          <h3 className="font-semibold">{credit ? t("bill.recordRefund") : t("bill.recordAPayment")}</h3>
          <div className="grid gap-2 sm:grid-cols-3">
            <label>
              {t("bill.amount")}
              <input className={`${input} block w-full`} aria-label={t("bill.paymentAmount")} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
            </label>
            <label>
              {t("bill.paidOn")}
              <input className={`${input} block w-full`} type="date" value={date} onChange={(e) => setDate(e.target.value)} />
            </label>
            <label>
              {t("bill.paidFrom")}
              <select className={`${input} block w-full`} value={account} onChange={(e) => setAccount(e.target.value)}>
                {payFrom.map((a) => (
                  <option key={String(a.id)} value={String(a.id)}>
                    {a.name} {a.code}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <button type="submit" className={primary} disabled={busy}>
            {t("bill.savePayment")}
          </button>
        </form>
      )}
      <section className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
        <h3 className="mb-1 font-semibold">{t("bill.whatItWasFor")}</h3>
        <ul>
          {b.lines.map((l, i) => (
            <li key={i} className="flex justify-between border-b border-slate-100 py-1 dark:border-slate-800">
              <span>
                {accountName(l.account_id)}
                {l.memo && <span className="block text-xs text-slate-500">{l.memo}</span>}
              </span>
              <span className="tabular-nums">{money(l.amount_cents)}</span>
            </li>
          ))}
          <li className="flex justify-between py-1 font-semibold">
            <span>{t("bill.total")}</span>
            <span className="tabular-nums">{money(b.total_cents)}</span>
          </li>
        </ul>
      </section>
      {b.file_id !== undefined && (
        <section className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
          <h3 className="mb-1 font-semibold">{t("bill.theBill")}</h3>
          {file ? (
            file.pdf ? (
              <a className="text-teal-700 underline" href={file.url} target="_blank" rel="noreferrer">
                {t("bill.openPdf")}
              </a>
            ) : (
              <img src={file.url} alt={t("bill.theBill")} className="max-h-96 rounded" />
            )
          ) : openFile ? (
            <button
              className={button}
              onClick={async () => {
                try {
                  setFile(await openFile(b.file_id!));
                } catch (e) {
                  setFileError(errText(e));
                }
              }}
            >
              {t("bill.showTheBill")}
            </button>
          ) : (
            <p className="text-slate-500">{t("bill.attached")}</p>
          )}
          {fileError && <p className="text-red-700">{fileError}</p>}
        </section>
      )}
      <section>{comments}</section>
      {rights.enter && (b.status === BillStatus.Draft || b.status === BillStatus.Submitted) && (
        <div className="flex flex-wrap gap-2">
          {b.status === BillStatus.Draft && (
            <button className={primary} onClick={onSubmit}>
              {t("bill.sendForApproval")}
            </button>
          )}
          <button className={`${button} ml-auto text-red-700`} onClick={onVoid}>
            {t("bill.void")}
          </button>
        </div>
      )}
    </div>
  );
}

type LineDraft = { account: string; amount: string };

export function BillForm({
  company,
  units,
  vendors,
  accounts,
  bills = [],
  upload,
  onAddVendor,
  onSave,
  onCancel,
}: {
  company: NodeView;
  units: NodeView[];
  vendors: VendorView[];
  accounts: AccountView[];
  /** Bills already loaded, to warn of a repeated vendor invoice number before saving. */
  bills?: readonly BillView[];
  upload?: (f: File) => Promise<bigint>;
  /** Add a vendor from the form; returns its id. */
  onAddVendor?: (name: string, termsDays: number) => Promise<bigint>;
  onSave: (b: BillInputView, submit: boolean) => Promise<BillView>;
  onCancel: () => void;
}) {
  const { t } = useT();
  const [vendor, setVendor] = useState(vendors[0]?.id !== undefined ? String(vendors[0].id) : "");
  const [credit, setCredit] = useState(false);
  const [ref, setRef] = useState("");
  const [date, setDate] = useState(today());
  const [due, setDue] = useState<string>();
  const [unit, setUnit] = useState(String(units[0]?.id ?? company.id));
  const [lines, setLines] = useState<LineDraft[]>([{ account: "", amount: "" }]);
  const [fileId, setFileId] = useState<bigint>();
  const [fileName, setFileName] = useState<string>();
  const [adding, setAdding] = useState(vendors.length === 0);
  const [newName, setNewName] = useState("");
  const [newTerms, setNewTerms] = useState("30");
  const [error, setError] = useState<string>();
  const [warning, setWarning] = useState<string>();
  const [busy, setBusy] = useState(false);
  const expenseAccounts = accounts.filter((a) => !a.archived && (a.account_type === AccountTypeKey.Expense || a.account_type === AccountTypeKey.Asset));
  const total = lines.reduce((n, l) => n + (parseMoney(l.amount) ?? 0n), 0n);
  const terms = vendors.find((v) => v.id !== undefined && String(v.id) === vendor)?.terms_days ?? 0;
  const dueDate = due ?? dueFrom(date, terms);
  const repeat = vendor ? sameNumber(bills, BigInt(vendor), ref) : undefined;

  const addVendor = async () => {
    if (!onAddVendor || !newName.trim()) return;
    setError(undefined);
    try {
      const id = await onAddVendor(newName.trim(), Number(newTerms || "0"));
      setVendor(String(id));
      setAdding(false);
      setNewName("");
    } catch (e) {
      setError(errText(e));
    }
  };
  const save = async (submit: boolean) => {
    setError(undefined);
    if (!vendor) return setError(t("bill.err.vendor"));
    const parsed = lines.map((l) => ({ account: l.account, cents: parseMoney(l.amount) }));
    if (parsed.some((l) => !l.account || l.cents === null || l.cents <= 0n)) return setError(t("bill.err.lines"));
    setBusy(true);
    try {
      const made = await onSave(
        {
          legal_entity_id: company.id,
          vendor_id: BigInt(vendor),
          kind: credit ? BillKind.Credit : BillKind.Bill,
          vendor_ref: ref.trim() || undefined,
          bill_date: date,
          // Left to the canister (bill date plus terms) unless changed here.
          due_date: due,
          unit_id: BigInt(unit),
          file_id: fileId,
          lines: parsed.map((l) => ({ account_id: BigInt(l.account), amount_cents: l.cents! })),
        },
        submit,
      );
      if (made.duplicate_of !== undefined) setWarning(t("bill.duplicate", { id: String(made.duplicate_of) }));
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form aria-label={t("bill.bill")} className="space-y-4 pr-8 text-sm" onSubmit={(e) => e.preventDefault()}>
      <h2 className="text-xl font-semibold">{t("bill.enterABill")}</h2>
      {upload && (
        <FileDrop
          label={t("bill.attachTheBill")}
          hint={t("bill.dropHint")}
          accept="image/*,application/pdf"
          fileName={fileName}
          onFile={async (f) => {
            try {
              setFileId(await upload(f));
              setFileName(f.name);
            } catch (err) {
              setError(errText(err));
            }
          }}
        />
      )}
      {fileId !== undefined && <p className="text-teal-700">{t("bill.attached")}</p>}
      <div className="grid gap-3 sm:grid-cols-2">
        <div>
          <label>
            {t("bill.vendor")}
            <select className={`${input} block w-full`} value={vendor} onChange={(e) => (setVendor(e.target.value), setDue(undefined))}>
              {vendors.map((v) => (
                <option key={String(v.id)} value={String(v.id)}>
                  {v.name}
                </option>
              ))}
            </select>
          </label>
          <span className="text-xs text-slate-500">
            {vendor && t("bill.paysIn", { n: terms })}
            {onAddVendor && !adding && (
              <button type="button" className="ml-2 text-teal-700 underline" onClick={() => setAdding(true)}>
                {t("bill.newVendorPlus")}
              </button>
            )}
          </span>
        </div>
        <label>
          {t("bill.vendorInvoiceNumber")}
          <input className={`${input} block w-full`} value={ref} maxLength={200} onChange={(e) => setRef(e.target.value)} />
        </label>
        {adding && onAddVendor && (
          <div className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-2 sm:col-span-2 dark:border-slate-800">
            <label>
              {t("bill.newVendor")}
              <input className={`${input} block`} value={newName} maxLength={200} onChange={(e) => setNewName(e.target.value)} />
            </label>
            <label>
              {t("bill.termsDays")}
              <input className={`${input} block w-20`} inputMode="numeric" value={newTerms} onChange={(e) => setNewTerms(e.target.value.replace(/\D/g, ""))} />
            </label>
            <button type="button" className={button} disabled={!newName.trim()} onClick={addVendor}>
              {t("bill.addVendor")}
            </button>
          </div>
        )}
        <label>
          {t("bill.billDate")}
          <input className={`${input} block w-full`} type="date" value={date} onChange={(e) => setDate(e.target.value)} />
        </label>
        <label>
          {t("bill.due")}
          <input className={`${input} block w-full`} type="date" aria-label={t("bill.due")} value={dueDate} onChange={(e) => setDue(e.target.value || undefined)} />
          {due === undefined && vendor && <span className="text-xs text-slate-500">{t("bill.fromTerms", { n: terms })}</span>}
        </label>
        <label>
          {t("bill.location")}
          <select className={`${input} block w-full`} value={unit} onChange={(e) => setUnit(e.target.value)}>
            {[company, ...units].map((u) => (
              <option key={String(u.id)} value={String(u.id)}>
                {u.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-2 self-end">
          <input type="checkbox" className="h-5 w-5" checked={credit} onChange={(e) => setCredit(e.target.checked)} /> {t("bill.creditNote")}
        </label>
      </div>
      {repeat && (
        <p role="status" className="rounded-lg border border-amber-300 bg-amber-50 p-2 text-amber-800 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-200">
          {t("bill.sameNumberBefore", { id: String(repeat.id), date: shortDate(repeat.bill_date) })}
        </p>
      )}
      <section className="space-y-2 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
        <h3 className="font-semibold">{t("bill.whatItWasFor")}</h3>
        {lines.map((l, i) => (
          <div key={i} className="flex gap-2">
            <select
              className={`${input} min-w-0 flex-1`}
              aria-label={`Account ${i + 1}`}
              value={l.account}
              onChange={(e) => setLines(lines.map((x, j) => (j === i ? { ...x, account: e.target.value } : x)))}
            >
              <option value="">{t("bill.account")}</option>
              {expenseAccounts.map((a) => (
                <option key={String(a.id)} value={String(a.id)}>
                  {a.code} {a.name}
                </option>
              ))}
            </select>
            <input
              className={`${input} w-32 text-right`}
              aria-label={t("bill.amountN", { n: i + 1 })}
              inputMode="decimal"
              value={l.amount}
              onChange={(e) => setLines(lines.map((x, j) => (j === i ? { ...x, amount: e.target.value } : x)))}
            />
            {lines.length > 1 && (
              <button type="button" className={button} aria-label={t("bill.removeLine", { n: i + 1 })} onClick={() => setLines(lines.filter((_, j) => j !== i))}>
                ✕
              </button>
            )}
          </div>
        ))}
        <div className="flex items-center">
          <button type="button" className={button} onClick={() => setLines([...lines, { account: "", amount: "" }])}>
            {t("bill.addLine")}
          </button>
          <b className="ml-auto tabular-nums">{t("bill.totalAmount", { amount: money(total) })}</b>
        </div>
      </section>
      <p className="text-xs text-slate-500">{t("bill.whatHappensNext")}</p>
      <div className="flex flex-wrap gap-2">
        <button type="button" className={primary} disabled={busy} onClick={() => save(true)}>
          {t("bill.saveAndSendFor")}
        </button>
        <button type="button" className={button} disabled={busy} onClick={() => save(false)}>
          {t("bill.saveDraft")}
        </button>
        <button type="button" className={button} onClick={onCancel}>
          {t("bill.cancel")}
        </button>
      </div>
      {warning && (
        <p role="status" className="text-amber-700">
          {warning}
        </p>
      )}
      {error && (
        <p role="alert" className="text-red-700">
          {error}
        </p>
      )}
    </form>
  );
}

function Aging({ rows }: { rows: BillAgingRow[] }) {
  const { t } = useT();
  if (rows.length === 0) return <p className="text-sm text-slate-500">{t("bill.nothingToPay")}</p>;
  return (
    <section aria-labelledby="bill-aging" className="space-y-2">
      <h2 id="bill-aging" className="text-lg font-semibold">
        {t("bill.whatWeOweBy")}
      </h2>
      <table className={table}>
        <thead>
          <tr>
            <th className={th}>{t("bill.vendor")}</th>
            <th className={`${th} text-right`}>{t("bill.current")}</th>
            <th className={`${th} text-right`}>1–30</th>
            <th className={`${th} text-right`}>31–60</th>
            <th className={`${th} text-right`}>61–90</th>
            <th className={`${th} text-right`}>{t("bill.over90")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r) => (
            <tr key={String(r.vendor_id)} className="border-t border-slate-100 dark:border-slate-800">
              <td className="py-1">{r.vendor_name}</td>
              {[r.current_cents, r.days_1_30_cents, r.days_31_60_cents, r.days_61_90_cents, r.over_90_cents].map((c, i) => (
                <td key={i} className="text-right tabular-nums">
                  {money(c)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

/** Expenses › Vendors (board 145): the vendor list moved off the bills page; terms and archive. */
export function VendorsList({ api, company, canEdit }: { api: Api; company: NodeView; canEdit: boolean }) {
  const { t } = useT();
  const qc = useQueryClient();
  const vendors = useQuery({ queryKey: ["list_vendors", String(company.id)], queryFn: async () => ok(await api.list_vendors(company.id)) });
  const [editing, setEditing] = useState<VendorView>();
  const [error, setError] = useState<string>();
  const save = async (v: VendorView) => {
    setError(undefined);
    try {
      ok(await api.save_vendor({ ...v, name: v.name.trim(), legal_entity_id: company.id }));
      setEditing(undefined);
      await qc.invalidateQueries({ queryKey: ["list_vendors"] });
    } catch (e) {
      setError(errText(e));
    }
  };
  return (
    <section aria-labelledby="vendors" className="space-y-3">
      <div className="flex items-center">
        <h2 id="vendors" className="mr-auto text-lg font-semibold">
          {t("bill.vendors")}
        </h2>
        {canEdit && (
          <button className={primary} onClick={() => setEditing({ name: "", terms_days: 30, archived: false, legal_entity_id: company.id })}>
            {t("bill.addVendor")}
          </button>
        )}
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      {editing && (
        <form
          aria-label={t("bill.vendor")}
          className="flex flex-wrap items-end gap-2 rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800"
          onSubmit={(e) => (e.preventDefault(), save(editing))}
        >
          <label>
            {t("bill.name")}
            <input className={`${input} block`} value={editing.name} maxLength={200} onChange={(e) => setEditing({ ...editing, name: e.target.value })} />
          </label>
          <label>
            {t("bill.termsDays")}
            <input
              className={`${input} block w-20`}
              inputMode="numeric"
              value={String(editing.terms_days)}
              onChange={(e) => setEditing({ ...editing, terms_days: Number(e.target.value.replace(/\D/g, "") || "0") })}
            />
          </label>
          {editing.id !== undefined && (
            <label className="flex items-center gap-2 self-center">
              <input type="checkbox" className="h-5 w-5" checked={editing.archived} onChange={(e) => setEditing({ ...editing, archived: e.target.checked })} /> {t("bill.archived")}
            </label>
          )}
          <button type="submit" className={primary} disabled={!editing.name.trim()}>
            {t("bill.saveVendor")}
          </button>
          <button type="button" className={button} onClick={() => setEditing(undefined)}>
            {t("bill.cancel")}
          </button>
        </form>
      )}
      {(vendors.data ?? []).length === 0 ? (
        <p className="text-sm text-slate-500">{t("bill.noVendorsYet")}</p>
      ) : (
        <table className={table}>
          <thead>
            <tr>
              <th className={th}>{t("bill.vendor")}</th>
              <th className={th}>{t("bill.terms")}</th>
              <th className={th} />
            </tr>
          </thead>
          <tbody>
            {vendors.data!.map((v) => (
              <tr key={String(v.id)} className="border-t border-slate-100 dark:border-slate-800">
                <td className="py-2">
                  {v.name}
                  {v.archived && <span className="ml-2 text-slate-500">({t("bill.archived")})</span>}
                </td>
                <td>{t("bill.paysIn", { n: v.terms_days })}</td>
                <td className="text-right">
                  {canEdit && (
                    <button className={button} aria-label={t("bill.editName", { name: v.name })} onClick={() => setEditing(v)}>
                      {t("bill.edit")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </section>
  );
}
