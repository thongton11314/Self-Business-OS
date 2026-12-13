// Admin > Payroll (#259; decision 0031, mockup board 25 step 1 "Review and
// approve"). A pay period's approved hours, overtime and cash tips per person
// and place; what still waits; changes carried forward from earlier periods.
// The owner approves the period, then exports it for the payroll provider
// (#260). Pay rates, taxes and net pay stay with the provider. The canister
// decides who may read or approve; this screen only hides what can't be used.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  NodeKindKey,
  PayPeriodStatus,
  PayScheduleKind,
  PayWaitReason,
  RoleKey,
  type NodeView,
  type PayLineView,
  type PaySchedule,
  type PayrollDashboardView,
  type PayrollOverviewView,
} from "../bindings/organization/organization";
import { useMe, useNodes } from "../shell/data";
import { dollars } from "./AdminPage";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-3 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-700 px-3 py-1 text-sm font-medium text-white hover:bg-teal-800 disabled:opacity-60";

/** "40 h", "7 h 30 m", "−1 h" (carried corrections can be negative). */
export function hours(minutes: bigint): string {
  if (minutes === 0n) return "-";
  const neg = minutes < 0n;
  const m = neg ? -minutes : minutes;
  const h = m / 60n;
  const r = m % 60n;
  const text = r === 0n ? `${h} h` : h === 0n ? `${r} m` : `${h} h ${r} m`;
  return neg ? `−${text}` : text;
}

function money(cents: bigint): string {
  if (cents === 0n) return "-";
  return cents < 0n ? `−${dollars(-cents)}` : dollars(cents);
}

const WAIT_TEXT: Record<PayWaitReason, string> = {
  [PayWaitReason.NotSubmitted]: "Timesheet not submitted",
  [PayWaitReason.Submitted]: "Timesheet waiting for approval",
  [PayWaitReason.SentBack]: "Timesheet sent back",
  [PayWaitReason.ClockedIn]: "Still clocked in",
};

const KIND_TEXT: Record<PayScheduleKind, string> = {
  [PayScheduleKind.Weekly]: "Every week",
  [PayScheduleKind.Biweekly]: "Every two weeks",
  [PayScheduleKind.Semimonthly]: "Twice a month (1st to 15th, 16th to month end)",
  [PayScheduleKind.Monthly]: "Every month",
};

/** "Dec 1" from "2026-12-01". */
export function shortDate(d: string): string {
  const [y, m, day] = d.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, day)).toLocaleDateString("en-US", { month: "short", day: "numeric", timeZone: "UTC" });
}

export type PayrollActions = {
  setSchedule: (s: PaySchedule) => Promise<unknown>;
  approve: (start: string, leaveOut: bigint[]) => Promise<unknown>;
};

function ScheduleForm({ current, onSave }: { current?: PaySchedule; onSave: (s: PaySchedule) => Promise<unknown> }) {
  const [kind, setKind] = useState<PayScheduleKind>(current?.kind ?? PayScheduleKind.Biweekly);
  const [anchor, setAnchor] = useState(current?.anchor_date ?? "");
  const [error, setError] = useState<string>();
  const needsAnchor = kind === PayScheduleKind.Weekly || kind === PayScheduleKind.Biweekly;
  const save = useMutation({
    mutationFn: () => onSave({ kind, anchor_date: needsAnchor ? anchor : undefined }),
    onError: (e) => setError(e.message),
    onSuccess: () => setError(undefined),
  });
  return (
    <form
      className="flex flex-wrap items-end gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <label className="text-sm">
        How often you pay{" "}
        <select className={input} value={kind} onChange={(e) => setKind(e.target.value as PayScheduleKind)}>
          {Object.values(PayScheduleKind).map((k) => (
            <option key={k} value={k}>
              {KIND_TEXT[k]}
            </option>
          ))}
        </select>
      </label>
      {needsAnchor && (
        <label className="text-sm">
          First day of a pay period <input type="date" className={input} value={anchor} onChange={(e) => setAnchor(e.target.value)} required />
        </label>
      )}
      <button type="submit" className={button} disabled={save.isPending}>
        Save schedule
      </button>
      {error && (
        <p role="alert" className="w-full text-sm text-red-700">
          {error}
        </p>
      )}
    </form>
  );
}

