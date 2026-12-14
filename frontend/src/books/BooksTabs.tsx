// The accountant's books screens (#96) and the Periods screen (#95). Each tab is
// a plain component fed with data and actions, so it is tested without a canister.
import { useState, type FormEvent, type ReactNode } from "react";
import {
  AccountTypeKey,
  CloseCheckState,
  CloseItem,
  JournalStatus,
  PeriodStatus,
  ReopenStatus,
  type AccountView,
  type CloseCheckView,
  type JournalView,
  type LedgerLineView,
  type NodeView,
  type PeriodView,
  type TrialBalanceRow,
} from "../bindings/organization/organization";
import { money, periodLabel, readTrialBalanceCsv, trialBalanceTemplate, type OpeningFile } from "./money";
import { button, input, primary, table, th } from "./style";

export const TYPE_LABEL: Record<AccountTypeKey, string> = {
  [AccountTypeKey.Asset]: "Asset",
  [AccountTypeKey.Liability]: "Liability",
  [AccountTypeKey.Equity]: "Equity",
  [AccountTypeKey.Revenue]: "Revenue",
  [AccountTypeKey.Expense]: "Expense",
};

function Problem({ text }: { text: string }) {
  return text ? (
    <p role="alert" className="text-sm text-red-700">
      {text}
    </p>
  ) : null;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Runs an action and keeps its error for display. */
function useAction() {
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const run = async (f: () => Promise<unknown>) => {
    setError("");
    setBusy(true);
    try {
      await f();
      return true;
    } catch (e) {
      setError(message(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  return { error, busy, run };
}

// ---------------------------------------------------------------- Accounts

export type AccountActions = {
  add: (code: string, name: string, type: AccountTypeKey, bank: boolean) => Promise<unknown>;
  rename: (id: bigint, name: string) => Promise<unknown>;
  setArchived: (id: bigint, archived: boolean) => Promise<unknown>;
  /** Owner only: mark an existing account as a bank or card account (#211). */
  setBank?: (id: bigint, bank: boolean) => Promise<unknown>;
};

const canBeBank = (t: AccountTypeKey) => t === AccountTypeKey.Asset || t === AccountTypeKey.Liability;

export function AccountsTab({ accounts, canEdit, actions }: { accounts: readonly AccountView[]; canEdit: boolean; actions: AccountActions }) {
  const [showArchived, setShowArchived] = useState(false);
  const [code, setCode] = useState("");
  const [name, setName] = useState("");
  const [type, setType] = useState<AccountTypeKey>(AccountTypeKey.Expense);
  const [bank, setBank] = useState(false);
  const [editing, setEditing] = useState<bigint | null>(null);
  const [newName, setNewName] = useState("");
  const act = useAction();
  const archived = accounts.filter((a) => a.archived).length;
  const shown = accounts.filter((a) => showArchived || !a.archived);

  const add = async (e: FormEvent) => {
    e.preventDefault();
    if (await act.run(() => actions.add(code.trim(), name.trim(), type, bank && canBeBank(type)))) {
      setCode("");
      setName("");
      setBank(false);
    }
  };

  return (
    <section aria-label="Chart of accounts" className="space-y-3">
      <table className={table}>
        <thead>
          <tr>
            <th className={th}>Code</th>
            <th className={th}>Name</th>
            <th className={th}>Type</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {shown.map((a) => (
            <tr key={String(a.id)} className={a.archived ? "text-slate-400" : ""}>
              <td className="py-1 font-mono">{a.code}</td>
              <td>
                {editing === a.id ? (
                  <form
                    className="flex gap-1"
                    onSubmit={async (e) => {
                      e.preventDefault();
                      if (await act.run(() => actions.rename(a.id, newName.trim()))) setEditing(null);
                    }}
                  >
                    <input aria-label="New name" className={input} value={newName} autoFocus onChange={(e) => setNewName(e.target.value)} />
                    <button className={button} type="submit">
                      Save
                    </button>
                    <button className={button} type="button" onClick={() => setEditing(null)}>
                      Cancel
                    </button>
                  </form>
                ) : (
                  <>
                    {a.name}
                    {a.archived && " (archived)"}
                  </>
                )}
              </td>
              <td>
                {TYPE_LABEL[a.account_type]}
                {a.bank && " · bank or card"}
              </td>
              <td className="space-x-1 text-right">
                {actions.setBank && !a.archived && (a.bank || canBeBank(a.account_type)) && (
                  <button className={button} type="button" onClick={() => act.run(() => actions.setBank!(a.id, !a.bank))}>
                    {a.bank ? "Not a bank account" : "Mark as bank account"}
                  </button>
                )}
                {canEdit && editing !== a.id && (
                  <>
                    {!a.archived && (
                      <button
                        className={button}
                        type="button"
                        onClick={() => {
                          setEditing(a.id);
                          setNewName(a.name);
                        }}
                      >
                        Rename
                      </button>
                    )}
                    <button className={button} type="button" onClick={() => act.run(() => actions.setArchived(a.id, !a.archived))}>
                      {a.archived ? "Restore" : "Archive"}
                    </button>
                  </>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {archived > 0 && (
        <button className={button} type="button" onClick={() => setShowArchived((v) => !v)}>
          {showArchived ? "Hide archived" : `Show archived (${archived})`}
        </button>
      )}
      {canEdit && (
        <form aria-label="Add account" onSubmit={add} className="flex flex-wrap gap-2">
          <input aria-label="Code" placeholder="Code" className={`${input} w-24`} value={code} onChange={(e) => setCode(e.target.value)} />
          <input aria-label="Name" placeholder="Name" className={input} value={name} onChange={(e) => setName(e.target.value)} />
          <select aria-label="Type" className={input} value={type} onChange={(e) => setType(e.target.value as AccountTypeKey)}>
            {Object.values(AccountTypeKey).map((t) => (
              <option key={t} value={t}>
                {TYPE_LABEL[t]}
              </option>
            ))}
          </select>
          {canBeBank(type) && (
            <label className="flex items-center gap-1 text-sm">
              <input type="checkbox" checked={bank} onChange={(e) => setBank(e.target.checked)} /> Bank or card account
            </label>
          )}
          <button className={primary} type="submit" disabled={!code.trim() || !name.trim() || act.busy}>
            Add account
          </button>
        </form>
      )}
      <Problem text={act.error} />
    </section>
  );
}

// ---------------------------------------------------------------- Journals

export const STATUS_LABEL: Record<JournalStatus, string> = {
  [JournalStatus.Draft]: "Draft",
  [JournalStatus.Submitted]: "Waiting for approval",
  [JournalStatus.Escalated]: "Waiting for a higher approver",
  [JournalStatus.Posted]: "Posted",
  [JournalStatus.Rejected]: "Sent back",
};

export type JournalActions = {
  submit: (id: bigint) => Promise<unknown>;
  approve: (id: bigint) => Promise<unknown>;
  sendBack: (id: bigint, note: string) => Promise<unknown>;
  reverse: (id: bigint, date: string) => Promise<unknown>;
  more?: () => void;
};

export function JournalsTab({
  journals,
  accounts,
  units,
  me,
  canApprove,
  canDraft,
  actions,
  hasMore,
  attachments,
}: {
  journals: readonly JournalView[];
  accounts: readonly AccountView[];
  units: readonly NodeView[];
  me: string;
  canApprove: boolean;
  canDraft: boolean;
  actions: JournalActions;
  hasMore: boolean;
  /** The journal's attachments (#80), shown when it is open. */
  attachments?: (journalId: bigint) => ReactNode;
}) {
  const [open, setOpen] = useState<bigint | null>(null);
  const [note, setNote] = useState("");
  const [date, setDate] = useState("");
  const act = useAction();
  const acct = new Map(accounts.map((a) => [a.id, `${a.code} ${a.name}`]));
  const unit = new Map(units.map((u) => [u.id, u.name]));
  if (!journals.length) return <p className="text-sm text-slate-500">No journals yet.</p>;
  return (
    <section aria-label="Journals" className="space-y-2">
      <table className={table}>
        <thead>
          <tr>
            <th className={th}>#</th>
            <th className={th}>Date</th>
            <th className={th}>Memo</th>
            <th className={`${th} text-right`}>Total</th>
            <th className={th}>Status</th>
          </tr>
        </thead>
        <tbody>
          {journals.map((j) => {
            const mine = j.created_by.toText() === me;
            const waiting = j.status === JournalStatus.Submitted || j.status === JournalStatus.Escalated;
            return [
              <tr key={String(j.id)} className="cursor-pointer border-t border-slate-200 dark:border-slate-800" onClick={() => setOpen(open === j.id ? null : j.id)}>
                <td className="py-1">{String(j.id)}</td>
                <td>{j.entry_date}</td>
                <td>
                  {j.memo}
                  {j.reverses_journal_id !== undefined && ` (reverses #${j.reverses_journal_id})`}
                  {j.partner_journal_id !== undefined && ` (between companies, with #${j.partner_journal_id})`}
                </td>
                <td className="text-right">{money(j.total_cents)}</td>
                <td>{STATUS_LABEL[j.status]}</td>
              </tr>,
              open === j.id && (
                <tr key={`${j.id}-detail`}>
                  <td colSpan={5} className="bg-slate-50 p-3 dark:bg-slate-900">
                    <table className={table}>
                      <tbody>
                        {j.lines.map((l, i) => (
                          <tr key={i}>
                            <td>{acct.get(l.account_id) ?? String(l.account_id)}</td>
                            <td>{unit.get(l.unit_id) ?? ""}</td>
                            <td className="text-right">{l.debit_cents ? money(l.debit_cents) : ""}</td>
                            <td className="text-right">{l.credit_cents ? money(l.credit_cents) : ""}</td>
                            <td className="text-slate-500">{l.memo}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                    {attachments?.(j.id)}
                    {j.reviews.map((r, i) => (
                      <p key={i} className="mt-1 text-xs text-slate-500">
                        {r.decision.toString()}: {r.note || "no note"}
                      </p>
                    ))}
                    <div className="mt-2 flex flex-wrap gap-2">
                      {canDraft && mine && j.status === JournalStatus.Draft && (
                        <button className={button} type="button" onClick={() => act.run(() => actions.submit(j.id))}>
                          Submit
                        </button>
                      )}
                      {canApprove && !mine && waiting && (
                        <>
                          <button className={primary} type="button" onClick={() => act.run(() => actions.approve(j.id))}>
                            Approve {money(j.total_cents)}
                          </button>
                          <input aria-label="Note" placeholder="Why it goes back" className={input} value={note} onChange={(e) => setNote(e.target.value)} />
                          <button className={button} type="button" disabled={!note.trim()} onClick={() => act.run(() => actions.sendBack(j.id, note.trim()))}>
                            Send back
                          </button>
                        </>
                      )}
                      {canDraft && j.status === JournalStatus.Posted && j.reversed_by_journal_id === undefined && j.reverses_journal_id === undefined && (
                        <>
                          <input aria-label="Reversal date" type="date" className={input} value={date} onChange={(e) => setDate(e.target.value)} />
                          <button className={button} type="button" disabled={!date} onClick={() => act.run(() => actions.reverse(j.id, date))}>
                            Reverse
                          </button>
                        </>
                      )}
                    </div>
                  </td>
                </tr>
              ),
            ];
          })}
        </tbody>
      </table>
      {hasMore && actions.more && (
        <button className={button} type="button" onClick={actions.more}>
          Older journals
        </button>
      )}
      <Problem text={act.error} />
    </section>
  );
}

// ---------------------------------------------------------------- Trial balance

export function TrialBalanceTab({ rows, accounts, onOpen }: { rows: readonly TrialBalanceRow[]; accounts: readonly AccountView[]; onOpen?: (accountId: bigint) => void }) {
  const byId = new Map(accounts.map((a) => [a.id, a]));
  let debit = 0n;
  let credit = 0n;
  const lines = rows
    .map((r) => {
      const net = r.debit_cents - r.credit_cents;
      if (net > 0n) debit += net;
      else credit -= net;
      return { r, a: byId.get(r.account_id), net };
    })
    .filter((x) => x.net !== 0n)
    .sort((x, y) => (x.a?.code ?? "").localeCompare(y.a?.code ?? ""));
  if (!lines.length) return <p className="text-sm text-slate-500">Nothing posted in these months.</p>;
  return (
    <table aria-label="Trial balance" className={table}>
      <thead>
        <tr>
          <th className={th}>Account</th>
          <th className={`${th} text-right`}>Debit</th>
          <th className={`${th} text-right`}>Credit</th>
        </tr>
      </thead>
      <tbody>
        {lines.map(({ r, a, net }) => (
          <tr key={String(r.account_id)}>
            <td className="py-1">
              {onOpen ? (
                <button type="button" className="text-left text-teal-700 hover:underline dark:text-teal-400" onClick={() => onOpen(r.account_id)}>
                  {a ? `${a.code} ${a.name}` : String(r.account_id)}
                </button>
              ) : a ? (
                `${a.code} ${a.name}`
              ) : (
                String(r.account_id)
              )}
            </td>
            <td className="text-right">{net > 0n ? money(net) : ""}</td>
            <td className="text-right">{net < 0n ? money(-net) : ""}</td>
          </tr>
        ))}
      </tbody>
      <tfoot>
        <tr className="border-t border-slate-300 font-semibold dark:border-slate-700">
          <td className="py-1">Total</td>
          <td className="text-right" data-testid="tb-debit">
            {money(debit)}
          </td>
          <td className="text-right" data-testid="tb-credit">
            {money(credit)}
          </td>
        </tr>
      </tfoot>
    </table>
  );
}

// ---------------------------------------------------------------- General ledger

export function LedgerTab({
  lines,
  accounts,
  units,
  hasMore,
  onMore,
  onJournal,
}: {
  lines: readonly LedgerLineView[];
  accounts: readonly AccountView[];
  units: readonly NodeView[];
  hasMore: boolean;
  onMore: () => void;
  onJournal?: (journalId: bigint) => void;
}) {
  const acct = new Map(accounts.map((a) => [a.id, `${a.code} ${a.name}`]));
  const unit = new Map(units.map((u) => [u.id, u.name]));
  if (!lines.length) return <p className="text-sm text-slate-500">No posted lines for this choice.</p>;
  return (
    <section aria-label="General ledger" className="space-y-2">
      <table className={table}>
        <thead>
          <tr>
            <th className={th}>Date</th>
            <th className={th}>Journal</th>
            <th className={th}>Account</th>
            <th className={th}>Location</th>
            <th className={th}>Memo</th>
            <th className={`${th} text-right`}>Debit</th>
            <th className={`${th} text-right`}>Credit</th>
          </tr>
        </thead>
        <tbody>
          {lines.map((l) => (
            <tr key={String(l.line_id)} className="border-t border-slate-100 dark:border-slate-800">
              <td className="py-1">{l.entry_date}</td>
              <td>
                {onJournal ? (
                  <button type="button" className="text-teal-700 hover:underline dark:text-teal-400" onClick={() => onJournal(l.journal_id)}>
                    #{String(l.journal_id)}
                  </button>
                ) : (
                  `#${l.journal_id}`
                )}
              </td>
              <td>{acct.get(l.account_id)}</td>
              <td>{unit.get(l.unit_id)}</td>
              <td className="text-slate-600 dark:text-slate-400">{[l.journal_memo, l.line_memo].filter(Boolean).join(" · ")}</td>
              <td className="text-right">{l.debit_cents ? money(l.debit_cents) : ""}</td>
              <td className="text-right">{l.credit_cents ? money(l.credit_cents) : ""}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {hasMore && (
        <button type="button" className={button} onClick={onMore}>
          Older lines
        </button>
      )}
    </section>
  );
}

// ---------------------------------------------------------------- Periods

export const PERIOD_LABEL: Record<PeriodStatus, string> = {
  [PeriodStatus.Open]: "Open",
  [PeriodStatus.SoftClosed]: "Soft closed",
  [PeriodStatus.HardClosed]: "Closed",
};

export const ITEM_LABEL: Record<CloseItem, string> = {
  [CloseItem.DrawersClosed]: "Drawers closed",
  [CloseItem.BankReconciled]: "Bank reconciled",
  [CloseItem.DocumentsApproved]: "Documents approved",
};

export type PeriodActions = {
  check: (unitId: bigint, item: CloseItem, state: CloseCheckState | undefined, note: string) => Promise<unknown>;
  softClose: () => Promise<unknown>;
  undoSoftClose: () => Promise<unknown>;
  hardClose: () => Promise<unknown>;
  requestReopen: (reason: string) => Promise<unknown>;
  decideReopen: (id: bigint, approve: boolean) => Promise<unknown>;
  cancelReopen: (id: bigint) => Promise<unknown>;
};

export type PeriodRights = { close: boolean; signOff: boolean; reopen: boolean };

const fmtTime = (ns?: bigint) => (ns === undefined ? "" : new Date(Number(ns / 1_000_000n)).toLocaleString());

export function PeriodsList({ periods, selected, onSelect }: { periods: readonly PeriodView[]; selected?: number; onSelect: (p: number) => void }) {
  return (
    <ul aria-label="Months" className="divide-y divide-slate-200 text-sm dark:divide-slate-800">
      {periods.map((p) => (
        <li key={p.period}>
          <button type="button" className={`flex w-full justify-between px-2 py-2 text-left ${selected === p.period ? "bg-teal-50 dark:bg-teal-950" : ""}`} onClick={() => onSelect(p.period)}>
            <span>{periodLabel(p.period)}</span>
            <span className="text-slate-500">
              {PERIOD_LABEL[p.status]}
              {p.status === PeriodStatus.Open && ` · ${p.checks_done}/${p.checks_total}`}
              {p.reopens.some((r) => r.status === ReopenStatus.Requested) && " · reopen asked"}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

export function PeriodDetail({ period, checklist, rights, actions, nowNs }: { period: PeriodView; checklist: readonly CloseCheckView[]; rights: PeriodRights; actions: PeriodActions; nowNs: bigint }) {
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [reason, setReason] = useState("");
  const act = useAction();
  const open = period.status === PeriodStatus.Open;
  const units = [...new Map(checklist.map((c) => [c.unit_id, c.unit_name])).entries()];
  const key = (u: bigint, i: CloseItem) => `${u}-${i}`;
  const find = (u: bigint, i: CloseItem) => checklist.find((c) => c.unit_id === u && c.item === i);
  const left = checklist.filter((c) => c.state === undefined).length;
  const waitingReopen = period.reopens.find((r) => r.status === ReopenStatus.Requested || (r.status === ReopenStatus.Approved && (r.effective_at_ns ?? 0n) > nowNs));

  return (
    <section aria-label={`Close ${periodLabel(period.period)}`} className="space-y-4">
      <header>
        <h2 className="text-lg font-semibold">
          {periodLabel(period.period)}: {PERIOD_LABEL[period.status]}
        </h2>
        {period.hard_closed_at_ns !== undefined && period.status === PeriodStatus.HardClosed && <p className="text-sm text-slate-500">Closed {fmtTime(period.hard_closed_at_ns)}</p>}
        {period.waiting_journals > 0 && open && (
          <p className="text-sm text-amber-700 dark:text-amber-400">{period.waiting_journals} journal(s) in this month are waiting for approval. They block the soft close.</p>
        )}
      </header>

      <table aria-label="Close checklist" className={table}>
        <thead>
          <tr>
            <th className={th}>Location</th>
            {Object.values(CloseItem).map((i) => (
              <th key={i} className={th}>
                {ITEM_LABEL[i]}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {units.map(([u, name]) => (
            <tr key={String(u)} className="border-t border-slate-100 align-top dark:border-slate-800">
              <td className="py-2">{name}</td>
              {Object.values(CloseItem).map((i) => {
                const c = find(u, i);
                const k = key(u, i);
                const label = `${name}: ${ITEM_LABEL[i]}`;
                return (
                  <td key={i} className="py-2 pr-2">
                    <label className="flex items-center gap-1">
                      <input
                        type="checkbox"
                        aria-label={label}
                        checked={c?.state === CloseCheckState.Done}
                        disabled={!open || !rights.close}
                        onChange={(e) => act.run(() => actions.check(u, i, e.target.checked ? CloseCheckState.Done : undefined, ""))}
                      />
                      {c?.state === CloseCheckState.NotNeeded ? <span className="text-slate-500">Not needed: {c.note}</span> : c?.state === CloseCheckState.Done ? "Done" : ""}
                    </label>
                    {open && rights.close && c?.state === undefined && (
                      <div className="mt-1 flex gap-1">
                        <input
                          aria-label={`${label} note`}
                          placeholder="Not needed because…"
                          className={`${input} w-40 text-xs`}
                          value={notes[k] ?? ""}
                          onChange={(e) => setNotes({ ...notes, [k]: e.target.value })}
                        />
                        <button
                          type="button"
                          className={`${button} text-xs`}
                          disabled={!(notes[k] ?? "").trim()}
                          onClick={() => act.run(() => actions.check(u, i, CloseCheckState.NotNeeded, notes[k] ?? ""))}
                        >
                          Not needed
                        </button>
                      </div>
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>

      <div className="flex flex-wrap items-center gap-2">
        {open && rights.close && (
          <button type="button" className={primary} disabled={left > 0 || period.waiting_journals > 0 || act.busy} onClick={() => act.run(actions.softClose)}>
            Soft close {periodLabel(period.period)}
          </button>
        )}
        {open && left > 0 && <span className="text-sm text-slate-500">{left} item(s) left</span>}
        {period.status === PeriodStatus.SoftClosed && rights.close && (
          <button type="button" className={button} onClick={() => act.run(actions.undoSoftClose)}>
            Undo soft close
          </button>
        )}
        {period.status === PeriodStatus.SoftClosed && rights.signOff && (
          <button type="button" className={primary} onClick={() => act.run(actions.hardClose)}>
            Close {periodLabel(period.period)}
          </button>
        )}
      </div>

      {period.status === PeriodStatus.HardClosed && (rights.close || rights.reopen) && !waitingReopen && (
        <form
          aria-label="Reopen"
          className="flex flex-wrap gap-2"
          onSubmit={async (e) => {
            e.preventDefault();
            if (await act.run(() => actions.requestReopen(reason.trim()))) setReason("");
          }}
        >
          <input aria-label="Reason to reopen" placeholder="Why it needs reopening" className={`${input} w-80`} value={reason} maxLength={500} onChange={(e) => setReason(e.target.value)} />
          <button type="submit" className={button} disabled={!reason.trim()}>
            {rights.reopen ? "Reopen (takes effect in 24 hours)" : "Ask the owner to reopen"}
          </button>
        </form>
      )}

      {period.reopens.length > 0 && (
        <ul aria-label="Reopen requests" className="space-y-1 text-sm">
          {period.reopens.map((r) => {
            const pendingApproval = r.status === ReopenStatus.Approved && (r.effective_at_ns ?? 0n) > nowNs;
            return (
              <li key={String(r.id)} className="flex flex-wrap items-center gap-2">
                <span>
                  “{r.reason}”:{" "}
                  {r.status === ReopenStatus.Requested
                    ? "waiting for the owner"
                    : pendingApproval
                      ? `approved, reopens ${fmtTime(r.effective_at_ns)}`
                      : r.status === ReopenStatus.Approved
                        ? "reopened"
                        : r.status === ReopenStatus.Declined
                          ? "declined"
                          : "cancelled"}
                </span>
                {r.status === ReopenStatus.Requested && rights.reopen && (
                  <>
                    <button type="button" className={primary} onClick={() => act.run(() => actions.decideReopen(r.id, true))}>
                      Approve
                    </button>
                    <button type="button" className={button} onClick={() => act.run(() => actions.decideReopen(r.id, false))}>
                      Decline
                    </button>
                  </>
                )}
                {(pendingApproval ? rights.reopen : r.status === ReopenStatus.Requested && (rights.reopen || rights.close)) && (
                  <button type="button" className={button} onClick={() => act.run(() => actions.cancelReopen(r.id))}>
                    Cancel
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <Problem text={act.error} />
    </section>
  );
}

// ---------------------------------------------------------------- Opening balances

export function OpeningTab({ accounts, units, onEnter }: { accounts: readonly AccountView[]; units: readonly NodeView[]; onEnter: (asOf: string, file: OpeningFile) => Promise<unknown> }) {
  const [asOf, setAsOf] = useState("");
  const [file, setFile] = useState<OpeningFile | null>(null);
  const [done, setDone] = useState(false);
  const act = useAction();
  const template = () => {
    const url = URL.createObjectURL(new Blob([trialBalanceTemplate(accounts, units[0]?.name ?? "")], { type: "text/csv" }));
    const a = document.createElement("a");
    a.href = url;
    a.download = "opening-balances.csv";
    a.click();
    URL.revokeObjectURL(url);
  };
  return (
    <section aria-label="Opening balances" className="max-w-2xl space-y-3 text-sm">
      <p className="text-slate-600 dark:text-slate-400">
        Your balances on the day before you start keeping books here, from your CPA or your old accounting app. Fill in the template (one row per account and location), save it as CSV, and upload it.
        It must balance. It goes for approval like any journal.
      </p>
      <button type="button" className={button} onClick={template}>
        Download the template
      </button>
      <label className="block">
        Balances as of
        <input type="date" aria-label="As of" className={`${input} ml-2`} value={asOf} onChange={(e) => setAsOf(e.target.value)} />
      </label>
      <label className="block">
        Trial balance file
        <input
          type="file"
          aria-label="Trial balance file"
          accept=".csv,text/csv"
          className="ml-2"
          onChange={async (e) => {
            const f = e.target.files?.[0];
            setDone(false);
            setFile(f ? readTrialBalanceCsv(await f.text(), accounts, units) : null);
          }}
        />
      </label>
      {file && (
        <div>
          <p>
            {file.lines.length} amount(s): debits {money(file.debits)}, credits {money(file.credits)}
          </p>
          {file.errors.length > 0 && (
            <ul role="alert" className="list-disc pl-5 text-red-700">
              {file.errors.slice(0, 20).map((e) => (
                <li key={e}>{e}</li>
              ))}
            </ul>
          )}
        </div>
      )}
      <button type="button" className={primary} disabled={!asOf || !file || file.errors.length > 0 || act.busy} onClick={async () => setDone(await act.run(() => onEnter(asOf, file!)))}>
        Submit opening balances
      </button>
      {done && <p role="status">Submitted for approval.</p>}
      <Problem text={act.error} />
    </section>
  );
}
