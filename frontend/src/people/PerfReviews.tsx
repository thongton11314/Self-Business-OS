// Performance reviews (#536; decision 0069; mockup board 62): People › Reviews.
// HR or the owner starts a cycle; each person writes a self review, their
// reviewer rates each area 1 to 5, writes what went well and goals, and signs
// off; the person then reads it, may reply, and acknowledges. Written text is
// sealed here in the browser with vetKeys to three identities (the company's
// HR key, the person and the reviewer), so the canister only ever holds
// ciphertext. Ratings stay plain numbers for team averages. The canister's
// `perf_review*` methods decide who sees and changes what; this screen only
// offers what the answer allows.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { NodeKindKey, type NodeView, type PerfCycleView, type PerfReviewSummaryView, type PerfReviewView, type PerfSealed } from "../bindings/organization/organization";
import { PerfReviewOpener, PerfReviewStep, RoleKey } from "../bindings/organization/enums";
import { useAuth } from "../auth/auth";
import { useMe } from "../shell/data";
import { Tabs } from "../nav/Tabs";
import { recordFromAddress, useTabParam } from "../nav/tabs";
import { useT, type MessageKey } from "../i18n";
import { hrIdentity, personIdentity } from "./keys";
import type { VaultApi } from "./vault";

const input = "w-full rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "min-h-11 rounded-md border border-slate-300 px-3 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "min-h-11 rounded-md bg-slate-900 px-3 text-sm font-semibold text-white disabled:opacity-60 dark:bg-slate-100 dark:text-slate-900";
const card = "space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const DAY_MS = 86_400_000;

export type ReviewsApi = Pick<
  Api,
  | "perf_review_cycles"
  | "perf_review_team"
  | "my_perf_reviews"
  | "perf_review"
  | "perf_review_areas"
  | "start_perf_review_cycle"
  | "save_perf_self_review"
  | "save_perf_manager_review"
  | "acknowledge_perf_review"
  | "time_team_hours"
  | "list_nodes"
  | "sensitive_public_key"
  | "sensitive_key"
>;

/** The browser crypto, swappable in tests. */
export interface ReviewVault {
  seal: (api: VaultApi, identity: Uint8Array, value: unknown) => Promise<Uint8Array>;
  key: (api: VaultApi, target: { company: bigint; version?: number } | "me") => Promise<{ vetKey: unknown; version: number }>;
  open: (vetKey: never, ct: Uint8Array) => unknown;
}
// The vetKeys library loads only when a review is opened or saved.
export const realReviewVault: ReviewVault = {
  seal: async (api, id, v) => (await import("./vault")).sealJson(api, id, v),
  key: async (api, target) => (await import("./vault")).key(api, target),
  open: async (vetKey, ct) => (await import("./vault")).openJson(vetKey, ct),
};

/** What each sealed text holds. */
export interface SelfText {
  text: string;
}
export interface ManagerText {
  well: string;
  goals: string;
}

/** A review's step in words. */
export function stepKey(r: PerfReviewSummaryView): MessageKey {
  if (r.step === PerfReviewStep.Acknowledged) return "perf.step.acknowledged";
  if (r.step === PerfReviewStep.Signed) return "perf.step.signed";
  if (r.manager_drafted) return "perf.step.draft";
  return r.self_sent ? "perf.step.selfIn" : "perf.step.waiting";
}

/** 42 -> "4.2"; none -> "—". */
export function ratingText(x10: number | undefined): string {
  return x10 === undefined ? "—" : (x10 / 10).toFixed(1);
}

/** Signed or acknowledged, and the team average of those, times 10. */
export function teamSummary(rows: readonly PerfReviewSummaryView[]): { done: number; avgX10: number | undefined } {
  const rated = rows.map((r) => r.rating_x10).filter((v): v is number => v !== undefined);
  const done = rows.filter((r) => r.step !== PerfReviewStep.Open).length;
  return { done, avgX10: rated.length === 0 ? undefined : Math.round(rated.reduce((a, b) => a + b, 0) / rated.length) };
}

