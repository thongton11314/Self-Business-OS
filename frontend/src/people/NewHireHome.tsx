// What a new hire sees on their phone before day one (board 92, #592): their
// start, their manager, a progress bar, their own items first, what the
// manager is getting ready, and when the full app opens. Nothing about other
// people and no pay.
import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { HrTaskView, MyEmailView, MyOnboardingView } from "../bindings/organization/organization";
import { dateLocale, useT } from "../i18n";
import { FIELD, PRIMARY, SECONDARY } from "../ui/controls";
import { StatusChip } from "../ui/StatusChip";
import { EMAIL_KEY } from "../security/EmailConfirm";
import { MyHrDocsScreen, type MyDocsApi } from "./HrDocs";

export type NewHireApi = Pick<Api, "send_email_confirmation"> & Partial<MyDocsApi>;

const settled = (x: HrTaskView) => x.done || !!x.skip_reason;

/** The start date as a short local date, such as "Mon, Dec 21". */
function day(date: string): string {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y, m - 1, d).toLocaleDateString(dateLocale(), { weekday: "short", month: "short", day: "numeric" });
}

const when = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

function Row({ title, detail, children }: { title: string; detail?: string; children?: React.ReactNode }) {
  return (
    <li className="flex items-center justify-between gap-3 py-2">
      <div className="min-w-0">
        <p className="font-medium">{title}</p>
        {detail && <p className="text-sm text-slate-600 dark:text-slate-400">{detail}</p>}
      </div>
      <div className="shrink-0">{children}</div>
    </li>
  );
}

/** Confirm your email: the address with Resend, or a field when there is none. */
function EmailRow({ api, status }: { api?: NewHireApi; status?: MyEmailView }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [address, setAddress] = useState(status?.pending ?? status?.work_email ?? "");
  const send = useMutation({
    mutationFn: async (to: string) => ok(await api!.send_email_confirmation(to.trim(), window.location.origin)),
    onSuccess: () => void qc.invalidateQueries({ queryKey: EMAIL_KEY }),
  });
  if (!status) return null;
  if (status.confirmed)
    return (
      <Row title={t("newHire.email")} detail={status.confirmed}>
        <StatusChip tone="good">{t("newHire.done")}</StatusChip>
      </Row>
    );
  const sentTo = status.pending;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    send.mutate(address);
  };
  return (
    <li className="py-2">
      {sentTo ? (
        <Row title={t("newHire.email")} detail={t("newHire.emailSent", { address: sentTo })}>
          <button type="button" className={SECONDARY} disabled={!api || send.isPending} onClick={() => send.mutate(sentTo)}>
            {t("newHire.resend")}
          </button>
        </Row>
      ) : (
        <form onSubmit={submit} className="space-y-1">
          <p className="font-medium">{t("newHire.email")}</p>
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-1 flex-col text-sm">
              <span className="text-slate-600 dark:text-slate-400">{t("emailConfirm.address")}</span>
              <input type="email" required className={FIELD} value={address} onChange={(e) => setAddress(e.target.value)} />
            </label>
            <button type="submit" className={PRIMARY} disabled={!api || send.isPending || !address.trim()}>
              {t("emailConfirm.send")}
            </button>
          </div>
        </form>
      )}
      {send.isSuccess && (
        <p role="status" className="text-sm text-teal-700 dark:text-teal-400">
          {t("newHire.linkSent")}
        </p>
      )}
      {send.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {send.error.message}
        </p>
      )}
    </li>
  );
}

