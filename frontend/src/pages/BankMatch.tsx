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
  type BankLineDetailView,
  type BankMatchPart,
  type BankRuleView,
  type BankRuleSuggestionView,
  type NodeView,
  type TransferCandidateView,
} from "../bindings/organization/organization";
import { dollars } from "./AdminPage";
import { signed } from "./BankPage";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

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
    <section aria-label="Bank line" className="mt-3 rounded-md border border-slate-200 p-3 dark:border-slate-800">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <p className="font-medium">{line.description}</p>
          <p className="text-sm text-slate-500">
            {line.posted_on} · {signed(line.amount_cents)}
          </p>
        </div>
        <button type="button" className={button} onClick={p.close}>
          Close
        </button>
      </div>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      {p.detail.matches.length > 0 && (
        <ul aria-label="Matched to" className="mt-2 text-sm">
          {p.detail.matches.map((m, i) => (
            <li key={i}>
              {m.label} · {dollars(m.amount_cents)}
              {m.rule_id !== undefined && <span className="ml-2 rounded bg-slate-100 px-1 text-xs dark:bg-slate-800">By rule</span>}
            </li>
          ))}
        </ul>
      )}
      {!isNew && p.canOperate && (
        <button type="button" className={`${button} mt-2`} onClick={() => run(() => p.actions.undo(line.id))}>
          Undo
        </button>
      )}
      {isNew && p.canOperate && (
        <div className="mt-3 space-y-4">
          <div>
            <h3 className="text-sm font-medium">Suggested</h3>
            {p.detail.suggestions.length === 0 && <p className="text-sm text-slate-500">Nothing with this exact amount.</p>}
            <ul className="mt-1 space-y-1">
              {p.detail.suggestions.map((c) => (
                <li key={key(c)} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                  <span>
                    {c.label} <span className="text-slate-500">· {c.date}</span>
                  </span>
                  <button type="button" className={primary} onClick={() => run(() => p.actions.match(line.id, [{ target: c.target, amount_cents: amount }]))}>
                    Match
                  </button>
                </li>
              ))}
            </ul>
          </div>
          {(p.actions.matchTransfer || p.actions.fileInTransit) && (
            <div>
              <h3 className="text-sm font-medium">Transfer between your accounts</h3>
              {transfers.length === 0 && (
                <p className="text-sm text-slate-500">
                  No line on your other accounts has the opposite amount within 5 days. If the other account isn't in Business OS yet, file this as a transfer in transit.
                </p>
              )}
              <ul className="mt-1 space-y-1">
                {transfers.map((t) => (
                  <li key={t.line.id.toString()} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                    <span>
                      {t.line.description}{" "}
                      <span className="text-slate-500">
                        · {t.bank_account_name} · {t.company_name} · {t.line.posted_on} · {signed(t.line.amount_cents)}
                        {t.in_transit && " · filed in transit, matching clears it"}
                      </span>
                    </span>
                    {p.actions.matchTransfer && (
                      <button type="button" className={primary} onClick={() => run(() => p.actions.matchTransfer!(line.id, t.line.id))}>
                        Match as transfer
                      </button>
                    )}
                  </li>
                ))}
              </ul>
              {p.actions.fileInTransit && (
                <button type="button" className={`${button} mt-1`} onClick={() => run(() => p.actions.fileInTransit!(line.id))}>
                  File as transfer in transit
                </button>
              )}
            </div>
          )}
          {p.detail.open.length > 0 && (
            <details>
              <summary className="cursor-pointer text-sm font-medium">Split across {line.amount_cents < 0n ? "bills" : "invoices or credits"}</summary>
              <ul className="mt-2 space-y-1">
                {p.detail.open.map((c) => (
                  <li key={key(c)} className="flex flex-wrap items-center justify-between gap-2 text-sm">
                    <span>
                      {c.label} <span className="text-slate-500">· {dollars(c.open_cents)} open</span>
                    </span>
                    <input
                      aria-label={`Amount for ${c.label}`}
                      className={`${input} w-28`}
                      inputMode="decimal"
                      value={split[key(c)] ?? ""}
                      onChange={(e) => setSplit({ ...split, [key(c)]: e.target.value })}
                    />
                  </li>
                ))}
              </ul>
              <p className="mt-2 text-sm">
                {dollars(splitTotal)} of {dollars(amount)}
              </p>
              <button type="button" className={`${primary} mt-1`} disabled={splitTotal !== amount} onClick={() => run(() => p.actions.match(line.id, parts))}>
                Match the split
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
              File to
              <select aria-label="Account" className={`${input} ml-1`} value={account} onChange={(e) => setAccount(e.target.value)}>
                <option value="">Pick an account…</option>
                {p.categories.map((a) => (
                  <option key={a.id.toString()} value={a.id.toString()}>
                    {a.code} {a.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="text-sm">
              at
              <select aria-label="Location" className={`${input} ml-1`} value={unit} onChange={(e) => setUnit(e.target.value)}>
                <option value="">The account's location</option>
                {p.units.map((u) => (
                  <option key={u.id.toString()} value={u.id.toString()}>
                    {u.name}
                  </option>
                ))}
              </select>
            </label>
            <input aria-label="Memo" placeholder="Memo (optional)" className={input} value={memo} onChange={(e) => setMemo(e.target.value)} />
            <button type="submit" className={button} disabled={!account}>
              File it
            </button>
          </form>
          <button type="button" className={button} onClick={() => run(() => p.actions.exclude(line.id))}>
            Exclude from the books
          </button>
        </div>
      )}
    </section>
  );
}

const DIRECTION_LABEL: Record<BankRuleDirection, string> = {
  [BankRuleDirection.Out]: "Money out",
  [BankRuleDirection.In]: "Money in",
  [BankRuleDirection.Any]: "Either way",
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
  const [contains, setContains] = useState("");
  const [direction, setDirection] = useState<BankRuleDirection>(BankRuleDirection.Out);
  const [account, setAccount] = useState("");
  const [unit, setUnit] = useState("");
  const [bank, setBank] = useState("");
  const [error, setError] = useState<string>();
  const name = (id: bigint) => p.categories.find((a) => a.id === id);
  const unitName = (id?: bigint) => (id === undefined ? "the bank account's location" : (p.units.find((u) => u.id === id)?.name ?? "an archived place"));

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
    <section aria-label="Bank rules">
      <p className="text-sm text-slate-500">A rule files each new line whose description contains its text, as lines arrive. Lines it files show "By rule" and can be undone.</p>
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
                "{r.contains}" · {DIRECTION_LABEL[r.direction]} → {a ? `${a.code} ${a.name}` : "an account"} at {unitName(r.unit_id)} · {r.lines_matched.toString()} lines
                {r.approved === false && !r.archived && <span className="ml-2 text-amber-700 dark:text-amber-400">Files imported lines once someone else approves it</span>}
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
                  Approve
                </button>
              )}
              {p.canOperate && (
                <button type="button" className={button} onClick={() => save({ ...r, archived: !r.archived })}>
                  {r.archived ? "Turn on" : "Turn off"}
                </button>
              )}
            </li>
          );
        })}
        {p.rules.length === 0 && <li className="py-3 text-sm text-slate-500">No rules yet.</li>}
      </ul>
      {p.canOperate && (
        <form
          aria-label="New rule"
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
          <input aria-label="Description contains" placeholder="Description contains, e.g. COMCAST" className={input} value={contains} onChange={(e) => setContains(e.target.value)} />
          <select aria-label="Direction" className={input} value={direction} onChange={(e) => setDirection(e.target.value as BankRuleDirection)}>
            {Object.entries(DIRECTION_LABEL).map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
          <select aria-label="Rule account" className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
            <option value="">File to…</option>
            {p.categories.map((a) => (
              <option key={a.id.toString()} value={a.id.toString()}>
                {a.code} {a.name}
              </option>
            ))}
          </select>
          <select aria-label="Rule location" className={input} value={unit} onChange={(e) => setUnit(e.target.value)}>
            <option value="">The bank account's location</option>
            {p.units.map((u) => (
              <option key={u.id.toString()} value={u.id.toString()}>
                {u.name}
              </option>
            ))}
          </select>
          <select aria-label="Rule bank account" className={input} value={bank} onChange={(e) => setBank(e.target.value)}>
            <option value="">Every bank account</option>
            {p.accounts.map((a) => (
              <option key={a.id.toString()} value={a.id.toString()}>
                {a.name}
              </option>
            ))}
          </select>
          <button type="submit" className={primary} disabled={contains.trim().length < 3 || !account}>
            Add rule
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
    <section aria-label="Suggested rules" className="mt-3 rounded-md border border-slate-200 p-3 text-sm dark:border-slate-800">
      <h3 className="font-medium">Suggested rules</h3>
      <p className="text-slate-500">You filed these the same way at least 3 times in 90 days.</p>
      {error && (
        <p role="alert" className="mt-1 text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {p.suggestions.map((s) => (
          <li key={`${s.contains}|${s.direction}|${s.account_id}|${s.unit_id}`} className="flex flex-wrap items-center justify-between gap-2 py-2">
            <span>
              Description contains "{s.contains}", {DIRECTION_LABEL[s.direction]} → {p.accountName(s.account_id)} at {p.unitName(s.unit_id)}
              <span className="ml-2 text-slate-500">
                {s.lines} lines, last {s.last_on}
              </span>
            </span>
            <span className="space-x-1">
              <button type="button" className={primary} onClick={() => run(() => p.accept(s))}>
                Create rule
              </button>
              <button type="button" className={button} onClick={() => run(() => p.dismiss(s))}>
                Don't suggest again
              </button>
            </span>
          </li>
        ))}
        {p.suggestions.length === 0 && <li className="py-2 text-slate-500">No suggestions right now.</li>}
      </ul>
      <p className="mt-1 text-xs text-slate-500">A new rule waits for approval like any rule you write yourself. At most 10 suggestions show at once.</p>
    </section>
  );
}