/** Reviews done and the average rating per place, for places with more than one person. */
export function byPlace(rows: readonly PerfReviewSummaryView[]): { place: bigint | undefined; total: number; done: number; avgX10: number | undefined }[] {
  const groups = new Map<string, PerfReviewSummaryView[]>();
  for (const r of rows) groups.set(String(r.place_id ?? ""), [...(groups.get(String(r.place_id ?? "")) ?? []), r]);
  return [...groups.values()].map((g) => ({ place: g[0].place_id, total: g.length, ...teamSummary(g) }));
}

function ByPlace({ rows, places }: { rows: readonly PerfReviewSummaryView[]; places: ReadonlyMap<bigint, string> }) {
  const { t } = useT();
  const groups = byPlace(rows);
  if (groups.length < 2) return null;
  return (
    <ul className="grid gap-2 text-sm sm:grid-cols-2" aria-label={t("perf.byPlace")}>
      {groups.map((g) => (
        <li key={String(g.place ?? "")} className="rounded-md border border-slate-200 p-2 dark:border-slate-800">
          <span className="font-semibold">{(g.place !== undefined && places.get(g.place)) || t("perf.noPlace")}</span>: {t("perf.summary", { done: g.done, total: g.total, avg: ratingText(g.avgX10) })}
        </li>
      ))}
    </ul>
  );
}

/** Default dates for a new cycle: last calendar year if we're early in the year, else this one. */
export function defaultCycle(nowMs: number): { name: string; first_day: string; last_day: string; self_due: string; manager_due: string; company_id?: bigint } {
  const d = new Date(nowMs);
  const year = d.getMonth() < 2 ? d.getFullYear() - 1 : d.getFullYear();
  const plus = (days: number) => {
    const x = new Date(nowMs + days * DAY_MS);
    return `${x.getFullYear()}-${String(x.getMonth() + 1).padStart(2, "0")}-${String(x.getDate()).padStart(2, "0")}`;
  };
  return { name: `${year}`, first_day: `${year}-01-01`, last_day: `${year}-12-31`, self_due: plus(14), manager_due: plus(28) };
}

/** Seals one value three times: to HR, the person and the reviewer. */
export async function sealThree(api: ReviewsApi, vault: ReviewVault, r: PerfReviewView, value: unknown): Promise<PerfSealed> {
  const s = r.summary;
  const [hr, person, reviewer] = await Promise.all([
    vault.seal(api, hrIdentity(s.company_id, r.hr_version), value),
    vault.seal(api, personIdentity(s.person_id), value),
    // No reviewer: HR writes it; the person's copy stands in.
    vault.seal(api, personIdentity(s.reviewer_id ?? s.person_id), value),
  ]);
  return { hr, person, reviewer };
}

export function PerfReviewsPage() {
  const { api } = useAuth();
  const me = useMe();
  if (!api || me.isLoading) return null;
  const roles = new Set((me.data?.grants ?? []).map((g) => g.role));
  return <PerfReviewsScreen api={api} roles={roles} />;
}

