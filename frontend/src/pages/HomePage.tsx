// Home (#74, #100): the guided setup checklist until setup is done, then a
// role-shaped Home (design doc "Owner experience" and "Experience by person";
// mockup boards 1, 3 and 7). One update call returns only what the caller's
// grants reach, so each role sees its own jobs: the owner cash, what needs them,
// alerts and location health; a manager their location and approvals; staff
// their shortcuts; the accountant the bank inbox.
import { AppLink } from "../nav/AppLink";
import { DOT_CLASS, SHOWN_WORD, shownHealth } from "../home/health";
import { OwnerBoard } from "../home/OwnerBoard";
import { DESKTOP, useMedia } from "../ui/useMedia";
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
import { getLang, translate, useT, type MessageKey, shortDate, localizeDates } from "../i18n";
import { useMe, useNodes } from "../shell/data";
import { useRoles } from "../shell/Shell";
import { hasOwnerPowers } from "../nav/roles";
import { MyPlaces } from "../nav/Pinned";
import { groupReviewReminders, localToday } from "../tasks/reviewReminders";
import { MonthReviews } from "../reports/MonthReview";
import { OnTheClock, WorkSwitch } from "../home/WorkSwitch";
import { WorkStyleKey, stateName, useTeamByState, useWorkStyle } from "../setup/workStyle";
import type { TeamView } from "../bindings/organization/organization";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";

export function HomePage() {
  const { api, principal } = useAuth();
  const grants = useMe().data?.grants ?? [];
  const nodes = useNodes(true).data ?? [];
  const roles = useRoles();
  const manages = managesOrganization(grants, nodes);
  const setup = useSetup(manages);
  const home = useQuery({ queryKey: ["home", principal], enabled: !!api, queryFn: async () => ok(await api!.home_view()), retry: false });
  const style = useWorkStyle();
  // The team by state shows for remote and mixed businesses (0056, board 55).
  const teamWanted = style.data === WorkStyleKey.Remote || style.data === WorkStyleKey.Mixed;
  const team = useTeamByState(teamWanted);
  const { t } = useT();
  // The owner's desktop dashboard from 1024 px (#515, board 7); phones keep the stack.
  const board = useMedia(DESKTOP) && hasOwnerPowers(roles);
  // The same task list the menu badge and Needs you page count (#742).
  const listsTasks = roles.some((r) => r !== RoleKey.Staff);
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api && listsTasks, retry: false, queryFn: async () => ok(await api!.task_inbox()) });
  const taskCount = tasks.data ? groupReviewReminders(tasks.data, localToday()).length : undefined;
  return (
    <section className="space-y-6">
      <WorkSwitch side="business" />
      <div className="flex items-center justify-between gap-2">
        <h1 className="text-2xl font-semibold">{t("home.title")}</h1>
        <Link to="/dashboards" className="text-sm underline">
          {t("home.dashboards")}
        </Link>
      </div>
      <OnTheClock />
      {manages && setup.data && <SetupCard steps={setup.data} />}
      <MyPlaces roles={roles} />
      {home.isLoading && <p className="text-slate-500">{t("home.loading")}</p>}
      {home.isError && <p className="text-slate-500">{t("home.error")}</p>}
      {home.data && (board ? <OwnerBoard home={home.data} /> : <HomeBody home={home.data} roles={roles} style={style.data ?? null} team={teamWanted ? team.data : undefined} taskCount={taskCount} />)}
      {api && <MonthReviews api={api} write />}
      {api && hasOwnerPowers(roles) && <Targets api={api} nodes={nodes} />}
    </section>
  );
}

/** Everything below the setup card; split out so it can be tested with data. */
export function HomeBody({
  home,
  roles,
  style = null,
  team,
  taskCount,
}: {
  home: HomeView;
  /** Open tasks as the Needs you page groups them; undefined until loaded. */
  taskCount?: number;
  roles: readonly RoleKey[];
  /** How the business works (0056); a remote business has no location health. */
  style?: WorkStyleKey | null;
  team?: TeamView;
}) {
  const staffOnly = roles.length > 0 && roles.every((r) => r === RoleKey.Staff);
  return (
    // Two columns on a wide screen (#512), one stack on phones and tablets.
    <div className="grid gap-4 lg:grid-cols-2 lg:items-start">
      <div className="min-w-0 space-y-4">
        <NeedsYou waiting={home.needs_you} alerts={home.alerts.length} tasks={taskCount} />
        {home.alerts.length > 0 && <Alerts alerts={home.alerts} />}
        {home.cash && <CashCard cash={home.cash} />}
        {home.month && <MonthCards month={home.month} />}
        <Shortcuts home={home} staffOnly={staffOnly} />
      </div>
      <div className="min-w-0 space-y-4">
        {team && team.people > 0 && !staffOnly && <TeamCard team={team} />}
        {home.places.length > 0 && style !== WorkStyleKey.Remote && <Places places={home.places} />}
        {home.coming_up.length > 0 && <ComingUp items={home.coming_up} />}
      </div>
    </div>
  );
}

