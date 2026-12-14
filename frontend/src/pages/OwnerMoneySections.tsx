import { csvCell } from "../search/csv";
// Business setup, owner only (#74 part 3; mockup board 17): loans, and past
// years uploaded from a template. Past-year totals are for charts only and never
// post to the books. The canister refuses everyone but the owner.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, type LoanTermsView, type LoanView, type NodeView, type PastMonthRow, type PastYearsSummary } from "../bindings/organization/organization";
import { dollars, parseDollars } from "./AdminPage";
import { parsePercent, percent } from "./CatalogsSection";
import { dateLocale, formatDate, getLang, translate, useT, type MessageKey, type Vars } from "../i18n";

const tr = (key: MessageKey, vars?: Vars) => translate(getLang(), key, vars);

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";
const whole = (c: bigint) => dollars(c).replace(/\.00$/, "");

/** The terms in force on `today` (YYYY-MM-DD): the latest on or before it, else the first. */
export function currentTerms(l: LoanView, today: string): LoanTermsView | undefined {
  const past = l.terms.filter((t) => t.effective_on <= today);
  return past[past.length - 1] ?? l.terms[0];
}

export function balanceText(l: LoanView): string {
  return l.credit_limit_cents !== undefined ? tr("money.balanceOf", { balance: whole(l.balance_cents), limit: whole(l.credit_limit_cents) }) : whole(l.balance_cents);
}

export function rateText(l: LoanView, t: LoanTermsView | undefined): string {
  if (!t) return "";
  return l.variable_rate ? tr("money.rateVariable", { rate: percent(t.rate_bp) }) : percent(t.rate_bp);
}

// ---- Loans ----

export type LoanActions = {
  save: (l: LoanView) => Promise<unknown>;
  setTerms: (id: bigint, t: LoanTermsView) => Promise<unknown>;
  archive: (id: bigint, archived: boolean) => Promise<unknown>;
};

export function LoansSection() {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["loans", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.list_loans()) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: () => qc.invalidateQueries({ queryKey: key }) });
  const actions: LoanActions = {
    save: (l) => m.mutateAsync(async () => ok(await api!.save_loan(l))),
    setTerms: (id, t) => m.mutateAsync(async () => ok(await api!.set_loan_terms(id, t))),
    archive: (id, a) => m.mutateAsync(async () => ok(await api!.archive_loan(id, a))),
  };
  if (q.isLoading) return <p>{t("money.loadingLoans")}</p>;
  if (q.error) return <p role="alert">{q.error.message}</p>;
  return <LoansScreen loans={q.data ?? []} actions={actions} />;
}

