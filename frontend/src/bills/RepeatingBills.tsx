// Repeating bills (#299; board 29): rent, software and other bills entered on
// schedule and sent for approval. They are never posted on their own.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ApiFailure, ok, type Api } from "../api/organization";
import {
  AccountTypeKey,
  RepeatAction,
  RepeatEvery,
  RepeatState,
  type AccountView,
  type BillRepeatView,
  type NewBillRepeat,
  type NodeView,
  type RepeatEnds,
  type VendorView,
} from "../bindings/organization/organization";
import { money, parseMoney, today } from "../books/money";
import { button, input, primary, table, th } from "../books/style";
import { dateLocale, getLang, translate, useT, type MessageKey } from "../i18n";
import { RowActions } from "../ui/RowActions";

const EVERY: Record<RepeatEvery, MessageKey> = {
  [RepeatEvery.Week]: "rep.week",
  [RepeatEvery.Month]: "rep.month",
  [RepeatEvery.Quarter]: "rep.quarter",
  [RepeatEvery.Year]: "rep.year",
};

const STATE: Record<RepeatState, MessageKey> = {
  [RepeatState.Active]: "rep.active",
  [RepeatState.Paused]: "rep.paused",
  [RepeatState.Stopped]: "rep.stopped",
  [RepeatState.Ended]: "rep.ended",
};

const tr = (k: MessageKey, v?: Record<string, string>) => translate(getLang(), k, v);

function ordinal(n: number): string {
  const s = n % 100 >= 11 && n % 100 <= 13 ? "th" : (["th", "st", "nd", "rd"][n % 10] ?? "th");
  return `${n}${s}`;
}

/** "Month, 1st", "Week, Mon", "Quarter", "Year". */
export function everyText(every: RepeatEvery, start: string): string {
  const [y, m, d] = start.split("-").map(Number);
  if (every === RepeatEvery.Week) return tr("rep.weekOn", { day: new Date(Date.UTC(y, m - 1, d)).toLocaleDateString(dateLocale(), { weekday: "short", timeZone: "UTC" }) });
  if (every === RepeatEvery.Month) return tr("rep.monthOn", { day: getLang() === "en" ? ordinal(d) : String(d) });
  return tr(EVERY[every]);
}

/** The next few dates, for the form's preview; mirrors the canister's rule for short months. */
export function nextDates(every: RepeatEvery, start: string, n = 3): string[] {
  const [y, m, d] = start.split("-").map(Number);
  if (!y || !m || !d) return [];
  const step = { [RepeatEvery.Month]: 1, [RepeatEvery.Quarter]: 3, [RepeatEvery.Year]: 12, [RepeatEvery.Week]: 0 }[every];
  return Array.from({ length: n }, (_, k) => {
    if (step === 0) return new Date(Date.UTC(y, m - 1, d + 7 * k)).toISOString().slice(0, 10);
    const months = m - 1 + step * k;
    const last = new Date(Date.UTC(y, months + 1, 0)).getUTCDate();
    return new Date(Date.UTC(y, months, Math.min(d, last))).toISOString().slice(0, 10);
  });
}

