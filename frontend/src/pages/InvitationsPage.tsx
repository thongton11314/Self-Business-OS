// Admin > Invitations (#71): invite someone with a role and place by email link
// or QR code, and see, approve or revoke invites. The canister checks every rule
// (you can only invite into what you could grant); this screen only narrows the
// choices to match.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import qrcode from "qrcode-generator";
import { useMemo, useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { derivationOrigin } from "../config";
import {
  InviteEmail,
  InviteStatus,
  NodeKindKey,
  RoleKey,
  type InviteIssued,
  type InviteView,
  type NewInvite,
  type NodeView,
} from "../bindings/organization/organization";
import { assignableRoles, modeFor, roleLabel } from "../nav/roles-label";
import { useMe, useNodes } from "../shell/data";

/** The app address the invite link points to. */
export function appOrigin(): string {
  return derivationOrigin() ?? window.location.origin;
}

/** Places a role can be given at: Owner for the whole organization, a location manager at a location. */
export function placesFor(role: RoleKey, nodes: readonly NodeView[]): NodeView[] {
  return nodes.filter((n) => {
    if (n.archived) return false;
    if (role === RoleKey.Owner) return n.kind === NodeKindKey.Organization;
    if (role === RoleKey.LocationManager) return n.kind === NodeKindKey.Location;
    return true;
  });
}

const STATUS_LABEL: Record<InviteStatus, string> = {
  [InviteStatus.AwaitingApproval]: "Waiting for approval",
  [InviteStatus.Open]: "Not used yet",
  [InviteStatus.Redeemed]: "Joined",
  [InviteStatus.Revoked]: "Cancelled",
  [InviteStatus.Expired]: "Expired",
};

export function inviteLine(i: InviteView, places: Map<bigint, string>): string {
  const who = i.email ?? "QR code";
  const where = places.get(i.node_id) ?? "a place";
  let line = `${who} · ${roleLabel(i.role)} at ${where} · ${STATUS_LABEL[i.status]}`;
  if (i.email_state === InviteEmail.Failed) line += " · email could not be delivered";
  return line;
}

/** A QR code for the link, as an SVG data URL. */
export function qrDataUrl(text: string): string {
  const qr = qrcode(0, "M");
  qr.addData(text);
  qr.make();
  const svg = qr.createSvgTag({ cellSize: 4, margin: 2, scalable: true });
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

type Actions = {
  create: (req: NewInvite) => Promise<InviteIssued>;
  approve: (id: bigint) => Promise<InviteIssued>;
  revoke: (id: bigint) => Promise<unknown>;
};

export function InvitationsPage() {
  const { api, principal } = useAuth();
  const me = useMe();
  const grants = me.data?.grants ?? [];
  const nodes = useNodes(grants.length > 0);
  const held = useMemo(() => [...new Set(grants.map((g) => g.role))], [grants]);
  const qc = useQueryClient();
  const [listAt, setListAt] = useState<bigint>();
  const listNode = listAt ?? nodes.data?.[0]?.id;
  const invites = useQuery({
    queryKey: ["invites", principal, listNode?.toString()],
    enabled: !!api && listNode !== undefined,
    queryFn: async () => ok(await api!.list_invites(listNode!)),
  });
  const refresh = () => qc.invalidateQueries({ queryKey: ["invites"] });
  const actions: Actions = {
    create: async (req) => {
      const r = ok(await api!.create_invite(req));
      await refresh();
      return r;
    },
    approve: async (id) => {
      const r = ok(await api!.approve_invite(id, appOrigin()));
      await refresh();
      return r;
    },
    revoke: async (id) => {
      ok(await api!.revoke_invite(id));
      await refresh();
    },
  };
  if (me.isPending || nodes.isPending) return <p>Loading…</p>;
  return (
    <InvitationsScreen
      me={principal ?? ""}
      held={held}
      nodes={nodes.data ?? []}
      invites={invites.data}
      listError={invites.isError ? invites.error.message : undefined}
      listAt={listNode}
      onListAt={setListAt}
      actions={actions}
    />
  );
}

export function InvitationsScreen({
  me,
  held,
  nodes,
  invites,
  listError,
  listAt,
  onListAt,
  actions,
}: {
  me: string;
  held: readonly RoleKey[];
  nodes: readonly NodeView[];
  invites?: InviteView[];
  listError?: string;
  listAt?: bigint;
  onListAt: (id: bigint) => void;
  actions: Actions;
}) {
  const roles = assignableRoles(held);
  const places = useMemo(() => new Map(nodes.map((n) => [n.id, n.name])), [nodes]);
  const [issued, setIssued] = useState<InviteIssued>();
  if (roles.length === 0) {
    return (
      <section>
        <h1 className="text-2xl font-semibold">Invitations</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">Your role can't invite people.</p>
      </section>
    );
  }
  return (
    <section className="max-w-2xl">
      <h1 className="text-2xl font-semibold">Invitations</h1>
      <p className="mt-1 text-slate-600 dark:text-slate-400">
        Invite someone with a role and place. They open the link or scan the QR code, sign in, and they're in. Links work once, for 7 days.
      </p>
      {issued ? (
        <Issued issued={issued} onDone={() => setIssued(undefined)} />
      ) : (
        <InviteForm roles={roles} nodes={nodes} onCreate={actions.create} onIssued={setIssued} />
      )}
      <h2 className="mt-8 font-medium">Invites</h2>
      <label className="mt-2 block text-sm">
        At
        <select
          className="ml-2 rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900"
          value={listAt?.toString() ?? ""}
          onChange={(e) => onListAt(BigInt(e.target.value))}
        >
          {nodes.map((n) => (
            <option key={n.id.toString()} value={n.id.toString()}>
              {n.name}
            </option>
          ))}
        </select>
      </label>
      {listError && <p className="mt-2 text-sm text-slate-500">{listError}</p>}
      <ul className="mt-2 divide-y divide-slate-200 dark:divide-slate-800">
        {(invites ?? []).map((i) => (
          <InviteRow key={i.id.toString()} invite={i} me={me} places={places} actions={actions} onIssued={setIssued} />
        ))}
        {invites?.length === 0 && <li className="py-3 text-sm text-slate-500">No invites here yet.</li>}
      </ul>
    </section>
  );
}

function useAction() {
  const [error, setError] = useState<string>();
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f() });
  const run = (f: () => Promise<unknown>) => {
    setError(undefined);
    m.mutate(f, { onError: (e) => setError(e instanceof Error ? e.message : String(e)) });
  };
  return { run, busy: m.isPending, error };
}

