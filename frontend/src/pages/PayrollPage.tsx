// Admin > Payroll (#259; decision 0031, mockup board 25 step 1 "Review and
// approve"). A pay period's approved hours, overtime and cash tips per person
// and place; what still waits; changes carried forward from earlier periods.
// The owner approves the period, then exports it for the payroll provider
// (#260) and imports the provider's register, which posts to the books (#261).
// Pay rates and bank details stay with the provider. The canister
// decides who may read or approve; this screen only hides what can't be used.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { MAX_FILE_BYTES, readRows } from "../imports/bankfile";
import type { Row } from "../imports/batch";
import { applyRegisterMapping, guessRegisterMapping, MAX_REGISTER_ROWS, REGISTER_FIELDS, sha256Hex, type RegisterMapping } from "../imports/payrollregister";
import { useAuth } from "../auth/auth";
import {
  NodeKindKey,
  PayPeriodStatus,
  PayScheduleKind,
  PayWaitReason,
  PayrollImportStatus,
  PayrollLayout,
  RoleKey,
  TimeOffKind,
  type NodeView,
  type PayLineView,
  type PaySchedule,
  type PayrollDashboardView,
  type PayrollExportPersonView,
  type PayrollDifference,
  type PayrollFileView,
  type PayrollImportView,
  type PayrollOverviewView,
  type PayrollRegisterRow,
} from "../bindings/organization/organization";
import { useMe, useNodes } from "../shell/data";
import { dollars } from "./AdminPage";
import { openPayDetails, PeriodChanges, type OpenedPay } from "./PayChanges";
import { PayMethods, PeriodCashReceipts } from "./CashPay";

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
  people: (start: string) => Promise<PayrollExportPersonView[]>;
  setProviderId: (person: bigint, id: string) => Promise<unknown>;
  exportFile: (start: string, layout: PayrollLayout) => Promise<PayrollFileView>;
  submitted: (start: string) => Promise<unknown>;
  /** The period's latest register import (#261), if any. */
  registerImport: (start: string) => Promise<PayrollImportView | null>;
  importRegister: (start: string, fileName: string, sha256: string, rows: PayrollRegisterRow[]) => Promise<PayrollImportView>;
  postRegister: (start: string, payDate: string) => Promise<bigint>;
  /** Time off (#275): add or remove in an open period. */
  addTimeOff?: (start: string, person: bigint, kind: TimeOffKind, minutes: number, note: string) => Promise<unknown>;
  removeTimeOff?: (id: bigint) => Promise<unknown>;
  /** Pay and job changes (#276), opened in the browser: the owner and HR. */
  payDetails?: (start: string) => Promise<OpenedPay>;
  /** Saves the file in the browser (a test passes a spy). */
  save?: (f: PayrollFileView) => void;
};

