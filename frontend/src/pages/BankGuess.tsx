// The bank inbox in plain words (#638, decision 0084, board 121): each line
// says what it probably is and why, with Confirm (or Choose) and Change;
// "Confirm sure matches" takes only lines with exactly one exact candidate;
// "Done by itself" lists what rules filed, each with Undo. The canister works
// out every guess and checks every match again.
import { useState } from "react";
import { shortDate, useT, type MessageKey } from "../i18n";
import { PRIMARY, SECONDARY } from "../ui/controls";
import type { BankDoneView, BankGuessView, BankLineView, BankSureView } from "../bindings/organization/organization";
import { useDifferenceText, type MatchActions } from "./BankMatch";

/** What the inbox needs for the plain-words view, when the caller may file lines. */
export interface InboxHelp {
  guesses?: BankGuessView[];
  confirmSure?: (lineIds: bigint[]) => Promise<BankSureView>;
  done?: BankDoneView;
}

const REASON: Record<BankGuessView["reason"]["__kind__"], MessageKey> = {
  Bill: "bank.guess.bill",
  Invoice: "bank.guess.invoice",
  CardDeposit: "bank.guess.cardDeposit",
  CashBag: "bank.guess.cashBag",
  Check: "bank.guess.check",
  Journal: "bank.guess.journal",
  History: "bank.guess.history",
  Close: "bank.guess.history",
  Several: "bank.guess.several",
  Nothing: "bank.guess.nothingWhy",
};

/** The best guess's headline and the sentence saying why. */
export function useGuessText() {
  const { t } = useT();
  const difference = useDifferenceText();
  return (g: BankGuessView): { what: string; why: string } => {
    const r = g.reason;
    if (r.__kind__ === "Close" && g.close) return { what: g.label, why: difference(g.close) };
    const date = g.date ? shortDate(g.date) : "";
    const n = r.__kind__ === "History" ? r.History.lines : r.__kind__ === "Several" ? r.Several.candidates : 0;
    const what = g.label || t("bank.guess.nothing");
    return { what, why: t(REASON[r.__kind__], { date, n }) };
  };
}

/** Confirm does what the guess says: match its one candidate, or file it where the last lines like it went. */
export function canConfirm(g: BankGuessView, actions?: MatchActions): boolean {
  if (g.reason.__kind__ === "Close" && g.close) return g.close.difference_cents === 0n || (g.close.account_id !== undefined && !!actions?.matchWith);
  return (g.sure && !!g.target) || (g.reason.__kind__ === "History" && g.account_id !== undefined);
}

/** A close match that books a fee or difference says so on its button. */
const withFee = (g: BankGuessView) => g.reason.__kind__ === "Close" && !!g.close && g.close.difference_cents !== 0n;

export async function confirmGuess(g: BankGuessView, line: BankLineView, actions: MatchActions): Promise<void> {
  const c = g.close;
  if (g.reason.__kind__ === "Close" && c) {
    if (c.difference_cents === 0n) await actions.match(line.id, c.parts);
    else if (c.account_id !== undefined && actions.matchWith) await actions.matchWith(line.id, c.parts, { account_id: c.account_id, unit_id: c.unit_id, cents: c.difference_cents });
  } else if (g.sure && g.target) {
    await actions.match(line.id, [{ target: g.target, amount_cents: line.amount_cents < 0n ? -line.amount_cents : line.amount_cents }]);
  } else if (g.reason.__kind__ === "History" && g.account_id !== undefined) {
    await actions.categorize(line.id, g.account_id, g.unit_id ?? null, "");
  }
}

