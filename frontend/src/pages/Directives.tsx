// Home > Oversight > Directives (#316; decision 0035, mockup board 36). An
// overseer sends someone under them a directive or a correction request with a
// due date; it lands in their Tasks and the Monday digest. They answer, the
// sender closes it. Late ones go to the person's manager after 3 days and to
// the owner after 7. The canister checks who may send to whom.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { DirectiveKind, DirectiveStatus, type DirectiveRecipientView, type DirectiveView, type NewDirectiveRequest } from "../bindings/organization/organization";
import { button, input, primary } from "../books/style";
import { dateLocale, useT } from "../i18n";

const short = (p: string) => p.slice(0, 11);
export const dueLabel = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(dateLocale(), { month: "short", day: "numeric" });

/** The status pill's words and colour. */
export function statusOf(d: DirectiveView, t: ReturnType<typeof useT>["t"]): [string, string] {
  if (d.status === DirectiveStatus.Closed) return [t("dir.closed"), "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300"];
  if (d.status === DirectiveStatus.Answered) return [d.can_close ? t("dir.answeredClose") : t("dir.answered"), "bg-teal-100 text-teal-900 dark:bg-teal-950 dark:text-teal-200"];
  if (d.days_late > 0) {
    const to = d.escalation > 0 && d.escalated_name ? t("dir.sentTo", { name: d.escalated_name }) : "";
    return [`${t("dir.late", { days: d.days_late })}${to}`, "bg-amber-100 text-amber-900 dark:bg-amber-950 dark:text-amber-200"];
  }
  return [t("dir.open"), "bg-blue-100 text-blue-900 dark:bg-blue-950 dark:text-blue-200"];
}

export type DirectiveActions = {
  send: (req: NewDirectiveRequest) => Promise<unknown>;
  answer: (id: bigint, text: string) => Promise<unknown>;
  close: (id: bigint) => Promise<unknown>;
};

function Row({ d, actions }: { d: DirectiveView; actions: DirectiveActions }) {
  const { t } = useT();
  const [reply, setReply] = useState("");
  const [label, tone] = statusOf(d, t);
  const to = `${d.recipient_name ?? short(d.recipient)} · ${d.node_name}`;
  const from = d.sender_name ?? short(d.sender);
  return (
    <li className="space-y-2 py-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 space-y-0.5">
          <p className="text-sm font-semibold">{d.can_answer ? t("dir.fromLine", { name: from, place: d.node_name }) : to}</p>
          <p className="text-sm">
            {d.kind === DirectiveKind.Correction ? `${t("dir.correction")}: ` : ""}
            {d.text}
          </p>
          {d.record ? <p className="text-xs text-slate-600 dark:text-slate-400">{t("dir.record", { record: d.record })}</p> : null}
          {d.answer ? <p className="text-sm text-slate-700 dark:text-slate-300">{t("dir.answerLine", { text: d.answer })}</p> : null}
        </div>
        <div className="flex shrink-0 flex-col items-end gap-1">
          <span className="text-sm">{t("dir.due", { date: dueLabel(d.due_date) })}</span>
          <span className={`rounded-full px-2 py-0.5 text-xs font-semibold ${tone}`}>{label}</span>
        </div>
      </div>
      {d.can_answer ? (
        <form
          className="flex flex-wrap gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            void actions.answer(d.id, reply).then(() => setReply(""));
          }}
        >
          <input
            className={`${input} min-w-0 flex-1`}
            aria-label={t("dir.answerFor", { text: d.text.slice(0, 40) })}
            value={reply}
            placeholder={t("dir.answerHint")}
            onChange={(e) => setReply(e.target.value)}
          />
          <button type="submit" className={button}>
            {reply.trim() ? t("dir.sendAnswer") : t("dir.markDone")}
          </button>
        </form>
      ) : null}
      {d.can_close ? (
        <button type="button" className={button} onClick={() => void actions.close(d.id)}>
          {t("dir.close")}
        </button>
      ) : null}
    </li>
  );
}

