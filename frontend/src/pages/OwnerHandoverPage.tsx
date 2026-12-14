// Admin > Owner (#326; board 38, decision 0038): hand the organization to
// someone who already has access. The owner starts, the new owner accepts, and
// the Owner role moves 72 hours later; either side can cancel until then. Both
// steps need a fresh authenticator code: the canister refuses with
// "code-required:" and the shell asks for one, then the person presses again.
import { Principal } from "@icp-sdk/core/principal";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HandoverKeepAs, HandoverStatus, RoleKey, type HandoverCandidate, type HandoverView } from "../bindings/organization/organization";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { EMAIL_KEY } from "../security/EmailConfirm";
import { useMe } from "../shell/data";

const when = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

/** "2 days 22 hours" until `ns`, from `now` (both in nanoseconds). */
export function timeLeft(ns: bigint, now: bigint): { days: number; hours: number } {
  const h = Math.max(0, Math.floor(Number((ns - now) / 3_600_000_000_000n)));
  return { days: Math.floor(h / 24), hours: h % 24 };
}

/** The refusal's words without the code prefix the shell reacts to. */
function message(e: unknown): string {
  const m = e instanceof Error ? e.message : String(e);
  return m.replace(/^code-(setup-)?required:\s*/, "");
}

export type HandoverActions = {
  start: (to: string, keepAs: HandoverKeepAs) => Promise<HandoverView>;
  accept: (id: bigint) => Promise<HandoverView>;
  cancel: (id: bigint) => Promise<HandoverView>;
};

const ENDED: Partial<Record<HandoverStatus, MessageKey>> = {
  [HandoverStatus.Done]: "owner.ended.done",
  [HandoverStatus.Cancelled]: "owner.ended.cancelled",
  [HandoverStatus.Declined]: "owner.ended.declined",
  [HandoverStatus.Expired]: "owner.ended.expired",
};

