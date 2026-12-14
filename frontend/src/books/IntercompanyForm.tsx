// An entry between two of your companies (#297, mockup board 27): one journal
// in each company, submitted together and approved, sent back and reversed as
// one. The company that paid or lent records 1400 Due from related companies;
// the other records 2450 Due to related companies.
import { useState } from "react";
import type { AccountView, NewIntercompany, NodeView } from "../bindings/organization/organization";
import { money, parseMoney, today } from "./money";
import { input, primary } from "./style";
import { getLang, translate, useT, type MessageKey } from "../i18n";

const tr = (k: MessageKey, v?: Record<string, string>) => translate(getLang(), k, v);

export const DUE_FROM = "1400";
export const DUE_TO = "2450";

type Kind = "cost" | "loan";

const KINDS: { key: Kind; label: MessageKey }[] = [
  { key: "cost", label: "ic.kind.cost" },
  { key: "loan", label: "ic.kind.loan" },
];

export type CompanyBooks = { company: NodeView; accounts: readonly AccountView[]; units: readonly NodeView[] };

/** The two journals for an entry, or a reason it can't be built yet. */
export function buildIntercompany(
  f: { date: string; memo: string; cents: bigint | null; aAccount: string; aUnit: string; bAccount: string; bUnit: string },
  a: CompanyBooks | undefined,
  b: CompanyBooks | undefined,
): NewIntercompany | string {
  if (!a || !b) return tr("ic.err.both");
  if (a.company.id === b.company.id) return tr("ic.err.different");
  if (f.cents === null || f.cents <= 0n) return tr("ic.err.amount");
  const dueFrom = a.accounts.find((x) => x.code === DUE_FROM && !x.archived);
  const dueTo = b.accounts.find((x) => x.code === DUE_TO && !x.archived);
  if (!dueFrom) return tr("ic.err.dueFrom", { name: a.company.name, code: DUE_FROM });
  if (!dueTo) return tr("ic.err.dueTo", { name: b.company.name, code: DUE_TO });
  if (!f.aAccount || !f.bAccount) return tr("ic.err.account");
  if (!f.aUnit || !f.bUnit) return tr("ic.err.location");
  const line = (account: string | bigint, unit: string, debit: bigint, credit: bigint) => ({
    account_id: BigInt(account),
    unit_id: BigInt(unit),
    debit_cents: debit,
    credit_cents: credit,
    memo: "",
  });
  return {
    entry_date: f.date,
    memo: f.memo.trim(),
    a: { legal_entity_id: a.company.id, lines: [line(dueFrom.id, f.aUnit, f.cents, 0n), line(f.aAccount, f.aUnit, 0n, f.cents)] },
    b: { legal_entity_id: b.company.id, lines: [line(f.bAccount, f.bUnit, f.cents, 0n), line(dueTo.id, f.bUnit, 0n, f.cents)] },
  };
}

