// Sales › Today, simplified for owners (decision 0070, #540, mockup boards 70
// and 71): one sentence on how we did against a fair comparison, three numbers,
// a Needs you list with one button per line, places with their details folded
// away, and what sold by business line. Pure helpers are exported for tests;
// the canister decides what each person may read.
import { useState } from "react";
import { Link } from "@tanstack/react-router";
import type { BusinessLineView, SalesDayView } from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { getLang, useT, type MessageKey } from "../i18n";

export type Period = "today" | "yesterday" | "week" | "month";
export const PERIODS: Period[] = ["today", "yesterday", "week", "month"];

export type Range = { from: string; to: string };

function iso(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

function shift(d: Date, days: number): Date {
  const c = new Date(d.getFullYear(), d.getMonth(), d.getDate());
  c.setDate(c.getDate() + days);
  return c;
}

/** Same calendar date a year earlier; 29 February becomes the 28th. */
function lastYear(d: Date): Date {
  const c = new Date(d.getFullYear() - 1, d.getMonth(), d.getDate());
  return c.getMonth() === d.getMonth() ? c : new Date(d.getFullYear() - 1, d.getMonth() + 1, 0);
}

/**
 * The range a period covers and the range it is compared with: a day against
 * the same weekday last week, this week (from Monday) against the same days
 * last week, this month against the same dates last year.
 */
export function periodRanges(period: Period, now = new Date()): { range: Range; compare: Range } {
  const day = (d: Date) => ({ from: iso(d), to: iso(d) });
  if (period === "today") return { range: day(now), compare: day(shift(now, -7)) };
  if (period === "yesterday") return { range: day(shift(now, -1)), compare: day(shift(now, -8)) };
  if (period === "week") {
    const monday = shift(now, -((now.getDay() + 6) % 7));
    return { range: { from: iso(monday), to: iso(now) }, compare: { from: iso(shift(monday, -7)), to: iso(shift(now, -7)) } };
  }
  const first = new Date(now.getFullYear(), now.getMonth(), 1);
  return { range: { from: iso(first), to: iso(now) }, compare: { from: iso(lastYear(first)), to: iso(lastYear(now)) } };
}

export type Totals = { sales: bigint; visits: number; newCustomers: number; bank: bigint; deposit: bigint; cash: bigint };

export function totals(days: SalesDayView[]): Totals {
  const t: Totals = { sales: 0n, visits: 0, newCustomers: 0, bank: 0n, deposit: 0n, cash: 0n };
  for (const d of days) {
    t.sales += d.sales_cents;
    t.visits += d.visits;
    t.newCustomers += d.new_customers;
    t.deposit += d.expected_deposit_cents;
    t.cash += d.cash_cents;
  }
  t.bank = t.deposit + t.cash;
  return t;
}

/** Whole-percent change, or undefined when there is nothing to compare with. */
export function change(now: bigint, before: bigint): number | undefined {
  if (before <= 0n) return undefined;
  return Math.round((Number(now - before) / Number(before)) * 100);
}

function locale(): string {
  return getLang() === "vi" ? "vi-VN" : "en-US";
}

function parse(isoDay: string): Date {
  const [y, m, d] = isoDay.split("-").map(Number);
  return new Date(y, m - 1, d);
}

/** "last Tuesday", "last week", "December last year". */
function compareLabel(period: Period, compare: Range, t: (k: MessageKey, v?: Record<string, string | number>) => string): string {
  if (period === "week") return t("salesToday.cmpWeek");
  if (period === "month") return t("salesToday.cmpMonth", { month: parse(compare.from).toLocaleDateString(locale(), { month: "long" }) });
  return t("salesToday.cmpDay", { day: parse(compare.from).toLocaleDateString(locale(), { weekday: "long" }) });
}

export type Need = { id: string; title: string; why: string; action: string; to?: string; search?: Record<string, string>; unit?: bigint };

/**
 * What waits on the person, one button each: Square stopped reading, drawers
 * left without a count or waiting for review, and refunds at a place well over
 * the comparison (over three times it, or $100 when it had none).
 */
export function needsYou(
  p: {
    squareError?: string;
    uncounted: { unit_name: string; day: string }[];
    toReview: { unit_name: string; difference_cents: bigint }[];
    days: SalesDayView[];
    compare: SalesDayView[];
  },
  t: (k: MessageKey, v?: Record<string, string | number>) => string,
): Need[] {
  const out: Need[] = [];
  if (p.squareError) out.push({ id: "square", title: t("salesToday.needSquare"), why: p.squareError, action: t("salesToday.reconnect"), to: "/admin/integrations" });
  for (const d of p.uncounted)
    out.push({
      id: `count-${d.unit_name}-${d.day}`,
      title: t("salesToday.needCount", { place: d.unit_name }),
      why: t("salesToday.needCountWhy", { day: d.day }),
      action: t("salesToday.countDrawer"),
      to: "/sales",
      search: { tab: "cash" },
    });
  for (const c of p.toReview)
    out.push({
      id: `review-${c.unit_name}`,
      title: t("salesToday.needReview", { place: c.unit_name }),
      why: t("salesToday.needReviewWhy", { amount: dollars(c.difference_cents < 0n ? -c.difference_cents : c.difference_cents) }),
      action: t("salesToday.review"),
      to: "/sales",
      search: { tab: "cash" },
    });
  const before = new Map(p.compare.map((d) => [d.unit_id, d.refunds_cents]));
  for (const d of p.days) {
    const was = before.get(d.unit_id) ?? 0n;
    const unusual = was > 0n ? d.refunds_cents > 3n * was : d.refunds_cents >= 10_000n;
    if (unusual)
      out.push({
        id: `refunds-${d.unit_id}`,
        title: t("salesToday.needRefunds", { place: d.unit_name, amount: dollars(d.refunds_cents) }),
        why: was > 0n ? t("salesToday.needRefundsWhy", { amount: dollars(was) }) : t("salesToday.needRefundsNone"),
        action: t("salesToday.seeRefunds"),
        unit: d.unit_id,
      });
  }
  return out;
}

function Number_({ label, value, note, tone }: { label: string; value: string; note?: string; tone?: "good" | "warn" }) {
  const toneCls = tone === "good" ? "text-emerald-800 dark:text-emerald-300" : tone === "warn" ? "text-amber-800 dark:text-amber-300" : "text-slate-600 dark:text-slate-300";
  return (
    <div className="flex flex-col gap-1 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
      <span className="text-sm text-slate-600 dark:text-slate-400">{label}</span>
      <span className="text-2xl font-bold sm:text-3xl">{value}</span>
      {note && <span className={`text-sm ${toneCls}`}>{note}</span>}
    </div>
  );
}

function arrow(pct: number | undefined): string {
  if (pct === undefined) return "";
  return pct > 0 ? `▲ ${pct}%` : pct < 0 ? `▼ ${-pct}%` : "0%";
}

const chip = "min-h-11 rounded-full border px-4 text-sm font-semibold";
const primary = "min-h-11 rounded-lg bg-teal-700 px-4 text-sm font-semibold text-white hover:bg-teal-800 dark:bg-teal-400 dark:text-slate-950";
const plain = "min-h-11 rounded-lg border border-slate-300 px-4 text-sm font-semibold hover:bg-slate-50 dark:border-slate-700 dark:hover:bg-slate-800";

export function SalesToday(p: {
  period: Period;
  onPeriod: (p: Period) => void;
  ranges: { range: Range; compare: Range };
  days: SalesDayView[];
  compare: SalesDayView[];
  lines: BusinessLineView[];
  needs: Need[];
  squareReadNs?: bigint;
}) {
  const { t } = useT();
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [done, setDone] = useState<Set<string>>(new Set());
  const now = totals(p.days);
  const before = totals(p.compare);
  const pct = change(now.sales, before.sales);
  const cmp = compareLabel(p.period, p.ranges.compare, t);
  const amount = dollars(now.sales);
  const month = parse(p.ranges.range.from).toLocaleDateString(locale(), { month: "long" });
  const headline =
    p.period === "today"
      ? t("salesToday.headToday", { amount })
      : p.period === "yesterday"
        ? t("salesToday.headYesterday", { amount })
        : p.period === "week"
          ? t("salesToday.headWeek", { amount })
          : t("salesToday.headMonth", { month, amount });
  const sub =
    pct === undefined ? t("salesToday.noCompare", { cmp }) : Math.abs(pct) < 2 ? t("salesToday.same", { cmp }) : pct > 0 ? t("salesToday.up", { pct, cmp }) : t("salesToday.down", { pct: -pct, cmp });
  const beforeBy = new Map(p.compare.map((d) => [d.unit_id, d.sales_cents]));
  const needs = p.needs.filter((n) => !done.has(n.id));
  const flagged = new Set(p.needs.filter((n) => n.unit !== undefined).map((n) => n.unit!.toString()));
  const byLine = new Map<string, bigint>();
  for (const d of p.days)
    for (const l of d.by_line) {
      const k = l.business_line_id?.toString() ?? "";
      byLine.set(k, (byLine.get(k) ?? 0n) + l.net_cents);
    }
  const sold = [...byLine.entries()].sort((a, b) => Number(b[1] - a[1])).slice(0, 5);
  const top = sold[0]?.[1] ?? 0n;
  const lineName = (k: string) => (k === "" ? t("sales.notTagged") : (p.lines.find((l) => l.id?.toString() === k)?.name ?? t("sales.lineN", { id: k })));
  const toggle = (id: string) =>
    setOpen((s) => {
      const n = new Set(s);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  const periodLabel: Record<Period, MessageKey> = { today: "salesToday.today", yesterday: "salesToday.yesterday", week: "salesToday.week", month: "salesToday.month" };

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h2 className="text-2xl font-bold sm:text-3xl">{headline}</h2>
          <p className="text-base text-slate-700 dark:text-slate-300">{sub}</p>
        </div>
        <div role="group" aria-label={t("salesToday.period")} className="flex flex-wrap gap-2">
          {PERIODS.map((k) => (
            <button
              key={k}
              type="button"
              aria-pressed={k === p.period}
              onClick={() => p.onPeriod(k)}
              className={`${chip} ${k === p.period ? "border-teal-700 bg-teal-50 text-teal-900 dark:border-teal-400 dark:bg-teal-950 dark:text-teal-100" : "border-slate-300 dark:border-slate-700"}`}
            >
              {t(periodLabel[k])}
            </button>
          ))}
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-3">
        <div className="col-span-2 lg:col-span-1">
          <Number_ label={t("sales.sales")} value={amount} note={pct === undefined ? undefined : `${arrow(pct)} ${cmp}`} tone={pct === undefined ? undefined : pct >= 0 ? "good" : "warn"} />
        </div>
        <Number_ label={t("salesToday.customers")} value={String(now.visits)} note={t("salesToday.customersNote", { fresh: now.newCustomers, back: Math.max(0, now.visits - now.newCustomers) })} />
        <Number_ label={t("salesToday.toBank")} value={dollars(now.bank)} note={t("salesToday.toBankNote", { card: dollars(now.deposit), cash: dollars(now.cash) })} />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <section aria-label={t("salesToday.needsYou")} className="flex flex-col gap-2 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <h2 className="text-lg font-semibold">{t("salesToday.needsYou")}</h2>
          {needs.length === 0 && <p className="text-sm font-semibold text-emerald-800 dark:text-emerald-300">{t("salesToday.allClear")}</p>}
          <ul className="flex flex-col">
            {needs.map((n) => (
              <li key={n.id} className="flex items-center justify-between gap-3 border-t border-slate-100 py-3 dark:border-slate-800">
                <div className="min-w-0">
                  <p className="font-semibold">{n.title}</p>
                  <p className="text-sm text-slate-600 dark:text-slate-400">{n.why}</p>
                </div>
                {n.to ? (
                  <Link to={n.to} search={n.search} className={`${primary} flex shrink-0 items-center`}>
                    {n.action}
                  </Link>
                ) : (
                  <button
                    type="button"
                    className={`${primary} shrink-0`}
                    onClick={() => {
                      if (n.unit !== undefined) setOpen((s) => new Set(s).add(n.unit!.toString()));
                      setDone((s) => new Set(s).add(n.id));
                    }}
                  >
                    {n.action}
                  </button>
                )}
              </li>
            ))}
          </ul>
        </section>

        <section aria-label={t("salesToday.whatSold")} className="flex flex-col gap-3 rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
          <h2 className="text-lg font-semibold">{t("salesToday.whatSold")}</h2>
          {sold.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("salesToday.nothingSold")}</p>}
          {sold.map(([k, v]) => (
            <div key={k} className="flex flex-col gap-1">
              <div className="flex justify-between text-sm">
                <span>{lineName(k)}</span>
                <strong>{dollars(v)}</strong>
              </div>
              <div className="h-2.5 rounded bg-slate-100 dark:bg-slate-800" aria-hidden="true">
                <div className="h-2.5 rounded bg-teal-700 dark:bg-teal-400" style={{ width: top > 0n ? `${Math.max(2, Number((v * 100n) / top))}%` : "0%" }} />
              </div>
            </div>
          ))}
          <Link to="/insights" className="flex min-h-11 items-center text-sm font-semibold text-teal-800 underline dark:text-teal-300">
            {t("salesToday.trends")}
          </Link>
        </section>
      </div>

      <section aria-label={t("salesToday.places")} className="flex flex-col rounded-xl border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-900">
        <h2 className="text-lg font-semibold">{t("salesToday.places")}</h2>
        {p.days.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("sales.noSalesForThis")}</p>}
        <ul>
          {p.days.map((d) => {
            const id = d.unit_id.toString();
            const was = beforeBy.get(d.unit_id) ?? 0n;
            const c = change(d.sales_cents, was);
            const warn = flagged.has(id) || (c !== undefined && c <= -10);
            const isOpen = open.has(id);
            const rows: [string, string][] = [
              [t("salesToday.beforeTax"), dollars(d.sales_cents)],
              [t("sales.tax"), dollars(d.tax_cents)],
              [t("sales.tips"), dollars(d.tips_cents)],
              [t("sales.card"), dollars(d.card_cents)],
              [t("sales.cash"), dollars(d.cash_cents)],
              [t("sales.cardFees"), dollars(d.fees_cents)],
              [t("sales.refunds"), d.refund_count > 0 ? `${dollars(d.refunds_cents)} (${d.refund_count})` : dollars(d.refunds_cents)],
              [t("salesToday.customers"), String(d.visits)],
            ];
            if (p.ranges.range.from === p.ranges.range.to) rows.push([t("sales.books"), d.journal_id !== undefined ? t("sales.posted") : t("sales.postsAfterClose")]);
            return (
              <li key={id} className="border-t border-slate-100 py-2 dark:border-slate-800">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <span className="flex items-center gap-2">
                    <span aria-hidden="true" className={`inline-block h-3 w-3 rounded-full ${warn ? "bg-amber-600" : "bg-emerald-700"}`} />
                    <span className="font-semibold">{d.unit_name}</span>
                    {warn && <span className="sr-only">{t("salesToday.needsLook")}</span>}
                  </span>
                  <span className="flex items-center gap-3">
                    <strong>{dollars(d.sales_cents)}</strong>
                    {c !== undefined && <span className={`text-sm font-semibold ${c >= 0 ? "text-emerald-800 dark:text-emerald-300" : "text-amber-800 dark:text-amber-300"}`}>{arrow(c)}</span>}
                    <button type="button" className={plain} aria-expanded={isOpen} aria-label={t("salesToday.detailsFor", { place: d.unit_name })} onClick={() => toggle(id)}>
                      {isOpen ? t("salesToday.hide") : t("salesToday.details")}
                    </button>
                  </span>
                </div>
                {isOpen && (
                  <dl className="mt-2 grid gap-x-6 pl-5 sm:grid-cols-2 lg:grid-cols-4">
                    {rows.map(([k, v]) => (
                      <div key={k} className="flex justify-between border-t border-slate-100 py-1 text-sm dark:border-slate-800">
                        <dt className="text-slate-600 dark:text-slate-400">{k}</dt>
                        <dd>{v}</dd>
                      </div>
                    ))}
                  </dl>
                )}
              </li>
            );
          })}
        </ul>
      </section>
      {p.squareReadNs !== undefined && (
        <p className="text-xs text-slate-600 dark:text-slate-400">{t("salesToday.squareRead", { when: new Date(Number(p.squareReadNs / 1_000_000n)).toLocaleString(locale()) })}</p>
      )}
    </div>
  );
}
