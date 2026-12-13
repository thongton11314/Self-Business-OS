// Admin operations (#73; design doc "Admin portal" and "Incident response";
// decisions 0002 #5 to #7, 0003 #8 and #22). Hosting health, the read-only
// freeze (the owner only), retention per record type and session lengths.
// The canister checks every change; this page only hides what can't be done.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HostingLevel, RecordTypeKey, RoleKey, type HostingView, type RetentionView, type SessionLengthView } from "../bindings/organization/organization";
import { useRoles } from "../shell/Shell";
import { Backups } from "./Backups";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const input = "rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700";

const T = 1_000_000_000_000n;

/** "4.21T cycles" with two decimals. */
export function trillions(c: bigint): string {
  const hundredths = (c * 100n) / T;
  return `${hundredths / 100n}.${String(hundredths % 100n).padStart(2, "0")}T`;
}

export function bytes(b: bigint): string {
  const n = Number(b);
  if (n >= 1 << 30) return `${(n / (1 << 30)).toFixed(1)} GiB`;
  if (n >= 1 << 20) return `${(n / (1 << 20)).toFixed(1)} MiB`;
  return `${Math.ceil(n / 1024)} KiB`;
}

const LEVEL: Record<HostingLevel, { label: string; className: string }> = {
  [HostingLevel.Ok]: { label: "Healthy", className: "text-teal-700 dark:text-teal-300" },
  [HostingLevel.Watch]: { label: "Under 90 days of cycles left: plan a top-up", className: "text-amber-700 dark:text-amber-300" },
  [HostingLevel.Urgent]: { label: "Under 30 days of cycles left: top up now", className: "text-red-700 dark:text-red-400" },
};

export const RECORD_LABEL: Record<RecordTypeKey, { label: string; detail: string }> = {
  [RecordTypeKey.Financial]: { label: "Financial records", detail: "Books, bills, invoices, bank lines, receipts and expense claims" },
  [RecordTypeKey.Payroll]: { label: "Payroll records", detail: "Pay, timesheets used for pay and tax forms" },
  [RecordTypeKey.AuditTrail]: { label: "Audit trail", detail: "Every change and refused action" },
  [RecordTypeKey.Customers]: { label: "Customer records", detail: "Names, visits and contact details" },
  [RecordTypeKey.Documents]: { label: "Other documents", detail: "Files that are not receipts or statements" },
};

export const ROLE_LABEL: Record<RoleKey, string> = {
  [RoleKey.Owner]: "Owner",
  [RoleKey.Admin]: "Admin",
  [RoleKey.FinanceController]: "Finance controller",
  [RoleKey.Accountant]: "Accountant",
  [RoleKey.HrManager]: "HR manager",
  [RoleKey.LocationManager]: "Location manager",
  [RoleKey.Staff]: "Staff",
  [RoleKey.Cpa]: "CPA",
};

export function OperationsPage() {
  const { api } = useAuth();
  const roles = useRoles();
  return (
    <section className="max-w-3xl space-y-6">
      <h1 className="text-2xl font-semibold">Operations</h1>
      {api ? <Operations api={api} isOwner={roles.includes(RoleKey.Owner)} /> : <p className="text-slate-500">Loading…</p>}
    </section>
  );
}

type OpsApi = Pick<
  Api,
  "hosting_health" | "set_freeze" | "retention" | "set_retention" | "session_lengths" | "set_session_length" | "backups" | "set_export_key" | "start_export" | "export_chunk" | "finish_export"
>;

export function Operations({ api, isOwner }: { api: OpsApi; isOwner: boolean }) {
  const hosting = useQuery({ queryKey: ["hosting_health"], queryFn: async () => ok(await api.hosting_health()), retry: false });
  const retention = useQuery({ queryKey: ["retention"], queryFn: async () => ok(await api.retention()), retry: false });
  const sessions = useQuery({ queryKey: ["session_lengths"], queryFn: async () => ok(await api.session_lengths()), retry: false });
  if (hosting.isError) return <p className="text-slate-500">Operations are for admins and the owner.</p>;
  return (
    <>
      {hosting.data && <Hosting h={hosting.data} />}
      {hosting.data && <FreezeCard api={api} frozen={hosting.data.freeze.frozen} reason={hosting.data.freeze.reason} isOwner={isOwner} />}
      <Backups api={api} isOwner={isOwner} />
      {retention.data && <RetentionCard api={api} rows={retention.data} />}
      {sessions.data && <SessionsCard api={api} rows={sessions.data} />}
    </>
  );
}

