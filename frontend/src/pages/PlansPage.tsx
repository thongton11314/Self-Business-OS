// Plans > Budgets (#311; decision 0035, mockup board 31). A budget per office or
// location and fiscal year, by account and month. The location manager or
// finance drafts and sends it to the owner, who approves it or sends it back
// with a note. An approved version is locked; a change starts the next version.
// The canister decides who may read, draft and approve.
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { BudgetStatus, NodeKindKey, type BudgetCellInput, type BudgetVersionsView, type BudgetView, type NodeView } from "../bindings/organization/organization";
import { fiscalYearStart, money, parseMoney, periodOfDate } from "../books/money";
import { button, input, primary } from "../books/style";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { useNodes } from "../shell/data";
import { useRoles } from "../shell/Shell";
import { RoleKey } from "../bindings/organization/organization";
import { BudgetVsActual } from "./BudgetVsActual";
import { CashForecast } from "./CashForecast";
import { WhatIf } from "./WhatIf";
import { PlansOverview } from "./PlansOverview";

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const UNIT_KINDS = [NodeKindKey.HeadOffice, NodeKindKey.HoldingOffice, NodeKindKey.Location];
const day = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });
const dollars = (c: bigint) => money(c).replace(/\.00$/, "");
const sum = (xs: Iterable<bigint>) => [...xs].reduce((a, b) => a + b, 0n);

const STATUS: Record<BudgetStatus, MessageKey> = {
  [BudgetStatus.Draft]: "plans.status.draft",
  [BudgetStatus.Submitted]: "plans.status.submitted",
  [BudgetStatus.Returned]: "plans.status.returned",
  [BudgetStatus.Approved]: "plans.status.approved",
  [BudgetStatus.Superseded]: "plans.status.superseded",
};

/** Spreads a yearly amount over twelve months in whole dollars; the remainder goes to the last month. */
export function spread(yearCents: bigint): bigint[] {
  const perMonth = (yearCents / 1200n) * 100n;
  const out = Array.from({ length: 12 }, () => perMonth);
  out[11] += yearCents - perMonth * 12n;
  return out;
}

/** The fiscal year to open first: the current one, or the next in its last quarter. */
export function defaultYear(today: Date, fyStartMonth: number): number {
  const start = fiscalYearStart(periodOfDate(today), fyStartMonth);
  const year = Math.floor(start / 100);
  const monthIndex = (today.getMonth() + 1 - fyStartMonth + 12) % 12;
  return monthIndex >= 9 ? year + 1 : year;
}

export type BudgetActions = {
  save: (cells: BudgetCellInput[]) => Promise<unknown>;
  fill: (percent: number) => Promise<unknown>;
  submit: () => Promise<unknown>;
  decide: (approve: boolean, note: string) => Promise<unknown>;
};

const cellKey = (account: bigint, period: number) => `${account}:${period}`;

