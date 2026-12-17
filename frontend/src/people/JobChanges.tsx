// Pay and job changes with a date they take effect (#589, board 96). Anyone
// who manages a person's place asks for a change on the person's page; HR
// approves pay inside the title's range and changes without pay, the owner
// pay outside it and anything back-dated. A manager sees "inside the range"
// or "outside", never the figures: pay is sealed in the browser with the
// company's HR key, and only HR's and the owner's browsers open it. On
// approval the approver's browser seals the person's record with the new pay;
// the canister writes it at local midnight on the date.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { ChangeBand, ChangeKindKey, ChangeStatus, PayTypeKey } from "../bindings/organization/enums";
import { type HistoryEventView, type JobChangeRequestView, type JobTitleView, type PersonView } from "../bindings/organization/organization";
import { shortDate, useT } from "../i18n";
import { Button, FIELD } from "../ui/controls";
import { StatusChip, type Tone } from "../ui/StatusChip";
import { payText, realVault, toCents, type Vault } from "./Sensitive";
import { hrIdentity, personIdentity } from "./keys";
import type { SensitiveFields } from "./vault";

export type ChangeApi = Pick<
  Api,
  | "job_change_band"
  | "request_job_change"
  | "decide_job_change"
  | "cancel_job_change"
  | "waiting_job_changes"
  | "person_job_changes"
  | "person_history"
  | "hr_key_version"
  | "person_sensitive"
  | "sensitive_public_key"
  | "sensitive_key"
>;
type T = ReturnType<typeof useT>["t"];

export const CHANGES_KEY = ["job_changes"];
const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const label = "text-xs font-medium text-slate-600 dark:text-slate-300";

/** Today in the browser, as YYYY-MM-DD. */
const todayIso = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
};

export function kindText(k: ChangeKindKey, t: T): string {
  switch (k) {
    case ChangeKindKey.Title:
      return t("chg.kind.title");
    case ChangeKindKey.PayType:
      return t("chg.kind.payType");
    case ChangeKindKey.Promotion:
      return t("chg.kind.promotion");
    default:
      return t("chg.kind.pay");
  }
}

export function statusChip(c: Pick<JobChangeRequestView, "status" | "needs_owner">, t: T): { text: string; tone: Tone } {
  switch (c.status) {
    case ChangeStatus.Approved:
      return { text: t("chg.status.approved"), tone: "good" };
    case ChangeStatus.Applied:
      return { text: t("chg.status.applied"), tone: "good" };
    case ChangeStatus.Rejected:
      return { text: t("chg.status.rejected"), tone: "bad" };
    case ChangeStatus.Cancelled:
      return { text: t("chg.status.cancelled"), tone: "neutral" };
    case ChangeStatus.Dropped:
      return { text: t("chg.status.dropped"), tone: "neutral" };
    default:
      return { text: c.needs_owner ? t("chg.status.owner") : t("chg.status.hr"), tone: "wait" };
  }
}

export function bandChip(b: ChangeBand, t: T): { text: string; tone: Tone } | undefined {
  if (b === ChangeBand.Inside) return { text: t("chg.band.inside"), tone: "good" };
  if (b === ChangeBand.Outside) return { text: t("chg.band.outside"), tone: "wait" };
  return undefined;
}

/** Who approves, in one line, for the form's "What happens". */
export function whoApproves(band: ChangeBand | undefined, backdated: boolean, t: T): string {
  if (backdated) return t("chg.who.backdated");
  if (band === ChangeBand.Outside) return t("chg.who.owner");
  return t("chg.who.hr");
}

