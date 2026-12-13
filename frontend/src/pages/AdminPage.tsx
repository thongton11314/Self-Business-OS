// Admin: people's access at the current scope, and approval limits per company
// (#75). The canister decides every rule; this screen only reflects them.
import { DigestSection } from "./DigestSection";
import { Principal } from "@icp-sdk/core/principal";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AccessMode, LimitKindKey, NodeKindKey, RoleKey, type ApprovalLimitView, type GrantView, type NodeView } from "../bindings/organization/organization";
import { ROLE_LABEL, assignableAt, assignableRoles, grantableAt, isDelayed, modesFor } from "../nav/roles";
import { useMe, useNodes } from "../shell/data";
import { rolesAt } from "../nav/scope";

const NS_PER_MS = 1_000_000n;

export function formatNs(ns: bigint): string {
  return new Date(Number(ns / NS_PER_MS)).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

/** The end of a local calendar day, in nanoseconds (grants end at close of the last day). */
export function endOfDayNs(date: string): bigint {
  const [y, m, d] = date.split("-").map(Number);
  return BigInt(new Date(y, m - 1, d, 23, 59, 59, 999).getTime()) * NS_PER_MS;
}

export function dollars(cents: bigint | undefined): string {
  if (cents === undefined) return "No limit";
  return (Number(cents) / 100).toLocaleString("en-US", { style: "currency", currency: "USD" });
}

/** "1,250.50" or "" → cents, or undefined for no limit; null when not a number. */
export function parseDollars(text: string): bigint | undefined | null {
  const t = text.replace(/[$,\s]/g, "");
  if (t === "") return undefined;
  if (!/^\d+(\.\d{1,2})?$/.test(t)) return null;
  const [whole, frac = ""] = t.split(".");
  return BigInt(whole) * 100n + BigInt((frac + "00").slice(0, 2));
}

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800";

export function AdminPage({ scope }: { roles?: readonly RoleKey[]; scope?: bigint }) {
  const nodes = useNodes(true).data ?? [];
  // Managing access and limits needs operate mode (oversee only reads), so offer
  // actions from the operate grants that apply here. The canister still decides.
  const grants = useMe().data?.grants ?? [];
  const roles = rolesAt(
    grants.filter((g) => g.mode === AccessMode.Operate),
    nodes,
    scope,
  );
  const mine = grants;
  return (
    <section className="max-w-4xl space-y-10">
      <h1 className="text-2xl font-semibold">Admin</h1>
      <AdminLinks roles={grants.filter((g) => g.mode === AccessMode.Operate).map((g) => g.role)} />
      {scope !== undefined && <AccessSection mine={mine} scope={scope} nodes={nodes} />}
      <LimitsSection roles={roles} nodes={nodes} scope={scope} />
      {grants.some((g) => g.mode === AccessMode.Operate && isDelayed(g.role)) && <DigestSection />}
    </section>
  );
}

/** The other admin screens this person can open: invitations for anyone who
 * manages access, integrations for owners and admins (the canister checks both). */
type AdminPath =
  | "/admin/business"
  | "/setup"
  | "/admin/people"
  | "/time"
  | "/admin/invitations"
  | "/admin/roles"
  | "/admin/integrations"
  | "/admin/dashboards"
  | "/admin/audit"
  | "/admin/operations"
  | "/admin/payroll";

export function adminLinks(roles: readonly RoleKey[]): { to: AdminPath; label: string }[] {
  const links: { to: AdminPath; label: string }[] = [];
  // Owner and Admin manage the organization: business setup and the setup checklist.
  if (roles.some(isDelayed)) links.push({ to: "/admin/business", label: "Business setup" }, { to: "/setup", label: "Guided setup" });
  // The team directory: HR, location managers and admins (the canister filters who they see).
  if (roles.some((r) => isDelayed(r) || r === RoleKey.HrManager || r === RoleKey.LocationManager)) links.push({ to: "/admin/people", label: "Team" });
  // Who is clocked in, forgotten clock-outs and tag rules.
  if (roles.some((r) => isDelayed(r) || r === RoleKey.HrManager || r === RoleKey.LocationManager)) links.push({ to: "/time", label: "Team time" });
  // Pay periods: the owner approves, HR managers review (#259).
  if (roles.some((r) => r === RoleKey.Owner || r === RoleKey.HrManager)) links.push({ to: "/admin/payroll", label: "Payroll" });
  if (assignableRoles(roles).length > 0) links.push({ to: "/admin/invitations", label: "Invitations" });
  // What each role can do (#246): owners and admins (org.manage).
  if (roles.some(isDelayed)) links.push({ to: "/admin/roles", label: "Roles" });
  if (roles.some(isDelayed)) links.push({ to: "/admin/integrations", label: "Integrations" }, { to: "/admin/dashboards", label: "Dashboards" }, { to: "/admin/operations", label: "Operations" });
  // The audit trail: everyone who holds audit.read (the CPA also reaches it from Reports).
  if (roles.some((r) => isDelayed(r) || r === RoleKey.FinanceController)) links.push({ to: "/admin/audit", label: "Audit trail" });
  return links;
}

function AdminLinks({ roles }: { roles: readonly RoleKey[] }) {
  const links = adminLinks(roles);
  if (links.length === 0) return null;
  return (
    <nav aria-label="Admin screens" className="flex flex-wrap gap-3">
      {links.map((l) => (
        <Link key={l.to} to={l.to} className={button}>
          {l.label}
        </Link>
      ))}
    </nav>
  );
}

function short(p: Principal): string {
  const t = p.toText();
  return t.length > 20 ? `${t.slice(0, 11)}…${t.slice(-5)}` : t;
}

function AccessSection({ mine, scope, nodes }: { mine: readonly GrantView[]; scope: bigint; nodes: NodeView[] }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const name = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? `#${id}`;
  const grants = useQuery({ queryKey: ["grants", principal, scope.toString()], queryFn: async () => ok(await api!.list_grants(scope)) });
  const pending = useQuery({
    queryKey: ["pending", principal, scope.toString()],
    queryFn: async () => ok(await api!.list_pending_grants(scope)),
  });
  const refresh = () => qc.invalidateQueries({ predicate: (q) => ["grants", "pending", "whoami"].includes(q.queryKey[0] as string) });
  const revoke = useMutation({
    mutationFn: async (id: bigint) => ok(await api!.revoke_access(id)),
    onSuccess: refresh,
  });
  const mayChange = (g: GrantView) => assignableAt(mine, nodes, g.node_id).includes(g.role);
  // Places where this person can give at least one role.
  const places = nodes.filter((n) => !n.archived && grantableAt(mine, nodes, n.id).length > 0);

  const row = (g: GrantView, action: string) => (
    <tr key={g.id.toString()} className="border-t border-slate-200 dark:border-slate-800">
      <td className="py-2 font-mono text-xs" title={g.principal.toText()}>
        {short(g.principal)}
      </td>
      <td>{ROLE_LABEL[g.role]}</td>
      <td>{name(g.node_id)}</td>
      <td>{g.mode === AccessMode.Oversee ? "Oversee" : "Operate"}</td>
      <td>{action === "Cancel" ? `Starts ${formatNs(g.valid_from_ns)}` : g.valid_to_ns ? `Ends ${formatNs(g.valid_to_ns)}` : "No end"}</td>
      <td className="text-right">
        {g.principal.toText() !== principal && mayChange(g) && (
          <button type="button" className={button} disabled={revoke.isPending} onClick={() => revoke.mutate(g.id)}>
            {action}
          </button>
        )}
      </td>
    </tr>
  );

  return (
    <div>
      <h2 className="text-lg font-semibold">People and access</h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
        Access at {name(scope)} and everything under it. Admin and Owner access starts 24 hours after it's given, and the owner can cancel it until then.
      </p>
      {revoke.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {revoke.error.message}
        </p>
      )}
      {pending.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          Couldn't load the grants waiting to start: {pending.error.message}
        </p>
      )}
      {(pending.data?.length ?? 0) > 0 && (
        <>
          <h3 className="mt-4 text-sm font-semibold">Waiting to start</h3>
          <table className="mt-1 w-full text-left text-sm">
            <GrantHeader />
            <tbody>{pending.data!.map((g) => row(g, "Cancel"))}</tbody>
          </table>
        </>
      )}
      <table className="mt-4 w-full text-left text-sm">
        <GrantHeader />
        <tbody>{grants.data?.map((g) => row(g, "Remove"))}</tbody>
      </table>
      {grants.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {grants.error.message}
        </p>
      )}
      {places.length > 0 && <GrantForm key={scope.toString()} mine={mine} nodes={nodes} places={places} scope={scope} onDone={refresh} />}
    </div>
  );
}

