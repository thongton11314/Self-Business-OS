// Bank matching (#89; design doc "Bank review"): a line's suggested matches in
// one click, a split across open bills or invoices, filing it to an account at a
// location, excluding it, or undoing a match. Rules file new lines by themselves.
import { useEffect, useState } from "react";
import {
  BankLineStatus,
  BankRuleDirection,
  type AccountView,
  type BankAccountView,
  type BankCandidateView,
  type BankCloseView,
  type BankDifference,
  type BankLineDetailView,
  type BankMatchPart,
  type BankRuleView,
  type BankRuleSuggestionView,
  type NodeView,
  type TransferCandidateView,
} from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { signed } from "./BankPage";
import { useT, type MessageKey, shortDate } from "../i18n";
import { FIELD, PRIMARY, SECONDARY } from "../ui/controls";

const input = FIELD;
const button = SECONDARY;
const primary = PRIMARY;

export type MatchActions = {
  match: (lineId: bigint, parts: BankMatchPart[]) => Promise<unknown>;
  categorize: (lineId: bigint, accountId: bigint, unitId: bigint | null, memo: string) => Promise<unknown>;
  exclude: (lineId: bigint) => Promise<unknown>;
  undo: (lineId: bigint) => Promise<unknown>;
  saveRule: (r: BankRuleView) => Promise<unknown>;
  /** A second person approves a rule so it also files imported file lines (#211). */
  approveRule?: (id: bigint) => Promise<unknown>;
  /** Transfers between your accounts and companies (#296, mockup board 26). */
  transferCandidates?: (lineId: bigint) => Promise<TransferCandidateView[]>;
  matchTransfer?: (lineId: bigint, otherLineId: bigint) => Promise<unknown>;
  fileInTransit?: (lineId: bigint) => Promise<unknown>;
  /** A close match with its difference booked in the same step (#639). */
  matchWith?: (lineId: bigint, parts: BankMatchPart[], difference: BankDifference) => Promise<unknown>;
  /** Suggested rules (#303, mockup board 30). */
  acceptSuggestion?: (s: BankRuleSuggestionView) => Promise<unknown>;
  dismissSuggestion?: (s: BankRuleSuggestionView) => Promise<unknown>;
};

const key = (c: BankCandidateView) => JSON.stringify(c.target, (_, v) => (typeof v === "bigint" ? v.toString() : v));

/** Cents from a dollars field ("12.30" → 1230n); undefined when not a positive amount. */
export function centsOf(text: string): bigint | undefined {
  const m = /^\s*\$?(\d{1,9})(?:\.(\d{1,2}))?\s*$/.exec(text);
  if (!m) return undefined;
  const c = BigInt(m[1]) * 100n + BigInt((m[2] ?? "").padEnd(2, "0"));
  return c > 0n ? c : undefined;
}