/** Request a change on one of the person's current jobs. */
export function RequestChange({
  api,
  person,
  titles,
  vault = realVault,
  onDone,
}: {
  api: ChangeApi;
  person: Pick<PersonView, "id" | "display_name" | "jobs">;
  titles: JobTitleView[];
  vault?: Vault;
  onDone: () => void;
}) {
  const { t } = useT();
  const qc = useQueryClient();
  const jobs = person.jobs.filter((j) => j.current);
  const [jobId, setJobId] = useState(jobs[0] ? String(jobs[0].id) : "");
  const job = jobs.find((j) => String(j.id) === jobId);
  const [kind, setKind] = useState<ChangeKindKey>(ChangeKindKey.Pay);
  const [amount, setAmount] = useState("");
  const [title, setTitle] = useState("");
  const [payType, setPayType] = useState<PayTypeKey | "">("");
  const [date, setDate] = useState("");
  const [reason, setReason] = useState("");
  const wantsPay = kind === ChangeKindKey.Pay || kind === ChangeKindKey.PayType || (kind === ChangeKindKey.Promotion && amount.trim() !== "");
  const wantsTitle = kind === ChangeKindKey.Title || kind === ChangeKindKey.Promotion;
  const effectiveType = (payType || job?.pay_type) ?? PayTypeKey.Hourly;
  const cents = toCents(amount);
  const band = useQuery({
    queryKey: [...CHANGES_KEY, "band", jobId, title, payType, cents],
    enabled: !!job && wantsPay && cents !== undefined && cents > 0,
    queryFn: async () => ok(await api.job_change_band(job!.id, title ? BigInt(title) : null, payType || null, BigInt(cents!))),
    retry: false,
  });
  const backdated = date !== "" && date < todayIso();
  const send = useMutation({
    mutationFn: async () => {
      if (!job) throw new Error(t("chg.noJob"));
      let newPay;
      if (wantsPay) {
        if (cents === undefined || cents <= 0) throw new Error(t("chg.enterPay"));
        const version = ok(await api.hr_key_version(job.company_id));
        const fields: SensitiveFields = { pay_cents: cents, pay_per: effectiveType === PayTypeKey.Salary ? "year" : "hour" };
        const ciphertext = await vault.seal(api, hrIdentity(job.company_id, version), fields);
        newPay = { cents: BigInt(cents), hr_version: version, ciphertext };
      }
      return ok(
        await api.request_job_change({
          job_id: job.id,
          kind,
          effective_date: date,
          reason: reason.trim(),
          new_title_id: wantsTitle && title ? BigInt(title) : undefined,
          new_pay_type: kind === ChangeKindKey.PayType && payType ? payType : undefined,
          new_pay: newPay,
        }),
      );
    },
    onSuccess: onDone,
    onSettled: () => qc.invalidateQueries({ queryKey: CHANGES_KEY }),
  });
  const chip = band.data !== undefined ? bandChip(band.data, t) : undefined;
  const kinds: [ChangeKindKey, string][] = [
    [ChangeKindKey.Pay, t("chg.kind.pay")],
    [ChangeKindKey.Title, t("chg.kind.title")],
    [ChangeKindKey.PayType, t("chg.kind.payType")],
    [ChangeKindKey.Promotion, t("chg.kind.promotion")],
  ];
  return (
    <form
      aria-label={t("chg.requestFor", { name: person.display_name })}
      className={`${card} mt-4 space-y-3`}
      onSubmit={(e) => {
        e.preventDefault();
        send.mutate();
      }}
    >
      <h3 className="font-semibold">{t("chg.requestFor", { name: person.display_name })}</h3>
      {jobs.length > 1 && (
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("chg.job")}</span>
          <select className={FIELD} value={jobId} onChange={(e) => setJobId(e.target.value)}>
            {jobs.map((j) => (
              <option key={String(j.id)} value={String(j.id)}>
                {j.job_title ?? t("chg.noTitle")}
              </option>
            ))}
          </select>
        </label>
      )}
      <fieldset>
        <legend className={label}>{t("chg.what")}</legend>
        <div role="radiogroup" className="mt-1 flex flex-wrap gap-1">
          {kinds.map(([k, text]) => (
            <label key={k} className={`cursor-pointer rounded-md border px-3 py-1.5 text-sm ${kind === k ? "border-teal-600 bg-teal-50 dark:bg-teal-950" : "border-slate-300 dark:border-slate-700"}`}>
              <input type="radio" className="sr-only" name="chg-kind" checked={kind === k} onChange={() => setKind(k)} />
              {text}
            </label>
          ))}
        </div>
      </fieldset>
      <div className="flex flex-wrap items-end gap-2">
        {wantsTitle && (
          <label className="flex flex-col gap-1 text-sm">
            <span className={label}>{t("chg.newTitle")}</span>
            <select className={FIELD} required value={title} onChange={(e) => setTitle(e.target.value)}>
              <option value="">{t("chg.pickTitle")}</option>
              {titles
                .filter((x) => !x.archived && x.id !== undefined && x.id !== job?.job_title_id)
                .map((x) => (
                  <option key={String(x.id)} value={String(x.id)}>
                    {x.name}
                  </option>
                ))}
            </select>
          </label>
        )}
        {kind === ChangeKindKey.PayType && (
          <label className="flex flex-col gap-1 text-sm">
            <span className={label}>{t("chg.newPayType")}</span>
            <select className={FIELD} required value={payType} onChange={(e) => setPayType(e.target.value as PayTypeKey)}>
              <option value="">{t("chg.pickPayType")}</option>
              <option value={PayTypeKey.Hourly}>{t("people.pay.hourly")}</option>
              <option value={PayTypeKey.Salary}>{t("people.pay.salary")}</option>
            </select>
          </label>
        )}
        {kind !== ChangeKindKey.Title && (
          <label className="flex flex-col gap-1 text-sm">
            <span className={label}>{effectiveType === PayTypeKey.Salary ? t("chg.newPayYear") : t("chg.newPayHour")}</span>
            <input className={FIELD} inputMode="decimal" required={kind !== ChangeKindKey.Promotion} value={amount} onChange={(e) => setAmount(e.target.value)} autoComplete="off" />
          </label>
        )}
        {chip && <StatusChip tone={chip.tone}>{chip.text}</StatusChip>}
      </div>
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("chg.effective")}</span>
          <input type="date" className={FIELD} required value={date} onChange={(e) => setDate(e.target.value)} />
        </label>
        <label className="flex min-w-64 flex-1 flex-col gap-1 text-sm">
          <span className={label}>{t("chg.reason")}</span>
          <input className={FIELD} required maxLength={300} value={reason} onChange={(e) => setReason(e.target.value)} />
        </label>
      </div>
      <ul className="space-y-1 text-sm text-slate-700 dark:text-slate-300">
        <li>{whoApproves(wantsPay ? band.data : ChangeBand.Unchanged, backdated, t)}</li>
        <li>{t("chg.applies", { date: date ? shortDate(date) : t("chg.theDate") })}</li>
        <li>{t("chg.told", { name: person.display_name })}</li>
      </ul>
      <p className="text-xs text-slate-500">{t("chg.privacy")}</p>
      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={send.isPending || !job || !date || !reason.trim()}>
          {t("chg.send")}
        </Button>
        <Button onClick={onDone}>{t("chg.cancel")}</Button>
      </div>
      {send.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {send.error.message}
        </p>
      )}
    </form>
  );
}

