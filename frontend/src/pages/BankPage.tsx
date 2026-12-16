// Bank (#87; design doc "Bank connections", "Bank review", module 9): a company's
// bank and card accounts, file import with a saved column mapping per bank, and
// the bank inbox where every line lands once. Accountants operate; controllers,
// the owner and the CPA read. The canister decides who may do what.
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { EmptyPage } from "../shell/EmptyPage";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo, useState, type FormEvent, type ReactNode } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  AccountTypeKey,
  BankAccountKind,
  BankLineStatus,
  FileKind,
  NodeKindKey,
  type AccountView,
  type BankAccountView,
  type BankImportProgress,
  type BankImportRow,
  type BankLineDetailView,
  type BankRuleView,
  type BankRuleSuggestionView,
  type BankLineView,
  type BankMappingView,
  type NodeView,
  type SaveBankAccount,
} from "../bindings/organization/organization";
import { applyMapping, bankBatches, DATE_FORMATS, fileDigest, guessMapping, OFX_MAPPING, readRows } from "../imports/bankfile";
import type { Row } from "../imports/batch";
import { useNodes } from "../shell/data";
import { dollars } from "./AdminPage";
import { BankFeeds, type FeedActions } from "./BankFeeds";
import { LinePanel, Rules, type MatchActions } from "./BankMatch";
import { Reconcile, type ReconcileActions } from "./BankReconcile";
import { Checks, type CheckActions } from "./BankChecks";
import { uploadFile } from "../api/files";
import { dateLocale, useT, type MessageKey, shortDate } from "../i18n";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

export const KIND_LABEL: Record<BankAccountKind, MessageKey> = {
  [BankAccountKind.Checking]: "bank.kind.checking",
  [BankAccountKind.Savings]: "bank.kind.savings",
  [BankAccountKind.CreditCard]: "bank.kind.card",
};

/** Signed amount as money: "+$250.00" in, "−$12.50" out. */
/** Which lines the inbox shows; "review" is the new ones, still waiting for a decision (#509). */
export type LineFilter = "review" | "matched" | "filed" | "excluded" | "all";
const FILTER_STATUS: Record<LineFilter, BankLineStatus | undefined> = {
  review: BankLineStatus.New,
  matched: BankLineStatus.Matched,
  filed: BankLineStatus.Categorized,
  excluded: BankLineStatus.Excluded,
  all: undefined,
};
const FILTER_LABEL: Record<LineFilter, MessageKey> = {
  review: "bank.filter.review",
  matched: "bank.filter.matched",
  filed: "bank.filter.filed",
  excluded: "bank.filter.excluded",
  all: "bank.filter.all",
};
const LINE_PAGE = 50;

/** The inbox's filter and paging, from the screen that loads the lines. */
export interface InboxPaging {
  filter: LineFilter;
  onFilter(f: LineFilter): void;
  hasMore: boolean;
  onMore(): void;
}

const STATUS_LABEL: Record<BankLineStatus, MessageKey> = {
  [BankLineStatus.New]: "bank.line.new",
  [BankLineStatus.Matched]: "bank.line.matched",
  [BankLineStatus.Categorized]: "bank.line.filed",
  [BankLineStatus.Excluded]: "bank.line.excluded",
};

export function signed(cents: bigint): string {
  const s = dollars(cents < 0n ? -cents : cents);
  return cents < 0n ? `−${s}` : `+${s}`;
}

export type BankActions = {
  saveAccount: (a: SaveBankAccount) => Promise<unknown>;
  archiveAccount: (id: bigint, archived: boolean) => Promise<unknown>;
  saveMapping: (id: bigint, m: BankMappingView) => Promise<unknown>;
  /** Cancels a waiting change of books account (#211). */
  cancelLedgerChange?: (id: bigint) => Promise<unknown>;
  /** Sends a whole file: starts (or resumes) the import, then each missing batch. */
  importFile: (accountId: bigint, fileName: string, digest: Uint8Array, rows: BankImportRow[], onProgress: (p: BankImportProgress) => void) => Promise<BankImportProgress>;
};

