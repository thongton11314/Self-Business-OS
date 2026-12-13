// Admin > Organization and access > Roles (#246; mockup board 24; decision 0030).
// See and change what each role can do, what differs from the defaults, and
// reset a role. The canister (#242) decides every change; this screen only
// greys out what the signed-in person can't change, for clarity.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  PermissionGroup,
  RoleKey,
  type PendingRoleChangeView,
  type PermissionInfoView,
  type RoleChangeView,
  type RoleRefArg,
  type RolesPage as RolesData,
  type RoleView,
} from "../bindings/organization/organization";
import { ROLE_LABEL } from "../nav/roles";
import { useRoles } from "../shell/Shell";

/** Plain names for permission keys: [label, note]. Unknown keys show as they are. */
export const PERMISSION_LABEL: Record<string, [string, string]> = {
  "time.read": ["See time and timesheets", "For the places the role covers"],
  "time.manage": ["Fix time entries", "Forgotten clock-outs and tags"],
  "time.approve": ["Approve timesheets", "For the places the role covers"],
  "reports.read": ["See reports", "Totals, not pay or private details"],
  "sales.read": ["See sales", "From the point of sale"],
  "sales.import": ["Import sales", "Upload a point-of-sale export"],
  "customers.read": ["See customers", "Names and visits"],
  "customers.contact": ["Contact customers", "Open phone and email, logged"],
  "customers.manage": ["Manage customers", "Edit, merge and delete on request"],
  "people.read": ["See the team", "Names, jobs and places"],
  "people.staffing": ["Schedule and staff people", "Shifts and assignments"],
  "files.share": ["Share files", "Send a file link outside the business"],
  "cash.operate": ["Run the cash drawer", "Open, count and close"],
  "org.tax_id.read": ["See tax ids", "The business's own tax numbers"],
  "access.read": ["See who has access", ""],
  "access.grant": ["Give people access", ""],
  "audit.read": ["Read the audit log", ""],
  "ledger.read": ["See the books", ""],
  "ledger.draft": ["Draft books entries", ""],
  "ledger.post": ["Post to the books", ""],
  "ledger.approve": ["Approve books entries", ""],
  "period.close": ["Close a month", ""],
  "period.signoff": ["Sign off a month", ""],
  "bank.read": ["See bank accounts", ""],
  "bank.operate": ["Match and reconcile bank lines", ""],
  "claims.review": ["Approve expense claims", ""],
  "bills.approve": ["Approve bills", ""],
  "cash.review": ["Review cash drawers", ""],
  "people.personal.read": ["See private HR details", "Pay, ID numbers, bank details"],
  "people.manage": ["Hire and change people", ""],
  "integrations.manage": ["Connect outside services", "Square, banks, email"],
  "sales.connect": ["Connect the point of sale", ""],
  "invoice.credit_approve": ["Approve invoice credits", ""],
  "time.approve_overtime": ["Approve overtime", ""],
};

export function permissionLabel(key: string): [string, string] {
  return PERMISSION_LABEL[key] ?? [key, ""];
}

const ROLE_ABOUT: Record<RoleKey, string> = {
  [RoleKey.Owner]: "Runs the business. Can do everything.",
  [RoleKey.Admin]: "Sets up the app and gives access. No money permissions.",
  [RoleKey.FinanceController]: "Oversees the books and approves.",
  [RoleKey.Accountant]: "Keeps the books for a company.",
  [RoleKey.HrManager]: "Looks after people and their details.",
  [RoleKey.LocationManager]: "Runs one location day to day.",
  [RoleKey.Staff]: "Clocks in, sends expenses, sees their own pay.",
  [RoleKey.Cpa]: "Outside accountant. Reads the books.",
};

/** A stable text key for a role reference. */
export function roleId(r: RoleRefArg): string {
  return r.__kind__ === "BuiltIn" ? `b:${r.BuiltIn}` : `c:${r.Custom}`;
}

const isCustom = (r: RoleView) => r.role.__kind__ === "Custom";