export function LinePanel(p: { detail: BankLineDetailView; canOperate: boolean; categories: AccountView[]; units: NodeView[]; actions: MatchActions; close: () => void }) {
  const { t } = useT();
  const { line } = p.detail;
  const amount = line.amount_cents < 0n ? -line.amount_cents : line.amount_cents;
  const [error, setError] = useState<string>();
  const [split, setSplit] = useState<Record<string, string>>({});
  const [account, setAccount] = useState("");
  const [unit, setUnit] = useState("");
  const [memo, setMemo] = useState("");
  const isNew = line.status === BankLineStatus.New;
  const [transfers, setTransfers] = useState<TransferCandidateView[]>([]);
  const findTransfers = isNew && p.canOperate ? p.actions.transferCandidates : undefined;
  useEffect(() => {
    let live = true;
    findTransfers?.(line.id)
      .then((t) => live && setTransfers(t))
      .catch(() => live && setTransfers([]));
    return () => {
      live = false;
    };
  }, [findTransfers, line.id]);

  async function run(f: () => Promise<unknown>) {
    setError(undefined);
    try {
      await f();
      p.close();
    } catch (e) {
      setError((e as Error).message);
    }
  }

  const parts: BankMatchPart[] = p.detail.open.flatMap((c) => {
    const cents = centsOf(split[key(c)] ?? "");
    return cents ? [{ target: c.target, amount_cents: cents }] : [];
  });
  const splitTotal = parts.reduce((n, x) => n + x.amount_cents, 0n);

  return (
    <section aria-label={t("bank.bankLine")} className="mt-3 rounded-md border border-slate-200 p-3 dark:border-slate-800">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <p className="font-medium">{line.description}</p>
          <p className="text-sm text-slate-500">
            {shortDate(line.posted_on)} · {signed(line.amount_cents)}
          </p>
        </div>
        <button type="button" className={button} onClick={p.close}>
          {t("bank.close")}
        </button>
      </div>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {p.detail.matches.length > 0 && (
        <ul aria-label={t("bank.matchedTo")} className="mt-2 text-sm">
          {p.detail.matches.map((m, i) => (
            <li key={i}>
              {m.label} · {dollars(m.amount_cents)}
              {m.rule_id !== undefined && <span className="ml-2 rounded bg-slate-100 px-1 text-xs dark:bg-slate-800">{t("bank.byRule")}</span>}
            </li>
          ))}
        </ul>
      )}
      {!isNew && p.canOperate && (
        <button type="button" className={`${button} mt-2`} onClick={() => run(() => p.actions.undo(line.id))}>
          {t("bank.undo")}
        </button>
      )}
      {isNew && p.canOperate && (
        <div className="mt-3 space-y-4">
          <div>
            <h3 className="text-sm font-medium">{t("bank.suggested")}</h3>
            {p.detail.suggestions.length === 0 && <p className="text-sm text-slate-500">{t("bank.nothingWithThisExact")}</p>}
            <ul className="mt-1 space-y-1">
              {p.detail.suggestions.map((c) => (
                <li key={key(c)} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                  <span>
                    {c.label} <span className="text-slate-500">· {shortDate(c.date)}</span>
                  </span>
                  <button type="button" className={primary} onClick={() => run(() => p.actions.match(line.id, [{ target: c.target, amount_cents: amount }]))}>
                    {t("bank.match")}
                  </button>
                </li>
              ))}
            </ul>
          </div>
          {p.detail.close.length > 0 && (
            <div>
              <h3 className="text-sm font-medium">{t("bank.close.title")}</h3>
              <ul className="mt-1 space-y-2">
                {p.detail.close.map((c, i) => (
                  <CloseOffer key={i} offer={c} line={line} categories={p.categories} actions={p.actions} run={run} />
                ))}
              </ul>
            </div>
          )}
          {(p.actions.matchTransfer || p.actions.fileInTransit) && (
            <div>
              <h3 className="text-sm font-medium">{t("bank.transfer.title")}</h3>
              {transfers.length === 0 && <p className="text-sm text-slate-500">{t("bank.transfer.none")}</p>}
              <ul className="mt-1 space-y-1">
                {transfers.map((x) => (
                  <li key={x.line.id.toString()} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                    <span>
                      {x.line.description}{" "}
                      <span className="text-slate-500">
                        · {x.bank_account_name} · {x.company_name} · {x.line.posted_on} · {signed(x.line.amount_cents)}
                        {x.in_transit && ` · ${t("bank.transfer.inTransit")}`}
                      </span>
                    </span>
                    {p.actions.matchTransfer && (
                      <button type="button" className={primary} onClick={() => run(() => p.actions.matchTransfer!(line.id, x.line.id))}>
                        {t("bank.transfer.match")}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
              {p.actions.fileInTransit && (
                <button type="button" className={`${button} mt-1`} onClick={() => run(() => p.actions.fileInTransit!(line.id))}>
                  {t("bank.transfer.fileInTransit")}
                </button>
              )}
            </div>
          )}
          {p.detail.open.length > 0 && (
            <details>
              <summary className="cursor-pointer text-sm font-medium">{line.amount_cents < 0n ? t("bank.splitBills") : t("bank.splitInvoices")}</summary>
              <ul className="mt-2 space-y-1">
                {p.detail.open.map((c) => (
                  <li key={key(c)} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                    <span>
                      {c.label} <span className="text-slate-500">· {t("bank.openAmount", { amount: dollars(c.open_cents) })}</span>
                    </span>
                    <input
                      aria-label={t("bank.amountFor", { label: c.label })}
                      className={`${input} w-28`}
                      inputMode="decimal"
                      value={split[key(c)] ?? ""}
                      onChange={(e) => setSplit({ ...split, [key(c)]: e.target.value })}
                    />
                  </li>
                ))}
              </ul>
              <p className="mt-2 text-sm">{t("bank.splitOf", { total: dollars(splitTotal), amount: dollars(amount) })}</p>
              <button type="button" className={`${primary} mt-1`} disabled={splitTotal !== amount} onClick={() => run(() => p.actions.match(line.id, parts))}>
                {t("bank.matchTheSplit")}
              </button>
            </details>
          )}
          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              if (account) run(() => p.actions.categorize(line.id, BigInt(account), unit ? BigInt(unit) : null, memo));
            }}
          >
            <label className="text-sm">
              {t("bank.fileTo")}
              <select aria-label={t("bank.account")} className={`${input} ml-1`} value={account} onChange={(e) => setAccount(e.target.value)}>
                <option value="">{t("bank.pickAnAccount")}</option>
                {p.categories.map((a) => (
                  <option key={a.id.toString()} value={a.id.toString()}>
                    {a.code} {a.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="text-sm">
              at
              <select aria-label={t("bank.location")} className={`${input} ml-1`} value={unit} onChange={(e) => setUnit(e.target.value)}>
                <option value="">{t("bank.theAccountSLocation")}</option>
                {p.units.map((u) => (
                  <option key={u.id.toString()} value={u.id.toString()}>
                    {u.name}
                  </option>
                ))}
              </select>
            </label>
            <input aria-label={t("bank.memo")} placeholder={t("bank.memoOptional")} className={input} value={memo} onChange={(e) => setMemo(e.target.value)} />
            <button type="submit" className={button} disabled={!account}>
              {t("bank.fileIt")}
            </button>
          </form>
          <button type="button" className={button} onClick={() => run(() => p.actions.exclude(line.id))}>
            {t("bank.excludeFromTheBooks")}
          </button>
        </div>
      )}
    </section>
  );
}

const DIRECTION_LABEL: Record<BankRuleDirection, MessageKey> = {
  [BankRuleDirection.Out]: "bank.moneyOut",
  [BankRuleDirection.In]: "bank.moneyIn",
  [BankRuleDirection.Any]: "bank.eitherWay",
};

export function Rules(p: {
  company: bigint;
  rules: BankRuleView[];
  suggestions?: BankRuleSuggestionView[];
  accounts: BankAccountView[];
  categories: AccountView[];
  units: NodeView[];
  canOperate: boolean;
  actions: MatchActions;
}) {
  const { t } = useT();
  const [contains, setContains] = useState("");
  const [direction, setDirection] = useState<BankRuleDirection>(BankRuleDirection.Out);
  const [account, setAccount] = useState("");
  const [unit, setUnit] = useState("");
  const [bank, setBank] = useState("");
  const [error, setError] = useState<string>();
  const name = (id: bigint) => p.categories.find((a) => a.id === id);
  const unitName = (id?: bigint) => (id === undefined ? t("bank.theAccountsLocation") : (p.units.find((u) => u.id === id)?.name ?? t("bank.anArchivedPlace")));

  async function save(r: BankRuleView) {
    setError(undefined);
    try {
      await p.actions.saveRule(r);
      setContains("");
    } catch (e) {
      setError((e as Error).message);
    }
  }

  return (
    <section aria-label={t("bank.bankRules")}>
      <p className="text-sm text-slate-500">{t("bank.rulesIntro")}</p>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {p.canOperate && p.suggestions && p.actions.acceptSuggestion && p.actions.dismissSuggestion && (
        <SuggestedRules
          suggestions={p.suggestions}
          accountName={(id) => {
            const a = name(id);
            return a ? `${a.code} ${a.name}` : "an account";
          }}
          unitName={unitName}
          accept={p.actions.acceptSuggestion}
          dismiss={p.actions.dismissSuggestion}
        />
      )}
      <ul className="mt-3 divide-y divide-slate-200 dark:divide-slate-800">
        {p.rules.map((r) => {
          const a = name(r.account_id);
          return (
            <li key={r.id!.toString()} className={`flex flex-wrap items-center justify-between gap-2 py-2 text-sm ${r.archived ? "text-slate-500" : ""}`}>
              <span>
                {r.for_difference ? (
                  <>
                    {t("bank.close.ruleLine", { contains: r.contains, account: a ? `${a.code} ${a.name}` : t("bank.anAccount") })}
                    {r.approved === false && !r.archived && <span className="ml-2 text-amber-700 dark:text-amber-400">{t("bank.close.ruleWaits")}</span>}
                  </>
                ) : (
                  <>
                    {t("bank.ruleLine", {
                      contains: r.contains,
                      direction: t(DIRECTION_LABEL[r.direction]),
                      account: a ? `${a.code} ${a.name}` : t("bank.anAccount"),
                      place: unitName(r.unit_id),
                      n: r.lines_matched.toString(),
                    })}
                    {r.approved === false && !r.archived && <span className="ml-2 text-amber-700 dark:text-amber-400">{t("bank.filesImportedLinesOnce")}</span>}
                  </>
                )}
              </span>
              {p.canOperate && r.approved === false && !r.archived && p.actions.approveRule && (
                <button
                  type="button"
                  className={button}
                  onClick={async () => {
                    setError(undefined);
                    try {
                      await p.actions.approveRule!(r.id!);
                    } catch (e) {
                      setError((e as Error).message);
                    }
                  }}
                >
                  {t("bank.approve")}
                </button>
              )}
              {p.canOperate && (
                <button type="button" className={button} onClick={() => save({ ...r, archived: !r.archived })}>
                  {r.archived ? t("bank.turnOn") : t("bank.turnOff")}
                </button>
              )}
            </li>
          );
        })}
        {p.rules.length === 0 && <li className="py-3 text-sm text-slate-500">{t("bank.noRulesYet")}</li>}
      </ul>
      {p.canOperate && (
        <form
          aria-label={t("bank.newRule")}
          className="mt-3 flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!account) return;
            save({
              id: undefined,
              legal_entity_id: p.company,
              bank_account_id: bank ? BigInt(bank) : undefined,
              contains,
              direction,
              account_id: BigInt(account),
              unit_id: unit ? BigInt(unit) : undefined,
              archived: false,
              lines_matched: 0n,
              approved: undefined,
            });
          }}
        >
          <input aria-label={t("bank.descriptionContains")} placeholder={t("bank.descriptionContainsEG")} className={input} value={contains} onChange={(e) => setContains(e.target.value)} />
          <select aria-label={t("bank.direction")} className={input} value={direction} onChange={(e) => setDirection(e.target.value as BankRuleDirection)}>
            {Object.entries(DIRECTION_LABEL).map(([k, v]) => (
              <option key={k} value={k}>
                {t(v)}
              </option>
            ))}
          </select>
          <select aria-label={t("bank.ruleAccount")} className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
            <option value="">{t("bank.fileTo2")}</option>
            {p.categories.map((a) => (
              <option key={a.id.toString()} value={a.id.toString()}>
                {a.code} {a.name}
              </option>
            ))}
          </select>
          <select aria-label={t("bank.ruleLocation")} className={input} value={unit} onChange={(e) => setUnit(e.target.value)}>
            <option value="">{t("bank.theBankAccountS")}</option>
            {p.units.map((u) => (
              <option key={u.id.toString()} value={u.id.toString()}>
                {u.name}
              </option>
            ))}
          </select>
          <select aria-label={t("bank.ruleBankAccount")} className={input} value={bank} onChange={(e) => setBank(e.target.value)}>
            <option value="">{t("bank.everyBankAccount")}</option>
            {p.accounts.map((a) => (
              <option key={a.id.toString()} value={a.id.toString()}>
                {a.name}
              </option>
            ))}
          </select>
          <button type="submit" className={primary} disabled={contains.trim().length < 3 || !account}>
            {t("bank.addRule")}
          </button>
        </form>
      )}
    </section>
  );
}

/** Rules offered because lines were filed the same way 3 times in 90 days (#303). */
export function SuggestedRules(p: {
  suggestions: BankRuleSuggestionView[];
  accountName: (id: bigint) => string;
  unitName: (id?: bigint) => string;
  accept: (s: BankRuleSuggestionView) => Promise<unknown>;
  dismiss: (s: BankRuleSuggestionView) => Promise<unknown>;
}) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  async function run(f: () => Promise<unknown>) {
    setError(undefined);
    try {
      await f();
    } catch (e) {
      setError((e as Error).message);
    }
  }
  return (
    <section aria-label={t("bank.suggest.title")} className="mt-3 rounded-md border border-slate-200 p-3 text-sm dark:border-slate-800">
      <h3 className="font-medium">{t("bank.suggest.title")}</h3>
      <p className="text-slate-500">{t("bank.suggest.why")}</p>
      {error && (
        <p role="alert" className="mt-1 text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {p.suggestions.map((s) => (
          <li key={`${s.contains}|${s.direction}|${s.account_id}|${s.unit_id}`} className="flex flex-wrap items-center justify-between gap-2 py-2">
            <span>
              {t("bank.suggest.rule", { contains: s.contains, direction: t(DIRECTION_LABEL[s.direction]), account: p.accountName(s.account_id), place: p.unitName(s.unit_id) })}
              <span className="ml-2 text-slate-500">{t("bank.suggest.seen", { n: s.lines, date: s.last_on })}</span>
            </span>
            <span className="space-x-1">
              <button type="button" className={primary} onClick={() => run(() => p.accept(s))}>
                {t("bank.suggest.create")}
              </button>
              <button type="button" className={button} onClick={() => run(() => p.dismiss(s))}>
                {t("bank.suggest.dismiss")}
              </button>
            </span>
          </li>
        ))}
        {p.suggestions.length === 0 && <li className="py-2 text-slate-500">{t("bank.suggest.none")}</li>}
      </ul>
      <p className="mt-1 text-xs text-slate-500">{t("bank.suggest.note")}</p>
    </section>
  );
}

/** The text a "do this next time" rule looks for: the line's first words, lowercased. */
export function payeeText(description: string): string {
  return description
    .split(/[^\p{L}]+/u)
    .filter((w) => w.length >= 2)
    .slice(0, 2)
    .join(" ")
    .toLowerCase();
}

/** The sentence for a close match's difference. */
export function useDifferenceText() {
  const { t } = useT();
  return (c: Pick<BankCloseView, "difference_cents" | "processor" | "parts">) => {
    const d = c.difference_cents;
    const amount = dollars(d < 0n ? -d : d);
    if (d === 0n) return t("bank.close.days", { n: c.parts.length });
    if (d < 0n) return t("bank.close.over", { amount });
    return c.processor ? t("bank.close.fee", { amount, processor: c.processor }) : t("bank.close.short", { amount });
  };
}

/** One close match in the line panel: the difference, where it goes, and "do this next time". */
function CloseOffer(p: { offer: BankCloseView; line: BankLineDetailView["line"]; categories: AccountView[]; actions: MatchActions; run: (f: () => Promise<unknown>) => Promise<void> }) {
  const { t } = useT();
  const said = useDifferenceText();
  const c = p.offer;
  const [account, setAccount] = useState(c.account_id?.toString() ?? "");
  const [again, setAgain] = useState(false);
  const diff = c.difference_cents !== 0n;
  const company = p.categories[0]?.legal_entity_id;
  async function go() {
    if (!diff) return p.actions.match(p.line.id, c.parts);
    if (!account || !p.actions.matchWith) return;
    await p.actions.matchWith(p.line.id, c.parts, { account_id: BigInt(account), unit_id: c.unit_id, cents: c.difference_cents });
    if (again && company !== undefined) {
      await p.actions.saveRule({
        id: undefined,
        legal_entity_id: company,
        bank_account_id: undefined,
        contains: payeeText(p.line.description),
        direction: BankRuleDirection.Any,
        account_id: BigInt(account),
        unit_id: c.unit_id,
        archived: false,
        lines_matched: 0n,
        approved: undefined,
        for_difference: true,
      });
    }
  }
  return (
    <li className="rounded-md border border-slate-200 p-2 text-sm dark:border-slate-800">
      <p>
        {c.label} <span className="text-slate-500">· {shortDate(c.date)}</span>
      </p>
      <p className="text-slate-500">{said(c)}</p>
      <div className="mt-1 flex flex-wrap items-center gap-2">
        {diff && (
          <select aria-label={t("bank.close.account")} className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
            <option value="">{t("bank.fileTo2")}</option>
            {p.categories.map((a) => (
              <option key={a.id.toString()} value={a.id.toString()}>
                {a.code} {a.name}
              </option>
            ))}
          </select>
        )}
        {diff && payeeText(p.line.description).length >= 3 && (
          <label className="flex items-center gap-1">
            <input type="checkbox" checked={again} onChange={(e) => setAgain(e.target.checked)} />
            {t("bank.close.again")}
          </label>
        )}
        <button type="button" className={primary} disabled={diff && (!account || !p.actions.matchWith)} onClick={() => p.run(go)}>
          {diff ? t("bank.close.matchWithFee") : t("bank.match")}
        </button>
      </div>
    </li>
  );
}
