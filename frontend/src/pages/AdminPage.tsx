// Settings home and the People tabs (0102): people's access at the current scope,
// and approval limits per company (#75). The canister decides every rule; these
// screens only reflect them.
import { PersonLabel, SignInId, usePeopleNames } from "../people/names";
import { DigestSection } from "./DigestSection";
import { HeldMoves, MoveSignIn } from "../security/SignInMove";
import { Principal } from "@icp-sdk/core/principal";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearch } from "@tanstack/react-router";
import { Fragment, useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AccessMode, LimitKindKey, NodeKindKey, RoleKey, type ApprovalLimitView, type GrantView, type NodeView } from "../bindings/organization/organization";
import { ROLE_LABEL, assignableAt, assignableRoles, grantableAt, hasOwnerPowers, isDelayed, modesFor } from "../nav/roles";
import { isStaffPlace } from "../nav/roles-label";
import { settingsHiddenFor, useMe, useNodes, useOwners } from "../shell/data";
import { useRoles, useScope } from "../shell/Shell";
import { SETTINGS_SECTION, SETTINGS_SUBS, menuGroups, type MenuSub, type SettingsSection } from "../nav/menus";
import { InvitationsPage } from "./InvitationsPage";
import { OwnerAlerts } from "./IntegrationsPage";
import { rolesAt } from "../nav/scope";
import { dateLocale, getLang, translate, useT, type MessageKey } from "../i18n";
import { FIELD } from "../ui/controls";

const NS_PER_MS = 1_000_000n;

export function formatNs(ns: bigint): string {
  return new Date(Number(ns / NS_PER_MS)).toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
}

/** The end of a local calendar day, in nanoseconds (grants end at close of the last day). */
export function endOfDayNs(date: string): bigint {
  const [y, m, d] = date.split("-").map(Number);
  return BigInt(new Date(y, m - 1, d, 23, 59, 59, 999).getTime()) * NS_PER_MS;
}

export function dollars(cents: bigint | undefined): string {
  if (cents === undefined) return translate(getLang(), "admin.noLimit");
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

const input = FIELD;
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 dark:border-slate-700 dark:hover:bg-slate-800";

/**
 * Settings home (0102, board 2 of the Settings mockup): every tab this person can
 * open, under Your business, People and The app, with one line on what each does.
 * The cards come from the same list as the menu, so the two never disagree.
 */
export function AdminPage() {
  const roles = useRoles();
  const { t } = useT();
  const owners = useOwners(roles.some(isDelayed));
  const tabs = settingsTabs(roles, settingsHiddenFor(roles, owners.data?.admins.length));
  return (
    <section className="max-w-5xl space-y-8">
      <div>
        <h1 className="text-2xl font-semibold">{t("admin.title")}</h1>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t("settings.intro")}</p>
      </div>
      {SECTIONS.map((section) => {
        const list = tabs.filter((tab) => SETTINGS_SECTION[tab.id] === section);
        if (list.length === 0) return null;
        return (
          <section key={section} aria-labelledby={`settings-${section}`}>
            <h2 id={`settings-${section}`} className="text-sm font-semibold tracking-wide text-slate-500 uppercase dark:text-slate-400">
              {t(`settings.section.${section}`)}
            </h2>
            <ul className="mt-3 grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
              {list.map((tab) => (
                <li key={tab.id}>
                  <Link
                    to={tab.path}
                    className="flex h-full flex-col gap-1 rounded-lg border border-slate-200 p-4 hover:border-teal-600 focus-visible:border-teal-600 dark:border-slate-800 dark:hover:border-teal-400"
                  >
                    <span className="font-semibold">{t(`menu.sub.${tab.id}` as MessageKey)}</span>
                    <span className="text-sm text-slate-600 dark:text-slate-400">{t(`settings.job.${tab.id}` as MessageKey)}</span>
                  </Link>
                </li>
              ))}
            </ul>
          </section>
        );
      })}
      {roles.some(isDelayed) && (
        <p className="text-sm text-slate-600 dark:text-slate-400">
          <Link to="/setup" className="text-teal-700 underline-offset-2 hover:underline dark:text-teal-400">
            {t("admin.link.setup")}
          </Link>
        </p>
      )}
    </section>
  );
}