/** Permissions now different from the defaults (pending changes not counted). */
export function diffs(r: RoleView): { key: string; was: boolean; now: boolean }[] {
  const now = new Set(r.permissions);
  const was = new Set(r.defaults);
  return [...new Set([...now, ...was])].filter((k) => now.has(k) !== was.has(k)).map((k) => ({ key: k, was: was.has(k), now: now.has(k) }));
}

export type Tag = "Fixed" | "Custom" | "Waiting" | "Changed" | "Default";

export function roleTag(r: RoleView): Tag {
  if (r.fixed) return "Fixed";
  if (isCustom(r)) return "Custom";
  if (r.pending.length > 0) return "Waiting";
  if (diffs(r).length > 0) return "Changed";
  return "Default";
}

/**
 * Whether this person may switch `p` for role `r` (mirrors the canister):
 * nothing on Owner or Admin or a locked permission; owner-only permissions for
 * the owner alone; never an approval switched on for Staff or a copy of Staff.
 */
export function canSwitch(r: RoleView, p: PermissionInfoView, isOwner: boolean): boolean {
  if (r.fixed || p.group === PermissionGroup.Locked) return false;
  if (p.group === PermissionGroup.OwnerOnly && !isOwner) return false;
  if (p.approval && r.base === RoleKey.Staff && !r.permissions.includes(p.key)) return false;
  return true;
}

