// Admin > Access review (#289; decision 0003 #10). Every 90 days the owner goes
// through every grant in force and keeps or removes each one. The canister
// allows only the owner and refuses removing their own access.
import { AccessMode } from "../bindings/organization/enums";
import { PersonLabel, usePeopleNames, type PersonName } from "../people/names";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { AccessReviewRecordView, AccessReviewView } from "../bindings/organization/organization";
import { dateLocale, useT } from "../i18n";

const day = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleDateString(dateLocale(), { year: "numeric", month: "short", day: "numeric" });

export type ReviewActions = {
  finish: (remove: bigint[]) => Promise<AccessReviewRecordView>;
  /** Clears someone's authenticator after a lost phone (#288). */
  resetCodes?: (principal: string) => Promise<unknown>;
};

export function AccessReviewScreen({
  data,
  now,
  actions,
  onDone,
  names = new Map(),
}: {
  data: AccessReviewView;
  now: bigint;
  actions: ReviewActions;
  onDone: () => void;
  /** Names and emails for sign-in IDs the directory knows (#366). */
  names?: Map<string, PersonName>;
}) {
  const { t } = useT();
  const [remove, setRemove] = useState<Set<bigint>>(new Set());
  const [saved, setSaved] = useState<AccessReviewRecordView | undefined>();
  const finish = useMutation({
    mutationFn: () => actions.finish([...remove]),
    onSuccess: (r) => {
      setSaved(r);
      setRemove(new Set());
      onDone();
    },
  });
  const [resetDone, setResetDone] = useState<string | undefined>();
  const reset = useMutation({
    mutationFn: (principal: string) => actions.resetCodes!(principal),
    onSuccess: (_, principal) => setResetDone(principal),
  });
  const toggle = (id: bigint, on: boolean) =>
    setRemove((s) => {
      const next = new Set(s);
      if (on) next.add(id);
      else next.delete(id);
      return next;
    });
  const overdue = data.due_ns <= now;
  return (
    <div>
      <h1 className="mb-2 text-2xl font-semibold">{t("review.title")}</h1>
      <p>{t("review.intro")}</p>
      <p role={overdue ? "status" : undefined}>{overdue ? t("review.overdue", { date: day(data.due_ns) }) : t("review.dueOn", { date: day(data.due_ns) })}</p>
      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>{t("review.colPerson")}</th>
              <th>{t("review.colRole")}</th>
              <th>{t("review.colPlace")}</th>
              <th>{t("review.colSince")}</th>
              <th>{t("review.colGivenBy")}</th>
              <th>{t("review.colLastActive")}</th>
              <th>{t("review.colDecision")}</th>
            </tr>
          </thead>
          <tbody>
            {data.grants.map((g) => (
              <tr key={g.grant_id.toString()}>
                <td>{g.person_name ? <span title={g.principal}>{g.person_name}</span> : <PersonLabel principal={g.principal} names={names} />}</td>
                {/* Operate or oversee tells two grants for one person and place apart (#519). */}
                <td>
                  {g.role_name} · {g.mode === AccessMode.Operate ? t("admin.operate") : t("admin.oversee")}
                </td>
                <td>{g.node_name}</td>
                <td>
                  {day(g.valid_from_ns)}
                  {g.valid_to_ns !== undefined && <> ({t("review.until", { date: day(g.valid_to_ns) })})</>}
                </td>
                <td>{g.granted_by ? <PersonLabel principal={g.granted_by} names={names} /> : null}</td>
                <td>{g.last_active_ns !== undefined ? day(g.last_active_ns) : t("review.never")}</td>
                <td>
                  {g.removable ? (
                    <label>
                      <input type="checkbox" checked={remove.has(g.grant_id)} onChange={(e) => toggle(g.grant_id, e.target.checked)} /> {t("review.remove")}
                    </label>
                  ) : (
                    t("review.yours")
                  )}
                  {g.removable && actions.resetCodes && (
                    <button type="button" className="ml-2 text-xs underline" disabled={reset.isPending} onClick={() => reset.mutate(g.principal)}>
                      {resetDone === g.principal ? t("review.codesReset") : t("review.resetCodes")}
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p>
        <button type="button" disabled={finish.isPending} onClick={() => finish.mutate()}>
          {finish.isPending ? t("review.saving") : remove.size > 0 ? t("review.finishRemoving", { n: remove.size }) : t("review.finish")}
        </button>
      </p>
      {finish.isError && <p role="alert">{(finish.error as Error).message}</p>}
      {reset.isError && <p role="alert">{(reset.error as Error).message}</p>}
      {saved && <p role="status">{t("review.saved", { kept: saved.kept, removed: saved.removed })}</p>}
      <h2>{t("review.history")}</h2>
      {data.history.length === 0 ? (
        <p>{t("review.none")}</p>
      ) : (
        <ul>
          {data.history.map((h) => (
            <li key={h.completed_at_ns.toString()}>{t("review.historyRow", { date: day(h.completed_at_ns), kept: h.kept, removed: h.removed })}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** The access review with its data: the owner only; the canister checks. */
export function AccessReviewPage() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const { t } = useT();
  const key = ["access_review", principal];
  const [now] = useState(() => BigInt(Date.now()) * 1_000_000n);
  const data = useQuery({ queryKey: key, queryFn: async () => ok(await api!.access_review()), enabled: !!api });
  const names = usePeopleNames();
  if (data.isPending) return <p>{t("review.loading")}</p>;
  if (data.isError) return <p role="alert">{(data.error as Error).message}</p>;
  const actions: ReviewActions = {
    finish: async (remove) => ok(await api!.finish_access_review(BigUint64Array.from(remove))),
    resetCodes: async (who) => ok(await api!.reset_codes(who)),
  };
  return <AccessReviewScreen data={data.data} now={now} actions={actions} names={names} onDone={() => void qc.invalidateQueries({ queryKey: key })} />;
}