/** The list and, for overseers, the new-directive form. */
export function DirectivesScreen({ list, recipients, actions, today }: { list: DirectiveView[]; recipients: DirectiveRecipientView[]; actions: DirectiveActions; today: string }) {
  const { t } = useT();
  const [who, setWho] = useState("");
  const [kind, setKind] = useState<DirectiveKind>(DirectiveKind.Directive);
  const [record, setRecord] = useState("");
  const [text, setText] = useState("");
  const [due, setDue] = useState("");
  const [error, setError] = useState("");
  const open = list.filter((d) => d.status !== DirectiveStatus.Closed);
  const closed = list.filter((d) => d.status === DirectiveStatus.Closed);
  const key = (r: DirectiveRecipientView) => `${r.principal}|${r.node_id}`;
  const picked = recipients.find((r) => key(r) === who);
  const run = (p: Promise<unknown>) =>
    p.then(
      () => setError(""),
      (e: unknown) => setError(e instanceof Error ? e.message : String(e)),
    );
  const wrap = {
    send: (r: NewDirectiveRequest) => run(actions.send(r)),
    answer: (id: bigint, s: string) => run(actions.answer(id, s)),
    close: (id: bigint) => run(actions.close(id)),
  };
  return (
    <div className="flex flex-wrap items-start gap-4">
      <section className="min-w-0 flex-[3_1_36rem] rounded-xl border border-slate-200 p-4 dark:border-slate-700">
        <h2 className="text-lg font-semibold">{t("dir.openTitle")}</h2>
        {open.length === 0 ? <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">{t("dir.none")}</p> : null}
        <ul className="divide-y divide-slate-200 dark:divide-slate-800">
          {open.map((d) => (
            <Row key={String(d.id)} d={d} actions={wrap} />
          ))}
        </ul>
        <p className="mt-2 text-xs text-slate-600 dark:text-slate-400">{t("dir.rule")}</p>
        {closed.length ? (
          <details className="mt-3 text-sm">
            <summary className="cursor-pointer">{t("dir.closedCount", { count: closed.length })}</summary>
            <ul className="divide-y divide-slate-200 dark:divide-slate-800">
              {closed.map((d) => (
                <Row key={String(d.id)} d={d} actions={wrap} />
              ))}
            </ul>
          </details>
        ) : null}
        {error ? (
          <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
            {error}
          </p>
        ) : null}
      </section>
      {recipients.length ? (
        <form
          className="flex min-w-[18rem] flex-1 flex-col gap-2 rounded-xl border border-slate-200 p-4 dark:border-slate-700"
          onSubmit={(e) => {
            e.preventDefault();
            if (!picked) return;
            void wrap.send({ kind, recipient: picked.principal, node_id: picked.node_id, record: record.trim() ? record.trim() : undefined, text, due_date: due }).then(() => {
              setText("");
              setRecord("");
            });
          }}
        >
          <h2 className="text-base font-semibold">{t("dir.newTitle")}</h2>
          <label className="flex flex-col gap-1 text-sm">
            {t("dir.to")}
            <select className={input} value={who} onChange={(e) => setWho(e.target.value)}>
              <option value="">{t("dir.pick")}</option>
              {recipients.map((r) => (
                <option key={key(r)} value={key(r)}>
                  {`${r.name ?? short(r.principal)}, ${r.role} · ${r.node_name}`}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t("dir.kind")}
            <select className={input} value={kind} onChange={(e) => setKind(e.target.value as DirectiveKind)}>
              <option value={DirectiveKind.Directive}>{t("dir.kindDirective")}</option>
              <option value={DirectiveKind.Correction}>{t("dir.kindCorrection")}</option>
            </select>
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {kind === DirectiveKind.Correction ? t("dir.recordNeeded") : t("dir.recordOptional")}
            <input className={input} value={record} placeholder="expense_claim:12" onChange={(e) => setRecord(e.target.value)} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t("dir.what")}
            <textarea className={`${input} h-24`} value={text} onChange={(e) => setText(e.target.value)} />
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t("dir.dueLabel")}
            <input type="date" className={`${input} w-44`} min={today} value={due} onChange={(e) => setDue(e.target.value)} />
          </label>
          <button type="submit" className={primary} disabled={!picked || !text.trim() || !due || (kind === DirectiveKind.Correction && !record.trim())}>
            {t("dir.send")}
          </button>
          <p className="text-xs text-slate-600 dark:text-slate-400">{t("dir.formNote")}</p>
        </form>
      ) : null}
    </div>
  );
}

export function Directives() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const [today] = useState(() => new Date().toLocaleDateString("en-CA"));
  const list = useQuery({ queryKey: ["directives", principal], enabled: !!api, queryFn: async () => ok(await api!.directives()) });
  const recipients = useQuery({ queryKey: ["directive_recipients", principal], enabled: !!api, queryFn: async () => ok(await api!.directive_recipients()), retry: false });
  const changed = () => {
    void qc.invalidateQueries({ queryKey: ["directives"] });
    void qc.invalidateQueries({ queryKey: ["tasks"] });
  };
  const send = useMutation({ mutationFn: async (r: NewDirectiveRequest) => ok(await api!.send_directive(r)), onSuccess: changed });
  const answer = useMutation({ mutationFn: async (a: { id: bigint; text: string }) => ok(await api!.answer_directive(a.id, a.text)), onSuccess: changed });
  const close = useMutation({ mutationFn: async (id: bigint) => ok(await api!.close_directive(id)), onSuccess: changed });
  return (
    <DirectivesScreen
      list={list.data ?? []}
      recipients={recipients.data ?? []}
      today={today}
      actions={{ send: (r) => send.mutateAsync(r), answer: (id, text) => answer.mutateAsync({ id, text }), close: (id) => close.mutateAsync(id) }}
    />
  );
}