function GrantHeader() {
  return (
    <thead className="text-slate-500">
      <tr>
        <th className="py-1 font-normal">Person</th>
        <th className="font-normal">Role</th>
        <th className="font-normal">Place</th>
        <th className="font-normal">Mode</th>
        <th className="font-normal">Dates</th>
        <th />
      </tr>
    </thead>
  );
}

function GrantForm({ mine, nodes, places, scope, onDone }: { mine: readonly GrantView[]; nodes: NodeView[]; places: NodeView[]; scope: bigint; onDone(): void }) {
  const { api } = useAuth();
  const [who, setWho] = useState("");
  const [place, setPlace] = useState((places.find((p) => p.id === scope) ?? places[0]).id.toString());
  const assignable = grantableAt(mine, nodes, BigInt(place));
  const [picked, setPicked] = useState<RoleKey>();
  const role = picked && assignable.includes(picked) ? picked : assignable.includes(RoleKey.Staff) ? RoleKey.Staff : assignable[0];
  const [pickedMode, setMode] = useState<"Operate" | "Oversee">();
  const mode = pickedMode && modesFor(role).includes(pickedMode) ? pickedMode : modesFor(role)[0];
  const [end, setEnd] = useState("");
  const [message, setMessage] = useState<{ error: boolean; text: string }>();
  const give = useMutation({
    mutationFn: async () => {
      let p: Principal;
      try {
        p = Principal.fromText(who.trim());
      } catch {
        throw new Error("That sign-in ID isn't valid. Ask the person to copy it from their No access screen.");
      }
      return ok(
        await api!.grant_access({
          principal: p,
          role,
          node_id: BigInt(place),
          mode: mode === "Oversee" ? AccessMode.Oversee : AccessMode.Operate,
          valid_to_ns: end ? endOfDayNs(end) : undefined,
        }),
      );
    },
    onSuccess: () => {
      setMessage({
        error: false,
        text: isDelayed(role) ? "Done. It starts in 24 hours unless the owner cancels it." : "Done. It works on their next call.",
      });
      setWho("");
      onDone();
    },
    onError: (e) => setMessage({ error: true, text: e.message }),
  });
  return (
    <form
      className="mt-6 grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-2 dark:border-slate-800"
      onSubmit={(e) => {
        e.preventDefault();
        setMessage(undefined);
        give.mutate();
      }}
    >
      <h3 className="font-semibold sm:col-span-2">Give access</h3>
      <label className="text-sm sm:col-span-2">
        Sign-in ID
        <input required value={who} onChange={(e) => setWho(e.target.value)} className={`${input} mt-1 block w-full font-mono`} />
      </label>
      <label className="text-sm">
        Role
        <select value={role} onChange={(e) => setPicked(e.target.value as RoleKey)} className={`${input} mt-1 block w-full`}>
          {assignable.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        Place
        <select value={place} onChange={(e) => setPlace(e.target.value)} className={`${input} mt-1 block w-full`}>
          {places.map((n) => (
            <option key={n.id.toString()} value={n.id.toString()}>
              {n.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        Mode
        <select value={mode} onChange={(e) => setMode(e.target.value as "Operate" | "Oversee")} className={`${input} mt-1 block w-full`}>
          {modesFor(role).map((m) => (
            <option key={m}>{m}</option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        Last day {role === RoleKey.Cpa ? "(required for a CPA)" : "(optional)"}
        <input type="date" required={role === RoleKey.Cpa} value={end} onChange={(e) => setEnd(e.target.value)} className={`${input} mt-1 block w-full`} />
      </label>
      <div className="sm:col-span-2">
        <button type="submit" disabled={give.isPending} className="rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60">
          Give access
        </button>
        {message && (
          <p role={message.error ? "alert" : "status"} className={`mt-2 text-sm ${message.error ? "text-red-700 dark:text-red-400" : "text-slate-600 dark:text-slate-400"}`}>
            {message.text}
          </p>
        )}
      </div>
    </form>
  );
}

const KIND_LABEL: Record<LimitKindKey, string> = {
  [LimitKindKey.Journal]: "Manual journals",
  [LimitKindKey.Expense]: "Expense claims and bills",
};

function LimitsSection({ roles, nodes, scope }: { roles: readonly RoleKey[]; nodes: NodeView[]; scope?: bigint }) {
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const inScope = companies.find((c) => c.id === scope || c.id === nodes.find((n) => n.id === scope)?.legal_entity_id);
  const [picked, setPicked] = useState<string>();
  const company = picked ?? inScope?.id.toString() ?? companies[0]?.id.toString();
  if (companies.length === 0) return null;
  return (
    <div>
      <h2 className="text-lg font-semibold">Approval limits</h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">Above their limit, an item goes to the next level. The owner has no limit. Only the owner changes these.</p>
      <label className="mt-3 block text-sm">
        Company{" "}
        <select aria-label="Company" value={company} onChange={(e) => setPicked(e.target.value)} className={input}>
          {companies.map((c) => (
            <option key={c.id.toString()} value={c.id.toString()}>
              {c.name}
            </option>
          ))}
        </select>
      </label>
      {company && <LimitsTable entity={BigInt(company)} canEdit={roles.includes(RoleKey.Owner)} />}
    </div>
  );
}

function LimitsTable({ entity, canEdit }: { entity: bigint; canEdit: boolean }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const limits = useQuery({
    queryKey: ["limits", principal, entity.toString()],
    queryFn: async () => ok(await api!.list_approval_limits(entity)),
  });
  if (limits.isError)
    return (
      <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
        {limits.error.message}
      </p>
    );
  return (
    <table className="mt-3 w-full text-left text-sm">
      <thead className="text-slate-500">
        <tr>
          <th className="py-1 font-normal">Item</th>
          <th className="font-normal">Role</th>
          <th className="font-normal">Approves up to</th>
        </tr>
      </thead>
      <tbody>
        {limits.data?.map((l) => (
          <LimitRow
            key={`${entity}-${l.kind}-${l.role}-${l.limit_cents ?? "none"}`}
            limit={l}
            entity={entity}
            canEdit={canEdit}
            onSaved={() => qc.invalidateQueries({ queryKey: ["limits", principal, entity.toString()] })}
          />
        ))}
      </tbody>
    </table>
  );
}

function LimitRow({ limit, entity, canEdit, onSaved }: { limit: ApprovalLimitView; entity: bigint; canEdit: boolean; onSaved(): void }) {
  const { api } = useAuth();
  const [text, setText] = useState(limit.limit_cents === undefined ? "" : (Number(limit.limit_cents) / 100).toFixed(2));
  const [error, setError] = useState<string>();
  const save = useMutation({
    mutationFn: async () => {
      const cents = parseDollars(text);
      if (cents === null) throw new Error("Enter an amount in dollars, or leave it empty for no limit.");
      return ok(await api!.set_approval_limit({ legal_entity_id: entity, kind: limit.kind, role: limit.role, limit_cents: cents }));
    },
    onSuccess: () => {
      setError(undefined);
      onSaved();
    },
    onError: (e) => setError(e.message),
  });
  const label = `${KIND_LABEL[limit.kind]}, ${ROLE_LABEL[limit.role]}`;
  return (
    <tr className="border-t border-slate-200 dark:border-slate-800">
      <td className="py-2">{KIND_LABEL[limit.kind]}</td>
      <td>{ROLE_LABEL[limit.role]}</td>
      <td>
        {canEdit ? (
          <form
            className="flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              save.mutate();
            }}
          >
            <input aria-label={label} value={text} onChange={(e) => setText(e.target.value)} placeholder="No limit" inputMode="decimal" className={`${input} w-32`} />
            <button type="submit" className={button} disabled={save.isPending}>
              Save
            </button>
            {limit.is_default && <span className="text-xs text-slate-500">Suggested</span>}
            {error && (
              <span role="alert" className="text-xs text-red-700 dark:text-red-400">
                {error}
              </span>
            )}
          </form>
        ) : (
          <span>
            {dollars(limit.limit_cents)} {limit.is_default && <span className="text-xs text-slate-500">(suggested)</span>}
          </span>
        )}
      </td>
    </tr>
  );
}