function InviteForm({
  roles,
  nodes,
  onCreate,
  onIssued,
}: {
  roles: RoleKey[];
  nodes: readonly NodeView[];
  onCreate: Actions["create"];
  onIssued: (i: InviteIssued) => void;
}) {
  const [role, setRole] = useState<RoleKey>(roles[0]);
  const options = placesFor(role, nodes);
  const [node, setNode] = useState<string>("");
  const nodeId = options.some((n) => n.id.toString() === node) ? node : options[0]?.id.toString();
  const [email, setEmail] = useState("");
  const [endDate, setEndDate] = useState("");
  const [approval, setApproval] = useState(false);
  const { run, busy, error } = useAction();
  const needsEnd = role === RoleKey.Cpa;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!nodeId) return;
    run(async () => {
      const issued = await onCreate({
        email: email.trim() || undefined,
        role,
        node_id: BigInt(nodeId),
        mode: modeFor(role),
        grant_valid_to_ns: endDate ? BigInt(new Date(`${endDate}T23:59:59`).getTime()) * 1_000_000n : undefined,
        needs_approval: approval,
        app_origin: appOrigin(),
      });
      onIssued(issued);
    });
  };
  return (
    <form onSubmit={submit} className="mt-6 space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <label className="block text-sm">
        Role
        <select
          value={role}
          onChange={(e) => setRole(e.target.value as RoleKey)}
          className="mt-1 block w-full rounded-md border border-slate-300 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-900"
        >
          {roles.map((r) => (
            <option key={r} value={r}>
              {roleLabel(r)}
            </option>
          ))}
        </select>
      </label>
      <label className="block text-sm">
        Place
        <select
          value={nodeId ?? ""}
          onChange={(e) => setNode(e.target.value)}
          className="mt-1 block w-full rounded-md border border-slate-300 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-900"
        >
          {options.map((n) => (
            <option key={n.id.toString()} value={n.id.toString()}>
              {n.name}
            </option>
          ))}
        </select>
      </label>
      <label className="block text-sm">
        Email (optional; leave empty to show a QR code)
        <input
          type="email"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          placeholder="name@example.com"
          className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-1.5 dark:border-slate-700 dark:bg-slate-900"
        />
      </label>
      <label className="block text-sm">
        Access ends{needsEnd ? " (required for a CPA)" : " (optional)"}
        <input
          type="date"
          required={needsEnd}
          value={endDate}
          onChange={(e) => setEndDate(e.target.value)}
          className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-1.5 dark:border-slate-700 dark:bg-slate-900"
        />
      </label>
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" checked={approval} onChange={(e) => setApproval(e.target.checked)} />
        Ask someone else to approve before it's sent
      </label>
      {(role === RoleKey.Admin || role === RoleKey.Owner) && (
        <p className="text-sm text-amber-800 dark:text-amber-300">The owner is emailed, and this access starts 24 hours after it's accepted.</p>
      )}
      <button type="submit" disabled={busy || !nodeId} className="rounded-md bg-teal-600 px-4 py-2 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60">
        {busy ? "Creating…" : "Create invite"}
      </button>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}