function saveFile(f: PayrollFileView) {
  const url = URL.createObjectURL(new Blob([f.content], { type: "text/csv" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = f.file_name;
  a.click();
  URL.revokeObjectURL(url);
}

function ProviderId({ person, onSave }: { person: PayrollExportPersonView; onSave: (id: string) => Promise<unknown> }) {
  const [value, setValue] = useState(person.provider_id ?? "");
  const save = useMutation({ mutationFn: () => onSave(value) });
  return (
    <li className="flex flex-wrap items-center gap-2 text-sm">
      <span className="w-40">{person.person_name}</span>
      <input className={input} aria-label={`Provider employee ID for ${person.person_name}`} value={value} maxLength={40} onChange={(e) => setValue(e.target.value)} />
      <button type="button" className={button} disabled={save.isPending || value === (person.provider_id ?? "")} onClick={() => save.mutate()}>
        Save
      </button>
      {!person.provider_id && <span className="text-amber-700">Needs an ID</span>}
      {save.isError && (
        <span role="alert" className="text-red-700">
          {save.error.message}
        </span>
      )}
    </li>
  );
}

/** Step 2 of the payroll period: export for the provider (#260). */
export function PeriodExport({ dash, actions }: { dash: PayrollDashboardView; actions: PayrollActions }) {
  const qc = useQueryClient();
  const [layout, setLayout] = useState<PayrollLayout>(PayrollLayout.Gusto);
  const [error, setError] = useState<string>();
  const people = useQuery({ queryKey: ["payroll-people", dash.company_id.toString(), dash.start], queryFn: () => actions.people(dash.start) });
  const download = useMutation({
    mutationFn: () => actions.exportFile(dash.start, layout),
    onSuccess: (f) => {
      setError(undefined);
      (actions.save ?? saveFile)(f);
    },
    onError: (e) => setError(e.message),
  });
  const submitted = useMutation({ mutationFn: () => actions.submitted(dash.start), onError: (e) => setError(e.message) });
  const missing = !people.data || people.data.some((p) => !p.provider_id);
  return (
    <section className="space-y-3 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <h3 className="font-semibold">Export for your payroll provider</h3>
      <p className="text-sm text-slate-500">Download the file, upload it in your provider and submit payroll there. Business OS never sends pay itself.</p>
      <fieldset className="space-y-1 text-sm">
        <legend className="font-medium">File layout</legend>
        <label className="flex items-center gap-2">
          <input type="radio" name="layout" checked={layout === PayrollLayout.Gusto} onChange={() => setLayout(PayrollLayout.Gusto)} />
          Gusto import layout (hours, overtime and cash tips per person)
        </label>
        <label className="flex items-center gap-2">
          <input type="radio" name="layout" checked={layout === PayrollLayout.Neutral} onChange={() => setLayout(PayrollLayout.Neutral)} />
          Any provider, standard CSV (one row per person, location and pay type, with your provider&apos;s employee IDs)
        </label>
      </fieldset>
      {people.data && people.data.length > 0 && (
        <div className="space-y-1">
          <p className="text-sm font-medium">Provider employee IDs</p>
          <ul className="space-y-1">
            {people.data.map((p) => (
              <ProviderId
                key={p.person_id.toString()}
                person={p}
                onSave={async (id) => {
                  await actions.setProviderId(p.person_id, id);
                  await qc.invalidateQueries({ queryKey: ["payroll-people"] });
                }}
              />
            ))}
          </ul>
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        <button type="button" className={primary} disabled={missing || download.isPending} onClick={() => download.mutate()}>
          Download file
        </button>
        {dash.status === PayPeriodStatus.Approved && (
          <button type="button" className={button} disabled={submitted.isPending} onClick={() => submitted.mutate()}>
            I&apos;ve submitted payroll
          </button>
        )}
      </div>
      {people.data && missing && <p className="text-sm text-slate-500">Add each person&apos;s employee ID from your provider first.</p>}
      <p className="text-xs text-slate-500">The file has names, provider IDs, hours and tips only. No bank details, tax IDs or pay rates. Each download is logged.</p>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </section>
  );
}

function differenceText(d: PayrollDifference): string {
  switch (d.__kind__) {
    case "NotInRegister":
      return `${d.NotInRegister.person_name} was approved for this period but isn't in the register.`;
    case "NoApprovedTime":
      return `${d.NoApprovedTime.person_name} is paid with no approved time this period (a salary or bonus), booked to their job's location.`;
    case "Hours":
      return `${d.Hours.person_name}: the register has ${hours(d.Hours.register_minutes)}, approved ${hours(d.Hours.approved_minutes)}.`;
    case "CashTips":
      return `${d.CashTips.person_name}: cash tips ${money(d.CashTips.register_cents)} in the register, ${money(d.CashTips.approved_cents)} entered at clock-out.`;
  }
}

/** Step 3 of the payroll period: import the provider's register and post it (#261). */
export function PeriodImport({ dash, canApprove, actions, today }: { dash: PayrollDashboardView; canApprove: boolean; actions: PayrollActions; today?: string }) {
  const qc = useQueryClient();
  const key = ["payroll-register", dash.company_id.toString(), dash.start];
  const current = useQuery({ queryKey: key, queryFn: () => actions.registerImport(dash.start) });
  const [file, setFile] = useState<{ name: string; sha: string; rows: Row[] }>();
  const [m, setM] = useState<RegisterMapping>();
  const [payDate, setPayDate] = useState(() => today ?? new Date().toISOString().slice(0, 10));
  const [error, setError] = useState<string>();
  const mapped = file && m ? applyRegisterMapping(file.rows, m) : undefined;
  const missing = m ? REGISTER_FIELDS.filter(([k, , req]) => req && !m[k]).map(([, label]) => label) : [];
  const pick = async (f: File | undefined) => {
    setError(undefined);
    if (!f) return;
    if (f.size > MAX_FILE_BYTES) return setError("Files over 20 MB are refused.");
    try {
      const buf = await f.arrayBuffer();
      const { rows } = await readRows(f.name, buf);
      if (rows.length > MAX_REGISTER_ROWS + 50) return setError(`A register has at most ${MAX_REGISTER_ROWS} rows.`);
      setFile({ name: f.name, sha: await sha256Hex(buf), rows });
      setM(guessRegisterMapping(rows.length ? Object.keys(rows[0]) : []));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };
  const send = useMutation({
    mutationFn: () => actions.importRegister(dash.start, file!.name, file!.sha, mapped!.rows),
    onSuccess: async () => {
      setFile(undefined);
      setError(undefined);
      await qc.invalidateQueries({ queryKey: key });
    },
    onError: (e) => setError(e.message),
  });
  const post = useMutation({
    mutationFn: () => actions.postRegister(dash.start, payDate),
    onSuccess: async () => {
      setError(undefined);
      await qc.invalidateQueries({ queryKey: key });
    },
    onError: (e) => setError(e.message),
  });
  const v = current.data;
  return (
    <section aria-label="Import the payroll register" className="space-y-3 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <h3 className="font-semibold">Import the payroll register</h3>
      <p className="text-sm text-slate-500">
        After your provider runs payroll, download its payroll register (Gusto: Reports, Payroll journal, grouped by employee, CSV) and import it here. It is checked against this period, then posted
        to the books per location.
      </p>
      {canApprove && (
        <label className="block text-sm">
          Register file (CSV or Excel) <input type="file" accept=".csv,.xlsx" onChange={(e) => pick(e.target.files?.[0])} />
        </label>
      )}
      {file && m && (
        <div className="space-y-2 text-sm">
          <p className="text-slate-500">{file.name}: match the columns. Required: employee ID, gross pay, employee taxes, employer taxes and net pay.</p>
          <div className="grid gap-2 sm:grid-cols-3">
            {REGISTER_FIELDS.map(([k, label, req]) => (
              <label key={k} className="flex flex-col">
                <span>
                  {label}
                  {req ? "" : " (if any)"}
                </span>
                <select className={input} value={m[k] ?? ""} onChange={(e) => setM({ ...m, [k]: e.target.value || (req ? "" : undefined) })}>
                  <option value="">{req ? "Pick a column" : "None"}</option>
                  {Object.keys(file.rows[0] ?? {}).map((h) => (
                    <option key={h} value={h}>
                      {h}
                    </option>
                  ))}
                </select>
              </label>
            ))}
          </div>
          {mapped && (
            <p>
              {mapped.rows.length} people{mapped.skipped ? `, ${mapped.skipped} totals or blank rows skipped` : ""}
              {mapped.bad.length > 0 && `, ${mapped.bad.length} rows can't be read`}.
            </p>
          )}
          {mapped && mapped.bad.length > 0 && (
            <ul className="list-disc pl-5 text-red-700">
              {mapped.bad.slice(0, 5).map((b) => (
                <li key={b.line}>
                  Line {b.line}: {b.reason}
                </li>
              ))}
            </ul>
          )}
          <button type="button" className={primary} disabled={missing.length > 0 || !mapped || mapped.bad.length > 0 || mapped.rows.length === 0 || send.isPending} onClick={() => send.mutate()}>
            Check register
          </button>
        </div>
      )}
      {v && (
        <div className="space-y-2 text-sm">
          <p>
            {v.file_name}: {v.status === PayrollImportStatus.Posted ? `posted to the books on ${shortDate(v.pay_date ?? "")}` : "checked, not posted yet"}
            {v.corrects_import_id !== undefined ? " (a corrected register)" : ""}.
          </p>
          {v.differences.length > 0 ? (
            <div>
              <p className="font-medium">Differences from the approved period</p>
              <ul className="list-disc pl-5">
                {v.differences.map((d, i) => (
                  <li key={i}>{differenceText(d)}</li>
                ))}
              </ul>
            </div>
          ) : (
            <p className="text-teal-700">Everyone matches the approved period.</p>
          )}
          <div className="overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead>
                <tr className="border-b border-slate-200 dark:border-slate-800">
                  <th className="py-1 pr-2">Person</th>
                  <th className="py-1 pr-2">Hours</th>
                  <th className="py-1 pr-2">Gross</th>
                  <th className="py-1 pr-2">Taxes and deductions</th>
                  <th className="py-1 pr-2">Net</th>
                  <th className="py-1 pr-2">In cash</th>
                </tr>
              </thead>
              <tbody>
                {v.people.map((p) => (
                  <tr key={p.person_id.toString()} className="border-b border-slate-100 dark:border-slate-900">
                    <td className="py-1 pr-2">{p.person_name}</td>
                    <td className="py-1 pr-2">{hours(BigInt(p.approved_minutes))}</td>
                    <td className="py-1 pr-2">{money(p.gross_cents)}</td>
                    <td className="py-1 pr-2">{money(p.employee_taxes_cents + p.deductions_cents)}</td>
                    <td className="py-1 pr-2">{money(p.net_cents)}</td>
                    <td className="py-1 pr-2">{p.cash_pay_cents > 0n ? money(p.cash_pay_cents) : "-"}</td>
                  </tr>
                ))}
              </tbody>
              <tfoot>
                <tr className="font-medium">
                  <td className="py-1 pr-2">Total</td>
                  <td />
                  <td className="py-1 pr-2">{money(v.totals.gross_cents)}</td>
                  <td className="py-1 pr-2">{money(v.totals.employee_taxes_cents + v.totals.deductions_cents)}</td>
                  <td className="py-1 pr-2">{money(v.totals.net_cents)}</td>
                  <td className="py-1 pr-2">{v.totals.cash_pay_cents > 0n ? money(v.totals.cash_pay_cents) : "-"}</td>
                </tr>
              </tfoot>
            </table>
          </div>
          <p className="text-slate-500">Employer taxes: {money(v.totals.employer_taxes_cents)}.</p>
          {canApprove && v.status === PayrollImportStatus.Draft && (
            <div className="flex flex-wrap items-end gap-2">
              <label>
                Pay date <input type="date" className={input} value={payDate} onChange={(e) => setPayDate(e.target.value)} />
              </label>
              <button type="button" className={primary} disabled={!payDate || post.isPending} onClick={() => post.mutate()}>
                {v.replaces_posted_import_id !== undefined ? "Replace the posted payroll" : "Post to the books"}
              </button>
            </div>
          )}
          {v.replaces_posted_import_id !== undefined && v.status === PayrollImportStatus.Draft && (
            <p className="text-slate-500">Posting reverses the journal of the register posted before and posts this one.</p>
          )}
        </div>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </section>
  );
}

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

export const TIME_OFF_TEXT: Record<TimeOffKind, string> = {
  [TimeOffKind.Vacation]: "Vacation",
  [TimeOffKind.Sick]: "Sick",
  [TimeOffKind.Holiday]: "Holiday",
};

/** Hours typed as "8" or "7.5" → minutes, a quarter hour to 200 hours. */
export function timeOffMinutes(text: string): number | undefined {
  const t = text.trim();
  if (!/^\d{1,3}(\.\d{1,2})?$/.test(t)) return undefined;
  const m = Math.round(Number(t) * 60);
  return m >= 15 && m <= 200 * 60 ? m : undefined;
}

/** Paid time off in the period (#275): listed for payroll readers, changed by the owner or HR while the period is open. */
export function PeriodTimeOff({ dash, people, actions }: { dash: PayrollDashboardView; people: { id: bigint; name: string }[]; actions: PayrollActions }) {
  const open = dash.status === undefined;
  const canEdit = open && !!actions.addTimeOff;
  const [person, setPerson] = useState<string>("");
  const [kind, setKind] = useState<TimeOffKind>(TimeOffKind.Vacation);
  const [amount, setAmount] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string>();
  const minutes = timeOffMinutes(amount);
  const add = useMutation({
    mutationFn: () => actions.addTimeOff!(dash.start, BigInt(person), kind, minutes!, note),
    onSuccess: () => {
      setAmount("");
      setNote("");
      setError(undefined);
    },
    onError: (e) => setError(e.message),
  });
  const remove = useMutation({ mutationFn: (id: bigint) => actions.removeTimeOff!(id), onError: (e) => setError(e.message) });
  if (!canEdit && dash.time_off.length === 0) return null;
  const total = dash.time_off.reduce((a, t) => a + t.minutes, 0);
  return (
    <section aria-label="Time off" className="space-y-2">
      <h3 className="font-semibold">Time off</h3>
      {dash.time_off.length === 0 ? (
        <p className="text-sm text-slate-500">No paid time off in this period.</p>
      ) : (
        <table className="w-full text-sm">
          <thead>
            <tr className="text-left text-slate-500">
              <th className="py-1">Person</th>
              <th>Kind</th>
              <th className="text-right">Hours</th>
              <th>Note</th>
              {canEdit && <th />}
            </tr>
          </thead>
          <tbody>
            {dash.time_off.map((t) => (
              <tr key={t.id.toString()}>
                <td className="py-1">{t.person_name}</td>
                <td>{TIME_OFF_TEXT[t.kind]}</td>
                <td className="text-right">{hours(BigInt(t.minutes))}</td>
                <td>{t.note}</td>
                {canEdit && (
                  <td className="text-right">
                    <button
                      type="button"
                      className={button}
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(t.id)}
                      aria-label={`Remove ${TIME_OFF_TEXT[t.kind].toLowerCase()} for ${t.person_name}`}
                    >
                      Remove
                    </button>
                  </td>
                )}
              </tr>
            ))}
            <tr className="font-medium">
              <td className="py-1">Total</td>
              <td />
              <td className="text-right">{hours(BigInt(total))}</td>
              <td />
              {canEdit && <td />}
            </tr>
          </tbody>
        </table>
      )}
      {canEdit && (
        <form
          className="flex flex-wrap items-end gap-2 text-sm"
          onSubmit={(e) => {
            e.preventDefault();
            add.mutate();
          }}
        >
          <label className="flex flex-col">
            Person
            <select className={input} value={person} onChange={(e) => setPerson(e.target.value)}>
              <option value="">Pick someone</option>
              {people.map((p) => (
                <option key={p.id.toString()} value={p.id.toString()}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col">
            Kind
            <select className={input} value={kind} onChange={(e) => setKind(e.target.value as TimeOffKind)}>
              {Object.values(TimeOffKind).map((k) => (
                <option key={k} value={k}>
                  {TIME_OFF_TEXT[k]}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col">
            Hours
            <input className={`${input} w-20`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <label className="flex flex-col">
            Note (optional, no medical details)
            <input className={input} maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} />
          </label>
          <button type="submit" className={button} disabled={!person || minutes === undefined || add.isPending}>
            Add time off
          </button>
        </form>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      <p className="text-xs text-slate-500">Your payroll provider keeps time off balances. The export sends these hours with the period.</p>
    </section>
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
  /** Today as YYYY-MM-DD, for the pay date (tests pass one). */
  today?: string;
  /** People at the company, for adding time off. */
  people?: { id: bigint; name: string }[];
  /** Sections that load their own data (cash pay, #278). */
  extras?: { methods?: React.ReactNode; receipts?: (start: string) => React.ReactNode };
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
      {p.extras?.methods}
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
          <PeriodTimeOff key={`t-${p.dash.start}`} dash={p.dash} people={p.people ?? []} actions={p.actions} />
          {p.actions.payDetails && <PeriodChanges key={`c-${p.dash.start}`} dash={p.dash} kind={o.schedule.kind} load={() => p.actions.payDetails!(p.dash!.start)} />}
          <PeriodReview key={p.dash.start} dash={p.dash} canApprove={p.canApprove} onApprove={(l) => p.actions.approve(p.dash!.start, l)} />
          {p.dash.status !== undefined && p.canApprove && <PeriodExport key={`x-${p.dash.start}`} dash={p.dash} actions={p.actions} />}
          {p.dash.status === PayPeriodStatus.Exported && <PeriodImport key={`i-${p.dash.start}`} dash={p.dash} canApprove={p.canApprove} actions={p.actions} today={p.today} />}
          {p.dash.status === PayPeriodStatus.Exported && p.extras?.receipts?.(p.dash.start)}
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
  const canTimeOff = canApprove || grants.some((g) => g.role === RoleKey.HrManager);
  const directory = useQuery({
    queryKey: ["people", principal],
    enabled: !!api && canTimeOff,
    queryFn: async () => ok(await api!.list_people(null)),
  });
  const people = (directory.data ?? [])
    .filter((x) => x.jobs.some((j) => j.company_id === company && j.current))
    .map((x) => ({ id: x.id, name: x.display_name }))
    .sort((a, b) => a.name.localeCompare(b.name));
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
    people: async (s) => ok(await api!.payroll_export_people(company!, s)),
    setProviderId: async (person, id) => ok(await api!.set_payroll_provider_id({ company_id: company!, person_id: person, provider_id: id.trim() || undefined })),
    exportFile: async (s, layout) => ok(await api!.export_pay_period({ company_id: company!, start: s, layout })),
    submitted: async (s) => {
      ok(await api!.mark_pay_period_submitted(company!, s));
      await refresh();
    },
    registerImport: async (s) => ok(await api!.payroll_register_import(company!, s)),
    importRegister: async (s, file_name, file_sha256, rows) => ok(await api!.import_payroll_register({ company_id: company!, start: s, file_name, file_sha256, rows })),
    postRegister: async (s, pay_date) => ok(await api!.post_payroll_register({ company_id: company!, start: s, pay_date })),
    ...(canTimeOff && {
      payDetails: async (s: string) => openPayDetails(api!, company!, ok(await api!.payroll_pay_details(company!, s))),
      addTimeOff: async (s: string, person_id: bigint, kind: TimeOffKind, minutes: number, note: string) => {
        ok(await api!.add_time_off({ company_id: company!, start: s, person_id, kind, minutes, note }));
        await refresh();
      },
      removeTimeOff: async (id: bigint) => {
        ok(await api!.remove_time_off(company!, id));
        await refresh();
      },
    }),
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
      <p className="text-sm text-slate-500">Works with any payroll provider: approve the period here, export it for your provider, then import the provider's register.</p>
      {overview.isError && (
        <p role="alert" className="text-sm text-red-700">
          {overview.error.message}
        </p>
      )}
      {overview.data && (
        <PayrollScreen
          overview={overview.data}
          start={shown}
          onStart={setStart}
          dash={dash.data}
          dashError={dash.isError ? dash.error.message : undefined}
          canApprove={canApprove}
          actions={actions}
          people={people}
          extras={
            canTimeOff && company !== undefined
              ? { methods: <PayMethods company={company} />, receipts: (s: string) => <PeriodCashReceipts company={company} start={s} canApprove={canApprove} /> }
              : undefined
          }
        />
      )}
    </section>
  );
}