export function RepeatingBills(p: {
  company: bigint;
  repeats: BillRepeatView[];
  vendors: VendorView[];
  accounts: AccountView[];
  units: NodeView[];
  canEdit: boolean;
  onSave: (r: NewBillRepeat) => Promise<unknown>;
  onAction: (id: bigint, a: RepeatAction) => Promise<unknown>;
}) {
  const { t } = useT();
  const [adding, setAdding] = useState(false);
  return (
    <section aria-labelledby="repeating-bills" className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="repeating-bills" className="text-lg font-semibold">
          {t("rep.title")}
        </h2>
        {p.canEdit && !adding && (
          <button className={button} onClick={() => setAdding(true)}>
            {t("rep.add")}
          </button>
        )}
      </div>
      {adding && (
        <RepeatForm
          {...p}
          done={async (r) => {
            if (r) await p.onSave(r);
            setAdding(false);
          }}
        />
      )}
      {p.repeats.length > 0 ? (
        <table className={table}>
          <thead>
            <tr>
              {(["rep.col.vendor", "rep.col.every", "checks.col.amount", "rep.col.next", "checks.col.status", ""] as const).map((h, i) => (
                <th key={i} className={`${th} ${h === "checks.col.amount" ? "text-right" : ""}`}>
                  {h && t(h)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {p.repeats.map((r) => (
              <tr key={String(r.id)} className="border-t border-slate-200 dark:border-slate-800">
                <td className="py-1">{r.vendor_name}</td>
                <td>{everyText(r.every, r.start_on)}</td>
                <td className="text-right tabular-nums">{money(r.total_cents)}</td>
                <td>{r.next_on ?? ""}</td>
                <td className={r.state === RepeatState.Paused ? "text-amber-700 dark:text-amber-300" : ""}>
                  {t(STATE[r.state])}
                  {r.paused_reason ? `: ${r.paused_reason}` : ""}
                </td>
                <td className="text-right">
                  <RowActions>
                    {p.canEdit && r.state === RepeatState.Active && (
                      <button className={button} aria-label={t("rep.pauseName", { name: r.vendor_name })} onClick={() => p.onAction(r.id, RepeatAction.Pause)}>
                        {t("ret.pause")}
                      </button>
                    )}
                    {p.canEdit && r.state === RepeatState.Paused && (
                      <button className={button} aria-label={t("rep.resumeName", { name: r.vendor_name })} onClick={() => p.onAction(r.id, RepeatAction.Resume)}>
                        {t("ret.resume")}
                      </button>
                    )}
                    {p.canEdit && (r.state === RepeatState.Active || r.state === RepeatState.Paused) && (
                      <button className={button} aria-label={t("rep.stopName", { name: r.vendor_name })} onClick={() => p.onAction(r.id, RepeatAction.Stop)}>
                        {t("rep.stop")}
                      </button>
                    )}
                  </RowActions>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="text-sm text-slate-500">{t("rep.none")}</p>
      )}
      <p className="text-xs text-slate-500">{t("rep.note")}</p>
    </section>
  );
}

function RepeatForm(p: { company: bigint; vendors: VendorView[]; accounts: AccountView[]; units: NodeView[]; done: (r?: NewBillRepeat) => Promise<void> }) {
  const { t } = useT();
  const vendors = p.vendors.filter((v) => !v.archived);
  const expenses = p.accounts.filter((a) => !a.archived && a.account_type === AccountTypeKey.Expense);
  const [vendor, setVendor] = useState(vendors[0]?.id !== undefined ? String(vendors[0].id) : "");
  const [amount, setAmount] = useState("");
  const [account, setAccount] = useState(expenses[0] ? String(expenses[0].id) : "");
  const [unit, setUnit] = useState(p.units[0] ? String(p.units[0].id) : "");
  const [every, setEvery] = useState<RepeatEvery>(RepeatEvery.Month);
  const [start, setStart] = useState(today());
  const [ends, setEnds] = useState<"never" | "after" | "on">("never");
  const [count, setCount] = useState("12");
  const [endOn, setEndOn] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(undefined);
    const cents = parseMoney(amount);
    if (!vendor || !account || !unit) return setError(t("rep.err.pick"));
    if (cents === null || cents <= 0n) return setError(t("checks.err.amount"));
    let end: RepeatEnds = { __kind__: "Never", Never: null };
    if (ends === "after") {
      if (!/^\d+$/.test(count) || Number(count) < 1) return setError(t("rep.err.count"));
      end = { __kind__: "After", After: Number(count) };
    } else if (ends === "on") {
      if (!endOn) return setError(t("rep.err.end"));
      end = { __kind__: "On", On: endOn };
    }
    setBusy(true);
    try {
      await p.done({
        legal_entity_id: p.company,
        vendor_id: BigInt(vendor),
        unit_id: BigInt(unit),
        lines: [{ account_id: BigInt(account), amount_cents: cents }],
        every,
        start_on: start,
        ends: end,
      });
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }
  const preview = nextDates(every, start);
  return (
    <form onSubmit={submit} aria-label={t("rep.add")} className="grid gap-2 rounded-lg border border-slate-200 p-3 text-sm sm:grid-cols-3 dark:border-slate-800">
      <label>
        {t("rep.col.vendor")}
        <select className={`${input} block w-full`} value={vendor} onChange={(e) => setVendor(e.target.value)}>
          {vendors.map((v) => (
            <option key={String(v.id)} value={String(v.id)}>
              {v.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t("checks.col.amount")}
        <input className={`${input} block w-full`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
      </label>
      <label>
        {t("rep.account")}
        <select className={`${input} block w-full`} value={account} onChange={(e) => setAccount(e.target.value)}>
          {expenses.map((a) => (
            <option key={String(a.id)} value={String(a.id)}>
              {a.code} {a.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t("rep.location")}
        <select className={`${input} block w-full`} value={unit} onChange={(e) => setUnit(e.target.value)}>
          {p.units.map((u) => (
            <option key={String(u.id)} value={String(u.id)}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t("rep.howOften")}
        <select className={`${input} block w-full`} value={every} onChange={(e) => setEvery(e.target.value as RepeatEvery)}>
          {Object.values(RepeatEvery).map((k) => (
            <option key={k} value={k}>
              {t(EVERY[k])}
            </option>
          ))}
        </select>
      </label>
      <label>
        {t("rep.first")}
        <input type="date" className={`${input} block w-full`} value={start} onChange={(e) => setStart(e.target.value)} required />
      </label>
      <fieldset className="sm:col-span-3">
        <legend>{t("rep.ends")}</legend>
        <div className="flex flex-wrap items-center gap-3">
          <label>
            <input type="radio" name="ends" checked={ends === "never"} onChange={() => setEnds("never")} /> {t("rep.never")}
          </label>
          <label>
            <input type="radio" name="ends" checked={ends === "after"} onChange={() => setEnds("after")} /> {t("rep.after")}
          </label>
          {ends === "after" && <input aria-label={t("rep.count")} className={`${input} w-20`} inputMode="numeric" value={count} onChange={(e) => setCount(e.target.value)} />}
          <label>
            <input type="radio" name="ends" checked={ends === "on"} onChange={() => setEnds("on")} /> {t("rep.onDate")}
          </label>
          {ends === "on" && <input aria-label={t("rep.endDate")} type="date" className={input} value={endOn} onChange={(e) => setEndOn(e.target.value)} />}
        </div>
      </fieldset>
      {preview.length > 0 && <p className="text-slate-500 sm:col-span-3">{t("rep.preview", { dates: preview.join(", ") })}</p>}
      <div className="flex gap-2 sm:col-span-3">
        <button type="submit" className={primary} disabled={busy}>
          {t("rep.save")}
        </button>
        <button type="button" className={button} onClick={() => p.done()}>
          {t("checks.cancel")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-red-700 sm:col-span-3">
          {error}
        </p>
      )}
    </form>
  );
}

/** Repeating bills on their own page (Bills to pay › Repeating bills, board 145): loads what the list needs. */
export function RepeatingBillsPanel({ api, company, units, canEdit }: { api: Api; company: NodeView; units: NodeView[]; canEdit: boolean }) {
  const qc = useQueryClient();
  const entity = company.id;
  const [error, setError] = useState<string>();
  const repeats = useQuery({ queryKey: ["list_bill_repeats", String(entity)], queryFn: async () => ok(await api.list_bill_repeats(entity)) });
  const vendors = useQuery({ queryKey: ["list_vendors", String(entity)], queryFn: async () => ok(await api.list_vendors(entity)) });
  const accounts = useQuery({ queryKey: ["list_accounts", String(entity)], queryFn: async () => ok(await api.list_accounts(entity)) });
  const refresh = () => qc.invalidateQueries({ queryKey: ["list_bill_repeats"] });
  const run = async (f: () => Promise<unknown>) => {
    setError(undefined);
    try {
      await f();
      await refresh();
    } catch (e) {
      setError(e instanceof ApiFailure ? e.message : translate(getLang(), "bill.unreachable"));
    }
  };
  return (
    <div className="space-y-2">
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      <RepeatingBills
        company={entity}
        repeats={repeats.data ?? []}
        vendors={vendors.data ?? []}
        accounts={accounts.data ?? []}
        units={units}
        canEdit={canEdit}
        onSave={async (r) => {
          ok(await api.save_bill_repeat(r));
          await refresh();
        }}
        onAction={(id, a) => run(async () => ok(await api.set_bill_repeat_state(id, a)))}
      />
    </div>
  );
}