/** "Your team": remote people by state and everyone else by place (board 55). Counts only. */
export function TeamCard({ team }: { team: TeamView }) {
  const { t } = useT();
  const max = Math.max(1, ...team.groups.map((g) => g.people));
  const onsite = team.people - team.remote;
  const line =
    team.style === WorkStyleKey.Remote && onsite === 0
      ? t("home.team.remote", { states: team.states, clocked: team.clocked_in })
      : t("home.team.mixed", { onsite, remote: team.remote, states: team.states, clocked: team.clocked_in });
  return (
    <div className={card}>
      <div className="flex items-baseline justify-between">
        <h2 className="font-semibold">{t("home.team.title")}</h2>
        <span className="text-xs text-slate-500">{t("home.team.people", { count: team.people })}</span>
      </div>
      <p className="mt-1 text-sm text-slate-700 dark:text-slate-300">{line}</p>
      <ul className="mt-3 space-y-2">
        {team.groups.slice(0, 8).map((g) => {
          const label = g.state ? (team.style === WorkStyleKey.Remote ? stateName(g.state) : t("home.team.remoteIn", { state: g.state })) : (g.place_name ?? "");
          return (
            <li key={g.state ?? `p${g.place_id}`} className="grid grid-cols-[8rem_minmax(0,1fr)_4rem] items-center gap-2 text-sm">
              <span className="truncate font-medium">{label}</span>
              <span className="h-2.5 rounded-full bg-slate-100 dark:bg-slate-800">
                <span className={`block h-2.5 rounded-full ${g.remote ? "bg-teal-600" : "bg-teal-400"}`} style={{ width: `${Math.round((100 * g.people) / max)}%` }} />
              </span>
              <span className="text-right text-slate-500">{g.people}</span>
            </li>
          );
        })}
      </ul>
      <AppLink path="/admin/people" className="mt-3 inline-block text-sm underline">
        {t("home.team.open")}
      </AppLink>
    </div>
  );
}

const WAITING: Record<WaitingKindKey, { key: string; to: string }> = {
  [WaitingKindKey.Claims]: { key: "home.waiting.claims", to: "/expenses" },
  [WaitingKindKey.Timesheets]: { key: "home.waiting.timesheets", to: "/time" },
  [WaitingKindKey.Bills]: { key: "home.waiting.bills", to: "/bills" },
  [WaitingKindKey.InvoiceCredits]: { key: "home.waiting.credits", to: "/bills" },
};

/**
 * The Needs you card. With `tasks` (the task list, which holds budget
 * approvals, owner tasks and reminders too) it counts what the Needs you page
 * and the menu badge count (#742); before that loads, the approvals waiting.
 */