export function IntercompanyForm({
  companies,
  booksOf,
  from,
  onFrom,
  to,
  onTo,
  onSave,
  saving,
}: {
  companies: readonly NodeView[];
  /** Accounts and locations of a company, once loaded. */
  booksOf: (id: bigint) => CompanyBooks | undefined;
  from: bigint | undefined;
  onFrom: (id: bigint) => void;
  to: bigint | undefined;
  onTo: (id: bigint) => void;
  onSave: (entry: NewIntercompany) => Promise<unknown>;
  saving?: boolean;
}) {
  const { t } = useT();
  const [kind, setKind] = useState<Kind>("cost");
  const [date, setDate] = useState(today());
  const [amount, setAmount] = useState("");
  const [memo, setMemo] = useState("");
  const [aAccount, setAAccount] = useState("");
  const [bAccount, setBAccount] = useState("");
  const [aUnit, setAUnit] = useState("");
  const [bUnit, setBUnit] = useState("");
  const [error, setError] = useState("");
  const [saved, setSaved] = useState("");
  const a = from !== undefined ? booksOf(from) : undefined;
  const b = to !== undefined ? booksOf(to) : undefined;
  const cents = parseMoney(amount);
  const built = buildIntercompany({ date, memo, cents, aAccount, aUnit, bAccount, bUnit }, a, b);
  const ready = typeof built !== "string";
  const loan = kind === "loan";
  const pick = (books: CompanyBooks | undefined, skip: string) => (books?.accounts ?? []).filter((x) => !x.archived && x.code !== skip && (!loan || x.bank));
  const name = (books: CompanyBooks | undefined) => books?.company.name ?? "…";
  const accountName = (books: CompanyBooks | undefined, id: string) => {
    const x = books?.accounts.find((y) => String(y.id) === id);
    return x ? x.name : "…";
  };
  const shown = cents !== null && cents > 0n ? money(cents) : "$0.00";

  const save = async () => {
    if (!ready || saving) return;
    setError("");
    setSaved("");
    try {
      await onSave(built);
      setSaved(t("ic.saved"));
      setAmount("");
      setMemo("");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const companySelect = (label: string, value: bigint | undefined, set: (id: bigint) => void) => (
    <label className="flex flex-col gap-1 text-sm font-medium">
      {label}
      <select className={input} value={value === undefined ? "" : String(value)} onChange={(e) => e.target.value && set(BigInt(e.target.value))}>
        <option value="">{t("ic.pickCompany")}</option>
        {companies.map((c) => (
          <option key={String(c.id)} value={String(c.id)}>
            {c.name}
          </option>
        ))}
      </select>
    </label>
  );
  const accountSelect = (label: string, books: CompanyBooks | undefined, skip: string, value: string, set: (v: string) => void) => (
    <label className="flex flex-col gap-1 text-sm font-medium">
      {label}
      <select className={input} value={value} onChange={(e) => set(e.target.value)}>
        <option value="">{t("ic.pickAccount")}</option>
        {pick(books, skip).map((x) => (
          <option key={String(x.id)} value={String(x.id)}>
            {x.code} {x.name}
          </option>
        ))}
      </select>
    </label>
  );
  const unitSelect = (label: string, books: CompanyBooks | undefined, value: string, set: (v: string) => void) => (
    <label className="flex flex-col gap-1 text-sm font-medium">
      {label}
      <select className={input} value={value} onChange={(e) => set(e.target.value)}>
        <option value="">{t("ic.pickLocation")}</option>
        {(books?.units ?? []).map((u) => (
          <option key={String(u.id)} value={String(u.id)}>
            {u.name}
          </option>
        ))}
      </select>
    </label>
  );

  return (
    <form aria-label={t("ic.form")} onSubmit={(e) => (e.preventDefault(), void save())} className="flex flex-wrap items-start gap-5">
      <div className="flex min-w-0 flex-[999_1_560px] flex-col gap-3">
        <div className="flex flex-wrap gap-2" role="group" aria-label={t("ic.whatHappened")}>
          {KINDS.map((k) => (
            <button
              key={k.key}
              type="button"
              aria-pressed={kind === k.key}
              className={`rounded-full border px-3 py-1.5 text-sm font-medium ${kind === k.key ? "border-teal-600 bg-teal-600 text-white" : "border-slate-300 dark:border-slate-700"}`}
              onClick={() => (setKind(k.key), setAAccount(""), setBAccount(""))}
            >
              {t(k.label)}
            </button>
          ))}
        </div>
        <div className="grid grid-cols-2 gap-3">
          {companySelect(loan ? t("ic.lender") : t("ic.payer"), from, onFrom)}
          {companySelect(loan ? t("ic.borrower") : t("ic.forCompany"), to, onTo)}
          <label className="flex flex-col gap-1 text-sm font-medium">
            {t("checks.col.date")}
            <input type="date" className={input} value={date} onChange={(e) => setDate(e.target.value)} />
          </label>
          <label className="flex flex-col gap-1 text-sm font-medium">
            {t("checks.col.amount")}
            <input inputMode="decimal" className={input} value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
        </div>
        <label className="flex flex-col gap-1 text-sm font-medium">
          {t("ic.description")}
          <input className={input} maxLength={500} value={memo} onChange={(e) => setMemo(e.target.value)} />
        </label>
        <div className="grid grid-cols-2 gap-3">
          {accountSelect(loan ? t("ic.bankOf", { name: name(a) }) : t("ic.chargedTo", { name: name(a) }), a, DUE_FROM, aAccount, setAAccount)}
          {accountSelect(loan ? t("ic.bankOf", { name: name(b) }) : t("ic.expenseOf", { name: name(b) }), b, DUE_TO, bAccount, setBAccount)}
          {unitSelect(t("ic.locationIn", { name: name(a) }), a, aUnit, setAUnit)}
          {unitSelect(t("ic.locationIn", { name: name(b) }), b, bUnit, setBUnit)}
        </div>
        {!ready && (amount || aAccount || bAccount) && <p className="text-sm text-slate-500">{built}</p>}
        {error && (
          <p role="alert" className="text-sm text-red-700 dark:text-red-400">
            {error}
          </p>
        )}
        {saved && (
          <p role="status" className="text-sm text-teal-700 dark:text-teal-300">
            {saved}
          </p>
        )}
        <div>
          <button type="submit" className={primary} disabled={!ready || saving}>
            {t("ic.submit")}
          </button>
        </div>
      </div>
      <div className="flex flex-[1_1_340px] flex-col gap-3">
        <section aria-label={t("ic.whatPosts")} className="flex flex-col gap-2 rounded-xl border border-slate-200 p-4 text-sm dark:border-slate-800">
          <h3 className="font-semibold">{t("ic.postsBoth")}</h3>
          <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
            <p className="font-medium">{name(a)}</p>
            <p className="flex justify-between">
              <span>{t("ic.dueFrom")}</span>
              <span>{t("ic.dr", { amount: shown })}</span>
            </p>
            <p className="flex justify-between">
              <span>{accountName(a, aAccount)}</span>
              <span>{t("ic.cr", { amount: shown })}</span>
            </p>
          </div>
          <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
            <p className="font-medium">{name(b)}</p>
            <p className="flex justify-between">
              <span>{accountName(b, bAccount)}</span>
              <span>{t("ic.dr", { amount: shown })}</span>
            </p>
            <p className="flex justify-between">
              <span>{t("ic.dueTo")}</span>
              <span>{t("ic.cr", { amount: shown })}</span>
            </p>
          </div>
        </section>
        <p className="rounded-xl bg-teal-50 p-4 text-sm text-teal-900 dark:bg-teal-950 dark:text-teal-100">{t("ic.note")}</p>
      </div>
    </form>
  );
}
