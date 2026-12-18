// Admin > Invitations (#71): invite someone with a role and place by email link
// or QR code, and see, approve or revoke invites. The canister checks every rule
// (you can only invite into what you could grant); this screen only narrows the
// choices to match.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import qrcode from "qrcode-generator";
import { useMemo, useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { signInEnding } from "../auth/attributes";
import { useAuth } from "../auth/auth";
import { derivationOrigin } from "../config";
import { InviteEmail, InviteStatus, LanguageKey, NodeKindKey, RoleKey, type InviteIssued, type InviteView, type NewInvite, type NodeView } from "../bindings/organization/organization";
import { inviteRoles, isStaffPlace, modeFor, roleLabel } from "../nav/roles-label";
import { useMe, useNodes, useOwners } from "../shell/data";
import { getLang, translate, useT, type Lang, type MessageKey } from "../i18n";
import { LinkShare } from "./LinkShare";
import { BulkInvites, type BulkActions } from "./BulkInvites";

/** The app address the invite link points to. */
export function appOrigin(): string {
  return derivationOrigin() ?? window.location.origin;
}

/** Places a role can be given at: Owner for the whole organization, a location manager at a location, Staff at an office or location (#673). */
export function placesFor(role: RoleKey, nodes: readonly NodeView[]): NodeView[] {
  return nodes.filter((n) => {
    if (n.archived) return false;
    if (role === RoleKey.Owner) return n.kind === NodeKindKey.Organization;
    if (role === RoleKey.LocationManager) return n.kind === NodeKindKey.Location;
    if (role === RoleKey.Staff) return isStaffPlace(n.kind);
    return true;
  });
}

const STATUS_LABEL: Record<InviteStatus, MessageKey> = {
  [InviteStatus.AwaitingApproval]: "invite.status.awaiting",
  [InviteStatus.Open]: "invite.status.open",
  [InviteStatus.Redeemed]: "invite.status.redeemed",
  [InviteStatus.Revoked]: "invite.status.revoked",
  [InviteStatus.Expired]: "invite.status.expired",
};

const PROVIDER_NAME: Record<string, string> = { google: "Google", apple: "Apple", microsoft: "Microsoft" };

export function inviteLine(i: InviteView, places: Map<bigint, string>): string {
  const lang = getLang();
  const who = i.email ?? translate(lang, "invite.qr");
  const where = places.get(i.node_id) ?? translate(lang, "invite.somePlace");
  let line = translate(lang, "invite.line", { who, role: roleLabel(i.role), place: where, status: translate(lang, STATUS_LABEL[i.status]) });
  if (i.email_state === InviteEmail.Failed) line += translate(lang, "invite.emailFailed");
  // #394: who is waiting to be let in, and how the person who used it signed in.
  if (i.status === InviteStatus.Open && i.joined_by) line += translate(lang, "invite.waitingToJoin", { ending: signInEnding(i.joined_by.toText()) });
  const provider = i.joined_with && PROVIDER_NAME[i.joined_with];
  if (provider && i.status === InviteStatus.Redeemed) line += translate(lang, "invite.joinedWith", { provider });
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
  /** Lets in the person who opened a link with no email (#394). */
  letIn?: (id: bigint) => Promise<unknown>;
  bulk: BulkActions;
};

/** Inviting someone new; `embedded` on Settings › People and access, which gives the heading (0102). */
export function InvitationsPage({ embedded = false }: { embedded?: boolean } = {}) {
  const { api, principal } = useAuth();
  const me = useMe();
  const grants = me.data?.grants ?? [];
  const nodes = useNodes(grants.length > 0);
  const held = useMemo(() => [...new Set(grants.map((g) => g.role))], [grants]);
  const owners = useOwners(held.includes(RoleKey.Owner) || held.includes(RoleKey.Admin));
  const qc = useQueryClient();
  const { t } = useT();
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
    letIn: async (id) => {
      ok(await api!.let_in_invite(id));
      await refresh();
    },
    bulk: {
      check: async (rows) => ok(await api!.check_bulk_invites(rows, appOrigin())),
      send: async (rows, needsApproval) => {
        const r = ok(await api!.send_bulk_invites({ rows, needs_approval: needsApproval, app_origin: appOrigin() }));
        await refresh();
        return r;
      },
    },
  };
  if (me.isPending || nodes.isPending) return <p>{t("invite.loading")}</p>;
  return (
    <InvitationsScreen
      me={principal ?? ""}
      held={held}
      adminsExist={(owners.data?.admins.length ?? 0) > 0}
      nodes={nodes.data ?? []}
      invites={invites.data}
      listError={invites.isError ? invites.error.message : undefined}
      listAt={listNode}
      onListAt={setListAt}
      actions={actions}
      embedded={embedded}
    />
  );
}

