// Settings > Owners (decisions 0050, 0094; boards 133 to 135). A business has
// one or more owners and always at least one. Any owner or Global Admin adds an
// owner: they pick someone with access and a confirmed email and enter their
// authenticator code; the new owner accepts with their own code and is an owner
// at once. Handing over is adding the new owner, then stepping down. A full
// handover opened before 0094 still shows here and finishes under its 72 hours.
// Someone not in the app yet is invited as Owner on Invitations (0095); the
// invite waits under "Being added" until they accept.
// The canister refuses with "code-required:" when a fresh code is needed and
// the shell asks for one, then the person presses again.
//
// The owners panel lists owners and Global Admins. Any owner or Global Admin
// removes another owner after 24 hours; the owner being removed can object,
// which tells everyone but doesn't stop it. Owners step down after 24 hours,
// Global Admins at once; the last owner and the last Global Admin can't leave.
import { Principal } from "@icp-sdk/core/principal";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  HandoverKeepAs,
  HandoverStatus,
  InviteStatus,
  NodeKindKey,
  RoleKey,
  type HandoverCandidate,
  type HandoverView,
  type InviteView,
  type OwnerRemovalView,
  type OwnersView,
} from "../bindings/organization/organization";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { EMAIL_KEY } from "../security/EmailConfirm";
import { useMe, useNodes, useOwners } from "../shell/data";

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
  /** Add owner (offer_co_ownership, 0094). */
  add: (to: string) => Promise<HandoverView>;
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
  isAdmin = false,
  initialTo = "",
}: {
  me: string;
  isOwner: boolean;
  /** Global Admins add owners too (0094). */
  isAdmin?: boolean;
  /** Whether the person looking has confirmed their email (decision 0042). */
  emailConfirmed?: boolean;
  handover?: HandoverView;
  candidates: HandoverCandidate[];
  now: bigint;
  actions: HandoverActions;
  /** Someone already picked, from Team > Make owner (board 136). */
  initialTo?: string;
}) {
  const { t } = useT();
  const [to, setTo] = useState(initialTo);
  const canAdd = isOwner || isAdmin;
  const [error, setError] = useState<string>();
  const act = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onMutate: () => setError(undefined),
    onError: (e) => setError(message(e)),
  });
  const open = handover && (handover.status === HandoverStatus.Offered || handover.status === HandoverStatus.Accepted) ? handover : undefined;
  const iAmNew = open?.to.toText() === me;
  const co = !!open?.co_owner;
  const accepted = open?.accepted_at_ns !== undefined;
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
        accepted
          ? { done: true, title: t("owner.step.accepted", { name: open.to_name, when: when(open.accepted_at_ns!) }), detail: t("owner.step.acceptedDetail") }
          : { done: false, now: true, title: t("owner.step.waitingAccept", { name: open.to_name }), detail: t("owner.step.offerEnds", { when: when(open.offer_ends_ns) }) },
        // Only a full handover from before 0094 waits after acceptance.
        ...(co
          ? []
          : [
              open.effective_at_ns !== undefined
                ? { done: false, now: true, title: t("owner.step.wait", timeLeft(open.effective_at_ns, now)), detail: t("owner.step.waitDetail", { when: when(open.effective_at_ns) }) }
                : { done: false, title: t("owner.step.waitLater"), detail: t("owner.step.waitLaterDetail") },
            ]),
        { done: false, title: t(co ? "owner.step.becomesCo" : "owner.step.becomes", { name: open.to_name }), detail: t("owner.step.becomesDetail") },
      ]
    : [];
  const endedKey = !open && handover && endedRecently(handover, now) ? ENDED[handover.status] : undefined;
  return (
    <section className="max-w-3xl">
      <h1 className="text-2xl font-semibold">{t("owner.title")}</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">{t("owner.help")}</p>
      {!emailConfirmed && (canAdd || open) && (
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
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
            {iAmNew && open.status === HandoverStatus.Offered ? t(co ? "owner.offerLeadCo" : "owner.offerLead") : t(co ? "owner.openLeadCo" : "owner.openLead")}
          </p>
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
                className="min-h-11 rounded-md bg-teal-700 px-4 py-2 font-semibold text-white disabled:opacity-50"
                onClick={() => act.mutate(() => actions.accept(open.id))}
              >
                {t("owner.accept")}
              </button>
            )}
            {(iAmNew || open.from.toText() === me || canAdd) && (
              <button
                type="button"
                disabled={act.isPending}
                className="min-h-11 rounded-md border border-slate-300 px-4 py-2 font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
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

      {canAdd && !open && (
        <form
          className="mt-6 flex flex-col gap-3 rounded-xl border border-slate-200 p-5 dark:border-slate-800"
          onSubmit={(e) => {
            e.preventDefault();
            if (to) act.mutate(() => actions.add(to));
          }}
        >
          <h2 className="font-semibold">{t("owner.add")}</h2>
          <p className="text-sm text-slate-600 dark:text-slate-400">{t("owner.addLead")}</p>
          <label className="flex flex-col gap-1 text-sm">
            {t("owner.newOwner")}
            <select required value={to} onChange={(e) => setTo(e.target.value)} className="min-h-11 rounded-md border border-slate-300 px-2 py-2 dark:border-slate-700 dark:bg-slate-900">
              <option value="">{t("owner.pick")}</option>
              {candidates.map((c) => (
                <option key={c.principal.toText()} value={c.principal.toText()} disabled={!c.email_confirmed}>
                  {(c.email ? `${c.name} · ${c.email}` : c.name) + (c.email_confirmed ? "" : ` · ${t("owner.notConfirmed")}`)}
                </option>
              ))}
            </select>
          </label>
          <p className="text-xs text-slate-500">{t("owner.addNote")}</p>
          <p className="text-xs text-slate-500">{t("owner.needsConfirmed")}</p>
          <p className="text-xs text-slate-500">{t("owner.separate")}</p>
          <p className="text-xs text-slate-500">
            {t("owner.inviteNew")}{" "}
            <a href="/admin/invitations" className="font-semibold underline">
              {t("owner.inviteNewLink")}
            </a>
          </p>
          <button type="submit" disabled={!to || act.isPending} className="min-h-11 self-start rounded-md bg-teal-700 px-4 py-2 font-semibold text-white disabled:opacity-50">
            {t("owner.addButton")}
          </button>
        </form>
      )}

      {!canAdd && !handover && <p className="mt-6 text-sm text-slate-600 dark:text-slate-400">{t("owner.notOwner")}</p>}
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

/**
 * Owner invites not used yet, under "Being added" (decision 0095). The inviter,
 * any owner or any Global Admin can cancel one.
 */
export function OwnerInvites({ invites, now, onCancel }: { invites: readonly InviteView[]; now: bigint; onCancel: (id: bigint) => Promise<unknown> }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  const cancel = useMutation({
    mutationFn: (id: bigint) => onCancel(id),
    onMutate: () => setError(undefined),
    onError: (e) => setError(message(e)),
  });
  const waiting = invites.filter((i) => i.role === RoleKey.Owner && i.status === InviteStatus.Open && i.expires_at_ns > now);
  if (waiting.length === 0) return null;
  return (
    <section className="mt-6 max-w-3xl rounded-xl border border-slate-200 p-5 dark:border-slate-800">
      <h2 className="font-semibold">{t("owners.beingAdded")}</h2>
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {waiting.map((i) => (
          <li key={i.id.toString()} className="flex flex-wrap items-center justify-between gap-2 py-2 text-sm">
            <span>
              <span className="font-semibold">{i.email}</span>
              <span className="block text-slate-600 dark:text-slate-400">{t("owners.invited", { when: when(i.expires_at_ns) })}</span>
            </span>
            <button
              type="button"
              disabled={cancel.isPending}
              className="min-h-11 rounded-md border border-slate-300 px-3 py-1 font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
              onClick={() => cancel.mutate(i.id)}
            >
              {t("owners.cancelInvite")}
            </button>
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="mt-2 text-sm text-amber-800 dark:text-amber-300">
          {error}
        </p>
      )}
    </section>
  );
}

export type OwnersActions = {
  remove: (target: string, thenRole: HandoverKeepAs) => Promise<OwnerRemovalView>;
  removeAdmin?: (target: string) => Promise<OwnerRemovalView>;
  cancelRemoval: (id: bigint) => Promise<OwnerRemovalView>;
  /** The owner being removed objects (0094). */
  object?: (id: bigint) => Promise<OwnerRemovalView>;
  stepDownAdmin: () => Promise<number>;
};

/**
 * Owners and Global Admins, with removal, step-down, cancel and objection
 * (decisions 0050, 0051, 0094). Owners and Global Admins remove owners; Global
 * Admins remove Global Admins (owners too while there is none).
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
  // Owners and Global Admins add and remove owners (0094).
  const manages = iOwn || iAdmin;
  const waitingFor = (p: string, admin: boolean) => overview.waiting.find((w) => w.target.toText() === p && !!w.removes_admin === admin);
  const staying = overview.owners.filter((o) => !waitingFor(o.principal.toText(), false)).length;
  const adminsStaying = overview.admins.filter((a) => !waitingFor(a.principal.toText(), true)).length;
  const canCancel = (w: OwnerRemovalView) => w.by.toText() === me || ((w.removes_admin ? acting : manages) && w.target.toText() !== me);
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
                {w?.objected_at_ns !== undefined && (
                  <span className="block text-sm font-semibold text-amber-800 dark:text-amber-300">{t("owners.objected", { name: o.name, when: when(w.objected_at_ns) })}</span>
                )}
                {w && mine && w.by.toText() !== me && w.objected_at_ns === undefined && <span className="block text-sm text-slate-600 dark:text-slate-400">{t("owners.objectHelp")}</span>}
              </span>
              {w && mine && w.by.toText() !== me && w.objected_at_ns === undefined && actions.object && (
                <button
                  type="button"
                  disabled={act.isPending}
                  className="min-h-11 rounded-md border border-slate-300 px-3 py-1 text-sm font-semibold text-amber-800 disabled:opacity-50 dark:border-slate-700 dark:text-amber-300"
                  onClick={() => act.mutate(() => actions.object!(w.id))}
                >
                  {t("owners.object")}
                </button>
              )}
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
              {!w && staying > 1 && (mine ? iOwn : manages) && (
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
      {manages && (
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

/** A week after it closed, how the last handover ended is old news (#744). */
const ENDED_SHOWN_NS = 7n * 24n * 3_600_000_000_000n;

/**
 * Whether to say how the last handover ended: only a co-owner add (0094 ended
 * full handovers) that closed in the last week.
 */
export function endedRecently(h: Pick<HandoverView, "co_owner" | "closed_at_ns">, now: bigint): boolean {
  return !!h.co_owner && h.closed_at_ns !== undefined && now - h.closed_at_ns < ENDED_SHOWN_NS;
}

export function OwnerHandoverPage() {
  const { api, principal } = useAuth();
  const me = useMe();
  const qc = useQueryClient();
  const { t } = useT();
  const isOwner = (me.data?.grants ?? []).some((g) => g.role === RoleKey.Owner);
  const handover = useQuery({ queryKey: ["handover", principal], enabled: !!api, queryFn: async () => ok(await api!.ownership_handover()) });
  const isAdmin = (me.data?.grants ?? []).some((g) => g.role === RoleKey.Admin);
  // Team > Make owner opens this page with the person picked (board 136).
  const initialTo = new URLSearchParams(window.location.search).get("to") ?? "";
  const candidates = useQuery({ queryKey: ["handover-candidates", principal], enabled: !!api && (isOwner || isAdmin), queryFn: async () => ok(await api!.handover_candidates()) });
  const owners = useOwners(isOwner || isAdmin);
  const nodes = useNodes(isOwner || isAdmin);
  const root = nodes.data?.find((n) => n.kind === NodeKindKey.Organization)?.id;
  const invites = useQuery({
    queryKey: ["invites", principal, root?.toString()],
    enabled: !!api && root !== undefined,
    queryFn: async () => ok(await api!.list_invites(root!)),
    retry: false,
  });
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
        isAdmin={isAdmin}
        initialTo={initialTo}
        emailConfirmed={!email.data || !!email.data.confirmed}
        handover={handover.data ?? undefined}
        candidates={candidates.data ?? []}
        now={now}
        actions={{
          add: (to) => after((async () => ok(await api!.offer_co_ownership(Principal.fromText(to))))()),
          accept: (id) => after((async () => ok(await api!.accept_ownership_handover(id)))()),
          cancel: (id) => after((async () => ok(await api!.cancel_ownership_handover(id)))()),
        }}
      />
      {invites.data && (
        <OwnerInvites
          invites={invites.data}
          now={now}
          onCancel={async (id) => {
            ok(await api!.revoke_invite(id));
            await qc.invalidateQueries({ queryKey: ["invites"] });
          }}
        />
      )}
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
              object: (id) => after((async () => ok(await api!.object_to_owner_removal(id)))()),
              stepDownAdmin: () => after((async () => ok(await api!.step_down_admin()))()),
            }}
          />
        </section>
      )}
    </>
  );
}
