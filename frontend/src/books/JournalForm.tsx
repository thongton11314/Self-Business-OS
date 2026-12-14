// The journal entry form (#96): keyboard first. Save stays off until the entry
// balances, with the difference shown as you type.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { AccountView, JournalLine, NodeView } from "../bindings/organization/organization";
import { blankLine, checkDraft, money, toJournalLines, today, type DraftLine } from "./money";
import { button, input, primary } from "./style";
import { PREPARED } from "../assistant/drafts";
import { useT } from "../i18n";

export type JournalDraft = { entryDate: string; memo: string; lines: JournalLine[]; submit: boolean };

export function JournalForm({
  accounts,
  units,
  onSave,
  saving,
  initial,
}: {
  accounts: readonly AccountView[];
  units: readonly NodeView[];
  onSave: (d: JournalDraft) => Promise<unknown>;
  saving?: boolean;
  /** A draft from Ask (#106), shown until saved. */
  initial?: { entry_date: string; memo: string; lines: readonly JournalLine[] };
}) {
  const { t } = useT();
  const firstUnit = units.length === 1 ? String(units[0].id) : "";
  const [date, setDate] = useState(initial?.entry_date ?? today());
  const [memo, setMemo] = useState(initial?.memo ?? "");
  const [lines, setLines] = useState<DraftLine[]>(() => (initial ? initial.lines.map(fromJournalLine) : [blankLine(firstUnit), blankLine(firstUnit)]));
  const [prepared, setPrepared] = useState(!!initial);
  const [error, setError] = useState("");
  const check = checkDraft(lines);
  const active = accounts.filter((a) => !a.archived);
  const firstField = useRef<HTMLSelectElement>(null);

  const set = (i: number, patch: Partial<DraftLine>) => setLines((ls) => ls.map((l, j) => (j === i ? { ...l, ...patch } : l)));
  const addLine = () => setLines((ls) => [...ls, blankLine(ls[ls.length - 1]?.unitId ?? firstUnit)]);

  const save = async (submit: boolean) => {
    if (!check.ready || saving) return;
    setError("");
    try {
      await onSave({ entryDate: date, memo: memo.trim(), lines: toJournalLines(lines), submit });
      setPrepared(false);
      setMemo("");
      setLines([blankLine(firstUnit), blankLine(firstUnit)]);
      firstField.current?.focus();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const onKey = (e: KeyboardEvent) => {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      void save(true);
    } else if (e.altKey && (e.key === "l" || e.key === "L")) {
      e.preventDefault();
      addLine();
    }
  };

  // A new edit clears the last save error.
  useEffect(() => setError(""), [lines]);

  return (
    <form aria-label={t("books.journalEntry")} onKeyDown={onKey} onSubmit={(e) => (e.preventDefault(), void save(true))} className="space-y-3">
      {prepared && (
        <p role="note" className="rounded-md bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {PREPARED}
        </p>
      )}
      <div className="flex flex-wrap gap-3">
        <label className="text-sm">
          {t("books.date")}
          <input type="date" className={`${input} ml-2`} value={date} onChange={(e) => setDate(e.target.value)} />
        </label>
        <label className="flex-1 text-sm">
          {t("books.memo")}
          <input className={`${input} ml-2 w-2/3`} value={memo} maxLength={500} onChange={(e) => setMemo(e.target.value)} />
        </label>
      </div>
      <table className="w-full text-sm">
        <thead>
          <tr className="text-left text-slate-500">
            <th className="py-1">{t("books.account")}</th>
            <th>{t("books.location")}</th>
            <th className="text-right">{t("books.debit")}</th>
            <th className="text-right">{t("books.credit")}</th>
            <th>{t("books.lineMemo")}</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {lines.map((l, i) => (
            <tr key={i}>
              <td className="py-1 pr-2">
                <select
                  ref={i === 0 ? firstField : undefined}
                  aria-label={t("books.line.account", { n: i + 1 })}
                  className={`${input} w-full`}
                  value={l.accountId}
                  onChange={(e) => set(i, { accountId: e.target.value })}
                >
                  <option value="">{t("books.account2")}</option>
                  {active.map((a) => (
                    <option key={String(a.id)} value={String(a.id)}>
                      {a.code} {a.name}
                    </option>
                  ))}
                </select>
              </td>
              <td className="pr-2">
                <select aria-label={t("books.line.location", { n: i + 1 })} className={`${input} w-full`} value={l.unitId} onChange={(e) => set(i, { unitId: e.target.value })}>
                  <option value="">{t("books.location2")}</option>
                  {units.map((u) => (
                    <option key={String(u.id)} value={String(u.id)}>
                      {u.name}
                    </option>
                  ))}
                </select>
              </td>
              <td className="pr-2">
                <input
                  aria-label={t("books.line.debit", { n: i + 1 })}
                  inputMode="decimal"
                  className={`${input} w-28 text-right`}
                  value={l.debit}
                  onChange={(e) => set(i, { debit: e.target.value })}
                />
              </td>
              <td className="pr-2">
                <input
                  aria-label={t("books.line.credit", { n: i + 1 })}
                  inputMode="decimal"
                  className={`${input} w-28 text-right`}
                  value={l.credit}
                  onChange={(e) => set(i, { credit: e.target.value })}
                />
              </td>
              <td className="pr-2">
                <input aria-label={t("books.line.memo", { n: i + 1 })} className={`${input} w-full`} maxLength={200} value={l.memo} onChange={(e) => set(i, { memo: e.target.value })} />
              </td>
              <td>
                {lines.length > 2 && (
                  <button type="button" className={button} aria-label={t("books.line.remove", { n: i + 1 })} onClick={() => setLines((ls) => ls.filter((_, j) => j !== i))}>
                    ×
                  </button>
                )}
              </td>
            </tr>
          ))}
        </tbody>
        <tfoot>
          <tr className="font-medium">
            <td colSpan={2} className="py-2">
              <button type="button" className={button} onClick={addLine}>
                {t("books.addLineAltL")}
              </button>
            </td>
            <td className="text-right" data-testid="debits">
              {money(check.debits)}
            </td>
            <td className="text-right" data-testid="credits">
              {money(check.credits)}
            </td>
            <td colSpan={2} className="pl-3">
              {check.difference !== 0n ? (
                <span role="status" className="text-amber-700 dark:text-amber-400">
                  {t("books.outOfBalance", { amount: money(check.difference < 0n ? -check.difference : check.difference) })}
                </span>
              ) : check.debits > 0n ? (
                <span role="status" className="text-teal-700 dark:text-teal-400">
                  {t("books.balanced")}
                </span>
              ) : null}
            </td>
          </tr>
        </tfoot>
      </table>
      {check.problems.length > 0 && check.debits + check.credits > 0n && (
        <ul className="text-sm text-slate-600 dark:text-slate-400">
          {check.problems.map((p) => (
            <li key={p}>{p}</li>
          ))}
        </ul>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      <div className="flex gap-2">
        <button type="submit" className={primary} disabled={!check.ready || saving}>
          {t("books.saveAndSubmitCtrl")}
        </button>
        <button type="button" className={button} disabled={!check.ready || saving} onClick={() => void save(false)}>
          {t("books.saveAsDraft")}
        </button>
      </div>
    </form>
  );
}

const amountText = (c: bigint) => (c === 0n ? "" : (Number(c) / 100).toFixed(2));

/** A saved-form line from a journal line (Ask drafts). */
export function fromJournalLine(l: JournalLine): DraftLine {
  return { accountId: String(l.account_id), unitId: String(l.unit_id), debit: amountText(l.debit_cents), credit: amountText(l.credit_cents), memo: l.memo };
}