export function LoansScreen({ loans, actions, today = new Date().toISOString().slice(0, 10) }: { loans: LoanView[]; actions: LoanActions; today?: string }) {
  const { t } = useT();
  const [open, setOpen] = useState<string>();
  return (
    <section aria-label={t("money.loans")}>
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold">{t("money.loans")}</h2>
          <p className="text-sm text-slate-500">{t("money.moneyYouOweToday")}</p>
        </div>
        {open !== "new" && (
          <button type="button" className={button} onClick={() => setOpen("new")}>
            + Add a loan
          </button>
        )}
      </div>
      {open === "new" && (
        <div className="mt-3">
          <LoanForm onSave={actions.save} done={() => setOpen(undefined)} />
        </div>
      )}
      <div className="mt-3 overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="text-slate-500">
            <tr>
              {(["money.loan", "money.lender", "money.balanceToday", "money.rateAYear", "money.monthlyPayment", "money.ends", "money.paysFor", ""] as const).map((h) => (
                <th key={h} className="py-1 pr-3 font-normal">
                  {h && t(h)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
            {loans.map((l) => {
              const id = l.id!.toString();
              const terms = currentTerms(l, today);
              if (open === id || open === `terms-${id}`)
                return (
                  <tr key={id}>
                    <td colSpan={8} className="py-2">
                      {open === id ? (
                        <LoanForm item={l} onSave={actions.save} done={() => setOpen(undefined)} />
                      ) : (
                        <TermsForm loan={l} onSave={(x) => actions.setTerms(l.id!, x)} done={() => setOpen(undefined)} />
                      )}
                    </td>
                  </tr>
                );
              return (
                <tr key={id} className={l.archived ? "text-slate-500" : ""}>
                  <td className="py-2 pr-3">
                    {l.name}
                    {l.archived && <span className="ml-2 text-xs">{t("money.archived")}</span>}
                  </td>
                  <td className="py-2 pr-3">{l.lender}</td>
                  <td className="py-2 pr-3">{balanceText(l)}</td>
                  <td className="py-2 pr-3">{rateText(l, terms)}</td>
                  <td className="py-2 pr-3">{terms ? (terms.payment_cents === undefined ? t("money.interestOnly") : whole(terms.payment_cents)) : ""}</td>
                  <td className="py-2 pr-3">{l.ends_on ? formatDate(getLang(), l.ends_on) : ""}</td>
                  <td className="py-2 pr-3">{l.pays_for}</td>
                  <td className="whitespace-nowrap py-2 text-right">
                    {!l.archived && (
                      <>
                        <button type="button" className={`${button} mr-2`} aria-label={t("money.editName", { name: l.name })} onClick={() => setOpen(id)}>
                          {t("money.edit")}
                        </button>
                        <button type="button" className={`${button} mr-2`} aria-label={t("money.changeRateFor", { name: l.name })} onClick={() => setOpen(`terms-${id}`)}>
                          {t("money.changeRate")}
                        </button>
                      </>
                    )}
                    <button type="button" className={button} aria-label={`${l.archived ? "Restore" : "Archive"} ${l.name}`} onClick={() => actions.archive(l.id!, !l.archived)}>
                      {l.archived ? "Restore" : "Archive"}
                    </button>
                  </td>
                </tr>
              );
            })}
            {loans.length === 0 && (
              <tr>
                <td colSpan={8} className="py-3 text-slate-500">
                  {t("money.noLoansYet")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      <p className="mt-2 text-xs text-slate-500">{t("money.changeARateOr")}</p>
    </section>
  );
}

function useSubmit<T>(build: () => T | string, onSave: (t: T) => Promise<unknown>, done: () => void) {
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const v = build();
    if (typeof v === "string") return setError(v);
    setBusy(true);
    try {
      await onSave(v);
      done();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return { error, busy, submit };
}

function Buttons({ busy, done, error }: { busy: boolean; done: () => void; error?: string }) {
  const { t } = useT();
  return (
    <>
      <div className="flex items-end gap-2 sm:col-span-3">
        <button type="submit" className={primary} disabled={busy}>
          {t("money.save")}
        </button>
        <button type="button" className={button} onClick={done}>
          {t("money.cancel")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-3 dark:text-red-400">
          {error}
        </p>
      )}
    </>
  );
}

const centsText = (c: bigint | undefined) => (c === undefined ? "" : (Number(c) / 100).toFixed(2).replace(/\.00$/, ""));

function termsFrom(date: string, rate: string, payment: string, interestOnly: boolean): LoanTermsView | string {
  if (!date) return tr("money.err.rateDate");
  const r = parsePercent(rate);
  if (r === null || r === undefined || r < 0) return tr("money.err.rate");
  const p = interestOnly ? undefined : parseDollars(payment);
  if (p === null) return tr("money.err.payment");
  return { effective_on: date, rate_bp: r, payment_cents: p };
}

function LoanForm({ item, onSave, done }: { item?: LoanView; onSave: LoanActions["save"]; done: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(item?.name ?? "");
  const [lender, setLender] = useState(item?.lender ?? "");
  const [balance, setBalance] = useState(centsText(item?.balance_cents));
  const [limit, setLimit] = useState(centsText(item?.credit_limit_cents));
  const [variable, setVariable] = useState(item?.variable_rate ?? false);
  const [ends, setEnds] = useState(item?.ends_on ?? "");
  const [paysFor, setPaysFor] = useState(item?.pays_for ?? "");
  const [from, setFrom] = useState(new Date().toISOString().slice(0, 10));
  const [rate, setRate] = useState("");
  const [payment, setPayment] = useState("");
  const [interestOnly, setInterestOnly] = useState(false);
  const build = (): LoanView | string => {
    const b = parseDollars(balance);
    if (b === null || b === undefined) return t("money.err.balance");
    const lim = parseDollars(limit);
    if (lim === null) return t("money.err.limit");
    let terms = item?.terms ?? [];
    if (!item) {
      const t = termsFrom(from, rate, payment, interestOnly);
      if (typeof t === "string") return t;
      terms = [t];
    }
    return { id: item?.id, name, lender, balance_cents: b, credit_limit_cents: lim, variable_rate: variable, ends_on: ends || undefined, pays_for: paysFor.trim(), archived: false, terms };
  };
  const { error, busy, submit } = useSubmit(build, onSave, done);
  return (
    <form onSubmit={submit} className="grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-3 dark:border-slate-800">
      <label className="grid gap-1 text-sm">
        {t("money.loan")}
        <input className={input} value={name} required maxLength={120} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("money.lender")}
        <input className={input} value={lender} required maxLength={120} onChange={(e) => setLender(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("money.balanceToday")}
        <input className={input} value={balance} required inputMode="decimal" onChange={(e) => setBalance(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("money.creditLimitLinesOf")}
        <input className={input} value={limit} inputMode="decimal" onChange={(e) => setLimit(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("money.ends")}
        <input type="date" className={input} value={ends} onChange={(e) => setEnds(e.target.value)} />
      </label>
      <label className="flex items-end gap-2 text-sm">
        <input type="checkbox" checked={variable} onChange={(e) => setVariable(e.target.checked)} />
        {t("money.variableRate")}
      </label>
      <label className="grid gap-1 text-sm sm:col-span-3">
        {t("money.paysFor")}
        <input className={input} value={paysFor} maxLength={120} placeholder={t("money.sanJoseLocation")} onChange={(e) => setPaysFor(e.target.value)} />
      </label>
      {!item && (
        <>
          <label className="grid gap-1 text-sm">
            {t("money.rateAYear")}
            <input className={input} value={rate} placeholder="7.5%" onChange={(e) => setRate(e.target.value)} />
          </label>
          <label className="grid gap-1 text-sm">
            {t("money.monthlyPayment")}
            <input className={input} value={payment} disabled={interestOnly} inputMode="decimal" onChange={(e) => setPayment(e.target.value)} />
          </label>
          <label className="grid gap-1 text-sm">
            {t("money.since")}
            <input type="date" className={input} value={from} onChange={(e) => setFrom(e.target.value)} />
          </label>
          <label className="flex items-center gap-2 text-sm sm:col-span-3">
            <input type="checkbox" checked={interestOnly} onChange={(e) => setInterestOnly(e.target.checked)} />
            {t("money.interestOnly")}
          </label>
        </>
      )}
      <Buttons busy={busy} done={done} error={error} />
    </form>
  );
}

function TermsForm({ loan, onSave, done }: { loan: LoanView; onSave: (t: LoanTermsView) => Promise<unknown>; done: () => void }) {
  const { t } = useT();
  const last = loan.terms[loan.terms.length - 1];
  const [from, setFrom] = useState(new Date().toISOString().slice(0, 10));
  const [rate, setRate] = useState(last ? percent(last.rate_bp) : "");
  const [payment, setPayment] = useState(centsText(last?.payment_cents));
  const [interestOnly, setInterestOnly] = useState(last ? last.payment_cents === undefined : false);
  const { error, busy, submit } = useSubmit(() => termsFrom(from, rate, payment, interestOnly), onSave, done);
  return (
    <form onSubmit={submit} className="grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-3 dark:border-slate-800">
      <p className="text-sm font-medium sm:col-span-3">New rate for {loan.name}</p>
      <label className="grid gap-1 text-sm">
        {t("money.startsOn")}
        <input type="date" className={input} value={from} onChange={(e) => setFrom(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("money.rateAYear")}
        <input className={input} value={rate} onChange={(e) => setRate(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("money.monthlyPayment")}
        <input className={input} value={payment} disabled={interestOnly} inputMode="decimal" onChange={(e) => setPayment(e.target.value)} />
      </label>
      <label className="flex items-center gap-2 text-sm sm:col-span-3">
        <input type="checkbox" checked={interestOnly} onChange={(e) => setInterestOnly(e.target.checked)} />
        {t("money.interestOnly")}
      </label>
      <Buttons busy={busy} done={done} error={error} />
    </form>
  );
}

// ---- Past years ----

export const TEMPLATE_HEADER = ["month", "location", "revenue", "labor", "rent", "other_costs", "customers", "staff"];

/** Places a past-year row can belong to. */
export function pastYearPlaces(nodes: readonly NodeView[]): NodeView[] {
  return nodes.filter((n) => !n.archived && (n.kind === NodeKindKey.Location || n.kind === NodeKindKey.HeadOffice || n.kind === NodeKindKey.HoldingOffice));
}

/** A CSV template with a sample row per location for last month. */
export function templateCsv(places: readonly NodeView[], now = new Date()): string {
  const d = new Date(now.getFullYear(), now.getMonth() - 1, 1);
  const month = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
  // Names are neutralised so a spreadsheet never runs them as formulas (#202).
  const q = csvCell;
  const rows = places.map((p) => [month, q(p.name), "0", "0", "0", "0", "", ""].join(","));
  return [TEMPLATE_HEADER.join(","), ...rows].join("\n") + "\n";
}

/** Drops the quote our templates put before a field that starts like a formula (#202). */
const unguard = (f: string) => (/^'[=+\-@\t\r]/.test(f) ? f.slice(1) : f);

/** Splits CSV text into rows of fields, with quoted fields. */
export function splitCsv(text: string): string[][] {
  const out: string[][] = [];
  let row: string[] = [];
  let f = "";
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') {
        f += '"';
        i++;
      } else if (c === '"') quoted = false;
      else f += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") {
      row.push(unguard(f));
      f = "";
    } else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      row.push(unguard(f));
      out.push(row);
      row = [];
      f = "";
    } else f += c;
  }
  if (f !== "" || row.length) {
    row.push(unguard(f));
    out.push(row);
  }
  return out.filter((r) => r.some((x) => x.trim() !== ""));
}

export interface ParsedPastYears {
  rows: PastMonthRow[];
  errors: string[];
}

/** Reads the template: month YYYY-MM, location by name, dollar amounts, optional counts. */
export function parsePastYears(text: string, places: readonly NodeView[]): ParsedPastYears {
  const lines = splitCsv(text.replace(/^﻿/, ""));
  const errors: string[] = [];
  const rows: PastMonthRow[] = [];
  if (lines.length === 0) return { rows, errors: [tr("money.err.empty")] };
  const head = lines[0].map((h) => h.trim().toLowerCase());
  const col = (name: string) => head.indexOf(name);
  const missing = TEMPLATE_HEADER.slice(0, 6).filter((h) => col(h) < 0);
  if (missing.length) return { rows, errors: [tr("money.err.columns", { columns: missing.join(", ") })] };
  const byName = new Map(places.map((p) => [p.name.trim().toLowerCase(), p.id]));
  lines.slice(1).forEach((r, i) => {
    const at = tr("money.row", { n: i + 2 });
    const get = (name: string) => (col(name) >= 0 ? (r[col(name)] ?? "").trim() : "");
    const m = /^(\d{4})-(\d{2})$/.exec(get("month"));
    if (!m || Number(m[2]) < 1 || Number(m[2]) > 12) return errors.push(tr("money.err.month", { at }));
    const node = byName.get(get("location").toLowerCase());
    if (node === undefined) return errors.push(tr("money.err.location", { at, name: get("location") }));
    const money: bigint[] = [];
    for (const name of ["revenue", "labor", "rent", "other_costs"]) {
      const v = parseDollars(get(name) || "0");
      if (v === null || v === undefined) return errors.push(tr("money.err.dollars", { what: `${at}: ${name.replace("_", " ")}` }));
      money.push(v);
    }
    const count = (name: string): bigint | undefined | null => {
      const v = get(name);
      if (v === "") return undefined;
      return /^\d+$/.test(v) ? BigInt(v) : null;
    };
    const customers = count("customers");
    const staff = count("staff");
    if (customers === null || staff === null) return errors.push(tr("money.err.counts", { at }));
    rows.push({
      period: Number(m[1]) * 100 + Number(m[2]),
      node_id: node,
      revenue_cents: money[0],
      labor_cents: money[1],
      rent_cents: money[2],
      other_costs_cents: money[3],
      customers,
      staff,
    });
  });
  return { rows, errors };
}

/** Totals per year for the preview, matching the canister's summary. */
export function previewTotals(rows: readonly PastMonthRow[]): PastYearsSummary {
  const years = new Map<number, { months: Set<number>; revenue: bigint; labor: bigint; rent: bigint; other: bigint }>();
  for (const r of rows) {
    const y = Math.floor(r.period / 100);
    const t = years.get(y) ?? { months: new Set<number>(), revenue: 0n, labor: 0n, rent: 0n, other: 0n };
    t.months.add(r.period);
    t.revenue += r.revenue_cents;
    t.labor += r.labor_cents;
    t.rent += r.rent_cents;
    t.other += r.other_costs_cents;
    years.set(y, t);
  }
  const periods = [...new Set(rows.map((r) => r.period))].sort((a, b) => a - b);
  return {
    months: periods.length,
    first: periods[0],
    last: periods[periods.length - 1],
    years: [...years.entries()]
      .sort(([a], [b]) => a - b)
      .map(([year, t]) => ({
        year,
        months: t.months.size,
        revenue_cents: t.revenue,
        labor_cents: t.labor,
        rent_cents: t.rent,
        other_costs_cents: t.other,
        profit_cents: t.revenue - t.labor - t.rent - t.other,
      })),
  };
}

const monthText = (p?: number) => (p === undefined ? "" : new Date(Math.floor(p / 100), (p % 100) - 1, 1).toLocaleString(dateLocale(), { month: "short", year: "numeric" }));

function Totals({ s }: { s: PastYearsSummary }) {
  const { t } = useT();
  return (
    <table className="mt-2 w-full text-left text-sm">
      <thead className="text-slate-500">
        <tr>
          {(["money.col.year", "money.col.months", "insight.row.revenue", "money.col.labor", "money.col.rent", "money.col.other", "insight.row.profit"] as const).map((h) => (
            <th key={h} className="py-1 pr-3 font-normal">
              {t(h)}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {s.years.map((y) => (
          <tr key={y.year}>
            <td className="py-1 pr-3">{y.year}</td>
            <td className="py-1 pr-3">{y.months}</td>
            <td className="py-1 pr-3">{whole(BigInt(y.revenue_cents))}</td>
            <td className="py-1 pr-3">{whole(BigInt(y.labor_cents))}</td>
            <td className="py-1 pr-3">{whole(BigInt(y.rent_cents))}</td>
            <td className="py-1 pr-3">{whole(BigInt(y.other_costs_cents))}</td>
            <td className="py-1 pr-3">{whole(BigInt(y.profit_cents))}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export type PastYearActions = { replace: (rows: PastMonthRow[]) => Promise<unknown> };

export function PastYearsSection({ nodes }: { nodes: readonly NodeView[] }) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["past_years", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.past_years_summary()) });
  const m = useMutation({
    mutationFn: async (rows: PastMonthRow[]) => ok(await api!.replace_past_years(rows)),
    onSuccess: () => qc.invalidateQueries({ queryKey: key }),
  });
  if (q.isLoading) return <p>{t("money.loadingPastYears")}</p>;
  if (q.error) return <p role="alert">{q.error.message}</p>;
  return <PastYearsScreen saved={q.data!} places={pastYearPlaces(nodes)} actions={{ replace: (r) => m.mutateAsync(r) }} />;
}

export function PastYearsScreen({ saved, places, actions }: { saved: PastYearsSummary; places: readonly NodeView[]; actions: PastYearActions }) {
  const { t } = useT();
  const [parsed, setParsed] = useState<ParsedPastYears>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const download = () => {
    const url = URL.createObjectURL(new Blob([templateCsv(places)], { type: "text/csv" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "past-years-template.csv";
    a.click();
    URL.revokeObjectURL(url);
  };
  const run = async (rows: PastMonthRow[]) => {
    setBusy(true);
    try {
      await actions.replace(rows);
      setParsed(undefined);
      setError(undefined);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section aria-label={t("money.pastYears")}>
      <h2 className="text-lg font-semibold">{t("money.pastYears")}</h2>
      <p className="text-sm text-slate-500">{t("money.monthlyTotalsFromBefore")}</p>
      <ol className="mt-3 grid gap-3 sm:grid-cols-3">
        <li className="rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
          <p className="font-medium">1. Download the template</p>
          <p className="text-slate-500">{t("money.oneRowPerMonth")}</p>
          <button type="button" className={`${button} mt-2`} onClick={download} disabled={places.length === 0}>
            {t("money.downloadTemplate")}
          </button>
        </li>
        <li className="rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
          <p className="font-medium">2. Upload it</p>
          <p className="text-slate-500">{t("money.fromACpaReport")}</p>
          <label className="mt-2 block">
            <span className="sr-only">{t("money.pastYearsFile")}</span>
            <input
              type="file"
              accept=".csv,text/csv"
              onChange={async (e) => {
                const f = e.target.files?.[0];
                if (f) setParsed(parsePastYears(await f.text(), places));
              }}
            />
          </label>
        </li>
        <li className="rounded-lg border border-slate-200 p-3 text-sm dark:border-slate-800">
          <p className="font-medium">3. Check and save</p>
          <p className="text-slate-500">{t("money.previewTotalsPerYear")}</p>
        </li>
      </ol>
      {parsed && (
        <div className="mt-4 rounded-lg border border-slate-200 p-4 dark:border-slate-800" data-testid="past-years-preview">
          {parsed.errors.length > 0 ? (
            <>
              <p className="font-medium text-red-700 dark:text-red-400">{t("owner.fixRows")}</p>
              <ul className="mt-1 list-disc pl-5 text-sm">
                {parsed.errors.slice(0, 20).map((e) => (
                  <li key={e}>{e}</li>
                ))}
              </ul>
            </>
          ) : (
            <>
              <p className="font-medium">Preview: {previewTotals(parsed.rows).months} months</p>
              <Totals s={previewTotals(parsed.rows)} />
              <div className="mt-3 flex gap-2">
                <button type="button" className={primary} disabled={busy} onClick={() => run(parsed.rows)}>
                  {t("money.saveReplacingWhatS")}
                </button>
                <button type="button" className={button} onClick={() => setParsed(undefined)}>
                  {t("money.cancel")}
                </button>
              </div>
            </>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="mt-4 text-sm">
        {saved.months > 0 ? (
          <>
            <p data-testid="past-years-saved">{t("money.savedMonths", { n: saved.months, from: monthText(saved.first), to: monthText(saved.last) })}</p>
            <Totals s={saved} />
            <button type="button" className={`${button} mt-2`} disabled={busy} onClick={() => run([])}>
              {t("money.deleteAllPastYears")}
            </button>
          </>
        ) : (
          <p className="text-slate-500">{t("money.noPastYearsSaved")}</p>
        )}
        <p className="mt-2 text-xs text-slate-500">{t("money.usedForChartsOnly")}</p>
      </div>
    </section>
  );
}
