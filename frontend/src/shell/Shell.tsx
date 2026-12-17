// Signed-in frame: loads access, enforces the session length for the person's
// roles, keeps the scope, and renders the role-shaped menus.
import { Link, Outlet, useNavigate, useRouterState } from "@tanstack/react-router";
import { Avatar } from "../people/Avatar";
import { PinButton, usePins } from "../nav/Pinned";
import { addressOf, canOpen, recordVisit, titleOf } from "../nav/pins";
import { Suspense, createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import { AskPanel, OnboardingGate } from "../pages/lazy";
import { useAuth } from "../auth/auth";
import { DEFAULT_HOURS, PRIVILEGED_HOURS, readSession, sessionEndsAt, sessionHours, writeSession } from "../auth/session";
import { rolesAt, scopeOptions } from "../nav/scope";
import { NoAccessPage } from "../pages/NoAccessPage";
import { Centered } from "../pages/SignInPage";
import { settingsHiddenFor, useMe, useNodes, useOwners } from "./data";
import { SETTINGS_SUBS } from "../nav/menus";
import { ShellView } from "./ShellView";
import { CodePrompt } from "../security/CodePrompt";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { JoinDirectory } from "../people/MyPicture";
import { ok } from "../api/organization";
import { LanguageKey, RoleKey } from "../bindings/organization/enums";
import { setLanguage, getLang, useT } from "../i18n";
import { groupReviewReminders, localToday } from "../tasks/reviewReminders";

const RolesContext = createContext<readonly RoleKey[]>([]);
export const useRoles = () => useContext(RolesContext);
export const RolesProvider = RolesContext.Provider;
const ScopeContext = createContext<bigint | undefined>(undefined);
export const useScope = () => useContext(ScopeContext);
export const ScopeProvider = ScopeContext.Provider;
const SetScopeContext = createContext<(id: bigint) => void>(() => {});
/** Moves the top bar's scope, as a company screen's inline question does (#578). */
export const useSetScope = () => useContext(SetScopeContext);
export const SetScopeProvider = SetScopeContext.Provider;

const SCOPE_KEY = "bos.scope";
/** The signed-in person's name and picture, kept in memory only (#528). */
const lastFace: { current: { who?: string; name: string; fileId?: bigint } } = { current: { name: "" } };

export function Shell() {
  const { signOut, principal, api } = useAuth();
  const { t } = useT();
  const navigate = useNavigate();
  const me = useMe();
  const grants = me.data?.grants ?? [];
  const nodes = useNodes(grants.length > 0);
  const [scope, setScope] = useState<bigint | undefined>(() => {
    const s = localStorage.getItem(SCOPE_KEY);
    return s ? BigInt(s) : undefined;
  });
  const allRoles = useMemo(() => [...new Set(grants.map((g) => g.role))], [grants]);
  const options = useMemo(() => scopeOptions(nodes.data ?? []), [nodes.data]);
  const current = options.some((o) => o.id === scope) ? scope : options[0]?.id;
  const roles = useMemo(() => rolesAt(grants, nodes.data ?? [], current), [grants, nodes.data, current]);

  // Session length follows the strictest role the person holds anywhere, as
  // set by the admins (whoami returns it); the built-in defaults otherwise.
  const allowed = me.data?.session_hours ?? (allRoles.length > 0 ? sessionHours(allRoles) : undefined);
  useEffect(() => {
    if (allRoles.length === 0 || allowed === undefined) return;
    const rec = readSession() ?? { startedAtMs: Date.now(), hours: DEFAULT_HOURS, privileged: false };
    // Remembered so the next sign-in on this device asks for this length.
    const privileged = allowed <= PRIVILEGED_HOURS;
    if (!readSession() || rec.privileged !== privileged || rec.principal !== principal || rec.allowedHours !== allowed) {
      writeSession({ ...rec, privileged, principal, allowedHours: allowed });
    }
    const wait = sessionEndsAt(rec, allRoles, allowed) - Date.now();
    const end = () => signOut(t("shell.sessionEnded", { hours: Math.min(rec.hours, allowed) }));
    if (wait <= 0) {
      end();
      return;
    }
    const timer = setTimeout(end, Math.min(wait, 2 ** 31 - 1));
    return () => clearTimeout(timer);
  }, [allRoles, allowed, signOut, principal, t]);

  // An owner doesn't see technical settings while there is an Admin (0051).
  const ownersView = useOwners(allRoles.some((r) => r === RoleKey.Owner || r === RoleKey.Admin));
  const hide = settingsHiddenFor(allRoles, ownersView.data?.admins.length) ? SETTINGS_SUBS : [];

  // The person's saved language wins once signed in (#270).
  const profile = useQuery({ queryKey: ["my_profile", principal], enabled: !!api, queryFn: async () => ok(await api!.my_profile()) });
  const saved = profile.data?.prefs.language;
  useEffect(() => {
    if (saved === undefined) return;
    const want = saved === LanguageKey.Vietnamese ? "vi" : "en";
    if (getLang() !== want) setLanguage(want);
  }, [saved]);

  // ⌘K or Ctrl+K opens Ask: beside the screen on a desktop (#388), as its own
  // screen on a phone.
  const [askOpen, setAskOpen] = useState(false);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        // On the Ask screen the shortcut goes to its own box, not a second one (#528).
        const box = document.getElementById("ask-question");
        if (box) {
          box.focus();
          setAskOpen(false);
        } else if (wide()) setAskOpen((o) => !o);
        else navigate({ to: "/ask" });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate]);

  // The top bar's picture (#528): while the profile reloads, keep the last one known
  // this session, so the initials never flash in its place.
  const person = profile.data?.person;
  const who = principal?.toString();
  const face = person ? { name: person.display_name, fileId: person.picture_file_id } : profile.data || lastFace.current.who !== who ? { name: "" } : lastFace.current;
  useEffect(() => {
    if (person) lastFace.current = { who, name: person.display_name, fileId: person.picture_file_id };
  }, [person, who]);

  // Recent and pinned screens (#391): remember where the person goes.
  const loc = useRouterState({ select: (s) => s.location });
  const address = addressOf(loc.pathname, loc.searchStr ?? "");
  const title = titleOf(address, roles, t);
  const here = title ? { path: address, title } : undefined;
  useEffect(() => {
    if (here) recordVisit(principal, here);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [principal, here?.path, here?.title]);
  const pins = usePins();
  // The Needs you count for the menu and phone bar (0078): the same cached list Home shows.
  const listsTasks = roles.some((r) => r !== RoleKey.Staff);
  const tasks = useQuery({ queryKey: ["tasks", principal], enabled: !!api && listsTasks, retry: false, queryFn: async () => ok(await api!.task_inbox()) });
  const needsYou = tasks.data ? groupReviewReminders(tasks.data, localToday()).length : 0;
  const moveScope = useCallback((id: bigint) => {
    localStorage.setItem(SCOPE_KEY, id.toString());
    setScope(id);
  }, []);

  if (me.isPending) return <Centered>{t("shell.loading")}</Centered>;
  if (me.isError) return <Centered>{t("shell.accessError", { error: me.error.message })}</Centered>;
  if (grants.length === 0)
    return (
      <Suspense fallback={null}>
        <OnboardingGate fallback={<NoAccessPage />} />
      </Suspense>
    );
  // Roles depend on the scope, so wait for the places before choosing menus or a landing page.
  if (nodes.isPending) return <Centered>{t("shell.loading")}</Centered>;
  if (nodes.isError) return <Centered>{t("shell.placesError", { error: nodes.error.message })}</Centered>;

  return (
    <RolesProvider value={roles}>
      <ScopeProvider value={current}>
        <SetScopeProvider value={moveScope}>
          <ShellView
            roles={roles}
            hide={hide}
            scopes={options}
            scope={current}
            onScope={moveScope}
            onSignOut={() => signOut()}
            askOpen={askOpen}
            onAsk={() => setAskOpen((o) => !o)}
            askPanel={
              askOpen && (
                <Suspense fallback={null}>
                  <AskPanel onClose={() => setAskOpen(false)} />
                </Suspense>
              )
            }
            avatar={<Avatar name={face.name} fileId={face.fileId} size="md" />}
            pin={<PinButton place={here} pins={pins.pins} onChange={pins.set} />}
            pinned={pins.pins.filter((p) => canOpen(p.path, roles))}
            needsYou={needsYou}
          >
            {me.data?.frozen && <FrozenBanner reason={me.data.frozen_reason} />}
            {profile.data && !profile.data.person && me.data?.frozen && <JoinBanner />}
            <CodePrompt />
            {mustJoin(profile.data, me.data?.frozen) ? (
              <JoinStep />
            ) : (
              /* Screens load on first visit (#44); the menus stay while one loads. */
              <Suspense fallback={<p className="p-4 text-sm text-slate-500">{t("shell.loading")}</p>}>
                <Outlet />
              </Suspense>
            )}
          </ShellView>
        </SetScopeProvider>
      </ScopeProvider>
    </RolesProvider>
  );
}