export function Hosting({ h }: { h: HostingView }) {
  const level = LEVEL[h.level];
  return (
    <section aria-labelledby="hosting" className={card}>
      <h2 id="hosting" className="text-lg font-semibold">
        Hosting health
      </h2>
      <p className={`mt-1 font-medium ${level.className}`}>{level.label}</p>
      <dl className="mt-3 grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-3">
        <div>
          <dt className="text-slate-500">Cycles balance</dt>
          <dd>{trillions(h.cycles)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Burn per day</dt>
          <dd>{h.burn_per_day !== undefined ? trillions(h.burn_per_day) : "Measuring (needs a day of samples)"}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Days left</dt>
          <dd>{h.days_left !== undefined ? String(h.days_left) : "Not known yet"}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Database</dt>
          <dd>{bytes(h.database_bytes)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Stable memory</dt>
          <dd>{bytes(h.stable_bytes)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Heap</dt>
          <dd>{bytes(h.heap_bytes)}</dd>
        </div>
      </dl>
      <p className="mt-3 text-xs text-slate-500">This is the organization canister. Top-ups are done by the owner from the NNS app; the hosting runbook has the steps.</p>
    </section>
  );
}

export function FreezeCard({ api, frozen, reason, isOwner }: { api: Pick<Api, "set_freeze">; frozen: boolean; reason?: string; isOwner: boolean }) {
  const qc = useQueryClient();
  const [why, setWhy] = useState("");
  const change = useMutation({
    mutationFn: async (on: boolean) => ok(await api.set_freeze(on, on && why.trim() ? why.trim() : null)),
    onSuccess: () => {
      setWhy("");
      void qc.invalidateQueries({ queryKey: ["hosting_health"] });
      void qc.invalidateQueries({ queryKey: ["whoami"] });
    },
  });
  return (
    <section aria-labelledby="freeze" className={card}>
      <h2 id="freeze" className="text-lg font-semibold">
        Read-only freeze
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
        {frozen
          ? `The app is frozen${reason ? `: ${reason}` : ""}. Everyone can view; nobody can change anything, and scheduled jobs pause.`
          : "Use this in an incident: everyone keeps viewing, nobody can change anything, and scheduled jobs pause until you lift it."}
      </p>
      {isOwner ? (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          {!frozen && <input aria-label="Reason" className={`${input} flex-1`} placeholder="Reason (shown to everyone)" maxLength={300} value={why} onChange={(e) => setWhy(e.target.value)} />}
          <button type="button" className={frozen ? button : "rounded bg-red-700 px-3 py-1 text-sm text-white"} disabled={change.isPending} onClick={() => change.mutate(!frozen)}>
            {frozen ? "Lift the freeze" : "Freeze the app"}
          </button>
        </div>
      ) : (
        <p className="mt-2 text-sm text-slate-500">Only the owner can freeze or unfreeze the app.</p>
      )}
      {change.isError && <p className="mt-2 text-sm text-red-700">{change.error.message}</p>}
    </section>
  );
}

export function RetentionCard({ api, rows }: { api: Pick<Api, "set_retention">; rows: readonly RetentionView[] }) {
  const qc = useQueryClient();
  const [draft, setDraft] = useState<Partial<Record<RecordTypeKey, string>>>({});
  const save = useMutation({
    mutationFn: async ({ t, years }: { t: RecordTypeKey; years: number }) => ok(await api.set_retention(t, years)),
    onSuccess: (_, { t }) => {
      setDraft((d) => ({ ...d, [t]: undefined }));
      void qc.invalidateQueries({ queryKey: ["retention"] });
    },
  });
  return (
    <section aria-labelledby="retention" className={card}>
      <h2 id="retention" className="text-lg font-semibold">
        Retention
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">How long each kind of record is kept. Financial and payroll records have a 7-year legal floor that can't be lowered.</p>
      <ul className="mt-3 divide-y divide-slate-100 dark:divide-slate-800">
        {rows.map((r) => {
          const value = draft[r.record_type] ?? String(r.years);
          const n = Number(value);
          const valid = Number.isInteger(n) && n >= r.floor_years && n <= 50;
          return (
            <li key={r.record_type} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <div>
                <p className="font-medium">{RECORD_LABEL[r.record_type].label}</p>
                <p className="text-xs text-slate-500">
                  {RECORD_LABEL[r.record_type].detail}. At least {r.floor_years} year{r.floor_years === 1 ? "" : "s"}.
                </p>
              </div>
              <div className="flex items-center gap-2">
                <input
                  aria-label={`${RECORD_LABEL[r.record_type].label} years`}
                  type="number"
                  min={r.floor_years}
                  max={50}
                  className={`${input} w-20`}
                  value={value}
                  onChange={(e) => setDraft({ ...draft, [r.record_type]: e.target.value })}
                />
                <span className="text-sm">years</span>
                {value !== String(r.years) && (
                  <button type="button" className={button} disabled={!valid || save.isPending} onClick={() => save.mutate({ t: r.record_type, years: n })}>
                    Save
                  </button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {save.isError && <p className="mt-2 text-sm text-red-700">{save.error.message}</p>}
    </section>
  );
}

export function SessionsCard({ api, rows }: { api: Pick<Api, "set_session_length">; rows: readonly SessionLengthView[] }) {
  const qc = useQueryClient();
  const save = useMutation({
    mutationFn: async ({ role, hours }: { role: RoleKey; hours: number }) => ok(await api.set_session_length(role, hours)),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["session_lengths"] });
      void qc.invalidateQueries({ queryKey: ["whoami"] });
    },
  });
  return (
    <section aria-labelledby="sessions" className={card}>
      <h2 id="sessions" className="text-lg font-semibold">
        Session length
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
        How long someone stays signed in, 1 to 24 hours. A person with several roles gets the shortest. Short sessions for the owner, admins and HR keep a stolen sign-in short. A change applies from
        each person's next sign-in.
      </p>
      <ul className="mt-3 grid gap-2 sm:grid-cols-2">
        {rows.map((r) => (
          <li key={r.role} className="flex items-center justify-between gap-2">
            <label htmlFor={`session-${r.role}`} className="text-sm">
              {ROLE_LABEL[r.role]}
            </label>
            <select id={`session-${r.role}`} className={input} value={r.hours} disabled={save.isPending} onChange={(e) => save.mutate({ role: r.role, hours: Number(e.target.value) })}>
              {Array.from({ length: 24 }, (_, i) => i + 1).map((h) => (
                <option key={h} value={h}>
                  {h} hour{h === 1 ? "" : "s"}
                </option>
              ))}
            </select>
          </li>
        ))}
      </ul>
      {save.isError && <p className="mt-2 text-sm text-red-700">{save.error.message}</p>}
    </section>
  );
}
