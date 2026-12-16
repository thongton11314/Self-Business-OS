// Home > Oversight > Reviews (#317; decision 0035, mockup board 36). Each
// location is reviewed monthly or quarterly against the owner's checklist.
// System checks work out their own result; an overseer of the location ticks
// the rest, adds notes and signs off, which locks the review. The canister
// opens the reviews, runs the checks and decides who may review.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { ReviewCheckKind, ReviewFrequency, type ReviewSummaryView, type ReviewTemplateView, type ReviewView } from "../bindings/organization/organization";
import { button, input, primary } from "../books/style";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { periodLabel } from "../tasks/reviewReminders";

const day = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });
const dayNs = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });

export type ReviewActions = {
  tick: (id: bigint, position: number, done: boolean, note: string) => Promise<unknown>;
  notes: (id: bigint, notes: string) => Promise<unknown>;
  signOff: (id: bigint) => Promise<unknown>;
};

/** One review's checklist, notes and sign-off. */
export function ReviewCard({ review, actions, onCorrection }: { review: ReviewView; actions: ReviewActions; onCorrection: () => void }) {
  const { t } = useT();
  const [notes, setNotes] = useState(review.notes);
  const [error, setError] = useState("");
  const run = (p: Promise<unknown>) =>
    p.then(
      () => setError(""),
      (e: unknown) => setError(e instanceof Error ? e.message : String(e)),
    );
  const left = review.items.filter((i) => i.kind === ReviewCheckKind.Manual && !i.done).length;
  return (
    <section className="space-y-3 rounded-xl border border-slate-200 p-4 dark:border-slate-700">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <h2 className="text-lg font-semibold">{t("rev.heading", { place: review.unit_name, period: review.period })}</h2>
        <span className="text-sm text-slate-600 dark:text-slate-400">
          {review.signed && review.signed_at_ns !== undefined ? t("rev.signedOn", { date: dayNs(review.signed_at_ns) }) : t("rev.dueOn", { date: day(review.due_date) })}
        </span>
      </div>
      <ul className="space-y-2">
        {review.items.map((i) => {
          const system = i.kind !== ReviewCheckKind.Manual;
          return (
            <li key={i.position} className="flex items-start gap-3 rounded-lg border border-slate-200 p-3 dark:border-slate-700">
              <input
                type="checkbox"
                className="mt-0.5 h-5 w-5"
                aria-label={i.label}
                checked={i.done}
                disabled={system || !review.can_review}
                onChange={(e) => void run(actions.tick(review.id, i.position, e.target.checked, i.detail))}
              />
              <span className="space-y-0.5">
                <span className="block text-sm font-semibold">{i.label}</span>
                <span className="block text-sm text-slate-700 dark:text-slate-300">{system ? t("rev.system", { detail: i.detail }) : i.detail || t("rev.reviewer")}</span>
              </span>
            </li>
          );
        })}
      </ul>
      <label className="flex flex-col gap-1 text-sm">
        {t("rev.notes")}
        <textarea
          className={`${input} h-20`}
          value={notes}
          disabled={!review.can_review}
          onChange={(e) => setNotes(e.target.value)}
          onBlur={() => notes !== review.notes && review.can_review && void run(actions.notes(review.id, notes))}
        />
      </label>
      {review.can_review ? (
        <div className="flex flex-wrap gap-2">
          <button type="button" className={primary} disabled={left > 0} onClick={() => void run(actions.signOff(review.id))}>
            {t("rev.signOff")}
          </button>
          <button type="button" className={button} onClick={onCorrection}>
            {t("rev.correction")}
          </button>
          {left > 0 ? <span className="self-center text-sm text-slate-600 dark:text-slate-400">{t("rev.left", { count: left })}</span> : null}
        </div>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      ) : null}
    </section>
  );
}

/** The period asked for in the address, such as "2026-08" or "2026-Q3". */
export function periodFromAddress(search: string = window.location.search): string | undefined {
  const p = new URLSearchParams(search).get("period");
  return p && /^\d{4}-(0[1-9]|1[0-2]|Q[1-4])$/.test(p) ? p : undefined;
}

