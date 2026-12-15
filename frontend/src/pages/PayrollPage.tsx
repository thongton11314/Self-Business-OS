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
import { dateLocale, useT, type MessageKey } from "../i18n";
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

const WAIT_TEXT: Record<PayWaitReason, MessageKey> = {
  [PayWaitReason.NotSubmitted]: "pay.wait.notSubmitted",
  [PayWaitReason.Submitted]: "pay.wait.submitted",
  [PayWaitReason.SentBack]: "pay.wait.sentBack",
  [PayWaitReason.ClockedIn]: "pay.wait.clockedIn",
};

export const KIND_TEXT: Record<PayScheduleKind, MessageKey> = {
  [PayScheduleKind.Weekly]: "pay.kind.weekly",
  [PayScheduleKind.Biweekly]: "pay.kind.biweekly",
  [PayScheduleKind.Semimonthly]: "pay.kind.semimonthly",
  [PayScheduleKind.Monthly]: "pay.kind.monthly",
};

/** Labels for the register's columns (#261). */
const FIELD_TEXT: Record<string, MessageKey> = {
  provider_id: "pay.field.provider_id",
  gross: "pay.field.gross",
  employee_taxes: "pay.field.employee_taxes",
  deductions: "pay.field.deductions",
  employer_taxes: "pay.field.employer_taxes",
  net: "pay.field.net",
  cash_tips: "pay.field.cash_tips",
  paycheck_tips: "pay.field.paycheck_tips",
  reimbursements: "pay.field.reimbursements",
  cash_pay: "pay.field.cash_pay",
  hours: "pay.field.hours",
  period_start: "pay.field.period_start",
  period_end: "pay.field.period_end",
};

