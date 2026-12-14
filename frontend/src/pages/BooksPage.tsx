// Books (#95, #96): chart of accounts, journal entry, journals, trial balance,
// general ledger, periods with the close checklist, and opening balances.
// Keyboard: Alt+1 to Alt+7 switch tabs; on the journal form ⌘/Ctrl+Enter saves.
import { useSluggedTabParam } from "../nav/tabs";
import { EmptyPage } from "../shell/EmptyPage";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, RecordKind, RoleKey, type CloseCheckState, type CloseItem, type NodeView } from "../bindings/organization/organization";
import { AccountsTab, JournalsTab, LedgerTab, OpeningTab, PeriodDetail, PeriodsList, TrialBalanceTab } from "../books/BooksTabs";
import { JournalForm } from "../books/JournalForm";
import { IntercompanyForm } from "../books/IntercompanyForm";
import { takeDraft } from "../assistant/drafts";
import { Attachments } from "../shares/Attachments";
import { ShareFilesTab } from "../shares/ShareFilesTab";
import { fiscalYearStart, periodLabel, periodOfDate } from "../books/money";
import { button, input } from "../books/style";
import { useNodes } from "../shell/data";
import { useRoles, useScope } from "../shell/Shell";
import { useT, type MessageKey } from "../i18n";

export const TABS = ["Accounts", "New entry", "Journals", "Trial balance", "General ledger", "Periods", "Opening balances", "Share files", "Between companies"] as const;
export type Tab = (typeof TABS)[number];
const TAB_LABEL: Record<Tab, MessageKey> = {
  Accounts: "books.tab.accounts",
  "New entry": "books.tab.newEntry",
  Journals: "books.tab.journals",
  "Trial balance": "books.tab.trialBalance",
  "General ledger": "books.tab.ledger",
  Periods: "books.tab.periods",
  "Opening balances": "books.tab.opening",
  "Share files": "books.tab.share",
  "Between companies": "books.tab.between",
};

/** The company the screens work on: the scope's company, else the first one visible. */
export function companyFor(nodes: readonly NodeView[], scope: bigint | undefined): NodeView | undefined {
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const at = nodes.find((n) => n.id === scope);
  const id = at?.kind === NodeKindKey.LegalEntity ? at.id : at?.legal_entity_id;
  return companies.find((c) => c.id === id) ?? companies[0];
}

/** Offices and locations of a company (journal lines go to one of these). */
export function unitsOf(nodes: readonly NodeView[], company: bigint | undefined): NodeView[] {
  return nodes.filter((n) => n.legal_entity_id === company && n.kind !== NodeKindKey.LegalEntity && !n.archived);
}

const PAGE = 50;

