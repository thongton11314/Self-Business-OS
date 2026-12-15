// Admin > Owner (#326; board 38, decision 0038): hand the organization to
// someone who already has access. The owner starts, the new owner accepts, and
// the Owner role moves 72 hours later; either side can cancel until then. Both
// steps need a fresh authenticator code: the canister refuses with
// "code-required:" and the shell asks for one, then the person presses again.
//
// Several owners (decision 0050): the owner can stay on as Owner, so the new
// person becomes a co-owner after 24 hours. The owners panel lists owners and
// admins: an owner removes another owner or steps down after 24 hours (any
// other owner can cancel), and an admin steps down at once; the last owner and
// the last admin can't leave.
import { Principal } from "@icp-sdk/core/principal";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { HandoverKeepAs, HandoverStatus, RoleKey, type HandoverCandidate, type HandoverView, type OwnerRemovalView, type OwnersView } from "../bindings/organization/organization";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { EMAIL_KEY } from "../security/EmailConfirm";
import { useMe, useOwners } from "../shell/data";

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

/** What the owner keeps: a handover's choice, or "co" to stay on as Owner. */
export type KeepChoice = HandoverKeepAs | "co";

export type HandoverActions = {
  start: (to: string, keepAs: HandoverKeepAs) => Promise<HandoverView>;
  offerCoOwner?: (to: string) => Promise<HandoverView>;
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
  actingAdmin = false,
}: {
  me: string;
  isOwner: boolean;
  /** Admins add co-owners (0051); an owner does only while there is no Admin. */
  actingAdmin?: boolean;
  /** Whether the person looking has confirmed their email (decision 0042). */
  emailConfirmed?: boolean;
  handover?: HandoverView;
  candidates: HandoverCandidate[];
  now: bigint;
  actions: HandoverActions;
}) {
  const { t } = useT();
  const [to, setTo] = useState("");
  const [keepAs, setKeepAs] = useState<KeepChoice>(isOwner ? HandoverKeepAs.Admin : "co");
  const canCoOwner = actingAdmin && !!actions.offerCoOwner;
  const [error, setError] = useState<string>();
  const act = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onMutate: () => setError(undefined),
    onError: (e) => setError(message(e)),
  });
  const open = handover && (handover.status === HandoverStatus.Offered || handover.status === HandoverStatus.Accepted) ? handover : undefined;
  const iAmNew = open?.to.toText() === me;
  const co = !!open?.co_owner;
  const steps = open
    ? [
        {
          done: true,
          title: t("owner.step.started", { when: when(open.started_at_ns) }),
          detail: co
            ? t("owner.keep.owner.detail", { name: open.from_name })
            : open.keep_as === HandoverKeepAs.Admin
              ? t("owner.keep.admin.detail", { name: open.from_name })
              : t("owner.keep.leave.detail", { name: open.from_name }),
        },
        open.accepted_at_ns !== undefined
          ? { done: true, title: t("owner.step.accepted", { name: open.to_name, when: when(open.accepted_at_ns) }), detail: t("owner.step.acceptedDetail") }
          : { done: false, now: true, title: t("owner.step.waitingAccept", { name: open.to_name }), detail: t("owner.step.offerEnds", { when: when(open.offer_ends_ns) }) },
        open.effective_at_ns !== undefined
          ? {
              done: false,
              now: true,
              title: t(co ? "owner.step.waitCo" : "owner.step.wait", timeLeft(open.effective_at_ns, now)),
              detail: t("owner.step.waitDetail", { when: when(open.effective_at_ns) }),
            }
          : { done: false, title: t(co ? "owner.step.waitLaterCo" : "owner.step.waitLater"), detail: t("owner.step.waitLaterDetail") },
        { done: false, title: t(co ? "owner.step.becomesCo" : "owner.step.becomes", { name: open.to_name }), detail: t("owner.step.becomesDetail") },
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
          <h2 className="text-lg font-semibold">
            {iAmNew ? t(co ? "owner.offerTitleCo" : "owner.offerTitle", { name: open.from_name }) : t(co ? "owner.openTitleCo" : "owner.openTitle", { name: open.to_name })}
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{iAmNew && open.status === HandoverStatus.Offered ? t(co ? "owner.offerLeadCo" : "owner.offerLead") : t("owner.openLead")}</p>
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
            {(iAmNew || open.from.toText() === me || isOwner || actingAdmin) && (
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
          {t(handover.co_owner && handover.status === HandoverStatus.Done ? "owner.ended.doneCo" : endedKey, { name: handover.to_name })}
        </p>
      )}

      {(isOwner || canCoOwner) && !open && (
        <form
          className="mt-6 flex flex-col gap-3 rounded-xl border border-slate-200 p-5 dark:border-slate-800"
          onSubmit={(e) => {
            e.preventDefault();
            if (!to) return;
            if (keepAs === "co") {
              if (actions.offerCoOwner) act.mutate(() => actions.offerCoOwner!(to));
            } else act.mutate(() => actions.start(to, keepAs));
          }}
        >
          <h2 className="font-semibold">{isOwner ? t("owner.start") : t("owner.startCo")}</h2>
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
          {isOwner && (
            <label className="flex flex-col gap-1 text-sm">
              {t("owner.youAfter")}
              <select value={keepAs} onChange={(e) => setKeepAs(e.target.value as KeepChoice)} className="rounded-md border border-slate-300 px-2 py-2 dark:border-slate-700 dark:bg-slate-900">
                <option value={HandoverKeepAs.Admin}>{t("owner.keep.admin")}</option>
                <option value={HandoverKeepAs.Leave}>{t("owner.keep.leave")}</option>
                {canCoOwner && <option value="co">{t("owner.keep.owner")}</option>}
              </select>
            </label>
          )}
          <p className="text-xs text-slate-500">{t("owner.needsConfirmed")}</p>
          <p className="text-xs text-slate-500">{t("owner.separate")}</p>
          <button type="submit" disabled={!to || act.isPending} className="self-start rounded-md bg-teal-700 px-4 py-2 font-semibold text-white disabled:opacity-50">
            {keepAs === "co" ? t("owner.startButtonCo") : t("owner.startButton")}
          </button>
        </form>
      )}

      {!isOwner && !canCoOwner && !handover && <p className="mt-6 text-sm text-slate-600 dark:text-slate-400">{t("owner.notOwner")}</p>}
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

export type OwnersActions = {
  remove: (target: string, thenRole: HandoverKeepAs) => Promise<OwnerRemovalView>;
  removeAdmin?: (target: string) => Promise<OwnerRemovalView>;
  cancelRemoval: (id: bigint) => Promise<OwnerRemovalView>;
  stepDownAdmin: () => Promise<number>;
};

/**
 * Owners and admins, with removal, step-down and cancel (decisions 0050, 0051).
 * Admins remove owners and other Admins; an owner steps down themselves. While
 * there is no Admin, owners act as Admins.
 */
/** Admins act as Admins; owners do only while there is no Admin (0051). */
export function actingAdmin(me: string, overview: OwnersView): boolean {
  if (overview.admins.some((a) => a.principal.toText() === me)) return true;
  return overview.admins.length === 0 && overview.owners.some((o) => o.principal.toText() === me);
}

export function OwnersPanel({ me, overview, now, actions }: { me: string; overview: OwnersView; now: bigint; actions: OwnersActions }) {
  const { t } = useT();
  const [thenRole, setThenRole] = useState<HandoverKeepAs>(HandoverKeepAs.Admin);
  const [error, setError] = useState<string>();
  const act = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onMutate: () => setError(undefined),
    onError: (e) => setError(message(e)),
  });
  const iOwn = overview.owners.some((o) => o.principal.toText() === me);
  const iAdmin = overview.admins.some((a) => a.principal.toText() === me);
  const acting = actingAdmin(me, overview);
  const waitingFor = (p: string, admin: boolean) => overview.waiting.find((w) => w.target.toText() === p && !!w.removes_admin === admin);
  const staying = overview.owners.filter((o) => !waitingFor(o.principal.toText(), false)).length;
  const adminsStaying = overview.admins.filter((a) => !waitingFor(a.principal.toText(), true)).length;
  const canCancel = (w: OwnerRemovalView) => w.by.toText() === me || (acting && w.target.toText() !== me);
  return (
    <div className="mt-6 rounded-xl border border-slate-200 p-5 dark:border-slate-800">
      <h2 className="text-lg font-semibold">{t("owners.title")}</h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("owners.help")}</p>
      <h3 className="mt-4 text-sm font-semibold">{t("owners.owners")}</h3>
      <ul className="mt-1">
        {overview.owners.map((o) => {
          const p = o.principal.toText();
          const w = waitingFor(p, false);
          const mine = p === me;
          return (
            <li key={p} className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200 py-2 last:border-0 dark:border-slate-800">
              <span className="text-sm">
                <span className="font-semibold">{o.name}</span>
                {mine && <span className="text-slate-500"> · {t("owners.you")}</span>}
                {w && (
                  <span className="block text-amber-800 dark:text-amber-300">
                    {t(w.by.toText() === p ? "owners.steppingDown" : "owners.beingRemoved", { by: w.by_name, ...timeLeft(w.effective_at_ns, now) })}
                  </span>
                )}
              </span>
              {w && canCancel(w) && (
                <button
                  type="button"
                  disabled={act.isPending}
                  className="rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold disabled:opacity-50 dark:border-slate-700"
                  onClick={() => act.mutate(() => actions.cancelRemoval(w.id))}
                >
                  {t("owners.cancelRemoval")}
                </button>
              )}
              {!w && staying > 1 && (mine ? iOwn : acting) && (
                <button
                  type="button"
                  disabled={act.isPending}
                  className="rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
                  onClick={() => act.mutate(() => actions.remove(p, thenRole))}
                >
                  {mine ? t("owners.stepDown") : t("owners.remove", { name: o.name })}
                </button>
              )}
            </li>
          );
        })}
      </ul>
      {(iOwn || acting) && (
        <label className="mt-2 flex flex-col gap-1 text-sm">
          {t("owners.afterwards")}
          <select value={thenRole} onChange={(e) => setThenRole(e.target.value as HandoverKeepAs)} className="rounded-md border border-slate-300 px-2 py-2 dark:border-slate-700 dark:bg-slate-900">
            <option value={HandoverKeepAs.Admin}>{t("owner.keep.admin")}</option>
            <option value={HandoverKeepAs.Leave}>{t("owner.keep.leave")}</option>
          </select>
        </label>
      )}
      {iOwn && staying <= 1 && <p className="mt-2 text-xs text-slate-500">{t("owners.lastOwner")}</p>}
      <h3 className="mt-4 text-sm font-semibold">{t("owners.admins")}</h3>
      {overview.admins.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("owners.noAdmins")}</p>
      ) : (
        <ul className="mt-1">
          {overview.admins.map((a) => {
            const p = a.principal.toText();
            const w = waitingFor(p, true);
            const mine = p === me;
            return (
              <li key={p} className="flex flex-wrap items-center justify-between gap-2 py-1 text-sm">
                <span>
                  <span className="font-semibold">{a.name}</span>
                  {mine && <span className="text-slate-500"> · {t("owners.you")}</span>}
                  {w && <span className="block text-amber-800 dark:text-amber-300">{t("owners.beingRemoved", { by: w.by_name, ...timeLeft(w.effective_at_ns, now) })}</span>}
                </span>
                {w && canCancel(w) && (
                  <button
                    type="button"
                    disabled={act.isPending}
                    className="rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold disabled:opacity-50 dark:border-slate-700"
                    onClick={() => act.mutate(() => actions.cancelRemoval(w.id))}
                  >
                    {t("owners.cancelRemoval")}
                  </button>
                )}
                {!w && !mine && acting && adminsStaying > 1 && actions.removeAdmin && (
                  <button
                    type="button"
                    disabled={act.isPending}
                    className="rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
                    onClick={() => act.mutate(() => actions.removeAdmin!(p))}
                  >
                    {t("owners.remove", { name: a.name })}
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      {iAdmin &&
        (overview.admins.length > 1 ? (
          <button
            type="button"
            disabled={act.isPending}
            className="mt-2 rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
            onClick={() => act.mutate(() => actions.stepDownAdmin())}
          >
            {t("owners.stepDownAdmin")}
          </button>
        ) : (
          <p className="mt-2 text-xs text-slate-500">{t("owners.lastAdmin")}</p>
        ))}
      {error && (
        <p role="alert" className="mt-3 text-sm text-amber-800 dark:text-amber-300">
          {error}
        </p>
      )}
    </div>
  );
}

export function OwnerHandoverPage() {
  const { api, principal } = useAuth();
  const me = useMe();
  const qc = useQueryClient();
  const { t } = useT();
  const isOwner = (me.data?.grants ?? []).some((g) => g.role === RoleKey.Owner);
  const handover = useQuery({ queryKey: ["handover", principal], enabled: !!api, queryFn: async () => ok(await api!.ownership_handover()) });
  const isAdmin = (me.data?.grants ?? []).some((g) => g.role === RoleKey.Admin);
  const candidates = useQuery({ queryKey: ["handover-candidates", principal], enabled: !!api && (isOwner || isAdmin), queryFn: async () => ok(await api!.handover_candidates()) });
  const owners = useOwners(isOwner || isAdmin);
  const email = useQuery({ queryKey: EMAIL_KEY, enabled: !!api, queryFn: async () => ok(await api!.my_email_status()), retry: false });
  const after = async <T,>(p: Promise<T>) => {
    const r = await p;
    await qc.invalidateQueries({ queryKey: ["handover"] });
    await qc.invalidateQueries({ queryKey: ["owners"] });
    return r;
  };
  const now = BigInt(Date.now()) * 1_000_000n;
  if (me.isPending || handover.isPending) return <p>{t("owner.loading")}</p>;
  return (
    <>
      <OwnerHandoverScreen
        me={principal ?? ""}
        isOwner={isOwner}
        actingAdmin={!!owners.data && actingAdmin(principal ?? "", owners.data)}
        emailConfirmed={!email.data || !!email.data.confirmed}
        handover={handover.data ?? undefined}
        candidates={candidates.data ?? []}
        now={now}
        actions={{
          start: (to, keepAs) => after((async () => ok(await api!.start_ownership_handover(Principal.fromText(to), keepAs)))()),
          offerCoOwner: (to) => after((async () => ok(await api!.offer_co_ownership(Principal.fromText(to))))()),
          accept: (id) => after((async () => ok(await api!.accept_ownership_handover(id)))()),
          cancel: (id) => after((async () => ok(await api!.cancel_ownership_handover(id)))()),
        }}
      />
      {owners.data && (
        <section className="max-w-3xl">
          <OwnersPanel
            me={principal ?? ""}
            overview={owners.data}
            now={now}
            actions={{
              remove: (target, thenRole) => after((async () => ok(await api!.start_owner_removal(Principal.fromText(target), thenRole)))()),
              removeAdmin: (target) => after((async () => ok(await api!.start_admin_removal(Principal.fromText(target))))()),
              cancelRemoval: (id) => after((async () => ok(await api!.cancel_owner_removal(id)))()),
              stepDownAdmin: () => after((async () => ok(await api!.step_down_admin()))()),
            }}
          />
        </section>
      )}
    </>
  );
}
