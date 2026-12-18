// Settings › App health and Security (#73, split by 0102; design doc "Admin portal" and "Incident response";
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
import { TopUpCard } from "./TopUp";
import { CodeRequirementsCard } from "../security/CodeRequirements";
import { ROLE_LABEL, hasOwnerPowers } from "../nav/roles";
import { useT, type MessageKey } from "../i18n";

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

const LEVEL: Record<HostingLevel, { label: MessageKey; className: string }> = {
  [HostingLevel.Ok]: { label: "ops.level.ok", className: "text-teal-700 dark:text-teal-300" },
  [HostingLevel.Watch]: { label: "ops.level.watch", className: "text-amber-700 dark:text-amber-300" },
  [HostingLevel.Urgent]: { label: "ops.level.urgent", className: "text-red-700 dark:text-red-400" },
};

export const RECORD_LABEL: Record<RecordTypeKey, { label: MessageKey; detail: MessageKey }> = {
  [RecordTypeKey.Financial]: { label: "ops.rec.financial", detail: "ops.rec.financialDetail" },
  [RecordTypeKey.Payroll]: { label: "ops.rec.payroll", detail: "ops.rec.payrollDetail" },
  [RecordTypeKey.AuditTrail]: { label: "ops.rec.audit", detail: "ops.rec.auditDetail" },
  [RecordTypeKey.Customers]: { label: "ops.rec.customers", detail: "ops.rec.customersDetail" },
  [RecordTypeKey.Documents]: { label: "ops.rec.documents", detail: "ops.rec.documentsDetail" },
};

/** Settings › App health (0102): hosting, top-up, the freeze and backups. */
export function OperationsPage() {
  return <OpsTab part="health" />;
}

/** Settings › Security (0102): authenticator codes, session length and how long data is kept. */
export function SecurityPage() {
  return <OpsTab part="security" />;
}

function OpsTab({ part }: { part: "health" | "security" }) {
  const { api } = useAuth();
  const roles = useRoles();
  const { t } = useT();
  const id = part === "health" ? "operations" : "security";
  return (
    <section className="max-w-3xl space-y-6">
      <div>
        <h1 className="text-2xl font-semibold">{t(`menu.sub.${id}`)}</h1>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t(`settings.job.${id}`)}</p>
      </div>
      {api ? <Operations api={api} isOwner={hasOwnerPowers(roles)} part={part} /> : <p className="text-slate-500">{t("ops.loading")}</p>}
    </section>
  );
}

type OpsApi = Pick<
  Api,
  | "hosting_health"
  | "set_freeze"
  | "retention"
  | "set_retention"
  | "session_lengths"
  | "set_session_length"
  | "backups"
  | "set_export_key"
  | "start_export"
  | "export_chunk"
  | "finish_export"
  | "code_requirements"
  | "set_code_requirement"
  | "cycle_topup"
  | "save_cycle_topup"
>;

/** Both tabs, or one of them (`part`): App health, then Security (0102). */
export function Operations({ api, isOwner, part }: { api: OpsApi; isOwner: boolean; part?: "health" | "security" }) {
  const hosting = useQuery({ queryKey: ["hosting_health"], queryFn: async () => ok(await api.hosting_health()), retry: false });
  const retention = useQuery({ queryKey: ["retention"], queryFn: async () => ok(await api.retention()), retry: false });
  const sessions = useQuery({ queryKey: ["session_lengths"], queryFn: async () => ok(await api.session_lengths()), retry: false });
  const { t } = useT();
  if (hosting.isError) return <p className="text-slate-500">{t("ops.adminsOnly")}</p>;
  const health = part !== "security";
  const security = part !== "health";
  return (
    <>
      {health && hosting.data && <Hosting h={hosting.data} />}
      {health && hosting.data && isOwner && <TopUpCard api={api} />}
      {health && hosting.data && <FreezeCard api={api} frozen={hosting.data.freeze.frozen} reason={hosting.data.freeze.reason} isOwner={isOwner} />}
      {health && <Backups api={api} isOwner={isOwner} />}
      {security && <CodeRequirementsCard api={api} isOwner={isOwner} />}
      {security && sessions.data && <SessionsCard api={api} rows={sessions.data} />}
      {security && retention.data && <RetentionCard api={api} rows={retention.data} />}
    </>
  );
}