export function PerfReviewsScreen({ api, roles, vault = realReviewVault, nowMs: givenNow }: { api: ReviewsApi; roles: ReadonlySet<RoleKey>; vault?: ReviewVault; nowMs?: number }) {
  const [nowMs] = useState(() => givenNow ?? Date.now());
  const { t } = useT();
  const leads = [RoleKey.Owner, RoleKey.Admin, RoleKey.HrManager, RoleKey.LocationManager].some((r) => roles.has(r));
  const starts = [RoleKey.Owner, RoleKey.Admin, RoleKey.HrManager].some((r) => roles.has(r));
  const [tab, setTab] = useTabParam(leads ? (["team", "mine"] as const) : (["mine"] as const), leads ? "team" : "mine");
  const [open, setOpenState] = useState<bigint | undefined>(() => recordFromAddress("review"));
  const setOpen = (id: bigint | undefined) => {
    setOpenState(id);
    const q = new URLSearchParams(window.location.search);
    if (id === undefined) q.delete("review");
    else q.set("review", String(id));
    const qs = q.toString();
    window.history.replaceState(window.history.state, "", `${window.location.pathname}${qs ? `?${qs}` : ""}`);
  };
  const cycles = useQuery({ queryKey: ["perf_review_cycles"], queryFn: async () => ok(await api.perf_review_cycles()) });
  return (
    <section className="max-w-4xl space-y-6">
      <h1 className="text-2xl font-semibold">{t("perf.title")}</h1>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("perf.intro")}</p>
      {open !== undefined && <ReviewDetail api={api} id={open} vault={vault} nowMs={nowMs} onClose={() => setOpen(undefined)} />}
      {leads && (
        <Tabs
          label={t("perf.title")}
          tabs={[
            ["team", t("perf.tab.team")],
            ["mine", t("perf.tab.mine")],
          ]}
          value={tab}
          onChange={setTab}
        />
      )}
      {cycles.error && <p role="alert">{cycles.error.message}</p>}
      {tab === "team" && cycles.data && <TeamTab api={api} cycles={cycles.data} starts={starts} nowMs={nowMs} onOpen={setOpen} />}
      {tab === "mine" && cycles.data && <MineTab api={api} cycles={cycles.data} onOpen={setOpen} />}
    </section>
  );
}

function TeamTab({ api, cycles, starts, nowMs, onOpen }: { api: ReviewsApi; cycles: readonly PerfCycleView[]; starts: boolean; nowMs: number; onOpen: (id: bigint) => void }) {
  const { t } = useT();
  const nodes = useQuery({ queryKey: ["list_nodes_reviews"], queryFn: async () => ok(await api.list_nodes()), retry: false });
  const places = new Map((nodes.data ?? []).map((n) => [n.id, n.name]));
  const [picked, setPicked] = useState<bigint | undefined>(undefined);
  const cycle = cycles.find((c) => c.id === picked) ?? cycles[0];
  const team = useQuery({
    queryKey: ["perf_review_team", String(cycle?.id)],
    enabled: !!cycle,
    queryFn: async () => ok(await api.perf_review_team(cycle!.id)),
  });
  const rows = team.data ?? [];
  const sum = teamSummary(rows);
  return (
    <div className="space-y-4">
      {cycles.length === 0 ? (
        <p>{t("perf.noCycle")}</p>
      ) : (
        <label className="flex items-center gap-2 text-sm">
          {t("perf.cycle")}
          <select className={`${input} w-auto`} value={String(cycle!.id)} onChange={(e) => setPicked(BigInt(e.target.value))}>
            {cycles.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {t("perf.cycleName", { name: c.name, from: c.first_day, to: c.last_day })}
              </option>
            ))}
          </select>
        </label>
      )}
      {starts && <StartCycle api={api} nowMs={nowMs} nodes={nodes.data ?? []} />}
      {team.error && <p role="alert">{team.error.message}</p>}
      {cycle && team.data && (
        <>
          <p className="text-sm" data-testid="perf-summary">
            {t("perf.summary", { done: sum.done, total: rows.length, avg: ratingText(sum.avgX10) })}
          </p>
          <ByPlace rows={rows} places={places} />
          <p className="text-sm">
            <a className="text-teal-700 underline dark:text-teal-300" href="/time?tab=hours&period=year">
              {t("perf.hoursLink")}
            </a>
          </p>
          {rows.length === 0 ? (
            <p>{t("perf.noRows")}</p>
          ) : (
            <table className="w-full text-sm">
              <thead>
                <tr className="text-left text-slate-600 dark:text-slate-400">
                  <th className="py-1">{t("perf.col.person")}</th>
                  <th>{t("perf.col.reviewer")}</th>
                  <th>{t("perf.col.step")}</th>
                  <th>{t("perf.col.rating")}</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr key={String(r.id)} className="border-t border-slate-200 dark:border-slate-800">
                    <td className="py-2">{r.person_name}</td>
                    <td>{r.reviewer_name ?? t("perf.hrWrites")}</td>
                    <td>{t(stepKey(r))}</td>
                    <td>{ratingText(r.rating_x10)}</td>
                    <td className="text-right">
                      <button type="button" className={button} onClick={() => onOpen(r.id)}>
                        {r.mine_to_write && r.step === PerfReviewStep.Open ? t("perf.write") : t("perf.open")}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      )}
    </div>
  );
}