export function OnboardingScreen({
  data,
  onTick,
  busy,
  api,
  email,
}: {
  data: MyOnboardingView;
  onTick: (t: HrTaskView, done: boolean) => void;
  busy?: boolean;
  api?: NewHireApi;
  email?: MyEmailView;
}) {
  const { t } = useT();
  const mine = data.tasks.filter((x) => x.by_new_hire);
  const others = data.tasks.filter((x) => !x.by_new_hire);
  const emailOpen = !!email && !email.confirmed;
  const total = data.tasks.length + (email ? 1 : 0) + 1;
  const done = data.tasks.filter(settled).length + (email?.confirmed ? 1 : 0) + 1;
  const forYou = mine.filter((x) => !settled(x) && !x.submitted).length + (emailOpen ? 1 : 0);
  const pct = Math.round((done / total) * 100);
  const manager = data.manager;
  const lead = data.job_title ? t("newHire.startsAs", { date: day(data.start_date), title: data.job_title }) : t("newHire.starts", { date: day(data.start_date) });
  return (
    <main className="mx-auto max-w-xl space-y-5 p-4 sm:p-6">
      <header>
        <p className="text-sm text-slate-500 dark:text-slate-400">
          {data.company} · {data.place}
        </p>
        <h1 className="mt-1 text-2xl font-semibold">{t("hire.welcome", { name: data.display_name })}</h1>
        <p className="mt-1">
          {lead}
          {manager ? ` ${t("newHire.manager", { name: manager })}` : ""}
        </p>
      </header>

      <section aria-label={t("newHire.progress")}>
        <div className="flex justify-between text-sm">
          <span className="font-medium">{t("newHire.gettingReady")}</span>
          <span className="text-slate-600 dark:text-slate-400">{forYou > 0 ? t("newHire.forYouCount", { n: forYou }) : t("newHire.allYours")}</span>
        </div>
        <div role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct} aria-label={t("newHire.progress")} className="mt-1 h-2 rounded-full bg-slate-200 dark:bg-slate-800">
          <div className="h-2 rounded-full bg-teal-600" style={{ width: `${pct}%` }} />
        </div>
      </section>

      <section>
        <h2 className="text-lg font-semibold">{t("hire.forYou")}</h2>
        <ul className="divide-y divide-slate-200 dark:divide-slate-800">
          <Row title={t("newHire.signedIn")} detail={data.signed_in_at_ns ? t("newHire.signedInAt", { when: when(data.signed_in_at_ns) }) : undefined}>
            <StatusChip tone="good">{t("newHire.done")}</StatusChip>
          </Row>
          <EmailRow api={api} status={email} />
          {mine.map((x) => (
            <Row key={String(x.id)} title={x.item} detail={x.due_date && !settled(x) ? t("newHire.due", { date: day(x.due_date) }) : undefined}>
              {x.skip_reason ? (
                <StatusChip>{t("newHire.notNeeded")}</StatusChip>
              ) : x.done ? (
                <StatusChip tone="good">{t("newHire.done")}</StatusChip>
              ) : x.submitted ? (
                <span className="flex items-center gap-2">
                  <StatusChip tone="wait">{t("newHire.withHr")}</StatusChip>
                  <button type="button" className={SECONDARY} disabled={busy} onClick={() => onTick(x, false)} aria-label={t("newHire.undoItem", { item: x.item })}>
                    {t("newHire.undo")}
                  </button>
                </span>
              ) : (
                <button type="button" className={PRIMARY} disabled={busy} onClick={() => onTick(x, true)} aria-label={t("newHire.markItem", { item: x.item })}>
                  {t("newHire.markDone")}
                </button>
              )}
            </Row>
          ))}
        </ul>
        <p className="mt-1 text-xs text-slate-500">{t("hire.forYouHelp")}</p>
      </section>

      {api?.my_hr_docs && api.sign_hr_doc && api.signed_hr_doc_pdf && <MyHrDocsScreen api={api as MyDocsApi} phone />}

      {others.length > 0 && (
        <section>
          <h2 className="text-lg font-semibold">{manager ? t("newHire.managerReady", { name: manager }) : t("hire.managerReady")}</h2>
          <ul className="divide-y divide-slate-200 dark:divide-slate-800">
            {others.map((x) => (
              <Row key={String(x.id)} title={x.item}>
                {x.skip_reason ? (
                  <StatusChip>{t("newHire.notNeeded")}</StatusChip>
                ) : x.done ? (
                  <StatusChip tone="good">{t("newHire.ready")}</StatusChip>
                ) : (
                  <StatusChip tone="wait">{t("newHire.notStarted")}</StatusChip>
                )}
              </Row>
            ))}
          </ul>
        </section>
      )}

      <section>
        <h2 className="text-lg font-semibold">{t("newHire.firstDay")}</h2>
        <p className="text-sm">{t("newHire.opens", { when: when(data.starts_at_ns) })}</p>
      </section>

      <p className="border-t border-slate-200 pt-3 text-xs text-slate-500 dark:border-slate-800">{t("newHire.payNote")}</p>
    </main>
  );
}

/** Shown instead of "no access" to someone whose access starts later. */
export function OnboardingGate({ fallback }: { fallback: React.ReactNode }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["my_onboarding", String(principal ?? "")];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.my_onboarding()), retry: false });
  const email = useQuery({ queryKey: EMAIL_KEY, enabled: !!api && !!q.data, queryFn: async () => ok(await api!.my_email_status()), retry: false });
  const tick = useMutation({
    mutationFn: async ({ t, done }: { t: HrTaskView; done: boolean }) => ok(await api!.set_hr_task(t.id, done)),
    onSettled: () => qc.invalidateQueries({ queryKey: key }),
  });
  if (q.isPending) return null;
  if (!q.data) return <>{fallback}</>;
  return <OnboardingScreen data={q.data} api={api ?? undefined} email={email.data} busy={tick.isPending} onTick={(t, done) => tick.mutate({ t, done })} />;
}