/** One version's grid and the steps that fit its status. */
export function BudgetGrid({ budget, actions, onChanged }: { budget: BudgetView; actions: BudgetActions; onChanged: () => void }) {
  const { t } = useT();
  const periods = [...budget.periods];
  const [edits, setEdits] = useState<Map<string, string>>(new Map());
  const [percent, setPercent] = useState("3");
  const [note, setNote] = useState("");
  const done = {
    onSuccess: () => {
      setEdits(new Map());
      onChanged();
    },
  };
  const cells = (): BudgetCellInput[] | string => {
    const out: BudgetCellInput[] = [];
    for (const [k, text] of edits) {
      const cents = parseMoney(text);
      if (cents === null) return t("plans.badAmount", { text });
      const [account, period] = k.split(":");
      out.push({ account_id: BigInt(account), period: Number(period), amount_cents: cents });
    }
    return out;
  };
  const save = useMutation({
    mutationFn: async () => {
      const c = cells();
      if (typeof c === "string") throw new Error(c);
      return actions.save(c);
    },
    ...done,
  });
  const fill = useMutation({ mutationFn: () => actions.fill(Number(percent)), ...done });
  const submit = useMutation({
    mutationFn: async () => {
      const c = cells();
      if (typeof c === "string") throw new Error(c);
      if (c.length > 0) await actions.save(c);
      return actions.submit();
    },
    ...done,
  });
  const decide = useMutation({ mutationFn: (approve: boolean) => actions.decide(approve, note), ...done });
  const error = [save, fill, submit, decide].find((m) => m.isError)?.error as Error | undefined;
  const busy = [save, fill, submit, decide].some((m) => m.isPending);

  const amount = (account: bigint, m: number, saved: bigint): bigint => {
    const text = edits.get(cellKey(account, periods[m]));
    if (text === undefined) return saved;
    return parseMoney(text) ?? saved;
  };
  const setCell = (account: bigint, m: number, text: string) => setEdits((e) => new Map(e).set(cellKey(account, periods[m]), text));
  const setYear = (account: bigint, text: string) => {
    const cents = parseMoney(text);
    if (cents === null) return;
    setEdits((e) => {
      const next = new Map(e);
      spread(cents).forEach((c, m) => next.set(cellKey(account, periods[m]), (Number(c) / 100).toString()));
      return next;
    });
  };
  const months = (l: BudgetView["lines"][number]) => [...l.months].map((v, m) => amount(l.account_id, m, v));
  const groups: [string, BudgetView["lines"]][] = [
    [t("plans.moneyIn"), budget.lines.filter((l) => l.revenue)],
    [t("plans.moneyOut"), budget.lines.filter((l) => !l.revenue)],
  ];
  const totals = (revenue: boolean) => periods.map((_, m) => sum(budget.lines.filter((l) => l.revenue === revenue).map((l) => months(l)[m])));
  const moneyIn = totals(true);
  const moneyOut = totals(false);
  const v = budget.version;
  const edit = budget.can_edit;

  return (
    <div>
      <p>
        <strong>{t("plans.versionName", { n: v.version })}</strong> · {t(STATUS[v.status])}
        {v.status === BudgetStatus.Returned && v.note && <> · {t("plans.returnedNote", { note: v.note })}</>}
      </p>
      {edit && <p className="text-sm text-slate-500">{t("plans.editNote")}</p>}
      <div className="table-wrap overflow-x-auto">
        <table className="w-full text-sm">
          <thead>
            <tr>
              <th className="text-left">{t("plans.colAccount")}</th>
              {periods.map((p) => (
                <th key={p} className="text-right">
                  {MONTHS[(p % 100) - 1]}
                </th>
              ))}
              <th className="text-right">{t("plans.colYear")}</th>
              <th className="text-right">{t("plans.colLastYear")}</th>
            </tr>
          </thead>
          {groups.map(([label, lines]) => (
            <tbody key={label}>
              <tr>
                <th colSpan={periods.length + 3} className="pt-3 text-left">
                  {label}
                </th>
              </tr>
              {lines.map((l) => {
                const ms = months(l);
                return (
                  <tr key={l.account_id.toString()}>
                    <td>
                      {l.code} {l.name}
                    </td>
                    {ms.map((c, m) => (
                      <td key={m} className="text-right">
                        {edit ? (
                          <input
                            className={`${input} w-24 text-right`}
                            aria-label={`${l.name} ${MONTHS[(periods[m] % 100) - 1]}`}
                            inputMode="decimal"
                            value={edits.get(cellKey(l.account_id, periods[m])) ?? (c === 0n ? "" : (Number(c) / 100).toString())}
                            onChange={(e) => setCell(l.account_id, m, e.target.value)}
                          />
                        ) : (
                          dollars(c)
                        )}
                      </td>
                    ))}
                    <td className="text-right font-medium">
                      {edit ? (
                        <input
                          className={`${input} w-28 text-right`}
                          aria-label={t("plans.yearFor", { name: l.name })}
                          inputMode="decimal"
                          placeholder={dollars(sum(ms))}
                          onBlur={(e) => {
                            if (e.target.value.trim()) setYear(l.account_id, e.target.value);
                            e.target.value = "";
                          }}
                        />
                      ) : (
                        dollars(sum(ms))
                      )}
                    </td>
                    <td className="text-right text-slate-500">{dollars(sum(l.last_year))}</td>
                  </tr>
                );
              })}
            </tbody>
          ))}
          <tfoot>
            <tr>
              <th className="text-left">{t("plans.net")}</th>
              {periods.map((p, m) => (
                <th key={p} className="text-right">
                  {dollars(moneyIn[m] - moneyOut[m])}
                </th>
              ))}
              <th className="text-right">{dollars(sum(moneyIn) - sum(moneyOut))}</th>
              <th />
            </tr>
          </tfoot>
        </table>
      </div>
      {edit && (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <button type="button" className={button} disabled={busy || edits.size === 0} onClick={() => save.mutate()}>
            {t("plans.save")}
          </button>
          <label className="flex items-center gap-1">
            <button type="button" className={button} disabled={busy} onClick={() => fill.mutate()}>
              {t("plans.fill")}
            </button>
            <input className={`${input} w-16 text-right`} aria-label={t("plans.fillPercent")} value={percent} onChange={(e) => setPercent(e.target.value)} />%
          </label>
          <button type="button" className={primary} disabled={busy} onClick={() => submit.mutate()}>
            {t("plans.submit")}
          </button>
        </div>
      )}
      {budget.can_decide && (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <input className={`${input} min-w-64 flex-1`} aria-label={t("plans.noteLabel")} placeholder={t("plans.notePlaceholder")} value={note} onChange={(e) => setNote(e.target.value)} />
          <button type="button" className={primary} disabled={busy} onClick={() => decide.mutate(true)}>
            {t("plans.approve")}
          </button>
          <button type="button" className={button} disabled={busy} onClick={() => decide.mutate(false)}>
            {t("plans.sendBack")}
          </button>
        </div>
      )}
      {error && <p role="alert">{error.message}</p>}
    </div>
  );
}