function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString(undefined, { weekday: "short", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}

const people = (n: number) => (n === 1 ? "1 person" : `${n} people`);

const btn = "min-h-10 rounded-md border border-slate-300 bg-white px-3 text-sm font-semibold hover:bg-slate-100 disabled:opacity-50 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800";
const primary = "min-h-10 rounded-md bg-teal-700 px-3 text-sm font-semibold text-white hover:bg-teal-800 disabled:opacity-50";
const TAG_CLASS: Record<Tag, string> = {
  Fixed: "bg-slate-100 text-slate-700 dark:bg-slate-800 dark:text-slate-300",
  Custom: "bg-teal-100 text-teal-900 dark:bg-teal-900 dark:text-teal-100",
  Waiting: "bg-orange-50 text-orange-900 dark:bg-orange-950 dark:text-orange-200",
  Changed: "bg-teal-100 text-teal-900 dark:bg-teal-900 dark:text-teal-100",
  Default: "text-slate-600 dark:text-slate-400",
};

export interface RoleActions {
  setPermission(role: RoleRefArg, permission: string, allowed: boolean): Promise<RoleChangeView>;
  cancel(id: bigint): Promise<void>;
  reset(role: RoleRefArg): Promise<number>;
  create(name: string, base: RoleKey): Promise<bigint>;
  remove(id: bigint): Promise<void>;
}

interface Props {
  data: RolesData;
  isOwner: boolean;
  actions: RoleActions;
  /** Called after any change so the list is read again. */
  onChanged?: () => void;
}

export function RolesScreen({ data, isOwner, actions, onChanged }: Props) {
  const [view, setView] = useState<"role" | "changes">("role");
  const [selected, setSelected] = useState<string>(roleId(data.roles.find((r) => !r.fixed)?.role ?? data.roles[0].role));
  const [newRole, setNewRole] = useState<{ base: RoleKey } | null>(null);
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const run = useMutation({
    mutationFn: async (f: () => Promise<string | void>) => f(),
    onSuccess: (text) => {
      setMessage(text ? { ok: true, text } : null);
      onChanged?.();
    },
    onError: (e: Error) => setMessage({ ok: false, text: e.message }),
  });
  const sel = data.roles.find((r) => roleId(r.role) === selected) ?? data.roles[0];
  const info = (key: string) => data.permissions.find((p) => p.key === key);
  const changeRows = data.roles.flatMap((r) => diffs(r).map((d) => ({ r, ...d })));
  const pending = data.roles.flatMap((r) => r.pending.map((p) => ({ r, p })));
  const custom = data.roles.filter(isCustom);
  const changeCount = changeRows.length + pending.length + custom.length;

  const flip = (r: RoleView, key: string, allowed: boolean) =>
    run.mutate(async () => {
      const c = await actions.setPermission(r.role, key, allowed);
      const label = permissionLabel(key)[0];
      return c.effective_from_ns > BigInt(Date.now()) * 1_000_000n + 60_000_000_000n ? `"${label}" for ${r.name} starts ${when(c.effective_from_ns)}.` : undefined;
    });

  return (
    <section className="max-w-6xl space-y-5">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="space-y-1">
          <p className="text-sm text-slate-600 dark:text-slate-400">Admin › Organization and access › Roles</p>
          <h1 className="text-2xl font-semibold">Roles and permissions</h1>
          <p className="text-sm">Change what each role can do. The built-in roles keep their defaults, and you can reset any of them.</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <button type="button" className={btn} aria-pressed={view === "changes"} onClick={() => setView("changes")}>
            Changes from default ({changeCount})
          </button>
          <button type="button" className={primary} onClick={() => setNewRole({ base: sel.base === RoleKey.Owner || sel.base === RoleKey.Admin ? RoleKey.Staff : sel.base })}>
            + New role
          </button>
        </div>
      </div>

      {pending.map(({ r, p }) => (
        <WaitingBanner key={p.id.toString()} role={r} change={p} isOwner={isOwner} busy={run.isPending} onCancel={() => run.mutate(() => actions.cancel(p.id))} />
      ))}

      {message && (
        <p role={message.ok ? "status" : "alert"} className={message.ok ? "text-sm text-teal-800 dark:text-teal-300" : "text-sm text-red-700 dark:text-red-400"}>
          {message.text}
        </p>
      )}

      {newRole && (
        <NewRoleForm
          base={newRole.base}
          busy={run.isPending}
          onCancel={() => setNewRole(null)}
          onCreate={(name, base) =>
            run.mutate(async () => {
              const id = await actions.create(name, base);
              setNewRole(null);
              setSelected(`c:${id}`);
              setView("role");
              return `${name} created from ${ROLE_LABEL[base]}.`;
            })
          }
        />
      )}

      <div className="flex flex-wrap items-start gap-5">
        <nav aria-label="Roles" className="flex w-full flex-col gap-1 sm:w-60">
          <RoleList title="Built-in" roles={data.roles.filter((r) => !isCustom(r))} current={view === "role" ? selected : ""} onPick={(id) => (setSelected(id), setView("role"))} />
          <RoleList title="Your roles" roles={custom} current={view === "role" ? selected : ""} onPick={(id) => (setSelected(id), setView("role"))} />
        </nav>

        <div className="min-w-0 flex-1 basis-96 space-y-4 rounded-xl border border-slate-200 bg-white p-5 dark:border-slate-800 dark:bg-slate-900">
          {view === "changes" ? (
            <Changes
              rows={changeRows}
              pending={pending}
              custom={custom}
              info={info}
              isOwner={isOwner}
              busy={run.isPending}
              onUndo={(r, key, was) => flip(r, key, was)}
              onCancel={(id) => run.mutate(() => actions.cancel(id))}
              onOpen={(r) => (setSelected(roleId(r.role)), setView("role"))}
            />
          ) : (
            <RoleDetail
              role={sel}
              permissions={data.permissions}
              isOwner={isOwner}
              busy={run.isPending}
              onFlip={(key, allowed) => flip(sel, key, allowed)}
              onCopy={() => setNewRole({ base: sel.base === RoleKey.Owner || sel.base === RoleKey.Admin ? RoleKey.Staff : sel.base })}
              onReset={() =>
                run.mutate(async () => {
                  const n = await actions.reset(sel.role);
                  return n === 0 ? `${sel.name} already matches its defaults.` : `${sel.name} is back to its defaults.`;
                })
              }
              onDelete={() =>
                run.mutate(async () => {
                  if (sel.role.__kind__ !== "Custom") return;
                  await actions.remove(sel.role.Custom);
                  setSelected(roleId(data.roles[0].role));
                  return `${sel.name} deleted.`;
                })
              }
            />
          )}
        </div>
      </div>
    </section>
  );
}

function RoleList({ title, roles, current, onPick }: { title: string; roles: RoleView[]; current: string; onPick: (id: string) => void }) {
  if (roles.length === 0) return null;
  return (
    <>
      <h2 className="px-3 pt-2 text-xs font-semibold uppercase text-slate-600 dark:text-slate-400">{title}</h2>
      {roles.map((r) => {
        const id = roleId(r.role);
        const on = id === current;
        const tag = roleTag(r);
        return (
          <button
            key={id}
            type="button"
            aria-current={on ? "page" : undefined}
            onClick={() => onPick(id)}
            className={`flex min-h-11 items-center justify-between gap-2 rounded-md px-3 py-2 text-left text-sm font-semibold ${on ? "bg-teal-50 text-teal-900 dark:bg-teal-950 dark:text-teal-100" : "hover:bg-slate-100 dark:hover:bg-slate-800"}`}
          >
            <span className="flex flex-col">
              {r.name}
              <span className="text-xs font-normal text-slate-600 dark:text-slate-400">{people(r.people)}</span>
            </span>
            <span className={`rounded-full px-2 py-0.5 text-xs font-semibold ${TAG_CLASS[tag]}`}>{tag}</span>
          </button>
        );
      })}
    </>
  );
}

function WaitingBanner({ role, change, isOwner, busy, onCancel }: { role: RoleView; change: PendingRoleChangeView; isOwner: boolean; busy: boolean; onCancel: () => void }) {
  const label = permissionLabel(change.permission)[0];
  return (
    <div role="status" className="flex flex-wrap items-center gap-3 rounded-lg border border-orange-200 bg-orange-50 px-4 py-3 text-sm dark:border-orange-900 dark:bg-orange-950">
      <span className="flex-1 basis-72">
        <strong>Waiting 24 hours:</strong> the owner {change.allowed ? "gave" : "took away from"} {role.name} "{label}". It starts {when(change.effective_from_ns)}. The owner was emailed.
      </span>
      {isOwner && (
        <button type="button" className={btn} disabled={busy} onClick={onCancel}>
          Cancel change
        </button>
      )}
    </div>
  );
}

function NewRoleForm({ base, busy, onCancel, onCreate }: { base: RoleKey; busy: boolean; onCancel: () => void; onCreate: (name: string, base: RoleKey) => void }) {
  const [name, setName] = useState("");
  const [from, setFrom] = useState<RoleKey>(base);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (name.trim()) onCreate(name.trim(), from);
  };
  const bases = Object.values(RoleKey).filter((k) => k !== RoleKey.Owner && k !== RoleKey.Admin);
  return (
    <form onSubmit={submit} aria-label="New role" className="flex flex-wrap items-end gap-3 rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <label className="flex flex-col gap-1 text-sm">
        Name
        <input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} className="min-h-10 rounded-md border border-slate-300 px-2 dark:border-slate-700 dark:bg-slate-950" required />
      </label>
      <label className="flex flex-col gap-1 text-sm">
        Copy from
        <select value={from} onChange={(e) => setFrom(e.target.value as RoleKey)} className="min-h-10 rounded-md border border-slate-300 px-2 dark:border-slate-700 dark:bg-slate-950">
          {bases.map((k) => (
            <option key={k} value={k}>
              {ROLE_LABEL[k]}
            </option>
          ))}
        </select>
      </label>
      <button type="submit" className={primary} disabled={busy || !name.trim()}>
        Create role
      </button>
      <button type="button" className={btn} onClick={onCancel}>
        Cancel
      </button>
      <p className="basis-full text-xs text-slate-600 dark:text-slate-400">A new role starts with the defaults of the role it's copied from. Who can give it and where follow that role.</p>
    </form>
  );
}

