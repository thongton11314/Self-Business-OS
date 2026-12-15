// Sign-in with Internet Identity and the signed-in person's API.
import { AuthClient } from "@icp-sdk/auth/client";
import { useQueryClient } from "@tanstack/react-query";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { filesApi, type FilesApi } from "../api/files";
import { organizationApi, type Api } from "../api/organization";
import { derivationOrigin } from "../config";
import { forgetKeys } from "../people/keys";
import { E2E, e2eClient, type SignInClient } from "./e2e";
import { HOUR_MS, SOMEONE_ELSE, hoursToRequest, recordSignIn } from "./session";
import { loadReturnPages, redirectTo, takeNotice } from "./redirect";
import { emailKeys, finish, isProvider, nonce, type Provider } from "./attributes";
import { rememberWay, type SignInWay } from "./ways";

export interface Auth {
  state: "loading" | "signed-out" | "signed-in";
  /** Principal text of the signed-in person. */
  principal?: string;
  api?: Api;
  /** The files canister (receipts), with the same identity. */
  files?: (canisterId: string) => FilesApi;
  /** Shown on the sign-in screen, such as why the last session ended. */
  notice?: string;
  /** Signs in one way: a provider's one-tap button, or Internet Identity's own screen ("passkey", the default). */
  signIn(way?: SignInWay, opts?: { shareEmail?: boolean }): Promise<void>;
  /** Shares the provider's verified email for the person already signed in (#394). */
  shareEmail?(way: Provider): Promise<void>;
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
  // One client per way (#393): a provider's client skips Internet Identity's method screen.
  // They share one session store, so whichever signs in, the others see it.
  const clients = useMemo<Record<SignInWay, SignInClient>>(() => {
    if (E2E) {
      const c = e2eClient();
      return { passkey: c, google: c, apple: c, microsoft: c };
    }
    const base = { derivationOrigin: derivationOrigin() };
    return {
      passkey: new AuthClient(base),
      google: new AuthClient({ ...base, openIdProvider: "google" }),
      apple: new AuthClient({ ...base, openIdProvider: "apple" }),
      microsoft: new AuthClient({ ...base, openIdProvider: "microsoft" }),
    };
  }, []);
  const client = clients.passkey;
  // The client the person last signed in with holds the session's identity first;
  // the others pick it up from the shared store a moment later.
  const active = useRef<SignInClient>(client);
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

  const load = useCallback(async (notice?: string, from: SignInClient = active.current) => {
    await from.ready();
    if (!from.isAuthenticated()) {
      setAuth({ state: "signed-out", notice });
      return;
    }
    const identity = await from.getIdentity();
    const api = await organizationApi(identity);
    setAuth({
      state: "signed-in",
      principal: identity.getPrincipal().toText(),
      api,
      files: (id: string) => filesApi(id, identity),
    });
  }, []);

  useEffect(() => {
    if (!E2E) void loadReturnPages();
    load(takeNotice()).catch(() => setAuth({ state: "signed-out", notice: "Sign-in could not start. Reload to try again." }));
    return client.subscribe(() => {
      load().catch(() => setAuth({ state: "signed-out" }));
    });
  }, [client, load]);

  const signIn = useCallback(
    async (way: SignInWay = "passkey", opts?: { shareEmail?: boolean }) => {
      // On a phone, sign-in leaves for Internet Identity and comes back (#416), so
      // no second tab is left open. Computers keep the window.
      const away = redirectTo(way, opts?.shareEmail && isProvider(way) ? "join" : "sign-in");
      if (away) {
        window.location.assign(away);
        return new Promise<void>(() => {});
      }
      const via = clients[way];
      const hours = hoursToRequest();
      // No await before this call: the browser only opens the sign-in window from the tap itself.
      const signedIn = via.signIn({ maxTimeToLive: BigInt(hours * HOUR_MS) * 1_000_000n });
      // Joining with a provider also asks for its verified email, in the same window (#394).
      const attributes = opts?.shareEmail && isProvider(way) && via.requestAttributes ? via.requestAttributes({ keys: emailKeys(way), nonce }).catch(() => undefined) : undefined;
      const identity = await signedIn;
      active.current = via;
      rememberWay(way);
      if (!recordSignIn(identity.getPrincipal().toText(), hours)) {
        // Another account on this device: its roles aren't known yet, so start over at 1 hour.
        await via.signOut();
        active.current = client;
        await load(SOMEONE_ELSE);
        return;
      }
      const signed = await attributes;
      // A refused bundle isn't fatal: redeeming an emailed invite then says what to do.
      if (signed) await finish(identity, signed).catch(() => undefined);
      await load();
    },
    [clients, client, load],
  );

  const shareEmail = useCallback(
    async (way: Provider) => {
      const away = redirectTo(way, "email");
      if (away) {
        window.location.assign(away);
        return new Promise<void>(() => {});
      }
      const via = clients[way];
      if (!via.requestAttributes) return;
      // Straight from the tap, so the window may open.
      const signed = await via.requestAttributes({ keys: emailKeys(way), nonce });
      await finish(await active.current.getIdentity(), signed);
    },
    [clients],
  );

  const signOut = useCallback(
    async (notice?: string) => {
      forgetKeys();
      await active.current.signOut();
      active.current = client;
      await load(notice);
    },
    [client, load],
  );

  const value = useMemo(() => ({ ...auth, signIn, signOut, shareEmail }), [auth, signIn, signOut, shareEmail]);
  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}