export function BooksPage() {
  const { t } = useT();
  const { api, principal, files } = useAuth();
  const qc = useQueryClient();
  const roles = useRoles();
  const scope = useScope();
  const nodes = useNodes(true).data ?? [];
  const [aiDraft] = useState(() => takeDraft("Journal")?.Journal);
  const [picked, setPicked] = useState<bigint | undefined>(aiDraft?.legal_entity_id);
  const company = picked !== undefined ? nodes.find((n) => n.id === picked) : companyFor(nodes, scope);
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const entity = company?.id;
  const units = unitsOf(nodes, entity);
  const [tab, setTab] = useSluggedTabParam<Tab>(TABS, aiDraft ? "New entry" : "Journals");
  const thisMonth = periodOfDate(new Date());
  const fyStart = fiscalYearStart(thisMonth, company?.entity?.fiscal_year_start_month ?? 1);
  const [from, setFrom] = useState(fyStart);
  const [to, setTo] = useState(thisMonth);
  const [glAccount, setGlAccount] = useState<bigint | undefined>();
  const [glUnit, setGlUnit] = useState<bigint | undefined>();
  const [month, setMonth] = useState<number | undefined>();

  const has = (...r: RoleKey[]) => r.some((x) => roles.includes(x));
  const canDraft = has(RoleKey.Accountant);
  const canShare = has(RoleKey.Accountant, RoleKey.Owner, RoleKey.Cpa);
  const canApprove = has(RoleKey.Accountant, RoleKey.FinanceController, RoleKey.Owner);
  const rights = { close: has(RoleKey.Accountant), signOff: has(RoleKey.FinanceController, RoleKey.Owner), reopen: has(RoleKey.Owner) };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const n = Number(e.key);
      if (e.altKey && n >= 1 && n <= TABS.length) {
        e.preventDefault();
        setTab(TABS[n - 1]);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setTab]);

  const on = !!api && entity !== undefined;
  // Between companies (#297): the other company's accounts and locations.
  const [icFrom, setIcFrom] = useState<bigint | undefined>();
  const [icTo, setIcTo] = useState<bigint | undefined>();
  const fromId = icFrom ?? entity;
  const toId = icTo ?? companies.find((c) => c.id !== fromId)?.id;
  const icAccounts = (id: bigint | undefined) => ({
    queryKey: ["accounts", principal, String(id)],
    enabled: !!api && id !== undefined && tab === "Between companies",
    queryFn: async () => ok(await api!.list_accounts(id!)),
  });
  const fromAccounts = useQuery(icAccounts(fromId));
  const toAccounts = useQuery(icAccounts(toId));
  const key = (k: string, ...rest: unknown[]) => [k, principal, String(entity), ...rest.map(String)];
  const accounts = useQuery({ queryKey: key("accounts"), enabled: on, queryFn: async () => ok(await api!.list_accounts(entity!)) });
  const journals = useInfiniteQuery({
    queryKey: key("journals"),
    enabled: on && tab === "Journals",
    initialPageParam: undefined as bigint | undefined,
    queryFn: async ({ pageParam }) => ok(await api!.list_journals(entity!, null, pageParam ?? null, PAGE)),
    getNextPageParam: (last) => (last.length < PAGE ? undefined : last[last.length - 1].id),
  });
  const tb = useQuery({
    queryKey: key("tb", from, to),
    enabled: on && tab === "Trial balance",
    queryFn: async () => ok(await api!.trial_balance(entity!, null, from, to)),
  });
  const gl = useInfiniteQuery({
    queryKey: key("gl", from, to, glAccount, glUnit),
    enabled: on && tab === "General ledger",
    initialPageParam: undefined as bigint | undefined,
    queryFn: async ({ pageParam }) =>
      ok(
        await api!.general_ledger({
          legal_entity_id: entity!,
          account_id: glAccount,
          unit_id: glUnit,
          from_period: from,
          to_period: to,
          before_line_id: pageParam,
          limit: 200,
        }),
      ),
    getNextPageParam: (last) => (last.length < 200 ? undefined : last[last.length - 1].line_id),
  });
  const periods = useQuery({ queryKey: key("periods", thisMonth), enabled: on && tab === "Periods", queryFn: async () => ok(await api!.list_periods(entity!, thisMonth)) });
  const selected = month ?? periods.data?.find((p) => p.status !== "HardClosed")?.period ?? periods.data?.[0]?.period;
  const checklist = useQuery({
    queryKey: key("checklist", selected),
    enabled: on && tab === "Periods" && selected !== undefined,
    queryFn: async () => ok(await api!.close_checklist(entity!, selected!)),
  });

  const refresh = () => qc.invalidateQueries({ predicate: (q) => q.queryKey[1] === principal && q.queryKey[2] === String(entity) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: refresh });
  const run = (f: () => Promise<unknown>) => m.mutateAsync(f);

  if (!company) return <EmptyPage title={t("menu.books")} message={t("books.noCompany")} setup />;
  const accountList = accounts.data ?? [];

  return (
    <section className="space-y-4">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="text-2xl font-semibold">{t("books.title")}</h1>
        {companies.length > 1 && (
          <select aria-label={t("books.company")} className={input} value={String(entity)} onChange={(e) => setPicked(BigInt(e.target.value))}>
            {companies.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </select>
        )}
      </header>
      <nav aria-label={t("books.sections")} className="flex flex-wrap gap-1">
        {TABS.map((x, i) => (
          <button key={x} type="button" aria-pressed={tab === x} title={`Alt+${i + 1}`} className={`${button} ${tab === x ? "bg-teal-50 font-medium dark:bg-teal-950" : ""}`} onClick={() => setTab(x)}>
            {t(TAB_LABEL[x])}
          </button>
        ))}
      </nav>

      {(tab === "Trial balance" || tab === "General ledger") && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <MonthPicker label={t("report.from")} value={from} onChange={setFrom} />
          <MonthPicker label={t("report.to")} value={to} onChange={setTo} />
          {tab === "General ledger" && (
            <>
              <select
                aria-label={t("books.account")}
                className={input}
                value={glAccount === undefined ? "" : String(glAccount)}
                onChange={(e) => setGlAccount(e.target.value ? BigInt(e.target.value) : undefined)}
              >
                <option value="">{t("books.allAccounts")}</option>
                {accountList.map((a) => (
                  <option key={String(a.id)} value={String(a.id)}>
                    {a.code} {a.name}
                  </option>
                ))}
              </select>
              <select
                aria-label={t("tax.location")}
                className={input}
                value={glUnit === undefined ? "" : String(glUnit)}
                onChange={(e) => setGlUnit(e.target.value ? BigInt(e.target.value) : undefined)}
              >
                <option value="">{t("books.wholeCompany")}</option>
                {units.map((u) => (
                  <option key={String(u.id)} value={String(u.id)}>
                    {u.name}
                  </option>
                ))}
              </select>
            </>
          )}
        </div>
      )}

      {tab === "Accounts" && (
        <AccountsTab
          accounts={accountList}
          canEdit={canDraft}
          actions={{
            add: (code, name, account_type, bank) => run(async () => ok(await api!.create_account({ legal_entity_id: entity!, code, name, account_type, bank }))),
            rename: (id, name) => run(async () => ok(await api!.rename_account(id, name))),
            setArchived: (id, a) => run(async () => ok(await (a ? api!.archive_account(id) : api!.restore_account(id)))),
            setBank: has(RoleKey.Owner) ? (id, b) => run(async () => ok(await api!.set_bank_ledger_account(id, b))) : undefined,
          }}
        />
      )}
      {tab === "New entry" &&
        (canDraft ? (
          <JournalForm
            accounts={accountList}
            units={units}
            initial={aiDraft?.legal_entity_id === entity ? aiDraft : undefined}
            saving={m.isPending}
            onSave={(d) => run(async () => ok(await api!.create_journal({ legal_entity_id: entity!, entry_date: d.entryDate, memo: d.memo, lines: d.lines, submit: d.submit })))}
          />
        ) : (
          <p className="text-sm text-slate-500">{t("books.entriesByAccountant")}</p>
        ))}
      {tab === "Between companies" &&
        (canDraft && companies.length > 1 ? (
          <IntercompanyForm
            companies={companies}
            from={fromId}
            onFrom={setIcFrom}
            to={toId}
            onTo={setIcTo}
            booksOf={(id) => {
              const company = companies.find((c) => c.id === id);
              const accts = id === fromId ? fromAccounts.data : id === toId ? toAccounts.data : undefined;
              return company && accts ? { company, accounts: accts, units: unitsOf(nodes, id) } : undefined;
            }}
            saving={m.isPending}
            onSave={(entry) => run(async () => ok(await api!.create_intercompany(entry)))}
          />
        ) : (
          <p className="text-sm text-slate-500">{companies.length > 1 ? t("books.betweenByAccountant") : t("books.betweenNeedsTwo")}</p>
        ))}
      {tab === "Journals" && (
        <JournalsTab
          journals={journals.data?.pages.flat() ?? []}
          accounts={accountList}
          units={units}
          me={principal ?? ""}
          canApprove={canApprove}
          canDraft={canDraft}
          hasMore={!!journals.hasNextPage}
          attachments={(id) => <Attachments api={api!} files={files} kind={RecordKind.Journal} recordId={id} entity={entity!} canEdit={canDraft} />}
          actions={{
            submit: (id) => run(async () => ok(await api!.submit_journal(id))),
            approve: (id) =>
              run(async () => {
                // Read through consensus and approve the amount just verified (0003 #13).
                const j = ok(await api!.journal_for_review(id));
                return ok(await api!.approve_journal(id, j.total_cents, ""));
              }),
            sendBack: (id, note) => run(async () => ok(await api!.reject_journal(id, note))),
            reverse: (id, date) => run(async () => ok(await api!.reverse_journal(id, date, ""))),
            more: () => void journals.fetchNextPage(),
          }}
        />
      )}
      {tab === "Trial balance" && (
        <TrialBalanceTab
          rows={tb.data ?? []}
          accounts={accountList}
          onOpen={(id) => {
            setGlAccount(id);
            setTab("General ledger");
          }}
        />
      )}
      {tab === "General ledger" && <LedgerTab lines={gl.data?.pages.flat() ?? []} accounts={accountList} units={units} hasMore={!!gl.hasNextPage} onMore={() => void gl.fetchNextPage()} />}
      {tab === "Periods" && (
        <div className="grid gap-6 md:grid-cols-[14rem_1fr]">
          <PeriodsList periods={periods.data ?? []} selected={selected} onSelect={setMonth} />
          {selected !== undefined && periods.data && (
            <PeriodDetail
              period={periods.data.find((p) => p.period === selected)!}
              checklist={checklist.data ?? []}
              rights={rights}
              nowNs={BigInt(Date.now()) * 1_000_000n}
              actions={{
                check: (unit_id: bigint, item: CloseItem, state: CloseCheckState | undefined, note: string) =>
                  run(async () => ok(await api!.set_close_check({ legal_entity_id: entity!, period: selected, unit_id, item, state, note }))),
                softClose: () => run(async () => ok(await api!.soft_close_period(entity!, selected))),
                undoSoftClose: () => run(async () => ok(await api!.undo_soft_close(entity!, selected))),
                hardClose: () => run(async () => ok(await api!.hard_close_period(entity!, selected))),
                requestReopen: (reason) => run(async () => ok(await api!.request_period_reopen(entity!, selected, reason))),
                decideReopen: (id, approve) => run(async () => ok(await api!.decide_period_reopen(id, approve))),
                cancelReopen: (id) => run(async () => ok(await api!.cancel_period_reopen(id))),
              }}
            />
          )}
        </div>
      )}
      {tab === "Opening balances" &&
        (canDraft ? (
          <OpeningTab
            accounts={accountList}
            units={units}
            onEnter={(asOf, file) => run(async () => ok(await api!.enter_opening_balances({ legal_entity_id: entity!, as_of_date: asOf, lines: file.lines })))}
          />
        ) : (
          <p className="text-sm text-slate-500">{t("books.openingByAccountant")}</p>
        ))}
      {tab === "Share files" && (canShare ? <ShareFilesTab api={api!} entity={entity!} /> : <p className="text-sm text-slate-500">{t("books.shareBy")}</p>)}
    </section>
  );
}

/** A month input (YYYY-MM) that reads and writes YYYYMM. */
export function MonthPicker({ label, value, onChange }: { label: string; value: number; onChange: (p: number) => void }) {
  const text = `${Math.floor(value / 100)}-${String(value % 100).padStart(2, "0")}`;
  return (
    <label>
      {label}
      <input
        type="month"
        aria-label={label}
        title={periodLabel(value)}
        className={`${input} ml-1`}
        value={text}
        onChange={(e) => {
          const m = /^(\d{4})-(\d{2})$/.exec(e.target.value);
          if (m) onChange(Number(m[1]) * 100 + Number(m[2]));
        }}
      />
    </label>
  );
}