/** Confirm / Choose and Change for one line. */
export function GuessActions({ guess, line, actions, open }: { guess: BankGuessView; line: BankLineView; actions: MatchActions; open: () => void }) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  async function confirm() {
    setBusy(true);
    setError(undefined);
    try {
      await confirmGuess(guess, line, actions);
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="flex flex-wrap items-center justify-end gap-2">
      {canConfirm(guess, actions) ? (
        <button type="button" className={PRIMARY} disabled={busy} onClick={confirm} aria-label={`${withFee(guess) ? t("bank.close.confirmWithFee") : t("bank.guess.confirm")}: ${line.description}`}>
          {withFee(guess) ? t("bank.close.confirmWithFee") : t("bank.guess.confirm")}
        </button>
      ) : (
        <button type="button" className={SECONDARY} onClick={open} aria-label={`${t("bank.guess.choose")} ${line.description}`}>
          {t("bank.guess.choose")}
        </button>
      )}
      <button type="button" className="text-sm text-teal-700 underline-offset-2 hover:underline dark:text-teal-400" onClick={open} aria-label={`${t("bank.guess.change")}: ${line.description}`}>
        {t("bank.guess.change")}
      </button>
      {error && (
        <p role="alert" className="w-full text-right text-sm">
          {error}
        </p>
      )}
    </div>
  );
}

/** "Confirm N sure matches" for the lines on screen with exactly one exact candidate. */
export function ConfirmSure({ guesses, confirmSure }: { guesses: BankGuessView[]; confirmSure: (ids: bigint[]) => Promise<BankSureView> }) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string>();
  const sure = guesses.filter((g) => g.sure).map((g) => g.line_id);
  if (sure.length === 0 && !note) return null;
  async function go() {
    setBusy(true);
    setNote(undefined);
    try {
      const out = await confirmSure(sure);
      setNote(t("bank.guess.sureDone", { n: out.matched.length, left: out.left.length }));
    } catch (e) {
      setNote((e as Error).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <div className="flex flex-wrap items-center gap-2">
      {note && (
        <p role="status" className="text-sm text-slate-600 dark:text-slate-300">
          {note}
        </p>
      )}
      {sure.length > 0 && (
        <button type="button" className={PRIMARY} disabled={busy} onClick={go}>
          {t("bank.guess.confirmSure", { n: sure.length })}
        </button>
      )}
    </div>
  );
}

/** Lines the rules filed by themselves, each with Undo. */
export function DoneByItself({ done, accountName, signed, undo }: { done: BankDoneView; accountName: (id: bigint) => string; signed: (c: bigint) => string; undo?: (id: bigint) => Promise<unknown> }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  async function back(id: bigint) {
    if (!undo) return;
    setError(undefined);
    try {
      await undo(id);
    } catch (e) {
      setError((e as Error).message);
    }
  }
  return (
    <div className="mt-3">
      <p className="text-sm text-slate-500">{t("bank.done.help")}</p>
      {error && (
        <p role="alert" className="mt-2 text-sm">
          {error}
        </p>
      )}
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {done.lines.map((a) => (
          <li key={a.line.id.toString()} className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
            <div>
              <p>
                <span className="mr-3 text-slate-500">{shortDate(a.line.posted_on)}</span>
                <span className={`mr-2 font-medium tabular-nums ${a.line.amount_cents > 0n ? "text-teal-700 dark:text-teal-400" : ""}`}>{signed(a.line.amount_cents)}</span>
                {a.line.description}
              </p>
              <p className="text-slate-500">
                {a.label && `${t("bank.done.went")} ${a.label}`}
                {a.rule && ` · ${t("bank.done.rule", { rule: a.rule })}`}
                {` · ${accountName(a.line.bank_account_id)}`}
              </p>
            </div>
            {undo && (
              <button type="button" className={SECONDARY} onClick={() => back(a.line.id)} aria-label={`${t("bank.done.undo")}: ${a.line.description}`}>
                {t("bank.done.undo")}
              </button>
            )}
          </li>
        ))}
        {done.lines.length === 0 && <li className="py-3 text-sm text-slate-500">{t("bank.done.none")}</li>}
      </ul>
    </div>
  );
}