const SECTIONS: SettingsSection[] = ["business", "people", "app"];

/** The Settings tabs these roles open, in menu order, less the technical ones an owner doesn't see while there is a Global Admin (0088). */
export function settingsTabs(roles: readonly RoleKey[], settingsHidden = false): MenuSub[] {
  return menuGroups(roles, undefined, settingsHidden ? SETTINGS_SUBS : []).find((g) => g.id === "settings")?.children ?? [];
}

/** People and access (0102): who has access, adding someone, and the 90-day review, on one tab. */
export function AccessPage() {
  const scope = useScope();
  const nodes = useNodes(true).data ?? [];
  const mine = useMe().data?.grants ?? [];
  const held = mine.filter((g) => g.mode === AccessMode.Operate).map((g) => g.role);
  const { t } = useT();
  const qc = useQueryClient();
  // Old invitation links arrive as ?add=new and open on the invite form.
  const search = useSearch({ strict: false }) as { add?: string };
  const [add, setAdd] = useState<"existing" | "new" | undefined>(() => (search.add === "new" ? "new" : undefined));
  const places = nodes.filter((n) => !n.archived && grantableAt(mine, nodes, n.id).length > 0);
  const canGive = scope !== undefined && places.length > 0;
  const canInvite = assignableRoles(held).length > 0;
  const refresh = () => qc.invalidateQueries({ predicate: (q) => ["grants", "pending", "whoami"].includes(q.queryKey[0] as string) });
  const pick = "rounded-md border border-slate-300 px-3 py-2 text-sm dark:border-slate-700";
  return (
    <section className="max-w-4xl space-y-8">
      <div>
        <h1 className="text-2xl font-semibold">{t("menu.sub.access")}</h1>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t("settings.job.access")}</p>
      </div>
      {hasOwnerPowers(held) && (
        <div className="flex flex-wrap items-center gap-3 rounded-lg border border-amber-300 bg-amber-50 p-4 dark:border-amber-800 dark:bg-amber-950">
          <p className="min-w-0 flex-1 text-sm">
            <span className="font-semibold">{t("access.reviewTitle")}</span> {t("access.reviewHelp")}
          </p>
          <Link to="/admin/access-review" className="rounded-md border border-amber-700 bg-white px-3 py-2 text-sm font-medium text-amber-900 dark:bg-slate-900 dark:text-amber-200">
            {t("access.reviewOpen")}
          </Link>
        </div>
      )}
      {scope !== undefined && <AccessSection mine={mine} scope={scope} nodes={nodes} />}
      {(canGive || canInvite) && (
        <section aria-labelledby="add-someone">
          <h2 id="add-someone" className="text-lg font-semibold">
            {t("access.add")}
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("access.addHelp")}</p>
          <div className="mt-3 flex flex-wrap gap-2">
            {canGive && (
              <button type="button" aria-pressed={add === "existing"} className={`${pick} ${add === "existing" ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => setAdd("existing")}>
                {t("access.addExisting")}
              </button>
            )}
            {canInvite && (
              <button type="button" aria-pressed={add === "new"} className={`${pick} ${add === "new" ? "bg-teal-50 font-semibold dark:bg-teal-950" : ""}`} onClick={() => setAdd("new")}>
                {t("access.addNew")}
              </button>
            )}
          </div>
          {add === "existing" && canGive && <GrantForm key={scope!.toString()} mine={mine} nodes={nodes} places={places} scope={scope!} onDone={refresh} />}
          {add === "new" && canInvite && (
            <div className="mt-4">
              <InvitationsPage embedded />
            </div>
          )}
        </section>
      )}
    </section>
  );
}

/** Approval rules (0102): amount limits, and who checks bookkeeping entries. */
export function ApprovalsPage() {
  const scope = useScope();
  const nodes = useNodes(true).data ?? [];
  const grants = useMe().data?.grants ?? [];
  const roles = rolesAt(
    grants.filter((g) => g.mode === AccessMode.Operate),
    nodes,
    scope,
  );
  const { t } = useT();
  return (
    <section className="max-w-4xl space-y-10">
      <div>
        <h1 className="text-2xl font-semibold">{t("menu.sub.approvals")}</h1>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t("settings.job.approvals")}</p>
      </div>
      <LimitsSection roles={roles} nodes={nodes} scope={scope} />
      {roles.includes(RoleKey.Owner) && <ChecksSection />}
    </section>
  );
}

/** Alerts and emails (0102): where owner alerts go, and the weekly digest. */
export function AlertsPage() {
  const grants = useMe().data?.grants ?? [];
  const { t } = useT();
  return (
    <section className="max-w-3xl space-y-10">
      <div>
        <h1 className="text-2xl font-semibold">{t("menu.sub.alerts")}</h1>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t("settings.job.alerts")}</p>
      </div>
      <OwnerAlerts />
      {grants.some((g) => g.mode === AccessMode.Operate && isDelayed(g.role)) && <DigestSection />}
    </section>
  );
}

/**
 * One row per person, role, place and dates (#366): the owner's Operate and
 * Oversee grants read as one line instead of two identical-looking ones.
 */
export function groupGrants(grants: readonly GrantView[]): GrantView[][] {
  const groups = new Map<string, GrantView[]>();
  for (const g of grants) {
    const key = [g.principal.toText(), g.role, g.node_id, g.valid_from_ns, g.valid_to_ns ?? ""].join("|");
    groups.set(key, [...(groups.get(key) ?? []), g]);
  }
  // Operate first, then Oversee, so the row reads the same every time.
  return [...groups.values()].map((list) => [...list].sort((a, b) => (a.mode === b.mode ? 0 : a.mode === AccessMode.Operate ? -1 : 1)));
}

function AccessSection({ mine, scope, nodes }: { mine: readonly GrantView[]; scope: bigint; nodes: NodeView[] }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const { t } = useT();
  const name = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? `#${id}`;
  const grants = useQuery({ queryKey: ["grants", principal, scope.toString()], queryFn: async () => ok(await api!.list_grants(scope)) });
  const pending = useQuery({
    queryKey: ["pending", principal, scope.toString()],
    queryFn: async () => ok(await api!.list_pending_grants(scope)),
  });
  const refresh = () => qc.invalidateQueries({ predicate: (q) => ["grants", "pending", "whoami"].includes(q.queryKey[0] as string) });
  // A grouped row removes each of its grants (Operate and Oversee together).
  const revoke = useMutation({
    mutationFn: async (ids: readonly bigint[]) => {
      for (const id of ids) ok(await api!.revoke_access(id));
    },
    onSuccess: refresh,
  });
  const names = usePeopleNames();
  const [changing, setChanging] = useState<bigint>();
  // Only the owner or a Global Admin moves a lost sign-in to a new device (#376, 0088).
  const isOwner = mine.some((g) => (g.role === RoleKey.Owner || g.role === RoleKey.Admin) && g.mode === AccessMode.Operate && g.valid_to_ns === undefined);
  const mayChange = (g: GrantView) => assignableAt(mine, nodes, g.node_id).includes(g.role);

  const row = (group: readonly GrantView[], pendingRow: boolean) => {
    const g = group[0];
    const canChangeRole = !pendingRow && g.role !== RoleKey.Owner && g.principal.toText() !== principal && mayChange(g);
    return (
      <Fragment key={g.id.toString()}>
        <tr className="border-t border-slate-200 dark:border-slate-800">
          <td className="py-2">
            <PersonLabel principal={g.principal.toText()} names={names} me={principal} />
            <SignInId principal={g.principal.toText()} />
          </td>
          <td>{ROLE_LABEL[g.role]}</td>
          <td>{name(g.node_id)}</td>
          <td>{group.map((x) => (x.mode === AccessMode.Oversee ? t("admin.oversee") : t("admin.operate"))).join(", ")}</td>
          <td>{pendingRow ? t("admin.starts", { when: formatNs(g.valid_from_ns) }) : g.valid_to_ns ? t("admin.ends", { when: formatNs(g.valid_to_ns) }) : t("admin.noEnd")}</td>
          <td className="text-right">
            <span className="inline-flex flex-wrap justify-end gap-2">
              {!pendingRow && isOwner && api && g.role !== RoleKey.Owner && g.principal.toText() !== principal && (
                <MoveSignIn api={api} principal={g.principal.toText()} name={names.get(g.principal.toText())?.name ?? g.principal.toText().slice(0, 11)} />
              )}
              {canChangeRole && (
                <button type="button" className={button} aria-expanded={changing === g.id} onClick={() => setChanging(changing === g.id ? undefined : g.id)}>
                  {t("admin.changeRole")}
                </button>
              )}
              {g.principal.toText() !== principal && mayChange(g) && (
                <button type="button" className={button} disabled={revoke.isPending} onClick={() => revoke.mutate(group.map((x) => x.id))}>
                  {pendingRow ? t("admin.cancel") : t("admin.remove")}
                </button>
              )}
            </span>
          </td>
        </tr>
        {canChangeRole && changing === g.id && (
          <tr>
            <td colSpan={6} className="pb-3">
              <ChangeRoleForm
                grant={g}
                roles={grantableAt(mine, nodes, g.node_id).filter((r) => r !== g.role && r !== RoleKey.Owner)}
                name={names.get(g.principal.toText())?.name ?? g.principal.toText().slice(0, 11)}
                onDone={() => {
                  setChanging(undefined);
                  refresh();
                }}
              />
            </td>
          </tr>
        )}
      </Fragment>
    );
  };
  // People holding more than one role from before one role per person (0048).
  const stacked = moreThanOneRole(grants.data ?? []);
  // Staff given for a whole company or more, from before #673: kept, flagged to move.
  const tooWide = staffAboveAPlace(grants.data ?? [], nodes);

  return (
    <div>
      <h2 className="text-lg font-semibold">{t("admin.access")}</h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("admin.accessHelp", { place: name(scope) })}</p>
      {isOwner && api && <HeldMoves api={api} />}
      {revoke.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {revoke.error.message}
        </p>
      )}
      {pending.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {t("admin.pendingError", { error: pending.error.message })}
        </p>
      )}
      {(pending.data?.length ?? 0) > 0 && (
        <>
          <h3 className="mt-4 text-sm font-semibold">{t("admin.waiting")}</h3>
          <div className="table-wrap mt-1">
            <table className="w-full text-left text-sm">
              <GrantHeader />
              <tbody>{groupGrants(pending.data!).map((g) => row(g, true))}</tbody>
            </table>
          </div>
        </>
      )}
      <div className="table-wrap mt-4">
        <table className="w-full text-left text-sm">
          <GrantHeader />
          <tbody>{groupGrants(grants.data ?? []).map((g) => row(g, false))}</tbody>
        </table>
      </div>
      {grants.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {grants.error.message}
        </p>
      )}
      {stacked.length > 0 && (
        <section aria-labelledby="more-than-one-role" className="mt-4 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm dark:border-amber-800 dark:bg-amber-950">
          <h3 id="more-than-one-role" className="font-semibold">
            {t("admin.moreThanOne")}
          </h3>
          <p className="mt-1 text-slate-700 dark:text-slate-300">{t("admin.moreThanOneHelp")}</p>
          <ul className="mt-2 list-disc pl-5">
            {stacked.map(([who, roles]) => (
              <li key={who}>
                {names.get(who)?.name ?? who.slice(0, 11)}: {roles.map((r) => ROLE_LABEL[r]).join(", ")}
              </li>
            ))}
          </ul>
        </section>
      )}
      {tooWide.length > 0 && (
        <section aria-labelledby="staff-too-wide" className="mt-4 rounded-lg border border-amber-300 bg-amber-50 p-3 text-sm dark:border-amber-800 dark:bg-amber-950">
          <h3 id="staff-too-wide" className="font-semibold">
            {t("admin.staffTooWide")}
          </h3>
          <p className="mt-1 text-slate-700 dark:text-slate-300">{t("admin.staffTooWideHelp")}</p>
          <ul className="mt-2 list-disc pl-5">
            {tooWide.map((g) => (
              <li key={g.id.toString()}>
                {names.get(g.principal.toText())?.name ?? g.principal.toText().slice(0, 11)}: {name(g.node_id)}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

/// Staff grants above an office or location (#673): they show every location
/// under them, so the owner moves each one to the person's own place.
export function staffAboveAPlace(grants: readonly GrantView[], nodes: readonly NodeView[]): GrantView[] {
  return grants.filter((g) => g.role === RoleKey.Staff && !isStaffPlace(nodes.find((n) => n.id === g.node_id)?.kind));
}

/// People who hold more than one different role, with those roles (0048).
export function moreThanOneRole(grants: readonly GrantView[]): [string, RoleKey[]][] {
  const by = new Map<string, Set<RoleKey>>();
  for (const g of grants) {
    const who = g.principal.toText();
    by.set(who, (by.get(who) ?? new Set()).add(g.role));
  }
  return [...by.entries()].filter(([, roles]) => roles.size > 1).map(([who, roles]) => [who, [...roles]]);
}

/// Changes someone's role in place of a second invite (0048): the old role
/// ends when the new one starts.
function ChangeRoleForm({ grant, roles, name, onDone }: { grant: GrantView; roles: readonly RoleKey[]; name: string; onDone(): void }) {
  const { api } = useAuth();
  const { t } = useT();
  const [picked, setPicked] = useState<RoleKey>();
  const role = picked && roles.includes(picked) ? picked : roles[0];
  const [pickedMode, setMode] = useState<"Operate" | "Oversee">();
  const mode = role === undefined ? "Operate" : pickedMode && modesFor(role).includes(pickedMode) ? pickedMode : modesFor(role)[0];
  const change = useMutation({
    mutationFn: async () =>
      ok(
        await api!.change_role({
          grant_id: grant.id,
          role: role!,
          node_id: undefined,
          mode: mode === "Oversee" ? AccessMode.Oversee : AccessMode.Operate,
          custom_role_id: undefined,
        }),
      ),
    onSuccess: onDone,
  });
  if (role === undefined) return <p className="text-sm text-slate-600 dark:text-slate-400">{t("admin.noOtherRole")}</p>;
  return (
    <form
      aria-label={t("admin.changeRoleFor", { name })}
      className="grid gap-3 rounded-lg border border-slate-200 p-3 sm:grid-cols-3 dark:border-slate-800"
      onSubmit={(e) => {
        e.preventDefault();
        change.mutate();
      }}
    >
      <label className="text-sm">
        {t("admin.newRole")}
        <select value={role} onChange={(e) => setPicked(e.target.value as RoleKey)} className={`${input} mt-1 block w-full`}>
          {roles.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("admin.col.mode")}
        <select value={mode} onChange={(e) => setMode(e.target.value as "Operate" | "Oversee")} className={`${input} mt-1 block w-full`}>
          {modesFor(role).map((m) => (
            <option key={m} value={m}>
              {m === "Oversee" ? t("admin.oversee") : t("admin.operate")}
            </option>
          ))}
        </select>
      </label>
      <div className="self-end">
        <button type="submit" disabled={change.isPending} className="rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60">
          {t("admin.changeRole")}
        </button>
      </div>
      <p className="text-sm text-slate-600 sm:col-span-3 dark:text-slate-400">
        {t(isDelayed(role) ? "admin.changeWaits" : [RoleKey.HrManager, RoleKey.Accountant, RoleKey.FinanceController].includes(role) ? "admin.changeMayWait" : "admin.changeNow", {
          from: ROLE_LABEL[grant.role],
        })}
      </p>
      {change.isError && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-3 dark:text-red-400">
          {change.error.message}
        </p>
      )}
    </form>
  );
}

function GrantHeader() {
  const { t } = useT();
  return (
    <thead className="text-slate-500">
      <tr>
        <th className="py-1 font-normal">{t("admin.col.person")}</th>
        <th className="font-normal">{t("admin.col.role")}</th>
        <th className="font-normal">{t("admin.col.place")}</th>
        <th className="font-normal">{t("admin.col.mode")}</th>
        <th className="font-normal">{t("admin.col.dates")}</th>
        <th />
      </tr>
    </thead>
  );
}

function GrantForm({ mine, nodes, places, scope, onDone }: { mine: readonly GrantView[]; nodes: NodeView[]; places: NodeView[]; scope: bigint; onDone(): void }) {
  const { api } = useAuth();
  const { t } = useT();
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
        throw new Error(t("admin.badId"));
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
        text: isDelayed(role) ? t("admin.doneDelayed") : t("admin.doneNow"),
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
      <h3 className="font-semibold sm:col-span-2">{t("admin.give")}</h3>
      <label className="text-sm sm:col-span-2">
        {t("admin.signInId")}
        <input required value={who} onChange={(e) => setWho(e.target.value)} className={`${input} mt-1 block w-full font-mono`} />
      </label>
      <label className="text-sm">
        {t("admin.col.role")}
        <select value={role} onChange={(e) => setPicked(e.target.value as RoleKey)} className={`${input} mt-1 block w-full`}>
          {assignable.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("admin.col.place")}
        <select value={place} onChange={(e) => setPlace(e.target.value)} className={`${input} mt-1 block w-full`}>
          {places.map((n) => (
            <option key={n.id.toString()} value={n.id.toString()}>
              {n.name}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("admin.col.mode")}
        <select value={mode} onChange={(e) => setMode(e.target.value as "Operate" | "Oversee")} className={`${input} mt-1 block w-full`}>
          {modesFor(role).map((m) => (
            <option key={m} value={m}>
              {m === "Oversee" ? t("admin.oversee") : t("admin.operate")}
            </option>
          ))}
        </select>
      </label>
      <label className="text-sm">
        {t("admin.lastDay")} {role === RoleKey.Cpa ? t("admin.cpaRequired") : t("admin.optional")}
        <input type="date" required={role === RoleKey.Cpa} value={end} onChange={(e) => setEnd(e.target.value)} className={`${input} mt-1 block w-full`} />
      </label>
      <div className="sm:col-span-2">
        <button type="submit" disabled={give.isPending} className="rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60">
          {t("admin.give")}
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

const KIND_LABEL: Record<LimitKindKey, MessageKey> = {
  [LimitKindKey.Journal]: "admin.kind.journal",
  [LimitKindKey.Expense]: "admin.kind.expense",
};

function LimitsSection({ roles, nodes, scope }: { roles: readonly RoleKey[]; nodes: NodeView[]; scope?: bigint }) {
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const inScope = companies.find((c) => c.id === scope || c.id === nodes.find((n) => n.id === scope)?.legal_entity_id);
  const [picked, setPicked] = useState<string>();
  const company = picked ?? inScope?.id.toString() ?? companies[0]?.id.toString();
  const { t } = useT();
  if (companies.length === 0) return null;
  return (
    <div>
      <h2 className="text-lg font-semibold">{t("admin.limits")}</h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("admin.limitsHelp")}</p>
      <label className="mt-3 block text-sm">
        {t("admin.company")}{" "}
        <select aria-label={t("admin.company")} value={company} onChange={(e) => setPicked(e.target.value)} className={input}>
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

/** Who checks each company's bookkeeping entries (decision 0083, board 127). */
export function ChecksSection() {
  const { api, principal } = useAuth();
  const { t } = useT();
  const checks = useQuery({
    queryKey: ["bookkeeping-checks", principal],
    queryFn: async () => ok(await api!.bookkeeping_checks()),
    enabled: !!api,
  });
  return (
    <div>
      <h2 className="text-lg font-semibold">{t("admin.checks")}</h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("admin.checksHelp")}</p>
      {checks.isError && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {checks.error.message}
        </p>
      )}
      {checks.data && (
        <div className="mt-3 overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="text-slate-500">
              <tr>
                <th className="py-1 font-normal">{t("admin.company")}</th>
                <th className="font-normal">{t("admin.checks.people")}</th>
                <th className="font-normal">{t("admin.checks.who")}</th>
                <th className="font-normal">{t("admin.checks.recent")}</th>
              </tr>
            </thead>
            <tbody>
              {checks.data.map((c) => (
                <tr key={c.legal_entity_id.toString()} className="border-t border-slate-200 dark:border-slate-800">
                  <td className="py-2 font-medium">{c.name}</td>
                  <td>{c.bookkeepers.length === 0 ? "—" : c.bookkeepers.map((b) => (b.principal.toText() === principal ? t("admin.checks.you") : b.name)).join(", ")}</td>
                  <td>
                    <span
                      className={`rounded-full px-2 py-0.5 text-xs font-semibold ${c.second_person ? "bg-green-100 text-green-800 dark:bg-green-900/40 dark:text-green-300" : "bg-blue-100 text-blue-800 dark:bg-blue-900/40 dark:text-blue-300"}`}
                    >
                      {c.second_person ? t("admin.checks.second") : t("admin.checks.own")}
                    </span>
                  </td>
                  <td>{c.second_person && c.self_approved_recently === 0 ? "—" : c.self_approved_recently}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}

function LimitsTable({ entity, canEdit }: { entity: bigint; canEdit: boolean }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const { t } = useT();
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
          <th className="py-1 font-normal">{t("admin.col.item")}</th>
          <th className="font-normal">{t("admin.col.role")}</th>
          <th className="font-normal">{t("admin.col.upTo")}</th>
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
  const { t } = useT();
  const [text, setText] = useState(limit.limit_cents === undefined ? "" : (Number(limit.limit_cents) / 100).toFixed(2));
  const [error, setError] = useState<string>();
  const save = useMutation({
    mutationFn: async () => {
      const cents = parseDollars(text);
      if (cents === null) throw new Error(t("admin.badAmount"));
      return ok(await api!.set_approval_limit({ legal_entity_id: entity, kind: limit.kind, role: limit.role, limit_cents: cents }));
    },
    onSuccess: () => {
      setError(undefined);
      onSaved();
    },
    onError: (e) => setError(e.message),
  });
  const label = `${t(KIND_LABEL[limit.kind])}, ${ROLE_LABEL[limit.role]}`;
  return (
    <tr className="border-t border-slate-200 dark:border-slate-800">
      <td className="py-2">{t(KIND_LABEL[limit.kind])}</td>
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
            <input aria-label={label} value={text} onChange={(e) => setText(e.target.value)} placeholder={t("admin.noLimit")} inputMode="decimal" className={`${input} w-32`} />
            <button type="submit" className={button} disabled={save.isPending}>
              {t("admin.save")}
            </button>
            {limit.is_default && <span className="text-xs text-slate-500">{t("admin.suggested")}</span>}
            {error && (
              <span role="alert" className="text-xs text-red-700 dark:text-red-400">
                {error}
              </span>
            )}
          </form>
        ) : (
          <span>
            {dollars(limit.limit_cents)} {limit.is_default && <span className="text-xs text-slate-500">{t("admin.suggestedLower")}</span>}
          </span>
        )}
      </td>
    </tr>
  );
}