function Lines({ rows, carried }: { rows: PayLineView[]; carried?: boolean }) {
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="text-left text-slate-500">
          <th className="py-2 font-medium">Person</th>
          {carried && <th className="py-2 font-medium">Worked in</th>}
          <th className="py-2 font-medium">Regular</th>
          <th className="py-2 font-medium">Overtime</th>
          <th className="py-2 font-medium">Cash tips</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((l) => (
          <tr key={`${l.person_id}-${l.place_id}-${l.worked_in}`} className="border-t border-slate-200 dark:border-slate-800">
            <td className="py-2">
              <span className="font-medium">{l.person_name}</span>
              <span className="block text-xs text-slate-500">{l.place_name}</span>
            </td>
            {carried && <td className="py-2">Period from {shortDate(l.worked_in)}</td>}
            <td className="py-2">{hours(l.regular_minutes)}</td>
            <td className="py-2">{hours(l.overtime_minutes)}</td>
            <td className="py-2">{money(l.tips_cents)}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Tile({ label, value, sub }: { label: string; value: string; sub?: string }) {
  return (
    <div className="rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <p className="text-xs text-slate-500">{label}</p>
      <p className="text-xl font-semibold">{value}</p>
      {sub && <p className="text-xs text-slate-500">{sub}</p>}
    </div>
  );
}

/** Step 1 of the payroll period: review and approve. */
export function PeriodReview({ dash, canApprove, onApprove }: { dash: PayrollDashboardView; canApprove: boolean; onApprove: (leaveOut: bigint[]) => Promise<unknown> }) {
  const [leaveOut, setLeaveOut] = useState<Set<bigint>>(new Set());
  const [error, setError] = useState<string>();
  const approve = useMutation({
    mutationFn: () => onApprove([...leaveOut]),
    onError: (e) => setError(e.message),
    onSuccess: () => setError(undefined),
  });
  const all = [...dash.lines, ...dash.carried];
  const sum = (f: (l: PayLineView) => bigint) => all.reduce((a, l) => a + f(l), 0n);
  const waitingPeople = [...new Map(dash.waiting.map((w) => [w.person_id, w.person_name])).entries()];
  const blocked = waitingPeople.some(([id]) => !leaveOut.has(id));
  const open = dash.status === undefined;
  return (
    <div className="space-y-4">
      <div className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Tile
          label="Hours approved"
          value={hours(sum((l) => l.regular_minutes + l.overtime_minutes))}
          sub={open && dash.waiting.length > 0 ? `${waitingPeople.length} ${waitingPeople.length === 1 ? "person" : "people"} still waiting` : undefined}
        />
        <Tile label="Overtime" value={hours(sum((l) => l.overtime_minutes))} sub="Over 40 hours in a week" />
        <Tile label="Cash tips reported" value={money(sum((l) => l.tips_cents))} sub="Entered by staff at clock-out" />
        <Tile label="People" value={String(new Set(all.map((l) => l.person_id)).size)} />
      </div>

      <section className="space-y-2">
        <h3 className="font-semibold">Check each person before approving</h3>
        {dash.lines.length === 0 ? <p className="text-sm text-slate-500">No approved time in this period yet.</p> : <Lines rows={dash.lines} />}
      </section>

      {dash.carried.length > 0 && (
        <section className="space-y-2">
          <h3 className="font-semibold">Changes carried forward</h3>
          <p className="text-sm text-slate-500">Time fixed or approved after an earlier period was approved. It is paid in this period.</p>
          <Lines rows={dash.carried} carried />
        </section>
      )}

      {open && waitingPeople.length > 0 && (
        <section className="space-y-2">
          <h3 className="font-semibold">Still waiting</h3>
          <ul className="space-y-1 text-sm">
            {dash.waiting.map((w) => (
              <li key={`${w.person_id}-${w.place_id}-${w.week_start}`}>
                {w.person_name} · {w.place_name} · week of {shortDate(w.week_start)}: {WAIT_TEXT[w.reason]}
              </li>
            ))}
          </ul>
          {canApprove && (
            <fieldset className="space-y-1 text-sm">
              <legend className="text-slate-500">Leave out of this period (their time is paid in the next one):</legend>
              {waitingPeople.map(([id, name]) => (
                <label key={id.toString()} className="mr-4 inline-flex items-center gap-1">
                  <input
                    type="checkbox"
                    checked={leaveOut.has(id)}
                    onChange={(e) => {
                      const next = new Set(leaveOut);
                      if (e.target.checked) next.add(id);
                      else next.delete(id);
                      setLeaveOut(next);
                    }}
                  />
                  {name}
                </label>
              ))}
            </fieldset>
          )}
        </section>
      )}

      <p className="text-xs text-slate-500">Pay rates, taxes and net pay come from your payroll provider after it runs payroll.</p>

      {open && canApprove && (
        <div className="space-y-1">
          <button type="button" className={primary} disabled={!dash.ended || blocked || approve.isPending} onClick={() => approve.mutate()}>
            Approve period
          </button>
          {!dash.ended && <p className="text-sm text-slate-500">You can approve this period after {shortDate(dash.end)}.</p>}
          {dash.ended && blocked && <p className="text-sm text-slate-500">Approve the waiting timesheets, or leave those people out.</p>}
        </div>
      )}
      {!open && <p className="text-sm">{dash.status === PayPeriodStatus.Exported ? "Approved and exported." : "Approved."} Next: export the file for your payroll provider.</p>}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

/** The payroll screen for one company, given its data (tested without the canister). */
export function PayrollScreen(p: {
  overview: PayrollOverviewView;
  start?: string;
  onStart: (s: string) => void;
  dash?: PayrollDashboardView;
  dashError?: string;
  canApprove: boolean;
  actions: PayrollActions;
}) {
  const [editing, setEditing] = useState(false);
  const o = p.overview;
  if (!o.schedule) {
    return (
      <div className="space-y-2">
        <p className="text-sm">Set how often you pay. Pay periods follow this schedule.</p>
        {p.canApprove ? <ScheduleForm onSave={p.actions.setSchedule} /> : <p className="text-sm text-slate-500">The owner sets the pay schedule.</p>}
      </div>
    );
  }
  const choices = [...new Set([...(o.next_start ? [o.next_start] : []), ...o.periods.map((x) => x.start)])];
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3 text-sm">
        <span>
          {KIND_TEXT[o.schedule.kind]}
          {o.schedule.anchor_date ? `, from ${shortDate(o.schedule.anchor_date)}` : ""}
        </span>
        {p.canApprove && (
          <button type="button" className={button} onClick={() => setEditing(!editing)}>
            Change schedule
          </button>
        )}
        <label>
          Period{" "}
          <select className={input} value={p.start} onChange={(e) => p.onStart(e.target.value)}>
            {choices.map((s) => {
              const done = o.periods.find((x) => x.start === s);
              return (
                <option key={s} value={s}>
                  {done ? `${shortDate(done.start)} to ${shortDate(done.end)} · approved` : `From ${shortDate(s)} · open`}
                </option>
              );
            })}
          </select>
        </label>
      </div>
      {editing && (
        <ScheduleForm
          current={o.schedule}
          onSave={async (s) => {
            await p.actions.setSchedule(s);
            setEditing(false);
          }}
        />
      )}
      {p.dashError && (
        <p role="alert" className="text-sm text-red-700">
          {p.dashError}
        </p>
      )}
      {p.dash && (
        <>
          <h3 className="text-base font-semibold">
            Payroll, {shortDate(p.dash.start)} to {shortDate(p.dash.end)}
          </h3>
          <PeriodReview key={p.dash.start} dash={p.dash} canApprove={p.canApprove} onApprove={(l) => p.actions.approve(p.dash!.start, l)} />
        </>
      )}
    </div>
  );
}

export function PayrollPage() {
  const { api, principal } = useAuth();
  const me = useMe();
  const grants = me.data?.grants ?? [];
  const nodes = useNodes(grants.length > 0);
  const companies: NodeView[] = (nodes.data ?? []).filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const [picked, setPicked] = useState<bigint>();
  const company = picked ?? companies[0]?.id;
  const [start, setStart] = useState<string>();
  const qc = useQueryClient();
  const overview = useQuery({
    queryKey: ["payroll-overview", principal, company?.toString()],
    enabled: !!api && company !== undefined,
    queryFn: async () => ok(await api!.payroll_overview(company!)),
  });
  const shown = start ?? overview.data?.next_start;
  const dash = useQuery({
    queryKey: ["payroll-dashboard", principal, company?.toString(), shown],
    enabled: !!api && company !== undefined && !!shown,
    queryFn: async () => ok(await api!.payroll_dashboard(company!, shown!)),
  });
  const refresh = () => qc.invalidateQueries({ queryKey: ["payroll-overview"] }).then(() => qc.invalidateQueries({ queryKey: ["payroll-dashboard"] }));
  const canApprove = grants.some((g) => g.role === RoleKey.Owner);
  const actions: PayrollActions = {
    setSchedule: async (schedule) => {
      ok(await api!.set_pay_schedule({ company_id: company!, schedule }));
      setStart(undefined);
      await refresh();
    },
    approve: async (s, leaveOut) => {
      ok(await api!.approve_pay_period({ company_id: company!, start: s, leave_out: BigUint64Array.from(leaveOut) }));
      await refresh();
    },
  };
  if (me.isPending || nodes.isPending) return <p>Loading…</p>;
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <h2 className="text-lg font-semibold">Payroll</h2>
        {companies.length > 1 && (
          <select
            className={input}
            aria-label="Company"
            value={company?.toString()}
            onChange={(e) => {
              setPicked(BigInt(e.target.value));
              setStart(undefined);
            }}
          >
            {companies.map((c) => (
              <option key={c.id.toString()} value={c.id.toString()}>
                {c.name}
              </option>
            ))}
          </select>
        )}
      </div>
      <p className="text-sm text-slate-500">Works with any payroll provider: approve the period here, then export it for your provider.</p>
      {overview.isError && (
        <p role="alert" className="text-sm text-red-700">
          {overview.error.message}
        </p>
      )}
      {overview.data && (
        <PayrollScreen overview={overview.data} start={shown} onStart={setStart} dash={dash.data} dashError={dash.isError ? dash.error.message : undefined} canApprove={canApprove} actions={actions} />
      )}
    </section>
  );
}