export function NeedsYou({ waiting, alerts, tasks }: { waiting: readonly WaitingView[]; alerts: number; tasks?: number }) {
  const { t, tn } = useT();
  const approvals = waiting.reduce((n, w) => n + w.count, 0);
  const total = tasks ?? approvals;
  if (total === 0 && alerts === 0) {
    return (
      <div className={card}>
        <h2 className="font-semibold">{t("home.needsYou")}</h2>
        <p className="text-sm text-slate-500">{t("home.nothingWaiting")}</p>
      </div>
    );
  }
  return (
    <div className="rounded-lg bg-teal-700 p-4 text-white" aria-label={t("home.needsYou")}>
      <h2 className="font-semibold">
        {t("home.needsYou")} <span className="ml-1 rounded-full bg-white px-2 text-sm text-teal-800">{total + alerts}</span>
      </h2>
      <p className="text-sm opacity-90">
        <Link to="/home/needs-you" className="underline-offset-2 hover:underline">
          {tasks === undefined ? tn("home.approvals", total) : tn("home.toDo", total)}
        </Link>
        {" · "}
        {alerts > 0 ? (
          <a href="#alerts" className="underline-offset-2 hover:underline">
            {tn("home.alerts", alerts)}
          </a>
        ) : (
          tn("home.alerts", alerts)
        )}
      </p>
      {waiting.length > 0 && (
        <ul className="mt-2 flex flex-wrap gap-2 text-sm">
          {waiting.map((w) => (
            <li key={w.kind}>
              <Link to={WAITING[w.kind].to} className="inline-block rounded-md bg-white/15 px-2 py-1 hover:bg-white/25">
                {tn(WAITING[w.kind].key, w.count)}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

const CHANGE: Record<"week" | "month", { same: MessageKey; up: MessageKey; down: MessageKey }> = {
  week: { same: "home.sameAs.week", up: "home.up.week", down: "home.down.week" },
  month: { same: "home.sameAs.month", up: "home.up.month", down: "home.down.month" },
};

/** "up 4.1% on last week" — a comparison in words; empty without a base. */
export function change(now: bigint, before: bigint | undefined, what: "week" | "month"): string {
  if (before === undefined || before === 0n) return "";
  const pct = (Number(now - before) * 100) / Math.abs(Number(before));
  const lang = getLang();
  if (Math.abs(pct) < 0.05) return translate(lang, CHANGE[what].same);
  return translate(lang, pct > 0 ? CHANGE[what].up : CHANGE[what].down, { pct: Math.abs(pct).toFixed(1) });
}

/** Basis points as "18.2%". */
export const pct = (bp: bigint) => `${(Number(bp) / 100).toFixed(Number(bp) % 100 === 0 ? 0 : 1)}%`;

function CashCard({ cash }: { cash: CashView }) {
  const below = cash.floor_cents !== undefined && cash.total_cents < cash.floor_cents;
  const { t, tn } = useT();
  return (
    <div className={card}>
      <div className="flex items-baseline justify-between">
        <h2 className="text-sm font-semibold text-slate-500">{t("home.cash")}</h2>
        <span className="text-xs text-slate-500">{tn("home.companies", cash.companies)}</span>
      </div>
      <p className="text-3xl font-bold">{money(cash.total_cents)}</p>
      <p className="text-sm text-slate-600 dark:text-slate-400">{change(cash.total_cents, cash.week_ago_cents, "week") || t("home.weekChangeLater")}</p>
      {cash.floor_cents !== undefined && (
        <p className={`text-sm ${below ? "font-semibold text-red-700 dark:text-red-400" : "text-slate-600 dark:text-slate-400"}`}>
          {t("home.floor", { amount: money(cash.floor_cents) })}
          {cash.projected_cents !== undefined && t("home.projected", { amount: money(cash.projected_cents) })}
        </p>
      )}
    </div>
  );
}

function MonthCards({ month }: { month: MonthView }) {
  const margin = month.revenue_cents > 0n ? ((month.revenue_cents - month.expense_cents) * 10000n) / month.revenue_cents : undefined;
  const { t } = useT();
  return (
    <div className="grid gap-3 sm:grid-cols-2">
      <div className={card}>
        <h2 className="text-sm font-semibold text-slate-500">{t("home.revenue", { period: periodLabel(month.period) })}</h2>
        <p className="text-2xl font-bold">{money(month.revenue_cents)}</p>
        <p className="text-sm text-slate-600 dark:text-slate-400">{change(month.revenue_cents, month.last_revenue_cents, "month")}</p>
      </div>
      <div className={card}>
        <h2 className="text-sm font-semibold text-slate-500">{t("home.margin")}</h2>
        <p className="text-2xl font-bold">{margin === undefined ? t("home.noRevenue") : pct(margin)}</p>
        {month.target_margin_bp !== undefined && <p className="text-sm text-slate-600 dark:text-slate-400">{t("home.target", { pct: pct(month.target_margin_bp) })}</p>}
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("home.moneyInOut", { in: money(month.revenue_cents), out: money(month.expense_cents) })}</p>
      </div>
    </div>
  );
}

const DOT: Record<HealthKey, string> = {
  [HealthKey.Green]: "bg-green-600",
  [HealthKey.Amber]: "bg-amber-500",
  [HealthKey.Red]: "bg-red-600",
};
const HEALTH_WORD: Record<HealthKey, MessageKey> = {
  [HealthKey.Green]: "home.health.green",
  [HealthKey.Amber]: "home.health.amber",
  [HealthKey.Red]: "home.health.red",
};

export function Alerts({ alerts, tag }: { alerts: readonly AlertView[]; tag?: React.ReactNode }) {
  const [all, setAll] = useState(false);
  const shown = all ? alerts : alerts.slice(0, 3);
  const { t } = useT();
  return (
    <div id="alerts" className={card}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="font-semibold">{t("home.alertsTitle")}</h2>
        {tag}
      </div>
      <ul className="mt-2 space-y-1 text-sm">
        {shown.map((a, i) => (
          <li key={i} className="flex items-start gap-2">
            <span role="img" className={`mt-1.5 h-2.5 w-2.5 shrink-0 rounded-full ${DOT[a.level]}`} aria-label={t(HEALTH_WORD[a.level])} />
            <AppLink path={a.path} className="underline underline-offset-2">
              {localizeDates(a.text)}
            </AppLink>
          </li>
        ))}
      </ul>
      {alerts.length > 3 && (
        <button className="mt-2 text-sm text-teal-700 underline" onClick={() => setAll(!all)}>
          {all ? t("home.showFewer") : t("home.showAll", { count: alerts.length })}
        </button>
      )}
    </div>
  );
}

export function Places({ places, tag }: { places: readonly PlaceHealthView[]; tag?: React.ReactNode }) {
  const { t, tn } = useT();
  const shown = places.map((p) => shownHealth(p.health, p.revenue_cents, p.target_margin_bp));
  const troubled = shown.filter((s) => s === "watch" || s === "act").length;
  // Places with sales but no target aren't "no data" (#742, board 83's hollow dot).
  const noTarget = shown.filter((s) => s === "notarget").length;
  const noSales = shown.filter((s) => s === "nodata").length;
  const blank = noTarget + noSales;
  const good = places.length - troubled - blank;
  const base = troubled > 0 ? tn("home.someTroubled", troubled, { ok: good }) : blank > 0 ? t("home.onTrackCount", { ok: good }) : t("home.allOnTrack", { count: places.length });
  const summary = [base, noTarget > 0 ? t("home.placesNoTarget", { count: noTarget }) : "", noSales > 0 ? t("home.placesNoSales", { count: noSales }) : ""].filter(Boolean).join(" · ");
  return (
    <div className={card}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="flex items-center gap-2 font-semibold">
          {t("home.locations")}
          {tag}
        </h2>
        <span className="text-xs text-slate-500">{summary}</span>
      </div>
      <ul className="mt-2 divide-y divide-slate-100 dark:divide-slate-800">
        {places.map((p, i) => {
          const s = shown[i];
          return (
            <li key={String(p.unit_id)} className="py-2 text-sm" aria-label={t("home.placeLabel", { name: p.name, health: t(SHOWN_WORD[s]) })}>
              <div className="flex items-center gap-2">
                <span className={`h-3 w-3 shrink-0 rounded-full ${DOT_CLASS[s]}`} />
                <Link to="/reports" className="font-medium hover:underline">
                  {p.name}
                </Link>
                <span className="ml-auto">{s === "nodata" ? t(SHOWN_WORD[s]) : money(p.revenue_cents)}</span>
              </div>
              {s === "nodata" ? (
                <p className="ml-5 text-slate-600 dark:text-slate-400">{t("home.noSalesYet")}</p>
              ) : (
                <p className="ml-5 text-slate-600 dark:text-slate-400">
                  {t("home.placeLine", { labor: money(p.labor_cents), margin: p.margin_bp === undefined ? t("home.noRevenueLower") : pct(p.margin_bp) })}
                  {p.target_margin_bp !== undefined && t("home.placeTarget", { pct: pct(p.target_margin_bp) })}
                  {s === "notarget" && (
                    <>
                      {" · "}
                      <a href="#targets" className="underline">
                        {t("home.setTarget")}
                      </a>
                    </>
                  )}
                </p>
              )}
              {p.reason && <p className="ml-5 text-red-700 dark:text-red-400">{p.reason}</p>}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function ComingUp({ items }: { items: readonly DueView[] }) {
  const { t } = useT();
  return (
    <div className={card}>
      <h2 className="font-semibold">{t("home.comingUp")}</h2>
      <ul className="mt-2 space-y-1 text-sm">
        {items.map((d) => (
          <li key={`${d.kind}-${d.id}`} className="flex gap-2">
            <Link to="/bills" className="hover:underline">
              {d.kind === DueKindKey.Bill ? t("home.payBill", { name: d.name }) : t("home.owesUs", { name: d.name })}
            </Link>
            <span className="ml-auto">{money(d.amount_cents)}</span>
            <span className={`whitespace-nowrap ${d.overdue ? "font-semibold text-red-700 dark:text-red-400" : "text-slate-500"}`}>
              {d.overdue ? t("home.overdueSince", { date: shortDate(d.due_date) }) : t("home.due", { date: shortDate(d.due_date) })}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Shortcuts({ home, staffOnly }: { home: HomeView; staffOnly: boolean }) {
  const { t, tn } = useT();
  const links: { to: string; text: string }[] = [];
  if (home.clocked_in !== undefined) links.push({ to: "/time", text: t("home.clockedIn", { count: home.clocked_in }) });
  if (home.bank_inbox !== undefined) links.push({ to: "/bank", text: tn("home.bankLines", home.bank_inbox) });
  if (staffOnly || links.length === 0) {
    links.push({ to: "/time", text: t("home.clockInOut") }, { to: "/expenses", text: t("home.claimExpense") });
  }
  return (
    <ul className="flex flex-wrap gap-2 text-sm" aria-label={t("home.shortcuts")}>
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
  const { t } = useT();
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
      if (m !== undefined && !Number.isFinite(m)) throw new Error(t("home.badMargin"));
      const f = floor.trim() === "" ? undefined : parseMoney(floor);
      if (f === null) throw new Error(t("home.badFloor"));
      ok(await api.set_home_target({ node_id: id, target_margin_bp: m === undefined ? undefined : BigInt(m), cash_floor_cents: isCompany ? f : undefined }));
    },
    onSuccess: () => {
      setMsg(t("home.saved"));
      qc.invalidateQueries({ predicate: (q) => ["home", "home_targets"].includes(q.queryKey[0] as string) });
    },
    onError: (e) => setMsg((e as Error).message),
  });
  if (places.length === 0) return null;
  const chosen = places.find((p) => String(p.id) === node) ?? places[0];
  const current = targets.data?.find((t) => t.node_id === chosen.id);
  return (
    <details id="targets" className={card}>
      <summary className="cursor-pointer font-semibold">{t("home.targets")}</summary>
      <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">{t("home.targetsHelp")}</p>
      <div className="mt-2 flex flex-wrap items-end gap-2 text-sm">
        <label>
          {t("home.place")}
          <select className="block rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900" value={String(chosen.id)} onChange={(e) => setNode(e.target.value)}>
            {places.map((p) => (
              <option key={String(p.id)} value={String(p.id)}>
                {p.name}
              </option>
            ))}
          </select>
        </label>
        <label>
          {t("home.marginTarget")}
          <input
            className="block w-24 rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
            inputMode="decimal"
            placeholder={current?.target_margin_bp !== undefined ? pct(current.target_margin_bp) : t("home.none")}
            value={margin}
            onChange={(e) => setMargin(e.target.value)}
          />
        </label>
        {chosen.kind === NodeKindKey.LegalEntity && (
          <label>
            {t("home.cashFloor")}
            <input
              className="block w-32 rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
              inputMode="decimal"
              placeholder={current?.cash_floor_cents !== undefined ? money(current.cash_floor_cents) : t("home.none")}
              value={floor}
              onChange={(e) => setFloor(e.target.value)}
            />
          </label>
        )}
        <button className="rounded-md bg-teal-600 px-3 py-1.5 font-semibold text-white hover:bg-teal-700" onClick={() => save.mutate()}>
          {t("home.save")}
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
  const { t } = useT();
  if (s.finished) return null;
  const pct = s.total ? Math.round((s.done / s.total) * 100) : 0;
  return (
    <div className="rounded-lg border border-slate-200 p-4 dark:border-slate-800" data-testid="setup-card">
      <div className="flex items-baseline justify-between gap-4">
        <h2 className="text-lg font-semibold">{t("home.setupTitle")}</h2>
        <span className="text-sm text-slate-500">{t("home.setupProgress", { done: s.done, total: s.total, minutes: minutesLeft(steps) })}</span>
      </div>
      <div className="mt-2 h-2 rounded bg-slate-200 dark:bg-slate-800" role="progressbar" aria-label={t("home.setupBar")} aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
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
              {st.status === SetupStatus.Skipped && t("home.skipped")}
            </span>
          </li>
        ))}
      </ol>
      <Link to="/setup" className="mt-4 inline-block rounded-md bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">
        {s.done === 0 ? t("home.startSetup") : t("home.continueSetup")}
      </Link>
    </div>
  );
}