export function InvitationsScreen({
  me,
  held,
  adminsExist = false,
  nodes,
  invites,
  listError,
  listAt,
  onListAt,
  actions,
  embedded = false,
}: {
  me: string;
  held: readonly RoleKey[];
  /** Whether the business has a Global Admin (an owner then can't invite one). */
  adminsExist?: boolean;
  nodes: readonly NodeView[];
  invites?: InviteView[];
  listError?: string;
  listAt?: bigint;
  onListAt: (id: bigint) => void;
  actions: Actions;
  /** Inside People and access: no page title of its own. */
  embedded?: boolean;
}) {
  const roles = inviteRoles(held, adminsExist);
  const places = useMemo(() => new Map(nodes.map((n) => [n.id, n.name])), [nodes]);
  const [issued, setIssued] = useState<InviteIssued>();
  // The language chosen for the invite, for the text message (#375).
  const [issuedLang, setIssuedLang] = useState<Lang>();
  const showIssued = (i: InviteIssued, lang?: Lang) => {
    setIssued(i);
    setIssuedLang(lang);
  };
  const [tab, setTab] = useState<"one" | "spreadsheet">(() => (new URLSearchParams(window.location.search).get("tab") === "spreadsheet" ? "spreadsheet" : "one"));
  const { t } = useT();
  const pickTab = (k: "one" | "spreadsheet") => {
    setTab(k);
    const url = new URL(window.location.href);
    if (k === "one") url.searchParams.delete("tab");
    else url.searchParams.set("tab", k);
    window.history.replaceState(window.history.state, "", url);
  };
  if (roles.length === 0) {
    if (embedded) return null;
    return (
      <section>
        <h1 className="text-2xl font-semibold">{t("invite.title")}</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">{t("invite.cannot")}</p>
      </section>
    );
  }
  return (
    <section className="max-w-2xl">
      {embedded ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("invite.help")}</p>
      ) : (
        <>
          <h1 className="text-2xl font-semibold">{t("invite.title")}</h1>
          <p className="mt-1 text-slate-600 dark:text-slate-400">{t("invite.help")}</p>
        </>
      )}
      <nav className="mt-4 flex gap-1" aria-label={t("bulk.how")}>
        {(["one", "spreadsheet"] as const).map((k) => (
          <button key={k} type="button" aria-pressed={tab === k} className={`rounded-md px-3 py-2 text-sm ${tab === k ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => pickTab(k)}>
            {k === "one" ? t("bulk.tabOne") : t("bulk.tabSheet")}
          </button>
        ))}
      </nav>
      {tab === "spreadsheet" ? (
        <BulkInvites actions={actions.bulk} />
      ) : issued ? (
        <Issued issued={issued} lang={issuedLang} onDone={() => setIssued(undefined)} />
      ) : (
        <InviteForm roles={roles} safeguard={held.includes(RoleKey.Owner) || held.includes(RoleKey.Admin)} nodes={nodes} onCreate={actions.create} onIssued={showIssued} />
      )}
      <h2 className="mt-8 font-medium">{t("invite.list")}</h2>
      <label className="mt-2 block text-sm">
        {t("invite.at")}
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
          <InviteRow key={i.id.toString()} invite={i} me={me} places={places} actions={actions} onIssued={showIssued} />
        ))}
        {invites?.length === 0 && <li className="py-3 text-sm text-slate-500">{t("invite.none")}</li>}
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
  safeguard,
  nodes,
  onCreate,
  onIssued,
}: {
  roles: RoleKey[];
  /** Shows the note on who can choose Owner and Global Admin (0095). */
  safeguard: boolean;
  nodes: readonly NodeView[];
  onCreate: Actions["create"];
  onIssued: (i: InviteIssued, lang?: Lang) => void;
}) {
  const [role, setRole] = useState<RoleKey>(roles[0]);
  const options = placesFor(role, nodes);
  const [node, setNode] = useState<string>("");
  const nodeId = options.some((n) => n.id.toString() === node) ? node : options[0]?.id.toString();
  const [email, setEmail] = useState("");
  const [endDate, setEndDate] = useState("");
  const [approval, setApproval] = useState(false);
  const [language, setLanguage] = useState<LanguageKey>(LanguageKey.English);
  const { run, busy, error } = useAction();
  const needsEnd = role === RoleKey.Cpa;
  // An owner invite is Add owner for someone new (0095): the whole business,
  // an email, no end date and no approval step.
  const owner = role === RoleKey.Owner;
  const { t } = useT();
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!nodeId) return;
    run(async () => {
      const issued = await onCreate({
        email: email.trim() || undefined,
        role,
        node_id: BigInt(nodeId),
        mode: modeFor(role),
        grant_valid_to_ns: !owner && endDate ? BigInt(new Date(`${endDate}T23:59:59`).getTime()) * 1_000_000n : undefined,
        needs_approval: !owner && approval,
        app_origin: appOrigin(),
        language,
      });
      onIssued(issued, language === LanguageKey.Vietnamese ? "vi" : "en");
    });
  };
  return (
    <form onSubmit={submit} className="mt-6 space-y-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <label className="block text-sm">
        {t("invite.role")}
        <select value={role} onChange={(e) => setRole(e.target.value as RoleKey)} className="mt-1 block w-full rounded-md border border-slate-300 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-900">
          {roles.map((r) => (
            <option key={r} value={r}>
              {roleLabel(r)}
            </option>
          ))}
        </select>
      </label>
      {safeguard && <p className="-mt-2 text-xs text-slate-500">{t("invite.roleNote")}</p>}
      {owner && <p className="rounded-md bg-amber-50 p-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">{t("invite.ownerNote")}</p>}
      <label className="block text-sm">
        {t("invite.place")}
        <select value={nodeId ?? ""} onChange={(e) => setNode(e.target.value)} className="mt-1 block w-full rounded-md border border-slate-300 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-900">
          {options.map((n) => (
            <option key={n.id.toString()} value={n.id.toString()}>
              {n.name}
            </option>
          ))}
        </select>
      </label>
      <label className="block text-sm">
        {t("invite.email")}
        <input
          type="email"
          required={owner}
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          placeholder="name@example.com"
          className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-1.5 dark:border-slate-700 dark:bg-slate-900"
        />
      </label>
      {email.trim() && (
        <label className="block text-sm">
          {t("invite.emailLanguage")}
          <select
            value={language}
            onChange={(e) => setLanguage(e.target.value as LanguageKey)}
            className="mt-1 block w-full rounded-md border border-slate-300 px-2 py-1.5 dark:border-slate-700 dark:bg-slate-900"
          >
            <option value={LanguageKey.English}>{t("invite.lang.en")}</option>
            <option value={LanguageKey.Vietnamese}>{t("invite.lang.vi")}</option>
          </select>
        </label>
      )}
      {!owner && (
        <>
          <label className="block text-sm">
            {t("invite.ends")}
            {needsEnd ? t("invite.cpaRequired") : t("invite.optional")}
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
            {t("invite.askApproval")}
          </label>
        </>
      )}
      {role === RoleKey.Admin && <p className="text-sm text-amber-800 dark:text-amber-300">{t("invite.delayed")}</p>}
      <button type="submit" disabled={busy || !nodeId} className="rounded-md bg-teal-600 px-4 py-2 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60">
        {busy ? t("invite.creating") : t("invite.create")}
      </button>
      {error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}

function Issued({ issued, lang, onDone }: { issued: InviteIssued; lang?: Lang; onDone: () => void }) {
  const [copied, setCopied] = useState(false);
  const { t } = useT();
  return (
    <div className="mt-6 rounded-lg border border-teal-300 p-4 text-center dark:border-teal-800">
      {issued.link ? (
        <>
          <h2 className="font-medium">{t("invite.ready")}</h2>
          <img src={qrDataUrl(issued.link)} alt={t("invite.qrAlt")} className="mx-auto mt-3 h-56 w-56 bg-white p-2" />
          <p className="mt-2 text-sm">{issued.emailed ? t("invite.emailed") : t("invite.scan")}</p>
          <p className="mt-1 text-xs text-slate-500">{t("invite.once")}</p>
          <button
            type="button"
            className="mt-3 rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700"
            onClick={async () => {
              await navigator.clipboard?.writeText(issued.link!);
              setCopied(true);
            }}
          >
            {copied ? t("invite.copied") : t("invite.copy")}
          </button>
          <LinkShare link={issued.link} message="invite.smsBody" lang={lang} />
        </>
      ) : (
        <>
          <h2 className="font-medium">{t("invite.waiting")}</h2>
          <p className="mt-2 text-sm">{t("invite.waitingHelp")}</p>
        </>
      )}
      <div>
        <button type="button" className="mt-4 text-sm text-teal-700 underline dark:text-teal-400" onClick={onDone}>
          {t("invite.another")}
        </button>
      </div>
    </div>
  );
}

function InviteRow({ invite, me, places, actions, onIssued }: { invite: InviteView; me: string; places: Map<bigint, string>; actions: Actions; onIssued: (i: InviteIssued) => void }) {
  const { run, busy, error } = useAction();
  const { t } = useT();
  const canApprove = invite.status === InviteStatus.AwaitingApproval && invite.created_by.toText() !== me;
  const canRevoke = invite.status === InviteStatus.AwaitingApproval || invite.status === InviteStatus.Open;
  const canLetIn = invite.status === InviteStatus.Open && !!invite.joined_by && invite.joined_by.toText() !== me && !!actions.letIn;
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 py-3 text-sm">
      <span>{inviteLine(invite, places)}</span>
      <span className="flex gap-2">
        {canLetIn && (
          <button type="button" disabled={busy} onClick={() => run(() => actions.letIn!(invite.id))} className="rounded-md bg-teal-600 px-2 py-1 font-semibold text-white hover:bg-teal-700">
            {t("invite.letIn")}
          </button>
        )}
        {canApprove && (
          <button
            type="button"
            disabled={busy}
            onClick={() => run(async () => onIssued(await actions.approve(invite.id)))}
            className="rounded-md border border-slate-300 px-2 py-1 dark:border-slate-700"
          >
            {t("invite.approve")}
          </button>
        )}
        {canRevoke && (
          <button
            type="button"
            disabled={busy}
            onClick={() => run(() => actions.revoke(invite.id))}
            className="rounded-md border border-red-300 px-2 py-1 text-red-700 dark:border-red-900 dark:text-red-400"
          >
            {t("invite.revoke")}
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