interface DetailProps {
  role: RoleView;
  permissions: PermissionInfoView[];
  isOwner: boolean;
  busy: boolean;
  onFlip: (key: string, allowed: boolean) => void;
  onCopy: () => void;
  onReset: () => void;
  onDelete: () => void;
}

function RoleDetail({ role, permissions, isOwner, busy, onFlip, onCopy, onReset, onDelete }: DetailProps) {
  const custom = isCustom(role);
  const waiting = new Map(role.pending.map((p) => [p.permission, p]));
  const group = (g: PermissionGroup) => permissions.filter((p) => p.group === g);
  const row = (p: PermissionInfoView) => {
    const [label, note] = permissionLabel(p.key);
    const on = role.permissions.includes(p.key);
    const editable = canSwitch(role, p, isOwner);
    const w = waiting.get(p.key);
    const staffNote = p.approval && role.base === RoleKey.Staff ? "Staff can never approve" : "";
    const sub = w ? `Waiting: ${w.allowed ? "on" : "off"} from ${when(w.effective_from_ns)}` : staffNote || note || (p.group === PermissionGroup.OwnerOnly ? "Owner only" : "");
    return (
      <label
        key={p.key}
        className={`flex min-h-11 items-center justify-between gap-3 rounded-md border border-slate-200 px-3 py-1.5 text-sm dark:border-slate-800 ${editable ? "" : "bg-slate-50 dark:bg-slate-950"}`}
      >
        <span className="flex flex-col">
          {label}
          {sub && <span className="text-xs text-slate-600 dark:text-slate-400">{sub}</span>}
        </span>
        <input type="checkbox" className="h-5 w-5 accent-teal-700" checked={on} disabled={!editable || busy} onChange={() => onFlip(p.key, !on)} />
      </label>
    );
  };
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="text-lg font-bold">{role.name}</h2>
          <p className="text-sm">{custom ? `Copied from ${ROLE_LABEL[role.base]}.` : ROLE_ABOUT[role.base]}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          {!role.fixed && (
            <button type="button" className={btn} onClick={onCopy}>
              Copy as new role
            </button>
          )}
          {custom ? (
            <button type="button" className={btn} disabled={busy || role.people > 0} onClick={onDelete}>
              Delete role
            </button>
          ) : (
            !role.fixed && (
              <button type="button" className={btn} disabled={busy} onClick={onReset}>
                Reset to default
              </button>
            )
          )}
        </div>
      </div>
      {custom && role.people > 0 && (
        <p className="text-sm text-slate-700 dark:text-slate-300">
          {people(role.people)} hold{role.people === 1 ? "s" : ""} this role. Give them another role (Admin, access) before deleting it.
        </p>
      )}
      {role.fixed && <p className="rounded-md bg-slate-100 px-3 py-2 text-sm dark:bg-slate-800">This role can't be changed. Owner and Admin always keep their default permissions.</p>}
      <section aria-labelledby="roles-everyday" className="space-y-2">
        <h3 id="roles-everyday" className="font-bold">
          Everyday
        </h3>
        <p className="text-xs text-slate-600 dark:text-slate-400">Admins and the owner can change these. They apply right away.</p>
        {group(PermissionGroup.Everyday).map(row)}
      </section>
      <section aria-labelledby="roles-money" className="space-y-2">
        <h3 id="roles-money" className="font-bold">
          Money and private details · owner only
        </h3>
        <p className="text-xs text-slate-600 dark:text-slate-400">Only the owner can change these. Giving one waits 24 hours, and the owner gets an email. Taking one away applies at once.</p>
        {group(PermissionGroup.OwnerOnly).map(row)}
      </section>
      <section aria-labelledby="roles-always" className="space-y-1 rounded-md bg-slate-100 px-4 py-3 dark:bg-slate-800">
        <h3 id="roles-always" className="font-bold">
          Always on, for everyone
        </h3>
        <p className="text-sm">Nobody approves their own entry. Staff never get approval permissions. Owner-only powers stay with the owner. Approval amounts are set on the Limits screen.</p>
      </section>
    </div>
  );
}