function Issued({ issued, onDone }: { issued: InviteIssued; onDone: () => void }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="mt-6 rounded-lg border border-teal-300 p-4 text-center dark:border-teal-800">
      {issued.link ? (
        <>
          <h2 className="font-medium">Invite ready</h2>
          <img src={qrDataUrl(issued.link)} alt="Invite QR code" className="mx-auto mt-3 h-56 w-56 bg-white p-2" />
          <p className="mt-2 text-sm">{issued.emailed ? "The link was also emailed." : "Ask them to scan this with their phone camera."}</p>
          <p className="mt-1 text-xs text-slate-500">This code is shown only now. It works once and expires in 7 days.</p>
          <button
            type="button"
            className="mt-3 rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700"
            onClick={async () => {
              await navigator.clipboard?.writeText(issued.link!);
              setCopied(true);
            }}
          >
            {copied ? "Copied" : "Copy link"}
          </button>
        </>
      ) : (
        <>
          <h2 className="font-medium">Waiting for approval</h2>
          <p className="mt-2 text-sm">The owner was emailed. Once someone else approves it, the link is sent or shown to them.</p>
        </>
      )}
      <div>
        <button type="button" className="mt-4 text-sm text-teal-700 underline dark:text-teal-400" onClick={onDone}>
          Invite someone else
        </button>
      </div>
    </div>
  );
}

function InviteRow({
  invite,
  me,
  places,
  actions,
  onIssued,
}: {
  invite: InviteView;
  me: string;
  places: Map<bigint, string>;
  actions: Actions;
  onIssued: (i: InviteIssued) => void;
}) {
  const { run, busy, error } = useAction();
  const canApprove = invite.status === InviteStatus.AwaitingApproval && invite.created_by.toText() !== me;
  const canRevoke = invite.status === InviteStatus.AwaitingApproval || invite.status === InviteStatus.Open;
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 py-3 text-sm">
      <span>{inviteLine(invite, places)}</span>
      <span className="flex gap-2">
        {canApprove && (
          <button type="button" disabled={busy} onClick={() => run(async () => onIssued(await actions.approve(invite.id)))} className="rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700">
            Approve
          </button>
        )}
        {canRevoke && (
          <button type="button" disabled={busy} onClick={() => run(() => actions.revoke(invite.id))} className="rounded-md border border-red-300 px-2 py-1 text-red-700 dark:border-red-900 dark:text-red-400">
            Revoke
          </button>
        )}
      </span>
      {error && (
        <span role="alert" className="w-full text-red-700 dark:text-red-400">
          {error}
        </span>
      )}
    </li>
  );
}