/** "This period's reviews". */
export function ReviewList({ list, picked, onPick }: { list: ReviewSummaryView[]; picked?: bigint; onPick: (id: bigint) => void }) {
  const { t } = useT();
  return (
    <ul className="space-y-1">
      {list.map((r) => (
        <li key={String(r.id)}>
          <button
            type="button"
            aria-pressed={picked === r.id}
            className={`flex w-full justify-between gap-2 rounded-md px-2 py-1.5 text-left text-sm ${picked === r.id ? "bg-teal-50 dark:bg-teal-950" : ""}`}
            onClick={() => onPick(r.id)}
          >
            <span>{r.unit_name}</span>
            <span className={r.signed ? "font-semibold text-green-700 dark:text-green-400" : r.done === 0 ? "text-slate-600 dark:text-slate-400" : "font-semibold"}>
              {r.signed && r.signed_at_ns !== undefined ? t("rev.signedOn", { date: dayNs(r.signed_at_ns) }) : r.done === 0 ? t("rev.notStarted") : t("rev.progress", { done: r.done, total: r.total })}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

const SYSTEM: ReviewCheckKind[] = [ReviewCheckKind.Drawers, ReviewCheckKind.Receipts, ReviewCheckKind.Bank, ReviewCheckKind.Timesheets];
const KIND_LABEL: Record<ReviewCheckKind, MessageKey> = {
  [ReviewCheckKind.Drawers]: "rev.kindDrawers",
  [ReviewCheckKind.Receipts]: "rev.kindReceipts",
  [ReviewCheckKind.Bank]: "rev.kindBank",
  [ReviewCheckKind.Timesheets]: "rev.kindTimesheets",
  [ReviewCheckKind.Manual]: "rev.reviewerItem",
};

/** The owner's checklist editor. */
export function TemplateEditor({ template, onSave }: { template: ReviewTemplateView; onSave: (t: ReviewTemplateView) => Promise<unknown> }) {
  const { t } = useT();
  const [frequency, setFrequency] = useState(template.frequency);
  const [checks, setChecks] = useState(template.checks);
  const [added, setAdded] = useState("");
  const [error, setError] = useState("");
  const missing = SYSTEM.filter((k) => !checks.some((c) => c.kind === k));
  const label = (k: ReviewCheckKind) => t(KIND_LABEL[k]);
  return (
    <form
      className="space-y-2 rounded-xl border border-slate-200 p-4 dark:border-slate-700"
      onSubmit={(e) => {
        e.preventDefault();
        void onSave({ frequency, checks }).then(
          () => setError(""),
          (err: unknown) => setError(err instanceof Error ? err.message : String(err)),
        );
      }}
    >
      <h2 className="text-base font-semibold">{t("rev.checklist")}</h2>
      <label className="text-sm">
        {t("rev.howOften")}
        <select className={`${input} ml-2`} value={frequency} onChange={(e) => setFrequency(e.target.value as ReviewFrequency)}>
          <option value={ReviewFrequency.Monthly}>{t("rev.monthly")}</option>
          <option value={ReviewFrequency.Quarterly}>{t("rev.quarterly")}</option>
        </select>
      </label>
      <ul className="space-y-1">
        {checks.map((c, i) => (
          <li key={`${c.kind}-${i}`} className="flex items-center gap-2 text-sm">
            <span className="w-24 shrink-0 text-xs text-slate-600 dark:text-slate-400">{c.kind === ReviewCheckKind.Manual ? t("rev.reviewerItem") : t("rev.systemItem")}</span>
            <input
              className={`${input} min-w-0 flex-1`}
              aria-label={t("rev.itemLabel", { n: i + 1 })}
              value={c.label}
              onChange={(e) => setChecks(checks.map((x, j) => (j === i ? { ...x, label: e.target.value } : x)))}
            />
            <button type="button" className="text-xs underline" onClick={() => setChecks(checks.filter((_, j) => j !== i))}>
              {t("rev.removeItem")}
            </button>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap items-center gap-2">
        <input className={`${input} w-64`} aria-label={t("rev.newItem")} placeholder={t("rev.newItem")} value={added} onChange={(e) => setAdded(e.target.value)} />
        <button
          type="button"
          className={button}
          disabled={!added.trim()}
          onClick={() => {
            setChecks([...checks, { kind: ReviewCheckKind.Manual, label: added.trim() }]);
            setAdded("");
          }}
        >
          {t("rev.addItem")}
        </button>
        {missing.map((k) => (
          <button key={k} type="button" className={button} onClick={() => setChecks([...checks, { kind: k, label: label(k) }])}>
            {t("rev.addSystem", { name: label(k) })}
          </button>
        ))}
      </div>
      <button type="submit" className={primary} disabled={checks.length === 0}>
        {t("rev.saveChecklist")}
      </button>
      <p className="text-xs text-slate-600 dark:text-slate-400">{t("rev.checklistNote")}</p>
      {error ? (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      ) : null}
    </form>
  );
}

export function Reviews({ isOwner, onCorrection }: { isOwner: boolean; onCorrection: () => void }) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const [picked, setPicked] = useState<bigint | undefined>();
  const [editing, setEditing] = useState(false);
  // A late-review row in Tasks opens its period (#518): ?period=2026-08.
  const [period, setPeriod] = useState(() => periodFromAddress());
  const list = useQuery({ queryKey: ["reviews", principal, period], enabled: !!api, queryFn: async () => ok(await api!.reviews(period ?? null)) });
  const id = picked ?? list.data?.[0]?.id;
  const review = useQuery({ queryKey: ["review", principal, String(id)], enabled: !!api && id !== undefined, queryFn: async () => ok(await api!.review(id!)) });
  const template = useQuery({ queryKey: ["review_template", principal], enabled: !!api && isOwner && editing, queryFn: async () => ok(await api!.review_template()) });
  const changed = () => {
    void qc.invalidateQueries({ queryKey: ["reviews"] });
    void qc.invalidateQueries({ queryKey: ["review"] });
  };
  const tick = useMutation({ mutationFn: async (a: { id: bigint; p: number; done: boolean; note: string }) => ok(await api!.set_review_item(a.id, a.p, a.done, a.note)), onSuccess: changed });
  const notes = useMutation({ mutationFn: async (a: { id: bigint; notes: string }) => ok(await api!.set_review_notes(a.id, a.notes)), onSuccess: changed });
  const sign = useMutation({ mutationFn: async (rid: bigint) => ok(await api!.sign_off_review(rid)), onSuccess: changed });
  const save = useMutation({
    mutationFn: async (tpl: ReviewTemplateView) => ok(await api!.set_review_template(tpl)),
    onSuccess: () => {
      setEditing(false);
      void qc.invalidateQueries({ queryKey: ["review_template"] });
    },
  });
  const actions: ReviewActions = {
    tick: (rid, p, done, note) => tick.mutateAsync({ id: rid, p, done, note }),
    notes: (rid, n) => notes.mutateAsync({ id: rid, notes: n }),
    signOff: (rid) => sign.mutateAsync(rid),
  };
  return (
    <div className="flex flex-wrap items-start gap-4">
      <div className="min-w-0 flex-[3_1_36rem]">
        {review.data ? (
          <ReviewCard key={String(review.data.id)} review={review.data} actions={actions} onCorrection={onCorrection} />
        ) : (
          <p className="text-sm text-slate-600 dark:text-slate-400">{list.isSuccess && !list.data.length ? t("rev.none") : t("ov.loading")}</p>
        )}
      </div>
      <div className="min-w-[16rem] flex-1 space-y-3">
        <section className="space-y-2 rounded-xl border border-slate-200 p-4 dark:border-slate-700">
          <h2 className="text-base font-semibold">{period ? t("rev.periodHeading", { period: periodLabel(period) }) : t("rev.thisPeriod")}</h2>
          <ReviewList list={list.data ?? []} picked={id} onPick={setPicked} />
          {period ? (
            <button
              type="button"
              className="text-sm underline"
              onClick={() => {
                setPicked(undefined);
                setPeriod(undefined);
              }}
            >
              {t("rev.backToNow")}
            </button>
          ) : null}
          <p className="text-xs text-slate-600 dark:text-slate-400">{t("rev.how")}</p>
          {isOwner && !editing ? (
            <button type="button" className="text-sm font-semibold underline" onClick={() => setEditing(true)}>
              {t("rev.editChecklist")}
            </button>
          ) : null}
        </section>
        {isOwner && editing && template.data ? <TemplateEditor template={template.data} onSave={(tpl) => save.mutateAsync(tpl)} /> : null}
      </div>
    </div>
  );
}