/** Companies a cycle can be for: each company runs its own cycle (#618). */
export function cycleCompanies(nodes: readonly NodeView[]): NodeView[] {
  return nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
}

function StartCycle({ api, nowMs, nodes }: { api: ReviewsApi; nowMs: number; nodes: readonly NodeView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [show, setShow] = useState(false);
  const [f, setF] = useState(() => defaultCycle(nowMs));
  const companies = cycleCompanies(nodes);
  const company = f.company_id ?? companies[0]?.id;
  const start = useMutation({
    mutationFn: async () => ok(await api.start_perf_review_cycle({ ...f, company_id: company })),
    onSuccess: () => {
      setShow(false);
      void qc.invalidateQueries({ queryKey: ["perf_review_cycles"] });
      void qc.invalidateQueries({ queryKey: ["perf_review_team"] });
    },
  });
  if (!show)
    return (
      <div className="space-y-1">
        <button type="button" className={button} onClick={() => setShow(true)}>
          {t("perf.start")}
        </button>
        {start.data && (
          <p role="status" className="text-sm">
            {t("perf.started", { n: start.data.reviews })}
          </p>
        )}
      </div>
    );
  const field = (k: Exclude<keyof typeof f, "company_id">, label: MessageKey, type = "date") => (
    <label className="block text-sm">
      {t(label)}
      <input className={input} type={type} value={f[k]} onChange={(e) => setF({ ...f, [k]: e.target.value })} />
    </label>
  );
  return (
    <form
      className={card}
      onSubmit={(e) => {
        e.preventDefault();
        start.mutate();
      }}
    >
      <h2 className="font-semibold">{t("perf.start")}</h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("perf.startHelp")}</p>
      {companies.length > 0 && (
        <label className="block text-sm">
          {t("perf.f.company")}
          <select className={input} value={String(company)} onChange={(e) => setF({ ...f, company_id: BigInt(e.target.value) })}>
            {companies.map((c) => (
              <option key={String(c.id)} value={String(c.id)}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {field("name", "perf.f.name", "text")}
      <div className="grid gap-2 sm:grid-cols-2">
        {field("first_day", "perf.f.first")}
        {field("last_day", "perf.f.last")}
        {field("self_due", "perf.f.selfDue")}
        {field("manager_due", "perf.f.managerDue")}
      </div>
      {start.error && <p role="alert">{start.error.message}</p>}
      <div className="flex gap-2">
        <button type="submit" className={primary} disabled={start.isPending}>
          {t("perf.startGo")}
        </button>
        <button type="button" className={button} onClick={() => setShow(false)}>
          {t("perf.cancel")}
        </button>
      </div>
    </form>
  );
}

function MineTab({ api, cycles, onOpen }: { api: ReviewsApi; cycles: readonly PerfCycleView[]; onOpen: (id: bigint) => void }) {
  const { t } = useT();
  const mine = useQuery({ queryKey: ["my_perf_reviews"], queryFn: async () => ok(await api.my_perf_reviews()) });
  if (mine.error) return <p role="alert">{mine.error.message}</p>;
  if (!mine.data) return null;
  if (mine.data.length === 0) return <p>{t("perf.noMine")}</p>;
  return (
    <ul className="space-y-2">
      {mine.data.map((r) => (
        <li key={String(r.id)} className="flex items-center justify-between gap-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
          <span>
            <span className="font-semibold">{cycles.find((c) => c.id === r.cycle_id)?.name ?? ""}</span> · {t(stepKey(r))}
            {r.rating_x10 !== undefined && ` · ${ratingText(r.rating_x10)}`}
          </span>
          <button type="button" className={button} onClick={() => onOpen(r.id)}>
            {t("perf.open")}
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The opened text, by the key the canister says opens it. */
async function openAll(api: ReviewsApi, vault: ReviewVault, r: PerfReviewView) {
  if (r.opens_with === PerfReviewOpener.Nothing) return { self: undefined, mgr: undefined, reply: undefined };
  const target = r.opens_with === PerfReviewOpener.Hr ? { company: r.summary.company_id, version: r.sealed_hr_version } : ("me" as const);
  const { vetKey } = await vault.key(api, target);
  const one = async <T,>(ct: Uint8Array | undefined) => (ct ? ((await vault.open(vetKey as never, ct)) as T) : undefined);
  return { self: await one<SelfText>(r.self_text), mgr: await one<ManagerText>(r.manager_text), reply: await one<SelfText>(r.reply_text) };
}

function ReviewDetail({ api, id, vault, nowMs, onClose }: { api: ReviewsApi; id: bigint; vault: ReviewVault; nowMs: number; onClose: () => void }) {
  const { t } = useT();
  const review = useQuery({ queryKey: ["perf_review", String(id)], queryFn: async () => ok(await api.perf_review(id)), retry: false });
  const r = review.data;
  const text = useQuery({
    queryKey: ["perf_review_text", String(id), r?.summary.step, r?.self_text?.length, r?.manager_text?.length, r?.reply_text?.length],
    enabled: !!r,
    queryFn: () => openAll(api, vault, r!),
    retry: false,
  });
  return (
    <article className={card} aria-labelledby="perf-review">
      <div className="flex items-start justify-between gap-2">
        <h2 id="perf-review" className="text-lg font-semibold">
          {r ? t("perf.reviewOf", { name: r.summary.person_name, cycle: r.cycle.name }) : t("perf.loading")}
        </h2>
        <button type="button" className={button} onClick={onClose}>
          {t("perf.close")}
        </button>
      </div>
      {review.error && <p role="alert">{review.error.message}</p>}
      {text.error && <p role="alert">{t("perf.cantOpen")}</p>}
      {r && (
        <>
          <p className="text-sm text-slate-600 dark:text-slate-400">
            {t(stepKey(r.summary))} · {t("perf.reviewer", { name: r.summary.reviewer_name ?? t("perf.hrWrites") })} · {t("perf.period", { from: r.cycle.first_day, to: r.cycle.last_day })}
          </p>
          <Facts api={api} r={r} nowMs={nowMs} />
          {text.data && <Body api={api} r={r} vault={vault} opened={text.data} />}
        </>
      )}
    </article>
  );
}

/** Hours, on-time rate and no-shows over the cycle, when the caller may see them. */
function Facts({ api, r, nowMs }: { api: ReviewsApi; r: PerfReviewView; nowMs: number }) {
  const { t } = useT();
  const from = new Date(`${r.cycle.first_day}T00:00:00`).getTime();
  const to = Math.min(new Date(`${r.cycle.last_day}T00:00:00`).getTime() + DAY_MS, nowMs);
  const hours = useQuery({
    queryKey: ["perf_facts", String(r.summary.id), from, to],
    enabled: to > from,
    queryFn: async () => ok(await api.time_team_hours(r.summary.place_id ?? null, BigInt(from) * 1_000_000n, BigInt(to) * 1_000_000n)),
    retry: false,
  });
  const row = hours.data?.rows.find((x) => x.person_id === r.summary.person_id);
  if (!row) return null;
  return (
    <p className="text-sm" data-testid="perf-facts">
      {t("perf.facts", {
        hours: Math.round(Number(row.minutes) / 60),
        overtime: Math.round(Number(row.overtime_minutes) / 60),
        onTime: row.on_time_pct === undefined ? "—" : `${row.on_time_pct}%`,
        noShows: row.no_shows,
        daysOff: row.time_off_days,
      })}
    </p>
  );
}

function Body({ api, r, vault, opened }: { api: ReviewsApi; r: PerfReviewView; vault: ReviewVault; opened: Awaited<ReturnType<typeof openAll>> }) {
  const { t } = useT();
  const qc = useQueryClient();
  const s = r.summary;
  const isPerson = r.opens_with === PerfReviewOpener.Person;
  const writes = s.mine_to_write;
  const signed = s.step !== PerfReviewStep.Open;
  const [selfText, setSelfText] = useState(opened.self?.text ?? "");
  const [well, setWell] = useState(opened.mgr?.well ?? "");
  const [goals, setGoals] = useState(opened.mgr?.goals ?? "");
  const [reply, setReply] = useState(opened.reply?.text ?? "");
  const [reason, setReason] = useState("");
  const [ratings, setRatings] = useState<Map<bigint, number>>(() => new Map(r.ratings.map((x) => [x.area_id, x.rating])));
  const done = () => {
    void qc.invalidateQueries({ queryKey: ["perf_review", String(s.id)] });
    void qc.invalidateQueries({ queryKey: ["perf_review_team"] });
    void qc.invalidateQueries({ queryKey: ["my_perf_reviews"] });
  };
  const saveSelf = useMutation({
    mutationFn: async () => ok(await api.save_perf_self_review(s.id, r.hr_version, await sealThree(api, vault, r, { text: selfText.trim() } satisfies SelfText))),
    onSuccess: done,
  });
  const saveMgr = useMutation({
    mutationFn: async (sign: boolean) =>
      ok(
        await api.save_perf_manager_review(s.id, {
          hr_version: r.hr_version,
          ratings: [...ratings].map(([area_id, rating]) => ({ area_id, rating })),
          text: await sealThree(api, vault, r, { well: well.trim(), goals: goals.trim() } satisfies ManagerText),
          sign,
          reason: signed ? reason.trim() : undefined,
        }),
      ),
    onSuccess: done,
  });
  const ack = useMutation({
    mutationFn: async () => ok(await api.acknowledge_perf_review(s.id, r.hr_version, reply.trim() ? await sealThree(api, vault, r, { text: reply.trim() } satisfies SelfText) : null)),
    onSuccess: done,
  });
  const allRated = r.areas.every((a) => ratings.has(a.id));
  const showRatings = r.ratings.length > 0 || writes;
  const err = saveSelf.error ?? saveMgr.error ?? ack.error;

  return (
    <div className="space-y-4">
      {showRatings && (
        <fieldset className="space-y-2">
          <legend className="font-semibold">{t("perf.ratings")}</legend>
          <p className="text-xs text-slate-600 dark:text-slate-400">{t("perf.scale")}</p>
          {r.areas.map((a) => (
            <div key={String(a.id)} className="flex flex-wrap items-center gap-2">
              <span className="w-40 text-sm">{a.name}</span>
              {writes ? (
                [1, 2, 3, 4, 5].map((n) => (
                  <button
                    key={n}
                    type="button"
                    aria-pressed={ratings.get(a.id) === n}
                    aria-label={t("perf.rateAria", { area: a.name, n })}
                    className={`${button} w-11 ${ratings.get(a.id) === n ? "bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900" : ""}`}
                    onClick={() => setRatings(new Map(ratings).set(a.id, n))}
                  >
                    {n}
                  </button>
                ))
              ) : (
                <span className="text-sm font-semibold">{ratings.get(a.id) ?? "—"}</span>
              )}
            </div>
          ))}
        </fieldset>
      )}

      <section className="space-y-1">
        <h3 className="font-semibold">{t("perf.self")}</h3>
        {isPerson && !signed ? (
          <>
            <textarea aria-label={t("perf.self")} className={input} rows={4} value={selfText} onChange={(e) => setSelfText(e.target.value)} placeholder={t("perf.selfHint")} />
            <button type="button" className={primary} disabled={!selfText.trim() || saveSelf.isPending} onClick={() => saveSelf.mutate()}>
              {t("perf.sendSelf")}
            </button>
          </>
        ) : (
          <p className="whitespace-pre-wrap text-sm">{opened.self?.text ?? t("perf.none")}</p>
        )}
      </section>

      {(writes || opened.mgr) && (
        <section className="space-y-2">
          <h3 className="font-semibold">{t("perf.manager")}</h3>
          {writes ? (
            <>
              <label className="block text-sm">
                {t("perf.well")}
                <textarea className={input} rows={3} value={well} onChange={(e) => setWell(e.target.value)} />
              </label>
              <label className="block text-sm">
                {t("perf.goals")}
                <textarea className={input} rows={3} value={goals} onChange={(e) => setGoals(e.target.value)} />
              </label>
              {signed && (
                <label className="block text-sm">
                  {t("perf.reason")}
                  <input className={input} value={reason} onChange={(e) => setReason(e.target.value)} />
                </label>
              )}
              <div className="flex flex-wrap gap-2">
                {signed ? (
                  <button type="button" className={primary} disabled={!reason.trim() || !allRated || saveMgr.isPending} onClick={() => saveMgr.mutate(false)}>
                    {t("perf.saveChange")}
                  </button>
                ) : (
                  <>
                    <button type="button" className={button} disabled={saveMgr.isPending} onClick={() => saveMgr.mutate(false)}>
                      {t("perf.saveDraft")}
                    </button>
                    <button type="button" className={primary} disabled={!allRated || saveMgr.isPending} onClick={() => saveMgr.mutate(true)}>
                      {t("perf.sign")}
                    </button>
                  </>
                )}
              </div>
              {!allRated && <p className="text-xs text-slate-600 dark:text-slate-400">{t("perf.rateAll")}</p>}
            </>
          ) : (
            <>
              <p className="text-sm font-semibold">{t("perf.well")}</p>
              <p className="whitespace-pre-wrap text-sm">{opened.mgr?.well || t("perf.none")}</p>
              <p className="text-sm font-semibold">{t("perf.goals")}</p>
              <p className="whitespace-pre-wrap text-sm">{opened.mgr?.goals || t("perf.none")}</p>
            </>
          )}
        </section>
      )}

      {isPerson && s.step === PerfReviewStep.Signed && (
        <section className="space-y-1">
          <h3 className="font-semibold">{t("perf.reply")}</h3>
          <textarea aria-label={t("perf.reply")} className={input} rows={3} value={reply} onChange={(e) => setReply(e.target.value)} placeholder={t("perf.replyHint")} />
          <button type="button" className={primary} disabled={ack.isPending} onClick={() => ack.mutate()}>
            {t("perf.ack")}
          </button>
        </section>
      )}
      {opened.reply && !(isPerson && s.step === PerfReviewStep.Signed) && (
        <section className="space-y-1">
          <h3 className="font-semibold">{t("perf.reply")}</h3>
          <p className="whitespace-pre-wrap text-sm">{opened.reply.text}</p>
        </section>
      )}
      {r.opens_with === PerfReviewOpener.Nothing && <p className="text-sm text-slate-600 dark:text-slate-400">{t("perf.private")}</p>}
      {err && <p role="alert">{err.message}</p>}
    </div>
  );
}
