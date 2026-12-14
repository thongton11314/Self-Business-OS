// Sign-in with Internet Identity and the signed-in person's API.
import { AuthClient } from "@icp-sdk/auth/client";
import { useQueryClient } from "@tanstack/react-query";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { filesApi, type FilesApi } from "../api/files";
import { organizationApi, type Api } from "../api/organization";
import { derivationOrigin } from "../config";
import { forgetKeys } from "../people/keys";
import { E2E, e2eClient, type SignInClient } from "./e2e";
import { HOUR_MS, PRIVILEGED_HOURS, hoursToRequest, longerThanVerified, readSession, writeSession } from "./session";

export interface Auth {
  state: "loading" | "signed-out" | "signed-in";
  /** Principal text of the signed-in person. */
  principal?: string;
  api?: Api;
  /** The files canister (receipts), with the same identity. */
  files?: (canisterId: string) => FilesApi;
  /** Shown on the sign-in screen, such as why the last session ended. */
  notice?: string;
  signIn(): Promise<void>;
  signOut(notice?: string): Promise<void>;
}

const AuthContext = createContext<Auth | null>(null);

export function useAuth(): Auth {
  const a = useContext(AuthContext);
  if (!a) throw new Error("useAuth outside AuthProvider");
  return a;
}

/** For tests and previews: provide a ready-made Auth. */
export const AuthValueProvider = AuthContext.Provider;

export function AuthProvider({ children }: { children: ReactNode }) {
  // Browser tests against a local replica sign in with a test key (#51); every other build uses Internet Identity.
  const client = useMemo<SignInClient>(() => (E2E ? e2eClient() : new AuthClient({ derivationOrigin: derivationOrigin() })), []);
  const [auth, setAuth] = useState<Omit<Auth, "signIn" | "signOut">>({ state: "loading" });
  const qc = useQueryClient();
  // However a session ends (sign out, expiry, another tab) or the person changes,
  // nothing of theirs stays in memory: private-details keys and cached screens (#202).
  const shownFor = useRef<string | undefined>(undefined);
  useEffect(() => {
    const now = auth.state === "signed-in" ? auth.principal : undefined;
    if (auth.state !== "loading" && shownFor.current !== now) {
      if (shownFor.current !== undefined) {
        forgetKeys();
        qc.clear();
      }
      shownFor.current = now;
    }
  }, [auth.state, auth.principal, qc]);

  const load = useCallback(
    async (notice?: string) => {
      await client.ready();
      if (!client.isAuthenticated()) {
        setAuth({ state: "signed-out", notice });
        return;
      }
      const identity = await client.getIdentity();
      const api = await organizationApi(identity);
      setAuth({
        state: "signed-in",
        principal: identity.getPrincipal().toText(),
        api,
        files: (id: string) => filesApi(id, identity),
      });
    },
    [client],
  );

  useEffect(() => {
    load().catch(() => setAuth({ state: "signed-out", notice: "Sign-in could not start. Reload to try again." }));
    return client.subscribe(() => {
      load().catch(() => setAuth({ state: "signed-out" }));
    });
  }, [client, load]);

  const signIn = useCallback(async () => {
    const hours = hoursToRequest();
    const identity = await client.signIn({ maxTimeToLive: BigInt(hours * HOUR_MS) * 1_000_000n });
    const principal = identity.getPrincipal().toText();
    const before = readSession();
    if (longerThanVerified(before, hours, principal)) {
      // Another account on this device: its roles aren't known yet, so start over at 1 hour.
      writeSession({ startedAtMs: Date.now(), hours: PRIVILEGED_HOURS, privileged: true });
      await client.signOut();
      await load("This device was last used by someone else. Please sign in once more.");
      return;
    }
    writeSession({ startedAtMs: Date.now(), hours, privileged: before?.privileged ?? true, principal });
    await load();
  }, [client, load]);

  const signOut = useCallback(
    async (notice?: string) => {
      forgetKeys();
      await client.signOut();
      await load(notice);
    },
    [client, load],
  );

  const value = useMemo(() => ({ ...auth, signIn, signOut }), [auth, signIn, signOut]);
  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}