/** The versions list beside the grid. */
export function VersionList({ list, selected, onPick, onStart, starting }: { list: BudgetVersionsView; selected?: bigint; onPick: (id: bigint) => void; onStart: () => void; starting: boolean }) {
  const { t } = useT();
  const open = list.versions.some((v) => [BudgetStatus.Draft, BudgetStatus.Submitted, BudgetStatus.Returned].includes(v.status));
  return (
    <aside className="min-w-56">
      <h2>{t("plans.versions")}</h2>
      {list.versions.length === 0 && <p>{t("plans.noBudget")}</p>}
      <ul>
        {list.versions.map((v) => (
          <li key={v.id.toString()}>
            <button type="button" className={v.id === selected ? "font-semibold underline" : "underline"} onClick={() => onPick(v.id)}>
              {t("plans.versionRow", { n: v.version, status: t(STATUS[v.status]), date: day(v.decided_at_ns ?? v.updated_at_ns) })}
            </button>
          </li>
        ))}
      </ul>
      {list.can_draft && !open && (
        <button type="button" className={`${button} mt-2`} disabled={starting} onClick={onStart}>
          {list.versions.length === 0 ? t("plans.start") : t("plans.startNext")}
        </button>
      )}
      <p className="mt-2 text-sm text-slate-500">{t("plans.lockNote")}</p>
      <h2 className="mt-4">{t("plans.howTitle")}</h2>
      <ol className="list-decimal pl-5 text-sm">
        <li>{t("plans.how1")}</li>
        <li>{t("plans.how2")}</li>
        <li>{t("plans.how3")}</li>
      </ol>
    </aside>
  );
}