/** Opens a change's sealed new pay with the HR key. */
async function openPay(api: ChangeApi, vault: Vault, c: JobChangeRequestView): Promise<SensitiveFields | undefined> {
  if (!c.pay_ciphertext || c.pay_hr_version === undefined) return undefined;
  const { vetKey } = await vault.key(api, { company: c.company_id, version: c.pay_hr_version });
  return await vault.open(vetKey as never, c.pay_ciphertext as Uint8Array);
}

/** The approver's browser: the person's record with the new pay, sealed twice, and {from, to} for the history. */
export async function sealApproval(api: ChangeApi, vault: Vault, c: JobChangeRequestView) {
  const next = await openPay(api, vault, c);
  if (!next) throw new Error("The new pay couldn't be opened with the HR key.");
  const rows = ok(await api.person_sensitive(c.person_id));
  const row = rows.find((r) => r.company_id === c.company_id);
  let current: SensitiveFields = {};
  if (row) {
    if (!row.hr_can_open) throw new Error("Your HR key can't open their private details.");
    const { vetKey } = await vault.key(api, { company: c.company_id, version: row.hr_version });
    current = await vault.open(vetKey as never, row.hr_ciphertext as Uint8Array);
  }
  const merged: SensitiveFields = { ...current, pay_cents: next.pay_cents, pay_per: next.pay_per };
  const version = ok(await api.hr_key_version(c.company_id));
  const [hr, own, history] = await Promise.all([
    vault.seal(api, hrIdentity(c.company_id, version), merged),
    vault.seal(api, personIdentity(c.person_id), merged),
    vault.seal(api, hrIdentity(c.company_id, version), { from: current.pay_cents ?? null, to: next.pay_cents, pay_per: next.pay_per } as never),
  ]);
  return { hr_version: version, hr_ciphertext: hr, self_ciphertext: own, base_ns: row?.updated_at_ns ?? 0n, history_ciphertext: history };
}

