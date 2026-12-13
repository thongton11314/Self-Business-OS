// Home (#74, #100): the guided setup checklist until setup is done, then a
// role-shaped Home (design doc "Owner experience" and "Experience by person";
// mockup boards 1, 3 and 7). One update call returns only what the caller's
// grants reach, so each role sees its own jobs: the owner cash, what needs them,
// alerts and location health; a manager their location and approvals; staff
// their shortcuts; the accountant the bank inbox.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  DueKindKey,
  HealthKey,
  NodeKindKey,
  RoleKey,
  SetupStatus,
  WaitingKindKey,
  type AlertView,
  type CashView,
  type DueView,
  type HomeView,
  type MonthView,
  type NodeView,
  type PlaceHealthView,
  type SetupStepView,
  type WaitingView,
} from "../bindings/organization/organization";
import { money, parseMoney, periodLabel } from "../books/money";
import { STEP_INFO, managesOrganization, minutesLeft, summarize } from "../setup/steps";
import { useSetup } from "../setup/data";
import { useMe, useNodes } from "../shell/data";
import { useRoles } from "../shell/Shell";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";

export function HomePage() {
  const { api, principal } = useAuth();
  const grants = useMe().data?.grants ?? [];
  const nodes = useNodes(true).data ?? [];
  const roles = useRoles();
  const manages = managesOrganization(grants, nodes);
  const setup = useSetup(manages);
  const home = useQuery({ queryKey: ["home", principal], enabled: !!api, queryFn: async () => ok(await api!.home()), retry: false });
  return (
    <section className="max-w-3xl space-y-6">
      <div className="flex items-center justify-between gap-2">
        <h1 className="text-2xl font-semibold">Home</h1>
        <Link to="/dashboards" className="text-sm underline">
          Dashboards
        </Link>
      </div>
      {manages && setup.data && <SetupCard steps={setup.data} />}
      {home.isLoading && <p className="text-slate-500">Loading…</p>}
      {home.isError && <p className="text-slate-500">Home couldn't load. Try again in a moment.</p>}
      {home.data && <HomeBody home={home.data} roles={roles} />}
      {api && roles.includes(RoleKey.Owner) && <Targets api={api} nodes={nodes} />}
    </section>
  );
}

/** Everything below the setup card; split out so it can be tested with data. */
export function HomeBody({ home, roles }: { home: HomeView; roles: readonly RoleKey[] }) {
  const staffOnly = roles.length > 0 && roles.every((r) => r === RoleKey.Staff);
  return (
    <div className="space-y-4">
      <NeedsYou waiting={home.needs_you} alerts={home.alerts.length} />
      {home.cash && <CashCard cash={home.cash} />}
      {home.month && <MonthCards month={home.month} />}
      {home.alerts.length > 0 && <Alerts alerts={home.alerts} />}
      {home.places.length > 0 && <Places places={home.places} />}
      {home.coming_up.length > 0 && <ComingUp items={home.coming_up} />}
      <Shortcuts home={home} staffOnly={staffOnly} />
    </div>
  );
}

const WAITING: Record<WaitingKindKey, { one: string; many: string; to: string }> = {
  [WaitingKindKey.Claims]: { one: "expense claim", many: "expense claims", to: "/expenses" },
  [WaitingKindKey.Timesheets]: { one: "timesheet", many: "timesheets", to: "/time" },
  [WaitingKindKey.Bills]: { one: "bill", many: "bills", to: "/bills" },
  [WaitingKindKey.InvoiceCredits]: { one: "invoice credit", many: "invoice credits", to: "/bills" },
};

export function NeedsYou({ waiting, alerts }: { waiting: readonly WaitingView[]; alerts: number }) {
  const total = waiting.reduce((n, w) => n + w.count, 0);
  if (total === 0 && alerts === 0) {
    return (
      <div className={card}>
        <h2 className="font-semibold">Needs you</h2>
        <p className="text-sm text-slate-500">Nothing is waiting for you.</p>
      </div>
    );
  }
  return (
    <div className="rounded-lg bg-teal-700 p-4 text-white" aria-label="Needs you">
      <h2 className="font-semibold">
        Needs you <span className="ml-1 rounded-full bg-white px-2 text-sm text-teal-800">{total + alerts}</span>
      </h2>
      <p className="text-sm opacity-90">
        {total} approval{total === 1 ? "" : "s"} · {alerts} alert{alerts === 1 ? "" : "s"}
      </p>
      {waiting.length > 0 && (
        <ul className="mt-2 flex flex-wrap gap-2 text-sm">
          {waiting.map((w) => (
            <li key={w.kind}>
              <Link to={WAITING[w.kind].to} className="inline-block rounded-md bg-white/15 px-2 py-1 hover:bg-white/25">
                {w.count} {w.count === 1 ? WAITING[w.kind].one : WAITING[w.kind].many}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** "up 4.1% on last week" — a comparison in words; empty without a base. */
export function change(now: bigint, before: bigint | undefined, what: string): string {
  if (before === undefined || before === 0n) return "";
  const pct = (Number(now - before) * 100) / Math.abs(Number(before));
  if (Math.abs(pct) < 0.05) return `same as ${what}`;
  return `${pct > 0 ? "up" : "down"} ${Math.abs(pct).toFixed(1)}% on ${what}`;
}

/** Basis points as "18.2%". */
export const pct = (bp: bigint) => `${(Number(bp) / 100).toFixed(Number(bp) % 100 === 0 ? 0 : 1)}%`;

function CashCard({ cash }: { cash: CashView }) {
  const below = cash.floor_cents !== undefined && cash.total_cents < cash.floor_cents;
  return (
    <div className={card}>
      <div className="flex items-baseline justify-between">
        <h2 className="text-sm font-semibold text-slate-500">Cash on hand</h2>
        <span className="text-xs text-slate-500">
          {cash.companies} compan{cash.companies === 1 ? "y" : "ies"}
        </span>
      </div>
      <p className="text-3xl font-bold">{money(cash.total_cents)}</p>
      <p className="text-sm text-slate-600 dark:text-slate-400">{change(cash.total_cents, cash.week_ago_cents, "last week") || "Week-on-week change shows after a week of history."}</p>
      {cash.floor_cents !== undefined && (
        <p className={`text-sm ${below ? "font-semibold text-red-700 dark:text-red-400" : "text-slate-600 dark:text-slate-400"}`}>
          Floor {money(cash.floor_cents)}
          {cash.projected_cents !== undefined && ` · in 4 weeks at this pace about ${money(cash.projected_cents)}`}
        </p>
      )}
    </div>
  );
}

function MonthCards({ month }: { month: MonthView }) {
  const margin = month.revenue_cents > 0n ? ((month.revenue_cents - month.expense_cents) * 10000n) / month.revenue_cents : undefined;
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <div className={card}>
        <h2 className="text-sm font-semibold text-slate-500">Revenue, {periodLabel(month.period)}</h2>
        <p className="text-2xl font-bold">{money(month.revenue_cents)}</p>
        <p className="text-sm text-slate-600 dark:text-slate-400">{change(month.revenue_cents, month.last_revenue_cents, "last month")}</p>
      </div>
      <div className={card}>
        <h2 className="text-sm font-semibold text-slate-500">Net profit margin</h2>
        <p className="text-2xl font-bold">{margin === undefined ? "No revenue yet" : pct(margin)}</p>
        {month.target_margin_bp !== undefined && <p className="text-sm text-slate-600 dark:text-slate-400">Target {pct(month.target_margin_bp)}</p>}
        <p className="text-sm text-slate-600 dark:text-slate-400">
          Money in {money(month.revenue_cents)} · money out {money(month.expense_cents)}
        </p>
      </div>
    </div>
  );
}

const DOT: Record<HealthKey, string> = {
  [HealthKey.Green]: "bg-green-600",
  [HealthKey.Amber]: "bg-amber-500",
  [HealthKey.Red]: "bg-red-600",
};
const HEALTH_WORD: Record<HealthKey, string> = {
  [HealthKey.Green]: "on track",
  [HealthKey.Amber]: "needs a look",
  [HealthKey.Red]: "in trouble",
};

export function Alerts({ alerts }: { alerts: readonly AlertView[] }) {
  const [all, setAll] = useState(false);
  const shown = all ? alerts : alerts.slice(0, 3);
  return (
    <div className={card}>
      <h2 className="font-semibold">Alerts</h2>
      <ul className="mt-2 space-y-1 text-sm">
        {shown.map((a, i) => (
          <li key={i} className="flex items-start gap-2">
            <span role="img" className={`mt-1.5 h-2.5 w-2.5 shrink-0 rounded-full ${DOT[a.level]}`} aria-label={HEALTH_WORD[a.level]} />
            {a.text}
          </li>
        ))}
      </ul>
      {alerts.length > 3 && (
        <button className="mt-2 text-sm text-teal-700 underline" onClick={() => setAll(!all)}>
          {all ? "Show fewer" : `Show all ${alerts.length}`}
        </button>
      )}
    </div>
  );
}

export function Places({ places }: { places: readonly PlaceHealthView[] }) {
  const troubled = places.filter((p) => p.health !== HealthKey.Green).length;
  return (
    <div className={card}>
      <div className="flex items-baseline justify-between">
        <h2 className="font-semibold">Locations</h2>
        <span className="text-xs text-slate-500">
          {troubled === 0 ? `All ${places.length} on track` : `${places.length - troubled} on track · ${troubled} need${troubled === 1 ? "s" : ""} attention`}
        </span>
      </div>
      <ul className="mt-2 divide-y divide-slate-100 dark:divide-slate-800">
        {places.map((p) => (
          <li key={String(p.unit_id)} className="py-2 text-sm" aria-label={`${p.name}, ${HEALTH_WORD[p.health]}`}>
            <div className="flex items-center gap-2">
              <span className={`h-3 w-3 shrink-0 rounded-full ${DOT[p.health]}`} />
              <Link to="/reports" className="font-medium hover:underline">
                {p.name}
              </Link>
              <span className="ml-auto">{money(p.revenue_cents)}</span>
            </div>
            <p className="ml-5 text-slate-600 dark:text-slate-400">
              Labor {money(p.labor_cents)} · margin {p.margin_bp === undefined ? "no revenue yet" : pct(p.margin_bp)}
              {p.target_margin_bp !== undefined && ` (target ${pct(p.target_margin_bp)})`}
            </p>
            {p.reason && <p className="ml-5 text-red-700 dark:text-red-400">{p.reason}</p>}
          </li>
        ))}
      </ul>
    </div>
  );
}

function ComingUp({ items }: { items: readonly DueView[] }) {
  return (
    <div className={card}>
      <h2 className="font-semibold">Coming up</h2>
      <ul className="mt-2 space-y-1 text-sm">
        {items.map((d) => (
          <li key={`${d.kind}-${d.id}`} className="flex gap-2">
            <Link to="/bills" className="hover:underline">
              {d.kind === DueKindKey.Bill ? `Pay ${d.name}` : `${d.name} owes us`}
            </Link>
            <span className="ml-auto">{money(d.amount_cents)}</span>
            <span className={d.overdue ? "font-semibold text-red-700 dark:text-red-400" : "text-slate-500"}>{d.overdue ? `overdue since ${d.due_date}` : `due ${d.due_date}`}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Shortcuts({ home, staffOnly }: { home: HomeView; staffOnly: boolean }) {
  const links: { to: string; text: string }[] = [];
  if (home.clocked_in !== undefined) links.push({ to: "/time", text: `${home.clocked_in} clocked in now` });
  if (home.bank_inbox !== undefined) links.push({ to: "/bank", text: `${home.bank_inbox} bank line${home.bank_inbox === 1 ? "" : "s"} to review` });
  if (staffOnly || links.length === 0) {
    links.push({ to: "/time", text: "Clock in or out" }, { to: "/expenses", text: "Claim an expense" });
  }
  return (
    <ul className="flex flex-wrap gap-2 text-sm" aria-label="Shortcuts">
      {links.map((l) => (
        <li key={l.text}>
          <Link to={l.to} className="inline-block rounded-md border border-slate-300 px-3 py-1.5 hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800">
            {l.text}
          </Link>
        </li>
      ))}
    </ul>
  );
}

/** The owner's targets: margin per company or place, cash floor per company. */
export function Targets({ api, nodes }: { api: Pick<Api, "home_targets" | "set_home_target">; nodes: readonly NodeView[] }) {
  const qc = useQueryClient();
  const places = nodes.filter((n) => !n.archived && n.kind !== NodeKindKey.Organization);
  const [node, setNode] = useState<string>("");
  const [margin, setMargin] = useState("");
  const [floor, setFloor] = useState("");
  const [msg, setMsg] = useState<string>();
  const targets = useQuery({ queryKey: ["home_targets"], queryFn: async () => ok(await api.home_targets()) });
  const save = useMutation({
    mutationFn: async () => {
      const id = BigInt(node || String(places[0]?.id ?? 0));
      const isCompany = places.find((p) => p.id === id)?.kind === NodeKindKey.LegalEntity;
      const m = margin.trim() === "" ? undefined : Math.round(Number(margin) * 100);
      if (m !== undefined && !Number.isFinite(m)) throw new Error("Enter the margin as a percent, like 20.");
      const f = floor.trim() === "" ? undefined : parseMoney(floor);
      if (f === null) throw new Error("Enter the floor in dollars.");
      ok(await api.set_home_target({ node_id: id, target_margin_bp: m === undefined ? undefined : BigInt(m), cash_floor_cents: isCompany ? f : undefined }));
    },
    onSuccess: () => {
      setMsg("Saved. Home uses it now.");
      qc.invalidateQueries({ predicate: (q) => ["home", "home_targets"].includes(q.queryKey[0] as string) });
    },
    onError: (e) => setMsg((e as Error).message),
  });
  if (places.length === 0) return null;
  const chosen = places.find((p) => String(p.id) === node) ?? places[0];
  const current = targets.data?.find((t) => t.node_id === chosen.id);
  return (
    <details className={card}>
      <summary className="cursor-pointer font-semibold">Targets for location health</summary>
      <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">
        A dot turns amber 5 points under the margin target and red at 10 points, or at 30 and 60 days of an overdue client invoice. A place without its own target uses its company's.
      </p>
      <div className="mt-2 flex flex-wrap items-end gap-2 text-sm">
        <label>
          Place
          <select className="block rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" value={String(chosen.id)} onChange={(e) => setNode(e.target.value)}>
            {places.map((p) => (
              <option key={String(p.id)} value={String(p.id)}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          Margin target (%)
          <input
            className="block w-24 rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
            inputMode="decimal"
            placeholder={current?.target_margin_bp !== undefined ? pct(current.target_margin_bp) : "none"}
            value={margin}
            onChange={(e) => setMargin(e.target.value)}
          />
        </label>
        {chosen.kind === NodeKindKey.LegalEntity && (
          <label>
            Cash floor ($)
            <input
              className="block w-32 rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
              inputMode="decimal"
              placeholder={current?.cash_floor_cents !== undefined ? money(current.cash_floor_cents) : "none"}
              value={floor}
              onChange={(e) => setFloor(e.target.value)}
            />
          </label>
        )}
        <button className="rounded-md bg-teal-600 px-3 py-1.5 font-semibold text-white hover:bg-teal-700" onClick={() => save.mutate()}>
          Save
        </button>
      </div>
      {msg && <p className="mt-2 text-sm">{msg}</p>}
    </details>
  );
}

const MARK: Record<SetupStatus, string> = {
  [SetupStatus.Done]: "✓",
  [SetupStatus.Skipped]: "–",
  [SetupStatus.NotStarted]: "",
};

/** Progress and each step's mark; hidden once every step is done or skipped. */
export function SetupCard({ steps }: { steps: readonly SetupStepView[] }) {
  const s = summarize(steps);
  if (s.finished) return null;
  const pct = s.total ? Math.round((s.done / s.total) * 100) : 0;
  return (
    <div className="rounded-lg border border-slate-200 p-4 dark:border-slate-800" data-testid="setup-card">
      <div className="flex items-baseline justify-between gap-4">
        <h2 className="text-lg font-semibold">Set up Business OS</h2>
        <span className="text-sm text-slate-500">
          {s.done} of {s.total} done · about {minutesLeft(steps)} minutes left
        </span>
      </div>
      <div className="mt-2 h-2 rounded bg-slate-200 dark:bg-slate-800" role="progressbar" aria-label="Setup progress" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
        <div className="h-2 rounded bg-teal-600" style={{ width: `${pct}%` }} />
      </div>
      <ol className="mt-3 grid gap-1 text-sm sm:grid-cols-2">
        {steps.map((st, i) => (
          <li key={st.step} className="flex items-center gap-2">
            <span className={`inline-flex h-5 w-5 items-center justify-center rounded-full text-xs ${st.status === SetupStatus.Done ? "bg-teal-600 text-white" : "bg-slate-200 dark:bg-slate-800"}`}>
              {MARK[st.status] || i + 1}
            </span>
            <span className={st.status === SetupStatus.Skipped ? "text-slate-500" : ""}>
              {STEP_INFO[st.step].title}
              {st.status === SetupStatus.Skipped && " (skipped)"}
            </span>
          </li>
        ))}
      </ol>
      <Link to="/setup" className="mt-4 inline-block rounded-md bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">
        {s.done === 0 ? "Start setup" : "Continue setup"}
      </Link>
    </div>
  );
}