/** "Dec 1" from "2026-12-01". */
export function shortDate(d: string): string {
  const [y, m, day] = d.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, day)).toLocaleDateString(dateLocale(), { month: "short", day: "numeric", timeZone: "UTC" });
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
  const { t } = useT();
  const [value, setValue] = useState(person.provider_id ?? "");
  const save = useMutation({ mutationFn: () => onSave(value) });
  return (
    <li className="flex flex-wrap items-center gap-2 text-sm">
      <span className="w-40">{person.person_name}</span>
      <input className={input} aria-label={t("pay.providerIdFor", { name: person.person_name })} value={value} maxLength={40} onChange={(e) => setValue(e.target.value)} />
      <button type="button" className={button} disabled={save.isPending || value === (person.provider_id ?? "")} onClick={() => save.mutate()}>
        {t("pay.save")}
      </button>
      {!person.provider_id && <span className="text-amber-700">{t("pay.needsId")}</span>}
      {person.work_state ? <span className="text-slate-500">{t("pay.workState", { state: person.work_state })}</span> : <span className="text-amber-700">{t("pay.noWorkState")}</span>}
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
  const { t } = useT();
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
      <h3 className="font-semibold">{t("pay.export.title")}</h3>
      <p className="text-sm text-slate-500">{t("pay.export.help")}</p>
      <fieldset className="space-y-1 text-sm">
        <legend className="font-medium">{t("pay.export.layout")}</legend>
        <label className="flex items-center gap-2">
          <input type="radio" name="layout" checked={layout === PayrollLayout.Gusto} onChange={() => setLayout(PayrollLayout.Gusto)} />
          {t("pay.export.gusto")}
        </label>
        <label className="flex items-center gap-2">
          <input type="radio" name="layout" checked={layout === PayrollLayout.Neutral} onChange={() => setLayout(PayrollLayout.Neutral)} />
          {t("pay.export.neutral")}
        </label>
      </fieldset>
      {people.data && people.data.length > 0 && (
        <div className="space-y-1">
          <p className="text-sm font-medium">{t("pay.export.ids")}</p>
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
          {t("pay.export.download")}
        </button>
        {dash.status === PayPeriodStatus.Approved && (
          <button type="button" className={button} disabled={submitted.isPending} onClick={() => submitted.mutate()}>
            {t("pay.export.submitted")}
          </button>
        )}
      </div>
      {people.data && missing && <p className="text-sm text-slate-500">{t("pay.export.addIds")}</p>}
      <p className="text-xs text-slate-500">{t("pay.export.privacy")}</p>
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </section>
  );
}

function differenceText(t: ReturnType<typeof useT>["t"], d: PayrollDifference): string {
  switch (d.__kind__) {
    case "NotInRegister":
      return t("pay.diff.notInRegister", { name: d.NotInRegister.person_name });
    case "NoApprovedTime":
      return t("pay.diff.noApprovedTime", { name: d.NoApprovedTime.person_name });
    case "Hours":
      return t("pay.diff.hours", { name: d.Hours.person_name, register: hours(d.Hours.register_minutes), approved: hours(d.Hours.approved_minutes) });
    case "CashTips":
      return t("pay.diff.cashTips", { name: d.CashTips.person_name, register: money(d.CashTips.register_cents), approved: money(d.CashTips.approved_cents) });
  }
}

/** Step 3 of the payroll period: import the provider's register and post it (#261). */
export function PeriodImport({ dash, canApprove, actions, today }: { dash: PayrollDashboardView; canApprove: boolean; actions: PayrollActions; today?: string }) {
  const { t, tn } = useT();
  const qc = useQueryClient();
  const key = ["payroll-register", dash.company_id.toString(), dash.start];
  const current = useQuery({ queryKey: key, queryFn: () => actions.registerImport(dash.start) });
  const [file, setFile] = useState<{ name: string; sha: string; rows: Row[] }>();
  const [m, setM] = useState<RegisterMapping>();
  const [payDate, setPayDate] = useState(() => today ?? new Date().toISOString().slice(0, 10));
  const [error, setError] = useState<string>();
  const mapped = file && m ? applyRegisterMapping(file.rows, m) : undefined;
  const missing = m ? REGISTER_FIELDS.filter(([k, , req]) => req && !m[k]).map(([f]) => f) : [];
  const pick = async (f: File | undefined) => {
    setError(undefined);
    if (!f) return;
    if (f.size > MAX_FILE_BYTES) return setError(t("pay.import.tooBig"));
    try {
      const buf = await f.arrayBuffer();
      const { rows } = await readRows(f.name, buf);
      if (rows.length > MAX_REGISTER_ROWS + 50) return setError(t("pay.import.tooMany", { max: MAX_REGISTER_ROWS }));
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
    <section aria-label={t("pay.import.title")} className="space-y-3 rounded-lg border border-slate-200 p-3 dark:border-slate-800">
      <h3 className="font-semibold">{t("pay.import.title")}</h3>
      <p className="text-sm text-slate-500">{t("pay.import.help")}</p>
      {canApprove && (
        <label className="block text-sm">
          {t("pay.import.file")} <input type="file" accept=".csv,.xlsx" onChange={(e) => pick(e.target.files?.[0])} />
        </label>
      )}
      {file && m && (
        <div className="space-y-2 text-sm">
          <p className="text-slate-500">{t("pay.import.match", { name: file.name })}</p>
          <div className="grid gap-2 sm:grid-cols-3">
            {REGISTER_FIELDS.map(([k, , req]) => (
              <label key={k} className="flex flex-col">
                <span>{req ? t(FIELD_TEXT[k]) : t("pay.import.ifAny", { field: t(FIELD_TEXT[k]) })}</span>
                <select className={input} value={m[k] ?? ""} onChange={(e) => setM({ ...m, [k]: e.target.value || (req ? "" : undefined) })}>
                  <option value="">{req ? t("pay.import.pickColumn") : t("pay.import.none")}</option>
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
              {tn("pay.import.people", mapped.rows.length)}
              {mapped.skipped ? t("pay.import.skipped", { n: mapped.skipped }) : ""}
              {mapped.bad.length > 0 && t("pay.import.unreadable", { n: mapped.bad.length })}.
            </p>
          )}
          {mapped && mapped.bad.length > 0 && (
            <ul className="list-disc pl-5 text-red-700">
              {mapped.bad.slice(0, 5).map((b) => (
                <li key={b.line}>{t("pay.import.line", { line: b.line, reason: b.reason })}</li>
              ))}
            </ul>
          )}
          <button type="button" className={primary} disabled={missing.length > 0 || !mapped || mapped.bad.length > 0 || mapped.rows.length === 0 || send.isPending} onClick={() => send.mutate()}>
            {t("pay.import.check")}
          </button>
        </div>
      )}
      {v && (
        <div className="space-y-2 text-sm">
          <p>
            {v.status === PayrollImportStatus.Posted ? t("pay.import.posted", { name: v.file_name, date: shortDate(v.pay_date ?? "") }) : t("pay.import.checked", { name: v.file_name })}
            {v.corrects_import_id !== undefined ? t("pay.import.corrected") : ""}.
          </p>
          {v.differences.length > 0 ? (
            <div>
              <p className="font-medium">{t("pay.import.differences")}</p>
              <ul className="list-disc pl-5">
                {v.differences.map((d, i) => (
                  <li key={i}>{differenceText(t, d)}</li>
                ))}
              </ul>
            </div>
          ) : (
            <p className="text-teal-700">{t("pay.import.matches")}</p>
          )}
          <div className="overflow-x-auto">
            <table className="w-full text-left text-sm">
              <thead>
                <tr className="border-b border-slate-200 dark:border-slate-800">
                  <th className="py-1 pr-2">{t("pay.col.person")}</th>
                  <th className="py-1 pr-2">{t("pay.col.hours")}</th>
                  <th className="py-1 pr-2">{t("pay.col.gross")}</th>
                  <th className="py-1 pr-2">{t("pay.col.taxes")}</th>
                  <th className="py-1 pr-2">{t("pay.col.net")}</th>
                  <th className="py-1 pr-2">{t("pay.col.cash")}</th>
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
                  <td className="py-1 pr-2">{t("pay.total")}</td>
                  <td />
                  <td className="py-1 pr-2">{money(v.totals.gross_cents)}</td>
                  <td className="py-1 pr-2">{money(v.totals.employee_taxes_cents + v.totals.deductions_cents)}</td>
                  <td className="py-1 pr-2">{money(v.totals.net_cents)}</td>
                  <td className="py-1 pr-2">{v.totals.cash_pay_cents > 0n ? money(v.totals.cash_pay_cents) : "-"}</td>
                </tr>
              </tfoot>
            </table>
          </div>
          <p className="text-slate-500">{t("pay.import.employerTaxes", { amount: money(v.totals.employer_taxes_cents) })}</p>
          {canApprove && v.status === PayrollImportStatus.Draft && (
            <div className="flex flex-wrap items-end gap-2">
              <label>
                {t("pay.import.payDate")} <input type="date" className={input} value={payDate} onChange={(e) => setPayDate(e.target.value)} />
              </label>
              <button type="button" className={primary} disabled={!payDate || post.isPending} onClick={() => post.mutate()}>
                {v.replaces_posted_import_id !== undefined ? t("pay.import.replace") : t("pay.import.post")}
              </button>
            </div>
          )}
          {v.replaces_posted_import_id !== undefined && v.status === PayrollImportStatus.Draft && <p className="text-slate-500">{t("pay.import.replaceHelp")}</p>}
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
  const { t } = useT();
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
      <label className="flex max-w-full min-w-0 flex-col gap-1 text-sm">
        {t("pay.schedule.how")}
        <select className={`${input} max-w-full`} value={kind} onChange={(e) => setKind(e.target.value as PayScheduleKind)}>
          {Object.values(PayScheduleKind).map((k) => (
            <option key={k} value={k}>
              {t(KIND_TEXT[k])}
            </option>
          ))}
        </select>
      </label>
      {needsAnchor && (
        <label className="flex flex-col gap-1 text-sm">
          {t("pay.schedule.anchor")}
          <input type="date" className={input} value={anchor} onChange={(e) => setAnchor(e.target.value)} required />
        </label>
      )}
      <button type="submit" className={button} disabled={save.isPending}>
        {t("pay.schedule.save")}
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
  const { t } = useT();
  return (
    <table className="w-full text-sm">
      <thead>
        <tr className="text-left text-slate-500">
          <th className="py-2 font-medium">{t("pay.col.person")}</th>
          {carried && <th className="py-2 font-medium">{t("pay.col.workedIn")}</th>}
          <th className="py-2 font-medium">{t("pay.col.regular")}</th>
          <th className="py-2 font-medium">{t("pay.col.overtime")}</th>
          <th className="py-2 font-medium">{t("pay.col.tips")}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((l) => (
          <tr key={`${l.person_id}-${l.place_id}-${l.worked_in}`} className="border-t border-slate-200 dark:border-slate-800">
            <td className="py-2">
              <span className="font-medium">{l.person_name}</span>
              <span className="block text-xs text-slate-500">{l.place_name}</span>
            </td>
            {carried && <td className="py-2">{t("pay.periodFrom", { date: shortDate(l.worked_in) })}</td>}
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
  const { t, tn } = useT();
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
          label={t("pay.tile.hours")}
          value={hours(sum((l) => l.regular_minutes + l.overtime_minutes))}
          sub={open && dash.waiting.length > 0 ? tn("pay.tile.waiting", waitingPeople.length) : undefined}
        />
        <Tile label={t("pay.col.overtime")} value={hours(sum((l) => l.overtime_minutes))} sub={t("pay.tile.overtimeSub")} />
        <Tile label={t("pay.tile.tips")} value={money(sum((l) => l.tips_cents))} sub={t("pay.tile.tipsSub")} />
        <Tile label={t("pay.tile.people")} value={String(new Set(all.map((l) => l.person_id)).size)} />
      </div>

      <section className="space-y-2">
        <h3 className="font-semibold">{t("pay.review.check")}</h3>
        {dash.lines.length === 0 ? <p className="text-sm text-slate-500">{t("pay.review.none")}</p> : <Lines rows={dash.lines} />}
      </section>

      {dash.carried.length > 0 && (
        <section className="space-y-2">
          <h3 className="font-semibold">{t("pay.review.carried")}</h3>
          <p className="text-sm text-slate-500">{t("pay.review.carriedHelp")}</p>
          <Lines rows={dash.carried} carried />
        </section>
      )}

      {open && waitingPeople.length > 0 && (
        <section className="space-y-2">
          <h3 className="font-semibold">{t("pay.review.waiting")}</h3>
          <ul className="space-y-1 text-sm">
            {dash.waiting.map((w) => (
              <li key={`${w.person_id}-${w.place_id}-${w.week_start}`}>
                {t("pay.review.waitLine", { name: w.person_name, place: w.place_name, week: shortDate(w.week_start), reason: t(WAIT_TEXT[w.reason]) })}
              </li>
            ))}
          </ul>
          {canApprove && (
            <fieldset className="space-y-1 text-sm">
              <legend className="text-slate-500">{t("pay.review.leaveOut")}</legend>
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

      <p className="text-xs text-slate-500">{t("pay.review.ratesNote")}</p>

      {open && canApprove && (
        <div className="space-y-1">
          <button type="button" className={primary} disabled={!dash.ended || blocked || approve.isPending} onClick={() => approve.mutate()}>
            {t("pay.review.approve")}
          </button>
          {!dash.ended && <p className="text-sm text-slate-500">{t("pay.review.after", { date: shortDate(dash.end) })}</p>}
          {dash.ended && blocked && <p className="text-sm text-slate-500">{t("pay.review.blocked")}</p>}
        </div>
      )}
      {!open && <p className="text-sm">{dash.status === PayPeriodStatus.Exported ? t("pay.review.exported") : t("pay.review.approved")}</p>}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
    </div>
  );
}

export const TIME_OFF_TEXT: Record<TimeOffKind, MessageKey> = {
  [TimeOffKind.Vacation]: "pay.off.vacation",
  [TimeOffKind.Sick]: "pay.off.sick",
  [TimeOffKind.Holiday]: "pay.off.holiday",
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
  const { t } = useT();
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
  const total = dash.time_off.reduce((a, o) => a + o.minutes, 0);
  return (
    <section aria-label={t("pay.off.title")} className="space-y-2">
      <h3 className="font-semibold">{t("pay.off.title")}</h3>
      {dash.time_off.length === 0 ? (
        <p className="text-sm text-slate-500">{t("pay.off.none")}</p>
      ) : (
        <table className="w-full text-sm">
          <thead>
            <tr className="text-left text-slate-500">
              <th className="py-1">{t("pay.col.person")}</th>
              <th>{t("pay.off.kind")}</th>
              <th className="text-right">{t("pay.col.hours")}</th>
              <th>{t("pay.off.note")}</th>
              {canEdit && <th />}
            </tr>
          </thead>
          <tbody>
            {dash.time_off.map((o) => (
              <tr key={o.id.toString()}>
                <td className="py-1">{o.person_name}</td>
                <td>{t(TIME_OFF_TEXT[o.kind])}</td>
                <td className="text-right">{hours(BigInt(o.minutes))}</td>
                <td>{o.note}</td>
                {canEdit && (
                  <td className="text-right">
                    <button
                      type="button"
                      className={button}
                      disabled={remove.isPending}
                      onClick={() => remove.mutate(o.id)}
                      aria-label={t("pay.off.removeFor", { kind: t(TIME_OFF_TEXT[o.kind]).toLowerCase(), name: o.person_name })}
                    >
                      {t("pay.off.remove")}
                    </button>
                  </td>
                )}
              </tr>
            ))}
            <tr className="font-medium">
              <td className="py-1">{t("pay.total")}</td>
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
            {t("pay.col.person")}
            <select className={input} value={person} onChange={(e) => setPerson(e.target.value)}>
              <option value="">{t("pay.off.pick")}</option>
              {people.map((p) => (
                <option key={p.id.toString()} value={p.id.toString()}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col">
            {t("pay.off.kind")}
            <select className={input} value={kind} onChange={(e) => setKind(e.target.value as TimeOffKind)}>
              {Object.values(TimeOffKind).map((k) => (
                <option key={k} value={k}>
                  {t(TIME_OFF_TEXT[k])}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col">
            {t("pay.col.hours")}
            <input className={`${input} w-20`} inputMode="decimal" value={amount} onChange={(e) => setAmount(e.target.value)} />
          </label>
          <label className="flex flex-col">
            {t("pay.off.noteHelp")}
            <input className={input} maxLength={200} value={note} onChange={(e) => setNote(e.target.value)} />
          </label>
          <button type="submit" className={button} disabled={!person || minutes === undefined || add.isPending}>
            {t("pay.off.add")}
          </button>
        </form>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      )}
      <p className="text-xs text-slate-500">{t("pay.off.balances")}</p>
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
  const { t } = useT();
  const [editing, setEditing] = useState(false);
  const o = p.overview;
  if (!o.schedule) {
    return (
      <div className="space-y-2">
        <p className="text-sm">{t("pay.schedule.set")}</p>
        {p.canApprove ? <ScheduleForm onSave={p.actions.setSchedule} /> : <p className="text-sm text-slate-500">{t("pay.schedule.ownerSets")}</p>}
      </div>
    );
  }
  const choices = [...new Set([...(o.next_start ? [o.next_start] : []), ...o.periods.map((x) => x.start)])];
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3 text-sm">
        <span>
          {t(KIND_TEXT[o.schedule.kind])}
          {o.schedule.anchor_date ? t("pay.schedule.from", { date: shortDate(o.schedule.anchor_date) }) : ""}
        </span>
        {p.canApprove && (
          <button type="button" className={button} onClick={() => setEditing(!editing)}>
            {t("pay.schedule.change")}
          </button>
        )}
        <label>
          {t("pay.period")}{" "}
          <select className={input} value={p.start} onChange={(e) => p.onStart(e.target.value)}>
            {choices.map((s) => {
              const done = o.periods.find((x) => x.start === s);
              return (
                <option key={s} value={s}>
                  {done ? t("pay.periodApproved", { from: shortDate(done.start), to: shortDate(done.end) }) : t("pay.periodOpen", { from: shortDate(s) })}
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
          <h3 className="text-base font-semibold">{t("pay.heading", { from: shortDate(p.dash.start), to: shortDate(p.dash.end) })}</h3>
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
  const { t } = useT();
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
  if (me.isPending || nodes.isPending) return <p>{t("pay.loading")}</p>;
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <h1 className="text-2xl font-semibold">{t("pay.title")}</h1>
        {companies.length > 1 && (
          <select
            className={input}
            aria-label={t("pay.company")}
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
      <p className="text-sm text-slate-500">{t("pay.lead")}</p>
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
