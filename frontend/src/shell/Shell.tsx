// Signed-in frame: loads access, enforces the session length for the person's
// roles, keeps the scope, and renders the role-shaped menus.
import { Outlet, useNavigate } from "@tanstack/react-router";
import { OnboardingGate } from "../people/Hiring";
import { createContext, useContext, useEffect, useMemo, useState } from "react";
import type { RoleKey } from "../bindings/organization/organization";
import { useAuth } from "../auth/auth";
import { DEFAULT_HOURS, PRIVILEGED_HOURS, readSession, sessionEndsAt, sessionHours, writeSession } from "../auth/session";
import { rolesAt, scopeOptions } from "../nav/scope";
import { NoAccessPage } from "../pages/NoAccessPage";
import { Centered } from "../pages/SignInPage";
import { useMe, useNodes } from "./data";
import { ShellView } from "./ShellView";

const RolesContext = createContext<readonly RoleKey[]>([]);
export const useRoles = () => useContext(RolesContext);
export const RolesProvider = RolesContext.Provider;
const ScopeContext = createContext<bigint | undefined>(undefined);
export const useScope = () => useContext(ScopeContext);
export const ScopeProvider = ScopeContext.Provider;

const SCOPE_KEY = "bos.scope";

export function Shell() {
  const { signOut, principal } = useAuth();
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

  // Session length follows the strictest role the person holds anywhere.
  useEffect(() => {
    if (allRoles.length === 0) return;
    const rec = readSession() ?? { startedAtMs: Date.now(), hours: DEFAULT_HOURS, privileged: false };
    // Remembered so the next sign-in on this device asks for the short length.
    const privileged = sessionHours(allRoles) === PRIVILEGED_HOURS;
    if (!readSession() || rec.privileged !== privileged || rec.principal !== principal) {
      writeSession({ ...rec, privileged, principal });
    }
    const wait = sessionEndsAt(rec, allRoles) - Date.now();
    const end = () => signOut(`Your session ended after ${sessionHours(allRoles)} hour(s), as set for your role. Sign in again to continue.`);
    if (wait <= 0) {
      end();
      return;
    }
    const t = setTimeout(end, Math.min(wait, 2 ** 31 - 1));
    return () => clearTimeout(t);
  }, [allRoles, signOut, principal]);

  // ⌘K or Ctrl+K opens Ask.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        navigate({ to: "/ask" });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate]);

  if (me.isPending) return <Centered>Loading…</Centered>;
  if (me.isError) return <Centered>Couldn't load your access. {me.error.message}</Centered>;
  if (grants.length === 0) return <OnboardingGate fallback={<NoAccessPage />} />;
  // Roles depend on the scope, so wait for the places before choosing menus or a landing page.
  if (nodes.isPending) return <Centered>Loading…</Centered>;
  if (nodes.isError) return <Centered>Couldn't load your places. {nodes.error.message}</Centered>;

  return (
    <RolesProvider value={roles}>
      <ScopeProvider value={current}>
      <ShellView
        roles={roles}
        scopes={options}
        scope={current}
        onScope={(id) => {
          localStorage.setItem(SCOPE_KEY, id.toString());
          setScope(id);
        }}
        onSignOut={() => signOut()}
      >
        <Outlet />
      </ShellView>
      </ScopeProvider>
    </RolesProvider>
  );
}