export function BankPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const qc = useQueryClient();
  const nodes = useNodes(true).data ?? [];
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const [picked, setPicked] = useState<bigint>();
  const company = picked ?? companies[0]?.id;
  const enabled = !!api && company !== undefined;
  const accounts = useQuery({
    queryKey: ["bank-accounts", principal, company?.toString()],
    enabled,
    queryFn: async () => ok(await api!.list_bank_accounts(company!)),
  });
  const ledger = useQuery({
    queryKey: ["accounts", principal, company?.toString()],
    enabled,
    retry: false,
    queryFn: async () => ok(await api!.list_accounts(company!)),
  });
  // The inbox opens on lines that still need a decision, 50 at a time (#509).
  const [lineFilter, setLineFilter] = useState<LineFilter>("review");
  const lines = useInfiniteQuery({
    queryKey: ["bank-lines", principal, company?.toString(), lineFilter],
    enabled,
    initialPageParam: undefined as bigint | undefined,
    queryFn: async ({ pageParam }) => ok(await api!.list_bank_lines(company!, { status: FILTER_STATUS[lineFilter], before_id: pageParam, limit: LINE_PAGE })),
    getNextPageParam: (last) => (last.length < LINE_PAGE ? undefined : last[last.length - 1].id),
  });
  const feeds = useQuery({
    queryKey: ["bank-feeds", principal, company?.toString()],
    enabled,
    retry: false,
    queryFn: async () => ok(await api!.list_bank_feeds(company!)),
  });
  const rules = useQuery({
    queryKey: ["bank-rules", principal, company?.toString()],
    enabled,
    queryFn: async () => ok(await api!.list_bank_rules(company!)),
  });
  const suggestions = useQuery({
    queryKey: ["bank-rule-suggestions", principal, company?.toString()],
    enabled,
    retry: false,
    queryFn: async () => ok(await api!.bank_rule_suggestions(company!)),
  });
  const refresh = () => {
    qc.invalidateQueries({ queryKey: ["bank-rule-suggestions"] });
    qc.invalidateQueries({ queryKey: ["bank-rules"] });
    qc.invalidateQueries({ queryKey: ["bank-feeds"] });
    qc.invalidateQueries({ queryKey: ["bank-accounts"] });
    qc.invalidateQueries({ queryKey: ["bank-lines"] });
  };
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: refresh });
  const actions: BankActions = {
    saveAccount: (a) => m.mutateAsync(async () => ok(await api!.save_bank_account(a))),
    archiveAccount: (id, a) => m.mutateAsync(async () => ok(await api!.archive_bank_account(id, a))),
    saveMapping: (id, map) => m.mutateAsync(async () => ok(await api!.save_bank_mapping(id, map))),
    cancelLedgerChange: (id) => m.mutateAsync(async () => ok(await api!.cancel_bank_ledger_change(id))),
    importFile: async (accountId, fileName, digest, rows, onProgress) => {
      const batches = bankBatches(rows);
      let p = ok(await api!.start_bank_import({ bank_account_id: accountId, file_name: fileName, file_digest: digest, total_batches: batches.length }));
      onProgress(p);
      for (let i = 0; i < batches.length; i++) {
        if (p.done_batches.includes(i)) continue;
        p = ok(await api!.import_bank_batch(p.import_id, i, batches[i]));
        onProgress(p);
      }
      refresh();
      return p;
    },
  };
  const feedActions: FeedActions = {
    choices: async () => {
      // Plaid's accounts are stored; SimpleFIN is asked (and may not be connected).
      const plaid = ok(await api!.list_plaid_accounts(company!)).map((a) => ({ ...a, provider: "plaid" }));
      const simplefin = await api!.list_simplefin_accounts(company!);
      if (simplefin.__kind__ === "Err" && plaid.length > 0) return plaid;
      return [...ok(simplefin).map((a) => ({ ...a, provider: "simplefin" })), ...plaid];
    },
    link: (id, a) =>
      m.mutateAsync(async () =>
        ok(await api!.link_bank_feed({ bank_account_id: id, provider_account_id: a.id, provider_name: [a.institution, a.name].filter(Boolean).join(" "), provider: a.provider })),
      ),
    unlink: (id) => m.mutateAsync(async () => ok(await api!.unlink_bank_feed(id))),
  };
  const matchActions: MatchActions = {
    match: (id, parts) => m.mutateAsync(async () => ok(await api!.match_bank_line(id, parts))),
    categorize: (id, account, unit, memo) => m.mutateAsync(async () => ok(await api!.categorize_bank_line(id, account, unit, memo))),
    exclude: (id) => m.mutateAsync(async () => ok(await api!.exclude_bank_line(id))),
    undo: (id) => m.mutateAsync(async () => ok(await api!.undo_bank_line(id))),
    saveRule: (r) => m.mutateAsync(async () => ok(await api!.save_bank_rule(r))),
    approveRule: (id) => m.mutateAsync(async () => ok(await api!.approve_bank_rule(id))),
    transferCandidates: async (id) => ok(await api!.bank_transfer_candidates(id)),
    matchTransfer: (id, other) => m.mutateAsync(async () => ok(await api!.match_bank_transfer(id, other))),
    fileInTransit: (id) => m.mutateAsync(async () => ok(await api!.file_bank_line_in_transit(id))),
    acceptSuggestion: (s) => m.mutateAsync(async () => ok(await api!.accept_bank_rule_suggestion(s))),
    dismissSuggestion: (s) => m.mutateAsync(async () => ok(await api!.dismiss_bank_rule_suggestion(s))),
  };
  const reconcileActions: ReconcileActions = {
    load: async (id, month) => ok(await api!.bank_reconciliation(id, month)),
    prepare: async (id, month, cents, file) => {
      const v = ok(await api!.prepare_bank_reconciliation(id, month, cents, file));
      refresh();
      return v;
    },
    signOff: async (id, month) => ok(await api!.sign_off_bank_reconciliation(id, month)),
    upload: files && company !== undefined ? async (f) => (await uploadFile(api!, files, f, company, FileKind.Document)).fileId : undefined,
  };
  const checkActions: CheckActions = {
    list: async (id) => ok(await api!.list_bank_checks(id)),
    record: async (c) => {
      const v = ok(await api!.record_bank_check(c));
      refresh();
      return v;
    },
    void: async (id, on) => {
      const v = ok(await api!.void_bank_check(id, on));
      refresh();
      return v;
    },
    openBills: async () => ok(await api!.list_bills(company!, false)),
  };
  if (companies.length === 0) return <EmptyPage title={t("menu.bank")} message={t("bank.noCompanyYetAdd")} setup />;
  return (
    <section>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold">{t("bank.bank")}</h1>
        {companies.length > 1 && (
          <label className="text-sm">
            Company{" "}
            <select className={input} value={company?.toString()} onChange={(e) => setPicked(BigInt(e.target.value))}>
              {companies.map((c) => (
                <option key={c.id.toString()} value={c.id.toString()}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      {accounts.error ? (
        <p role="alert" className="mt-3">
          {accounts.error.message}
        </p>
      ) : accounts.isLoading ? (
        <p className="mt-3">{t("bank.loading")}</p>
      ) : (
        <BankScreen
          company={company!}
          accounts={accounts.data ?? []}
          ledgerAccounts={ledger.data ?? []}
          units={nodes.filter((n) => n.legal_entity_id === company && n.kind !== NodeKindKey.LegalEntity && !n.archived)}
          lines={lines.data?.pages.flat() ?? []}
          inbox={{ filter: lineFilter, onFilter: setLineFilter, hasMore: !!lines.hasNextPage, onMore: () => void lines.fetchNextPage() }}
          canOperate={!ledger.error}
          actions={actions}
          feeds={feeds.data && <BankFeeds accounts={accounts.data ?? []} view={feeds.data} canOperate={!ledger.error} actions={feedActions} />}
          rules={rules.data ?? []}
          suggestions={suggestions.data}
          openLine={async (id) => ok(await api!.bank_line_detail(id))}
          matchActions={matchActions}
          checks={
            <Checks
              accounts={(accounts.data ?? []).filter((a) => !a.archived)}
              ledgerAccounts={ledger.data ?? []}
              units={nodes.filter((n) => n.legal_entity_id === company && n.kind !== NodeKindKey.LegalEntity && !n.archived)}
              canOperate={!ledger.error}
              actions={checkActions}
            />
          }
          reconcile={<Reconcile accounts={(accounts.data ?? []).filter((a) => !a.archived)} canPrepare={!ledger.error} actions={reconcileActions} me={principal} />}
        />
      )}
    </section>
  );
}

export function BankScreen(p: {
  company: bigint;
  accounts: BankAccountView[];
  ledgerAccounts: AccountView[];
  units: NodeView[];
  lines: BankLineView[];
  inbox?: InboxPaging;
  canOperate: boolean;
  actions: BankActions;
  /** The Bank feeds tab (#88), when the caller may see it. */
  feeds?: ReactNode;
  rules?: BankRuleView[];
  suggestions?: BankRuleSuggestionView[];
  openLine?: (id: bigint) => Promise<BankLineDetailView>;
  matchActions?: MatchActions;
  /** The Reconcile tab, when the caller may see it. */
  reconcile?: ReactNode;
  /** The check register (#302). */
  checks?: ReactNode;
}) {
  const { t } = useT();
  type BankTab = "inbox" | "import" | "feeds" | "rules" | "reconcile" | "checks" | "accounts";
  const waiting = p.accounts.reduce((n, a) => n + Number(a.new_lines), 0);
  const tabs: [BankTab, string][] = [
    ["inbox", waiting ? t("bank.tab.inboxCount", { n: waiting }) : t("bank.tab.inbox")],
    ["import", t("bank.tab.import")],
    ...(p.feeds ? ([["feeds", t("bank.bankFeeds")]] as [BankTab, string][]) : []),
    ...(p.rules && p.matchActions ? ([["rules", t("bank.tab.rules")]] as [BankTab, string][]) : []),
    ...(p.reconcile && p.accounts.length > 0 ? ([["reconcile", t("bank.reconcile")]] as [BankTab, string][]) : []),
    ...(p.checks && p.accounts.length > 0 ? ([["checks", t("bank.tab.checks")]] as [BankTab, string][]) : []),
    ["accounts", t("bank.tab.accounts")],
  ];
  const [tab, setTab] = useTabParam<BankTab>(
    tabs.map(([id]) => id),
    p.accounts.length === 0 ? "accounts" : "inbox",
  );
  return (
    <div className="mt-4">
      <Tabs tabs={tabs} value={tab} onChange={setTab} label={t("menu.bank")} />
      <div className="mt-4">
        {tab === "inbox" && (
          <Inbox accounts={p.accounts} lines={p.lines} paging={p.inbox} ledgerAccounts={p.ledgerAccounts} units={p.units} canOperate={p.canOperate} openLine={p.openLine} actions={p.matchActions} />
        )}
        {tab === "reconcile" && p.reconcile}
        {tab === "checks" && p.checks}
        {tab === "rules" && p.rules && p.matchActions && (
          <Rules
            company={p.company}
            rules={p.rules}
            suggestions={p.suggestions}
            accounts={p.accounts.filter((a) => !a.archived)}
            categories={categoriesOf(p.ledgerAccounts, p.accounts)}
            units={p.units}
            canOperate={p.canOperate}
            actions={p.matchActions}
          />
        )}
        {tab === "import" &&
          (p.accounts.some((a) => !a.archived) ? (
            <ImportFlow accounts={p.accounts.filter((a) => !a.archived)} actions={p.actions} />
          ) : (
            <p className="text-sm text-slate-500">{t("bank.addABankAccount")}</p>
          ))}
        {tab === "feeds" && p.feeds}
        {tab === "accounts" && <Accounts {...p} />}
      </div>
    </div>
  );
}

/** Accounts a line can be filed to: active, and not a bank account's own. */
function categoriesOf(ledger: AccountView[], banks: BankAccountView[]): AccountView[] {
  const own = new Set(banks.map((b) => b.ledger_account_id));
  return ledger.filter((a) => !a.archived && !own.has(a.id));
}

function Inbox({
  accounts,
  lines,
  ledgerAccounts,
  units,
  canOperate,
  openLine,
  actions,
  paging,
}: {
  accounts: BankAccountView[];
  lines: BankLineView[];
  paging?: InboxPaging;
  ledgerAccounts: AccountView[];
  units: NodeView[];
  canOperate: boolean;
  openLine?: (id: bigint) => Promise<BankLineDetailView>;
  actions?: MatchActions;
}) {
  const { t } = useT();
  const [account, setAccount] = useState<string>("");
  const [detail, setDetail] = useState<BankLineDetailView>();
  const [error, setError] = useState<string>();
  async function open(id: bigint) {
    if (!openLine) return;
    setError(undefined);
    try {
      setDetail(await openLine(id));
    } catch (e) {
      setError((e as Error).message);
    }
  }
  const name = (id: bigint) => accounts.find((a) => a.id === id)?.name ?? "";
  const shown = lines.filter((l) => account === "" || l.bank_account_id.toString() === account);
  return (
    <section aria-label={t("bank.bankInbox")}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-slate-500">{t("bank.everyLineFromFiles")}</p>
        {paging && (
          <div role="group" aria-label={t("bank.filter.label")} className="flex flex-wrap gap-1">
            {(Object.keys(FILTER_LABEL) as LineFilter[]).map((f) => (
              <button
                key={f}
                type="button"
                aria-pressed={paging.filter === f}
                className={`rounded-full border px-3 py-1 text-sm ${paging.filter === f ? "border-teal-700 bg-teal-700 text-white" : "border-slate-300 dark:border-slate-700"}`}
                onClick={() => paging.onFilter(f)}
              >
                {t(FILTER_LABEL[f])}
              </button>
            ))}
          </div>
        )}
        <select aria-label={t("bank.account")} className={input} value={account} onChange={(e) => setAccount(e.target.value)}>
          <option value="">{t("bank.allAccounts")}</option>
          {accounts.map((a) => (
            <option key={a.id.toString()} value={a.id.toString()}>
              {a.name}
            </option>
          ))}
        </select>
      </div>
      {error && (
        <p role="alert" className="mt-2 text-sm">
          {error}
        </p>
      )}
      {detail && actions && (
        <LinePanel detail={detail} canOperate={canOperate} categories={categoriesOf(ledgerAccounts, accounts)} units={units} actions={actions} close={() => setDetail(undefined)} />
      )}
      <div className="mt-3 overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="text-slate-500">
            <tr>
              {(["bank.col.date", "bank.col.description", "bank.account", "bank.col.amount", "bank.status"] as const).map((h) => (
                <th key={h} className={`py-1 pr-3 font-normal ${h === "bank.col.amount" ? "text-right" : ""}`}>
                  {t(h)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
            {shown.map((l) => (
              <tr key={l.id.toString()}>
                <td className="whitespace-nowrap py-2 pr-3">{shortDate(l.posted_on)}</td>
                <td className="py-2 pr-3">
                  {openLine ? (
                    <button type="button" className="text-left underline-offset-2 hover:underline" onClick={() => open(l.id)}>
                      {l.description}
                    </button>
                  ) : (
                    l.description
                  )}
                </td>
                <td className="py-2 pr-3">{name(l.bank_account_id)}</td>
                <td className={`whitespace-nowrap py-2 pr-3 text-right tabular-nums ${l.amount_cents > 0n ? "text-teal-700 dark:text-teal-400" : ""}`}>{signed(l.amount_cents)}</td>
                <td className="py-2 pr-3">{t(STATUS_LABEL[l.status])}</td>
              </tr>
            ))}
            {shown.length === 0 && (
              <tr>
                <td colSpan={5} className="py-3 text-slate-500">
                  {paging?.filter === "review" && accounts.length > 0 ? t("bank.nothingToReview") : t("bank.noLinesYetImport")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      {paging?.hasMore && (
        <button type="button" className={`${button} mt-3`} onClick={paging.onMore}>
          {t("ui.showMore")}
        </button>
      )}
    </section>
  );
}

const today = () => new Date().toISOString().slice(0, 10);

function Accounts(p: { company: bigint; accounts: BankAccountView[]; ledgerAccounts: AccountView[]; units: NodeView[]; canOperate: boolean; actions: BankActions }) {
  const { t } = useT();
  const [adding, setAdding] = useState(false);
  const unitName = (id: bigint) => p.units.find((u) => u.id === id)?.name ?? t("bank.archivedPlace");
  const ledgerName = (id: bigint) => {
    const l = p.ledgerAccounts.find((x) => x.id === id);
    return l ? `${l.code} ${l.name}` : t("bank.anotherAccount");
  };
  return (
    <section aria-label={t("bank.bankAccounts")}>
      <div className="flex items-start justify-between gap-3">
        <p className="text-sm text-slate-500">{t("bank.eachBankOrCard")}</p>
        {p.canOperate && !adding && (
          <button type="button" className={button} onClick={() => setAdding(true)}>
            + Add a bank account
          </button>
        )}
      </div>
      {adding && <AccountForm company={p.company} ledgerAccounts={p.ledgerAccounts} units={p.units} onSave={p.actions.saveAccount} done={() => setAdding(false)} />}
      <ul className="mt-3 divide-y divide-slate-200 dark:divide-slate-800">
        {p.accounts.map((a) => {
          const unit = a.units[a.units.length - 1];
          return (
            <li key={a.id.toString()} className={`flex flex-wrap items-center justify-between gap-2 py-2 text-sm ${a.archived ? "text-slate-500" : ""}`}>
              <span>
                <span className="font-medium">{a.name}</span>
                {a.last4 && <span className="ml-1">··{a.last4}</span>}
                <span className="ml-2 text-slate-500">{[a.institution, t(KIND_LABEL[a.kind]), unit ? unitName(unit.unit_id) : ""].filter(Boolean).join(" · ")}</span>
                {a.archived && <span className="ml-2 text-xs">{t("bank.archived")}</span>}
                {a.pending_ledger_account_id !== undefined && a.pending_from_ns !== undefined && (
                  <span className="ml-2 text-amber-700 dark:text-amber-400">
                    {t("bank.pendingLedger", { account: ledgerName(a.pending_ledger_account_id), when: new Date(Number(a.pending_from_ns / 1_000_000n)).toLocaleString(dateLocale()) })}
                    {p.canOperate && p.actions.cancelLedgerChange && (
                      <button type="button" className={`${button} ml-2`} onClick={() => p.actions.cancelLedgerChange!(a.id)}>
                        {t("bank.cancelChange")}
                      </button>
                    )}
                  </span>
                )}
              </span>
              {p.canOperate && (
                <button type="button" className={button} aria-label={`${a.archived ? "Restore" : "Archive"} ${a.name}`} onClick={() => p.actions.archiveAccount(a.id, !a.archived)}>
                  {a.archived ? "Restore" : "Archive"}
                </button>
              )}
            </li>
          );
        })}
        {p.accounts.length === 0 && <li className="py-3 text-sm text-slate-500">{t("bank.noBankAccountsYet")}</li>}
      </ul>
    </section>
  );
}

function AccountForm(p: { company: bigint; ledgerAccounts: AccountView[]; units: NodeView[]; onSave: BankActions["saveAccount"]; done: () => void }) {
  const { t } = useT();
  // Only accounts marked as bank or card accounts (#211): the owner marks them in Books.
  const choices = p.ledgerAccounts.filter((a) => !a.archived && a.bank && (a.account_type === AccountTypeKey.Asset || a.account_type === AccountTypeKey.Liability));
  const [name, setName] = useState("");
  const [institution, setInstitution] = useState("");
  const [last4, setLast4] = useState("");
  const [kind, setKind] = useState(BankAccountKind.Checking);
  const [ledger, setLedger] = useState(choices.find((a) => a.code === "1000")?.id.toString() ?? choices[0]?.id.toString() ?? "");
  const [unit, setUnit] = useState(p.units[0]?.id.toString() ?? "");
  const [from, setFrom] = useState(today());
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  async function submit(e: FormEvent) {
    e.preventDefault();
    setError(undefined);
    if (!/^(\d{4})?$/.test(last4)) return setError(t("bank.err.last4"));
    if (!ledger || !unit) return setError(t("bank.err.pick"));
    setBusy(true);
    try {
      await p.onSave({
        legal_entity_id: p.company,
        name,
        institution,
        last4,
        kind,
        ledger_account_id: BigInt(ledger),
        first_unit: { effective_on: from, unit_id: BigInt(unit) },
      });
      p.done();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }
  return (
    <form onSubmit={submit} className="mt-3 grid gap-2 rounded-md border border-slate-200 p-3 sm:grid-cols-2 dark:border-slate-800" aria-label={t("bank.newBankAccount")}>
      <label className="text-sm">
        {t("bank.name")}
        <input className={`${input} mt-1 block w-full`} value={name} onChange={(e) => setName(e.target.value)} required placeholder={t("bank.operatingChecking")} />
      </label>
      <label className="text-sm">
        {t("bank.bank")}
        <input className={`${input} mt-1 block w-full`} value={institution} onChange={(e) => setInstitution(e.target.value)} />
      </label>
      <label className="text-sm">
        {t("bank.last4Digits")}
        <input className={`${input} mt-1 block w-full`} value={last4} onChange={(e) => setLast4(e.target.value.trim())} inputMode="numeric" maxLength={4} />
      </label>
      <label className="text-sm">
        {t("bank.type")}
        <select className={`${input} mt-1 block w-full`} value={kind} onChange={(e) => setKind(e.target.value as BankAccountKind)}>
          {Object.values(BankAccountKind).map((k) => (
            <option key={k} value={k}>
              {t(KIND_LABEL[k])}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("bank.booksAccount")}
        <select className={`${input} mt-1 block w-full`} value={ledger} onChange={(e) => setLedger(e.target.value)}>
          {choices.map((a) => (
            <option key={a.id.toString()} value={a.id.toString()}>
              {a.code} {a.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("bank.locationOrOffice")}
        <select className={`${input} mt-1 block w-full`} value={unit} onChange={(e) => setUnit(e.target.value)}>
          {p.units.map((u) => (
            <option key={u.id.toString()} value={u.id.toString()}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("bank.belongsThereFrom")}
        <input type="date" className={`${input} mt-1 block w-full`} value={from} onChange={(e) => setFrom(e.target.value)} required />
      </label>
      <div className="flex items-end gap-2">
        <button type="submit" className={primary} disabled={busy}>
          {t("bank.save")}
        </button>
        <button type="button" className={button} onClick={p.done}>
          {t("bank.cancel")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-2 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}

type Loaded = { name: string; buf: ArrayBuffer; rows: Row[]; ofx: boolean };

export function ImportFlow({ accounts, actions }: { accounts: BankAccountView[]; actions: BankActions }) {
  const { t } = useT();
  const [accountId, setAccountId] = useState(accounts[0].id.toString());
  const account = accounts.find((a) => a.id.toString() === accountId) ?? accounts[0];
  const [file, setFile] = useState<Loaded>();
  const [mapping, setMapping] = useState<BankMappingView>();
  const [error, setError] = useState<string>();
  const [progress, setProgress] = useState<BankImportProgress>();
  const [busy, setBusy] = useState(false);
  const headers = useMemo(() => (file?.rows[0] ? Object.keys(file.rows[0]) : []), [file]);
  const mapped = useMemo(() => (file && mapping ? applyMapping(file.rows, mapping) : undefined), [file, mapping]);

  async function pick(f: File | undefined) {
    setError(undefined);
    setProgress(undefined);
    setFile(undefined);
    if (!f) return;
    try {
      const buf = await f.arrayBuffer();
      const { rows, kind } = await readRows(f.name, buf);
      if (rows.length === 0) throw new Error(t("bank.err.noLines"));
      setFile({ name: f.name, buf, rows, ofx: kind === "ofx" });
      setMapping(kind === "ofx" ? OFX_MAPPING : (account.mapping ?? guessMapping(Object.keys(rows[0]))));
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function send() {
    if (!file || !mapping || !mapped || mapped.rows.length === 0) return;
    setBusy(true);
    setError(undefined);
    try {
      if (!file.ofx) await actions.saveMapping(account.id, mapping);
      const digest = await fileDigest(file.buf);
      await actions.importFile(account.id, file.name, digest, mapped.rows, setProgress);
    } catch (e) {
      setError(`${(e as Error).message} Import the same file again to pick up where it stopped.`);
    } finally {
      setBusy(false);
    }
  }

  const set = (k: keyof BankMappingView, v: string | boolean | undefined) => setMapping((m) => ({ ...m!, [k]: v === "" ? undefined : v }));
  const columnSelect = (label: string, k: keyof BankMappingView, optional = true) => (
    <label className="text-sm">
      {label}
      <select className={`${input} mt-1 block w-full`} value={(mapping?.[k] as string | undefined) ?? ""} onChange={(e) => set(k, e.target.value)}>
        {optional && <option value="">{t("bank.none")}</option>}
        {headers.map((h) => (
          <option key={h} value={h}>
            {h}
          </option>
        ))}
      </select>
    </label>
  );
  const done = progress?.finished;
  return (
    <section aria-label={t("bank.importABankFile")} className="space-y-4">
      <div className="flex flex-wrap items-end gap-3">
        <label className="text-sm">
          {t("bank.intoAccount")}
          <select className={`${input} mt-1 block`} value={accountId} onChange={(e) => setAccountId(e.target.value)}>
            {accounts.map((a) => (
              <option key={a.id.toString()} value={a.id.toString()}>
                {a.name}
              </option>
            ))}
          </select>
        </label>
        <label className="text-sm">
          {t("bank.bankFileCsvOfx")}
          <input aria-label={t("bank.bankFile")} type="file" accept=".csv,.txt,.ofx,.qfx,.xlsx" className="mt-1 block text-sm" onChange={(e) => pick(e.target.files?.[0])} />
        </label>
      </div>
      {file && mapping && !file.ofx && (
        <fieldset className="grid gap-2 rounded-md border border-slate-200 p-3 sm:grid-cols-3 dark:border-slate-800">
          <legend className="px-1 text-sm font-medium">{account.mapping ? t("bank.columnsSaved") : t("bank.columns")}</legend>
          {columnSelect(t("bank.col.date"), "date_column", false)}
          {columnSelect(t("bank.col.description"), "description_column", false)}
          <label className="text-sm">
            {t("bank.dateFormat")}
            <select className={`${input} mt-1 block w-full`} value={mapping.date_format} onChange={(e) => set("date_format", e.target.value)}>
              {DATE_FORMATS.map((f) => (
                <option key={f}>{f}</option>
              ))}
            </select>
          </label>
          {columnSelect(t("bank.col.amountOne"), "amount_column")}
          {columnSelect(t("bank.moneyOut"), "debit_column")}
          {columnSelect(t("bank.moneyIn"), "credit_column")}
          {columnSelect(t("bank.col.txId"), "id_column")}
          {mapping.amount_column && (
            <label className="flex items-center gap-2 text-sm sm:col-span-2">
              <input type="checkbox" checked={!mapping.money_out_negative} onChange={(e) => set("money_out_negative", !e.target.checked)} />
              {t("bank.thisBankShowsMoney")}
            </label>
          )}
        </fieldset>
      )}
      {mapped && (
        <div>
          <p className="text-sm">{mapped.bad.length > 0 ? t("bank.readySkipped", { n: mapped.rows.length, bad: mapped.bad.length }) : t("bank.ready", { n: mapped.rows.length })}</p>
          {mapped.bad.length > 0 && (
            <ul className="mt-1 text-sm text-amber-700 dark:text-amber-400" aria-label={t("bank.skippedLines")}>
              {mapped.bad.slice(0, 5).map((b) => (
                <li key={b.line}>{t("bank.lineReason", { n: b.line, reason: b.reason })}</li>
              ))}
            </ul>
          )}
          <table className="mt-2 w-full text-left text-sm" aria-label={t("bank.preview")}>
            <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
              {mapped.rows.slice(0, 8).map((r, i) => (
                <tr key={i}>
                  <td className="whitespace-nowrap py-1 pr-3">{shortDate(r.posted_on)}</td>
                  <td className="py-1 pr-3">{r.description}</td>
                  <td className="py-1 text-right tabular-nums">{signed(r.amount_cents)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <button type="button" className={`${primary} mt-3`} disabled={busy || mapped.rows.length === 0 || done} onClick={send}>
            {busy ? t("bank.importing") : t("bank.importN", { n: mapped.rows.length })}
          </button>
        </div>
      )}
      {progress && (
        <p role="status" className="text-sm">
          {done ? t("bank.importDone", { n: progress.lines_new, dup: progress.lines_duplicate }) : t("bank.importSent", { n: progress.done_batches.length, of: progress.total_batches })}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </section>
  );
}