function ChangeRow({ api, c, vault }: { api: ChangeApi; c: JobChangeRequestView; vault: Vault }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [note, setNote] = useState("");
  const [back, setBack] = useState(false);
  const figures = useQuery({ queryKey: [...CHANGES_KEY, "pay", String(c.id)], enabled: !!c.pay_ciphertext, queryFn: () => openPay(api, vault, c), retry: false });
  const done = () => qc.invalidateQueries({ queryKey: CHANGES_KEY });
  const approve = useMutation({
    mutationFn: async () => ok(await api.decide_job_change(c.id, true, "", c.has_pay ? await sealApproval(api, vault, c) : null)),
    onSettled: done,
  });
  const reject = useMutation({ mutationFn: async () => ok(await api.decide_job_change(c.id, false, note.trim(), null)), onSettled: done });
  const cancel = useMutation({ mutationFn: async () => ok(await api.cancel_job_change(c.id)), onSettled: done });
  const chip = statusChip(c, t);
  const b = bandChip(c.band, t);
  const err = approve.error ?? reject.error ?? cancel.error;
  const what = [kindText(c.kind, t), c.new_title ? t("chg.toTitle", { title: c.new_title }) : undefined, figures.data ? t("chg.toPay", { pay: payText(figures.data) }) : undefined]
    .filter(Boolean)
    .join(" · ");
  return (
    <li className="py-2">
      <div className="flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <p className="font-medium">
            {c.person_name} · {what}
          </p>
          <p className="text-xs text-slate-600 dark:text-slate-400">
            {[t("chg.fromDate", { date: shortDate(c.effective_date) }), c.place, c.reason, t("chg.askedBy", { name: c.requested_by }), c.backdated ? t("chg.backdated") : undefined]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </div>
        {b && <StatusChip tone={b.tone}>{b.text}</StatusChip>}
        <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
        {c.can_decide && (
          <>
            <Button variant="primary" disabled={approve.isPending} onClick={() => approve.mutate()} aria-label={t("chg.approveFor", { name: c.person_name })}>
              {t("chg.approve")}
            </Button>
            <Button onClick={() => setBack((x) => !x)}>{t("chg.sendBack")}</Button>
          </>
        )}
        {c.can_cancel && !c.can_decide && (
          <Button disabled={cancel.isPending} onClick={() => cancel.mutate()} aria-label={t("chg.cancelFor", { name: c.person_name })}>
            {t("chg.cancelChange")}
          </Button>
        )}
      </div>
      {back && (
        <form
          className="mt-2 flex flex-wrap items-end gap-2"
          aria-label={t("chg.sendBackFor", { name: c.person_name })}
          onSubmit={(e) => {
            e.preventDefault();
            reject.mutate();
          }}
        >
          <label className="flex min-w-64 flex-1 flex-col gap-1 text-sm">
            <span className={label}>{t("chg.why")}</span>
            <input className={FIELD} required maxLength={300} value={note} onChange={(e) => setNote(e.target.value)} />
          </label>
          <Button type="submit" disabled={!note.trim() || reject.isPending}>
            {t("chg.sendBack")}
          </Button>
        </form>
      )}
      {err && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {err.message}
        </p>
      )}
    </li>
  );
}