interface ChangesProps {
  rows: { r: RoleView; key: string; was: boolean; now: boolean }[];
  pending: { r: RoleView; p: PendingRoleChangeView }[];
  custom: RoleView[];
  info: (key: string) => PermissionInfoView | undefined;
  isOwner: boolean;
  busy: boolean;
  onUndo: (r: RoleView, key: string, was: boolean) => void;
  onCancel: (id: bigint) => void;
  onOpen: (r: RoleView) => void;
}

function Changes({ rows, pending, custom, info, isOwner, busy, onUndo, onCancel, onOpen }: ChangesProps) {
  const onOff = (b: boolean) => (b ? "On" : "Off");
  const empty = rows.length + pending.length + custom.length === 0;
  return (
    <div className="space-y-3">
      <h2 className="text-lg font-bold">Changes from default</h2>
      <p className="text-sm">Every change is kept in the audit log with who made it, and what it was before and after.</p>
      {empty ? (
        <p className="text-sm">Every role matches its defaults.</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full min-w-[560px] text-left text-sm">
            <thead className="text-xs text-slate-600 dark:text-slate-400">
              <tr>
                <th scope="col" className="py-2 pr-3">
                  Role
                </th>
                <th scope="col" className="py-2 pr-3">
                  Permission
                </th>
                <th scope="col" className="py-2 pr-3">
                  Default
                </th>
                <th scope="col" className="py-2 pr-3">
                  Now
                </th>
                <th scope="col" className="py-2">
                  <span className="sr-only">Action</span>
                </th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
              {rows.map(({ r, key, was, now }) => {
                const owner = info(key)?.group !== PermissionGroup.Everyday;
                return (
                  <tr key={`${roleId(r.role)}-${key}`}>
                    <th scope="row" className="py-2 pr-3 font-semibold">
                      {r.name}
                    </th>
                    <td className="py-2 pr-3">{permissionLabel(key)[0]}</td>
                    <td className="py-2 pr-3">{onOff(was)}</td>
                    <td className="py-2 pr-3">{onOff(now)}</td>
                    <td className="py-2">
                      {(isOwner || !owner) && (
                        <button type="button" className={btn} disabled={busy} onClick={() => onUndo(r, key, was)} aria-label={`Undo ${permissionLabel(key)[0]} for ${r.name}`}>
                          Undo
                        </button>
                      )}
                    </td>
                  </tr>
                );
              })}
              {pending.map(({ r, p }) => (
                <tr key={`p-${p.id}`}>
                  <th scope="row" className="py-2 pr-3 font-semibold">
                    {r.name}
                  </th>
                  <td className="py-2 pr-3">{permissionLabel(p.permission)[0]}</td>
                  <td className="py-2 pr-3">{onOff(r.defaults.includes(p.permission))}</td>
                  <td className="py-2 pr-3">Waiting until {when(p.effective_from_ns)}</td>
                  <td className="py-2">
                    {isOwner && (
                      <button type="button" className={btn} disabled={busy} onClick={() => onCancel(p.id)} aria-label={`Cancel ${permissionLabel(p.permission)[0]} for ${r.name}`}>
                        Cancel
                      </button>
                    )}
                  </td>
                </tr>
              ))}
              {custom.map((r) => (
                <tr key={`c-${roleId(r.role)}`}>
                  <th scope="row" className="py-2 pr-3 font-semibold">
                    {r.name}
                  </th>
                  <td className="py-2 pr-3">New role, copied from {ROLE_LABEL[r.base]}</td>
                  <td className="py-2 pr-3">-</td>
                  <td className="py-2 pr-3">{diffs(r).length === 1 ? "1 change" : `${diffs(r).length} changes`}</td>
                  <td className="py-2">
                    <button type="button" className={btn} onClick={() => onOpen(r)} aria-label={`Open ${r.name}`}>
                      Open
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

/** The Roles screen with its data: shown to people with org.manage; the canister checks. */
export function RolesPage() {
  const { api, principal } = useAuth();
  const roles = useRoles();
  const qc = useQueryClient();
  const key = ["roles", principal];
  const data = useQuery({ queryKey: key, queryFn: async () => ok(await api!.list_roles()), enabled: !!api });
  if (data.isPending) return <p>Loading…</p>;
  if (data.isError) return <p role="alert">{(data.error as Error).message}</p>;
  const actions: RoleActions = {
    setPermission: async (role, permission, allowed) => ok(await api!.set_role_permission({ role, permission, allowed })),
    cancel: async (id) => void ok(await api!.cancel_role_change(id)),
    reset: async (role) => Number(ok(await api!.reset_role(role))),
    create: async (name, base) => BigInt(ok(await api!.create_custom_role({ name, base }))),
    remove: async (id) => void ok(await api!.delete_custom_role(id)),
  };
  return <RolesScreen data={data.data} isOwner={roles.includes(RoleKey.Owner)} actions={actions} onChanged={() => void qc.invalidateQueries({ queryKey: key })} />;
}