export function Hosting({ h }: { h: HostingView }) {
  const level = LEVEL[h.level];
  const { t } = useT();
  return (
    <section aria-labelledby="hosting" className={card}>
      <h2 id="hosting" className="text-lg font-semibold">
        {t("ops.hosting")}
      </h2>
      <p className={`mt-1 font-medium ${level.className}`}>{t(level.label)}</p>
      <dl className="mt-3 grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-3">
        <div>
          <dt className="text-slate-500">{t("ops.cycles")}</dt>
          <dd>{trillions(h.cycles)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("ops.burn")}</dt>
          <dd>{h.burn_per_day !== undefined ? trillions(h.burn_per_day) : t("ops.measuring")}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("ops.daysLeft")}</dt>
          <dd>{h.days_left !== undefined ? String(h.days_left) : t("ops.notKnown")}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("ops.database")}</dt>
          <dd>{bytes(h.database_bytes)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("ops.stable")}</dt>
          <dd>{bytes(h.stable_bytes)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("ops.heap")}</dt>
          <dd>{bytes(h.heap_bytes)}</dd>
        </div>
      </dl>
      <p className="mt-3 text-xs text-slate-500">{t("ops.hostingHelp")}</p>
    </section>
  );
}

export function FreezeCard({ api, frozen, reason, isOwner }: { api: Pick<Api, "set_freeze">; frozen: boolean; reason?: string; isOwner: boolean }) {
  const qc = useQueryClient();
  const [why, setWhy] = useState("");
  const { t } = useT();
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
        {t("ops.freeze")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{frozen ? (reason ? t("ops.frozenWhy", { reason }) : t("ops.frozen")) : t("ops.freezeHelp")}</p>
      {isOwner ? (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          {!frozen && (
            <input aria-label={t("ops.reason")} className={`${input} flex-1`} placeholder={t("ops.reasonPlaceholder")} maxLength={300} value={why} onChange={(e) => setWhy(e.target.value)} />
          )}
          <button type="button" className={frozen ? button : "rounded bg-red-700 px-3 py-1 text-sm text-white"} disabled={change.isPending} onClick={() => change.mutate(!frozen)}>
            {frozen ? t("ops.lift") : t("ops.freezeNow")}
          </button>
        </div>
      ) : (
        <p className="mt-2 text-sm text-slate-500">{t("ops.ownerFreeze")}</p>
      )}
      {change.isError && <p className="mt-2 text-sm text-red-700">{change.error.message}</p>}
    </section>
  );
}

export function RetentionCard({ api, rows }: { api: Pick<Api, "set_retention">; rows: readonly RetentionView[] }) {
  const qc = useQueryClient();
  const [draft, setDraft] = useState<Partial<Record<RecordTypeKey, string>>>({});
  const { t: tr, tn } = useT();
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
        {tr("ops.retention")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{tr("ops.retentionHelp")}</p>
      <ul className="mt-3 divide-y divide-slate-100 dark:divide-slate-800">
        {rows.map((r) => {
          const value = draft[r.record_type] ?? String(r.years);
          const n = Number(value);
          const valid = Number.isInteger(n) && n >= r.floor_years && n <= 50;
          return (
            <li key={r.record_type} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <div>
                <p className="font-medium">{tr(RECORD_LABEL[r.record_type].label)}</p>
                <p className="text-xs text-slate-500">{tn("ops.atLeast", r.floor_years, { detail: tr(RECORD_LABEL[r.record_type].detail) })}</p>
              </div>
              <div className="flex items-center gap-2">
                <input
                  aria-label={tr("ops.yearsLabel", { label: tr(RECORD_LABEL[r.record_type].label) })}
                  type="number"
                  min={r.floor_years}
                  max={50}
                  className={`${input} w-20`}
                  value={value}
                  onChange={(e) => setDraft({ ...draft, [r.record_type]: e.target.value })}
                />
                <span className="text-sm">{tr("ops.years")}</span>
                {value !== String(r.years) && (
                  <button type="button" className={button} disabled={!valid || save.isPending} onClick={() => save.mutate({ t: r.record_type, years: n })}>
                    {tr("ops.save")}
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
  const { t, tn } = useT();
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
        {t("ops.sessions")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("ops.sessionsHelp")}</p>
      <ul className="mt-3 grid gap-2 sm:grid-cols-2">
        {rows.map((r) => (
          <li key={r.role} className="flex items-center justify-between gap-2">
            <label htmlFor={`session-${r.role}`} className="text-sm">
              {ROLE_LABEL[r.role]}
            </label>
            <select id={`session-${r.role}`} className={input} value={r.hours} disabled={save.isPending} onChange={(e) => save.mutate({ role: r.role, hours: Number(e.target.value) })}>
              {Array.from({ length: 24 }, (_, i) => i + 1).map((h) => (
                <option key={h} value={h}>
                  {tn("ops.hours", h)}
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