/** People › Pay changes: what waits for approval or for its date. */
export function ChangesScreen({ api, vault = realVault }: { api: ChangeApi; vault?: Vault }) {
  const { t } = useT();
  const q = useQuery({ queryKey: [...CHANGES_KEY, "waiting"], queryFn: async () => ok(await api.waiting_job_changes()), retry: false });
  const rows = q.data ?? [];
  const waiting = rows.filter((c) => c.status === ChangeStatus.Waiting);
  const approved = rows.filter((c) => c.status === ChangeStatus.Approved);
  return (
    <div className="space-y-4">
      <h1 className="text-2xl font-semibold">{t("chg.title")}</h1>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("chg.intro")}</p>
      {q.error && <p role="alert">{q.error.message}</p>}
      <section className={card} aria-labelledby="chg-waiting">
        <h2 id="chg-waiting" className="font-semibold">
          {t("chg.waiting", { n: waiting.length })}
        </h2>
        {waiting.length === 0 ? (
          <p className="text-sm">{t("chg.noneWaiting")}</p>
        ) : (
          <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
            {waiting.map((c) => (
              <ChangeRow key={String(c.id)} api={api} c={c} vault={vault} />
            ))}
          </ul>
        )}
      </section>
      {approved.length > 0 && (
        <section className={card} aria-labelledby="chg-approved">
          <h2 id="chg-approved" className="font-semibold">
            {t("chg.approvedTitle")}
          </h2>
          <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
            {approved.map((c) => (
              <ChangeRow key={String(c.id)} api={api} c={c} vault={vault} />
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

export function ChangesPage() {
  const { api } = useAuth();
  if (!api) return null;
  return <ChangesScreen api={api} />;
}

/** Opens a pay change's sealed {from, to} in HR's browser. */
async function openHistory(api: ChangeApi, vault: Vault, company: bigint, e: HistoryEventView): Promise<string | undefined> {
  if (!e.history_ciphertext || e.hr_version === undefined) return undefined;
  const { vetKey } = await vault.key(api, { company, version: e.hr_version });
  const v = (await vault.open(vetKey as never, e.history_ciphertext as Uint8Array)) as unknown as { from: number | null; to: number; pay_per?: "hour" | "year" };
  const per = (c: number) => payText({ pay_cents: c, pay_per: v.pay_per });
  return v.from === null ? per(v.to) : `${per(v.from)} → ${per(v.to)}`;
}

/** The person's page: a dated history, and Request a change. */
export function PersonHistoryScreen({
  api,
  person,
  titles,
  canRequest,
  vault = realVault,
}: {
  api: ChangeApi;
  person: Pick<PersonView, "id" | "display_name" | "jobs">;
  titles: JobTitleView[];
  canRequest: boolean;
  vault?: Vault;
}) {
  const { t } = useT();
  const [asking, setAsking] = useState(false);
  const [figures, setFigures] = useState<Record<string, string>>({});
  const q = useQuery({ queryKey: [...CHANGES_KEY, "history", String(person.id)], queryFn: async () => ok(await api.person_history(person.id)), retry: false });
  const company = person.jobs.find((j) => j.current)?.company_id ?? person.jobs[0]?.company_id;
  const show = useMutation({
    mutationFn: async () => {
      const out: Record<string, string> = {};
      for (const e of q.data ?? []) {
        if (e.change_id === undefined || company === undefined) continue;
        const text = await openHistory(api, vault, company, e);
        if (text) out[String(e.change_id)] = text;
      }
      setFigures(out);
    },
  });
  const events = q.data ?? [];
  const sealedAny = events.some((e) => !!e.history_ciphertext);
  return (
    <section aria-labelledby={`history-${person.id}`} className={`${card} mt-4`}>
      <div className="flex flex-wrap items-center gap-2">
        <h3 id={`history-${person.id}`} className="flex-1 font-semibold">
          {t("chg.history")}
        </h3>
        {sealedAny && (
          <Button disabled={show.isPending} onClick={() => show.mutate()}>
            {t("chg.showFigures")}
          </Button>
        )}
        {canRequest && person.jobs.some((j) => j.current) && <Button onClick={() => setAsking((a) => !a)}>{t("chg.request")}</Button>}
      </div>
      {asking && <RequestChange api={api} person={person} titles={titles} vault={vault} onDone={() => setAsking(false)} />}
      {events.length === 0 ? (
        <p className="mt-1 text-sm text-slate-500">{t("chg.noHistory")}</p>
      ) : (
        <ol className="mt-2 space-y-2 text-sm">
          {events.map((e, i) => (
            <li key={i} className="flex gap-3">
              <span className="w-24 shrink-0 text-slate-500">{shortDate(e.date)}</span>
              <span>
                <span className="font-medium">{e.text}</span>
                {e.change_id !== undefined && figures[String(e.change_id)] && <span className="ml-1">{figures[String(e.change_id)]}</span>}
                {e.by && <span className="text-slate-500"> · {e.by}</span>}
              </span>
            </li>
          ))}
        </ol>
      )}
      {show.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {show.error.message}
        </p>
      )}
    </section>
  );
}

export function PersonHistory({ person, titles }: { person: PersonView; titles: JobTitleView[] }) {
  const { api } = useAuth();
  if (!api) return null;
  return <PersonHistoryScreen api={api} person={person} titles={titles} canRequest={person.can_manage} />;
}

/** Me: changes to your own job, without figures (open your private details for pay). */
export function MyChangesScreen({ api, person }: { api: Pick<Api, "person_job_changes">; person?: bigint }) {
  const { t } = useT();
  const q = useQuery({ queryKey: [...CHANGES_KEY, "mine", String(person)], enabled: person !== undefined, queryFn: async () => ok(await api.person_job_changes(person!)), retry: false });
  const rows = (q.data ?? []).filter((c) => c.status === ChangeStatus.Applied || c.status === ChangeStatus.Approved);
  if (rows.length === 0) return null;
  return (
    <section aria-labelledby="my-changes" className="mt-8">
      <h2 id="my-changes" className="text-lg font-semibold">
        {t("chg.mine")}
      </h2>
      <ul className="mt-1 divide-y divide-slate-100 text-sm dark:divide-slate-900">
        {rows.map((c) => {
          const chip = statusChip(c, t);
          return (
            <li key={String(c.id)} className="flex items-center justify-between gap-3 py-2">
              <span>
                <span className="font-medium">{[kindText(c.kind, t), c.new_title].filter(Boolean).join(": ")}</span>
                <span className="text-slate-500"> · {t("chg.fromDate", { date: shortDate(c.effective_date) })}</span>
              </span>
              <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
            </li>
          );
        })}
      </ul>
      <p className="mt-1 text-xs text-slate-500">{t("chg.mineHelp")}</p>
    </section>
  );
}

export function MyChanges() {
  const { api, principal } = useAuth();
  const profile = useQuery({ queryKey: ["my_profile", principal], enabled: !!api, queryFn: async () => ok(await api!.my_profile()) });
  if (!api) return null;
  return <MyChangesScreen api={api} person={profile.data?.person?.id} />;
}