/** A desktop-wide window, where Ask opens as a side panel (the `md` breakpoint). */
function wide(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(min-width: 768px)").matches;
}

/**
 * Everyone with access is on Team (0100): someone with no directory record adds
 * their name and work phone before the app opens. While the business is frozen
 * nothing can be saved, so they get the banner instead and carry on.
 */
export function mustJoin(profile: { person?: unknown } | undefined, frozen: boolean | undefined): boolean {
  return profile !== undefined && !profile.person && !frozen;
}

/** The step itself: the directory form, then the app opens. */
export function JoinStep() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const join = async (name: string, phone?: string) => {
    ok(await api!.join_directory(name, phone ?? null));
    await Promise.all([qc.invalidateQueries({ queryKey: ["my_profile", principal] }), qc.invalidateQueries({ queryKey: ["people"] })]);
  };
  return <JoinDirectory onJoin={join} />;
}

/** Someone with access but no directory record is asked who they are (#389). */
export function JoinBanner() {
  const { t } = useT();
  return (
    <p role="note" className="mb-4 rounded-md border border-teal-200 bg-teal-50 px-3 py-2 text-sm text-teal-900 dark:border-teal-900 dark:bg-teal-950 dark:text-teal-100">
      {t("profile.joinBanner")}{" "}
      <Link to="/me" className="font-medium underline">
        {t("profile.joinTitle")}
      </Link>
    </p>
  );
}

/** Shown on every screen while the owner has frozen changes (#73). */
export function FrozenBanner({ reason }: { reason?: string }) {
  const { t } = useT();
  return (
    <p role="status" className="mb-4 rounded-md border border-amber-300 bg-amber-50 px-3 py-2 text-sm text-amber-900 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-100">
      {t("shell.frozen")}
      {reason ? ` ${t("shell.frozenReason", { reason })}` : ""}
    </p>
  );
}