export function OwnerHandoverScreen({
  me,
  isOwner,
  handover,
  candidates,
  now,
  actions,
  emailConfirmed = true,
}: {
  me: string;
  isOwner: boolean;
  /** Whether the person looking has confirmed their email (decision 0042). */
  emailConfirmed?: boolean;
  handover?: HandoverView;
  candidates: HandoverCandidate[];
  now: bigint;
  actions: HandoverActions;
}) {
  const { t } = useT();
  const [to, setTo] = useState("");
  const [keepAs, setKeepAs] = useState<HandoverKeepAs>(HandoverKeepAs.Admin);
  const [error, setError] = useState<string>();
  const act = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onMutate: () => setError(undefined),
    onError: (e) => setError(message(e)),
  });
  const open = handover && (handover.status === HandoverStatus.Offered || handover.status === HandoverStatus.Accepted) ? handover : undefined;
  const iAmNew = open?.to.toText() === me;
  const steps = open
    ? [
        {
          done: true,
          title: t("owner.step.started", { when: when(open.started_at_ns) }),
          detail: open.keep_as === HandoverKeepAs.Admin ? t("owner.keep.admin.detail", { name: open.from_name }) : t("owner.keep.leave.detail", { name: open.from_name }),
        },
        open.accepted_at_ns !== undefined
          ? { done: true, title: t("owner.step.accepted", { name: open.to_name, when: when(open.accepted_at_ns) }), detail: t("owner.step.acceptedDetail") }
          : { done: false, now: true, title: t("owner.step.waitingAccept", { name: open.to_name }), detail: t("owner.step.offerEnds", { when: when(open.offer_ends_ns) }) },
        open.effective_at_ns !== undefined
          ? { done: false, now: true, title: t("owner.step.wait", timeLeft(open.effective_at_ns, now)), detail: t("owner.step.waitDetail", { when: when(open.effective_at_ns) }) }
          : { done: false, title: t("owner.step.waitLater"), detail: t("owner.step.waitLaterDetail") },
        { done: false, title: t("owner.step.becomes", { name: open.to_name }), detail: t("owner.step.becomesDetail") },
      ]
    : [];
  const endedKey = !open && handover ? ENDED[handover.status] : undefined;
  return (
    <section className="max-w-3xl">
      <h1 className="text-2xl font-semibold">{t("owner.title")}</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">{t("owner.help")}</p>
      {!emailConfirmed && (isOwner || open) && (
        <p role="note" className="mt-3 rounded-lg bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {t("owner.confirmEmailFirst")}{" "}
          <Link to="/me" className="font-semibold underline">
            {t("owner.confirmEmailLink")}
          </Link>
        </p>
      )}

      {open && (
        <div className="mt-6 rounded-xl border border-slate-200 p-5 dark:border-slate-800">
          <h2 className="text-lg font-semibold">{iAmNew ? t("owner.offerTitle", { name: open.from_name }) : t("owner.openTitle", { name: open.to_name })}</h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{iAmNew && open.status === HandoverStatus.Offered ? t("owner.offerLead") : t("owner.openLead")}</p>
          <ol className="mt-3">
            {steps.map((s, i) => (
              <li key={i} className="flex gap-3 border-b border-slate-200 py-3 last:border-0 dark:border-slate-800">
                <span
                  aria-hidden
                  className={`flex h-7 w-7 flex-none items-center justify-center rounded-full text-xs font-bold ${s.done ? "bg-teal-700 text-white" : s.now ? "bg-blue-100 text-blue-800 dark:bg-blue-950 dark:text-blue-300" : "bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-300"}`}
                >
                  {i + 1}
                </span>
                <span>
                  <span className="block text-sm font-semibold">{s.title}</span>
                  <span className="block text-sm text-slate-600 dark:text-slate-400">{s.detail}</span>
                </span>
              </li>
            ))}
          </ol>
          <div className="mt-3 flex flex-wrap gap-2">
            {iAmNew && open.status === HandoverStatus.Offered && (
              <button
                type="button"
                disabled={act.isPending}
                className="rounded-md bg-teal-700 px-4 py-2 font-semibold text-white disabled:opacity-50"
                onClick={() => act.mutate(() => actions.accept(open.id))}
              >
                {t("owner.accept")}
              </button>
            )}
            {(iAmNew || open.from.toText() === me) && (
              <button
                type="button"
                disabled={act.isPending}
                className="rounded-md border border-slate-300 px-4 py-2 font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
                onClick={() => act.mutate(() => actions.cancel(open.id))}
              >
                {iAmNew && open.status === HandoverStatus.Offered ? t("owner.decline") : t("owner.cancel")}
              </button>
            )}
          </div>
        </div>
      )}

      {endedKey && handover && (
        <p role="status" className="mt-6 rounded-lg bg-slate-50 p-3 text-sm dark:bg-slate-900">
          {t(endedKey, { name: handover.to_name })}
        </p>
      )}

      {isOwner && !open && (
        <form
          className="mt-6 flex flex-col gap-3 rounded-xl border border-slate-200 p-5 dark:border-slate-800"
          onSubmit={(e) => {
            e.preventDefault();
            if (to) act.mutate(() => actions.start(to, keepAs));
          }}
        >
          <h2 className="font-semibold">{t("owner.start")}</h2>
          <label className="flex flex-col gap-1 text-sm">
            {t("owner.newOwner")}
            <select required value={to} onChange={(e) => setTo(e.target.value)} className="rounded-md border border-slate-300 px-2 py-2 dark:border-slate-700 dark:bg-slate-900">
              <option value="">{t("owner.pick")}</option>
              {candidates.map((c) => (
                <option key={c.principal.toText()} value={c.principal.toText()}>
                  {(c.email ? `${c.name} · ${c.email}` : c.name) + (c.email_confirmed ? "" : ` · ${t("owner.notConfirmed")}`)}
                </option>
              ))}
            </select>
          </label>
          <label className="flex flex-col gap-1 text-sm">
            {t("owner.youAfter")}
            <select value={keepAs} onChange={(e) => setKeepAs(e.target.value as HandoverKeepAs)} className="rounded-md border border-slate-300 px-2 py-2 dark:border-slate-700 dark:bg-slate-900">
              <option value={HandoverKeepAs.Admin}>{t("owner.keep.admin")}</option>
              <option value={HandoverKeepAs.Leave}>{t("owner.keep.leave")}</option>
            </select>
          </label>
          <p className="text-xs text-slate-500">{t("owner.needsConfirmed")}</p>
          <p className="text-xs text-slate-500">{t("owner.separate")}</p>
          <button type="submit" disabled={!to || act.isPending} className="self-start rounded-md bg-teal-700 px-4 py-2 font-semibold text-white disabled:opacity-50">
            {t("owner.startButton")}
          </button>
        </form>
      )}

      {!isOwner && !handover && <p className="mt-6 text-sm text-slate-600 dark:text-slate-400">{t("owner.notOwner")}</p>}
      {error && (
        <p role="alert" className="mt-3 text-sm text-amber-800 dark:text-amber-300">
          {error}
        </p>
      )}

      <div className="mt-6 rounded-xl border border-slate-200 p-5 text-sm dark:border-slate-800">
        <h2 className="font-semibold">{t("owner.whyTitle")}</h2>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t("owner.why")}</p>
      </div>
    </section>
  );
}

export function OwnerHandoverPage() {
  const { api, principal } = useAuth();
  const me = useMe();
  const qc = useQueryClient();
  const { t } = useT();
  const isOwner = (me.data?.grants ?? []).some((g) => g.role === RoleKey.Owner);
  const handover = useQuery({ queryKey: ["handover", principal], enabled: !!api, queryFn: async () => ok(await api!.ownership_handover()) });
  const candidates = useQuery({ queryKey: ["handover-candidates", principal], enabled: !!api && isOwner, queryFn: async () => ok(await api!.handover_candidates()) });
  const email = useQuery({ queryKey: EMAIL_KEY, enabled: !!api, queryFn: async () => ok(await api!.my_email_status()), retry: false });
  const after = async <T,>(p: Promise<T>) => {
    const r = await p;
    await qc.invalidateQueries({ queryKey: ["handover"] });
    return r;
  };
  if (me.isPending || handover.isPending) return <p>{t("owner.loading")}</p>;
  return (
    <OwnerHandoverScreen
      me={principal ?? ""}
      isOwner={isOwner}
      emailConfirmed={!email.data || !!email.data.confirmed}
      handover={handover.data ?? undefined}
      candidates={candidates.data ?? []}
      now={BigInt(Date.now()) * 1_000_000n}
      actions={{
        start: (to, keepAs) => after((async () => ok(await api!.start_ownership_handover(Principal.fromText(to), keepAs)))()),
        accept: (id) => after((async () => ok(await api!.accept_ownership_handover(id)))()),
        cancel: (id) => after((async () => ok(await api!.cancel_ownership_handover(id)))()),
      }}
    />
  );
}