function BudgetsTab() {
  const { api, principal } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const nodes = useNodes(true).data ?? [];
  const units = nodes.filter((n) => UNIT_KINDS.includes(n.kind) && !n.archived);
  const [unitPick, setUnitPick] = useState<bigint | undefined>(() => {
    const v = new URLSearchParams(window.location.search).get("unit");
    return v && /^\d+$/.test(v) ? BigInt(v) : undefined;
  });
  const unit: NodeView | undefined = units.find((u) => u.id === unitPick) ?? units[0];
  const fy = nodes.find((n) => n.id === unit?.legal_entity_id)?.entity?.fiscal_year_start_month ?? 1;
  const [yearPick, setYearPick] = useState<number | undefined>();
  const [today] = useState(() => new Date());
  const year = yearPick ?? defaultYear(today, fy);
  const [picked, setPicked] = useState<bigint | undefined>();

  const versionsKey = ["budget_versions", principal, unit?.id.toString(), year];
  const versions = useQuery({ queryKey: versionsKey, enabled: !!api && !!unit, queryFn: async () => ok(await api!.budget_versions(unit!.id, year)) });
  const list = versions.data;
  const selected = list?.versions.find((v) => v.id === picked)?.id ?? list?.versions[0]?.id;
  const budget = useQuery({ queryKey: ["budget", principal, selected?.toString()], enabled: !!api && selected !== undefined, queryFn: async () => ok(await api!.budget(selected!)) });
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: ["budget_versions"] });
    void qc.invalidateQueries({ queryKey: ["budget"] });
    void qc.invalidateQueries({ queryKey: ["tasks"] });
  };
  const start = useMutation({
    mutationFn: async () => ok(await api!.start_budget(unit!.id, year)),
    onSuccess: (id) => {
      setPicked(id);
      refresh();
    },
  });
  const actions: BudgetActions = {
    save: async (cells) => ok(await api!.save_budget_lines(selected!, cells)),
    fill: async (percent) => ok(await api!.fill_budget_from_last_year(selected!, percent)),
    submit: async () => ok(await api!.submit_budget(selected!)),
    decide: async (approve, note) => ok(await api!.decide_budget(selected!, approve, note)),
  };
  const yearLabel = (y: number) => (fy === 1 ? String(y) : `${y}-${String((y + 1) % 100).padStart(2, "0")}`);

  return (
    <div>
      <div className="mb-3 flex flex-wrap items-center gap-2">
        <label>
          {t("plans.budgetFor")}{" "}
          <select
            className={input}
            value={unit?.id.toString() ?? ""}
            onChange={(e) => {
              setUnitPick(BigInt(e.target.value));
              setPicked(undefined);
            }}
          >
            {units.map((u) => (
              <option key={u.id.toString()} value={u.id.toString()}>
                {u.name}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className={button}
          aria-label={t("plans.prevYear")}
          onClick={() => {
            setYearPick(year - 1);
            setPicked(undefined);
          }}
        >
          ‹
        </button>
        <strong>{t("plans.yearTitle", { year: yearLabel(year) })}</strong>
        <button
          type="button"
          className={button}
          aria-label={t("plans.nextYear")}
          onClick={() => {
            setYearPick(year + 1);
            setPicked(undefined);
          }}
        >
          ›
        </button>
      </div>
      {units.length === 0 && <p>{t("plans.noUnits")}</p>}
      {versions.isError && <p role="alert">{(versions.error as Error).message}</p>}
      {start.isError && <p role="alert">{(start.error as Error).message}</p>}
      {list && (
        <div className="flex flex-col gap-6 lg:flex-row">
          <div className="min-w-0 flex-1">
            {budget.isError && <p role="alert">{(budget.error as Error).message}</p>}
            {budget.data && <BudgetGrid key={`${budget.data.version.id}:${budget.data.version.updated_at_ns}`} budget={budget.data} actions={actions} onChanged={refresh} />}
          </div>
          <VersionList list={list} selected={selected} onPick={setPicked} onStart={() => start.mutate()} starting={start.isPending} />
        </div>
      )}
    </div>
  );
}

type Tab = "budgets" | "actual" | "forecast" | "whatif";

/** Budget vs actual for a company or one place: the picker and the comparison. */
function ActualTab() {
  const { t } = useT();
  const roles = useRoles();
  const nodes = useNodes(true).data ?? [];
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const units = nodes.filter((n) => UNIT_KINDS.includes(n.kind) && !n.archived);
  const [pick, setPick] = useState<string | undefined>();
  const choice = pick ?? (companies[0] ? `c${companies[0].id}` : units[0] ? `u${units[0].id}` : undefined);
  const unit = choice?.startsWith("u") ? units.find((u) => `u${u.id}` === choice) : undefined;
  const company = unit ? unit.legal_entity_id : choice?.startsWith("c") ? BigInt(choice.slice(1)) : undefined;
  const fy = nodes.find((n) => n.id === company)?.entity?.fiscal_year_start_month ?? 1;
  return (
    <div>
      <label className="mb-3 block">
        {t("bva.scope")}{" "}
        <select className={input} value={choice ?? ""} onChange={(e) => setPick(e.target.value)}>
          {companies.map((c) => (
            <option key={`c${c.id}`} value={`c${c.id}`}>
              {t("bva.allPlaces", { name: c.name })}
            </option>
          ))}
          {units.map((u) => (
            <option key={`u${u.id}`} value={`u${u.id}`}>
              {u.name}
            </option>
          ))}
        </select>
      </label>
      {company !== undefined && <BudgetVsActual key={choice} company={company} unit={unit?.id} fyStartMonth={fy} isOwner={roles.includes(RoleKey.Owner)} />}
    </div>
  );
}

/** The cash forecast for one company or all of them. */
function ForecastTab() {
  const { t } = useT();
  const roles = useRoles();
  const companies = (useNodes(true).data ?? []).filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const [pick, setPick] = useState<string>("");
  const company = pick ? BigInt(pick) : companies.length === 1 ? companies[0].id : undefined;
  return (
    <div>
      {companies.length > 1 && (
        <label className="mb-3 block">
          {t("bva.scope")}{" "}
          <select className={input} value={pick} onChange={(e) => setPick(e.target.value)}>
            <option value="">{t("fc.allCompanies")}</option>
            {companies.map((c) => (
              <option key={c.id.toString()} value={c.id.toString()}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <CashForecast company={company} isOwner={roles.includes(RoleKey.Owner)} />
    </div>
  );
}

export function PlansPage() {
  const { t } = useT();
  // One page first (decision 0070, board 72); the detailed screens stay one link away.
  const [tab, setTab] = useTabParam<Tab | "overview">(["overview", "budgets", "actual", "forecast", "whatif"], "overview");
  const tabs: [Tab, MessageKey][] = [
    ["budgets", "plans.tabBudgets"],
    ["actual", "plans.tabActual"],
    ["forecast", "plans.tabForecast"],
    ["whatif", "plans.tabWhatIf"],
  ];
  if (tab === "overview")
    return (
      <div>
        <h1 className="mb-2 text-2xl font-semibold">{t("plans.title")}</h1>
        <PlansOverview />
      </div>
    );
  return (
    <div>
      <h1 className="mb-2 text-2xl font-semibold">{t("plans.title")}</h1>
      <Link to="/plans" search={{ tab: "overview" }} className="mb-2 inline-flex min-h-11 items-center text-sm font-semibold underline">
        {t("plansHome.back")}
      </Link>
      <div className="mb-3 flex flex-wrap items-end gap-2">
        <Tabs className="flex-1" tabs={tabs.map(([k, label]) => [k, t(label)] as const)} value={tab} onChange={setTab} label={t("plans.title")} />
        <Link to="/reports" className="pb-2 text-sm underline">
          {t("plans.toReports")}
        </Link>
      </div>
      {tab === "budgets" ? <BudgetsTab /> : tab === "actual" ? <ActualTab /> : tab === "forecast" ? <ForecastTab /> : <WhatIf />}
    </div>
  );
}
