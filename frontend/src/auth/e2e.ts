// Test sign-in for the browser tests (#51). Only builds with VITE_E2E=1 (the
// `npm run build:e2e` used against a local replica) include it: everywhere else
// `E2E` is the constant false, so Vite drops this branch and the dynamic import,
// and staging and production builds carry no fixed key. `scripts/check-no-e2e.mjs`
// checks the production build for the marker below.
import type { AuthClient } from "@icp-sdk/auth/client";
import type { Identity } from "@icp-sdk/core/agent";

export const E2E = import.meta.env.VITE_E2E === "1";

/** Seed of the test owner's key; `frontend/e2e/replica.mjs` makes that principal the owner. */
export const E2E_SEED_HEX = "e2e-test-identity:0707070707070707070707070707070707070707070707070707070707070707";

export type SignInClient = Pick<AuthClient, "ready" | "isAuthenticated" | "getIdentity" | "signIn" | "signOut" | "subscribe"> & Partial<Pick<AuthClient, "requestAttributes">>;

async function identity(): Promise<Identity> {
  const { Ed25519KeyIdentity } = await import("@icp-sdk/core/identity");
  const hex = E2E_SEED_HEX.split(":")[1];
  return Ed25519KeyIdentity.generate(Uint8Array.from(hex.match(/../g)!.map((b) => parseInt(b, 16))));
}

/** A sign-in that needs no Internet Identity: the button signs the test owner in at once. */
export function e2eClient(): SignInClient {
  let signedIn = sessionStorage.getItem("e2e-signed-in") === "1";
  const listeners = new Set<() => void>();
  const notify = () => listeners.forEach((l) => l());
  return {
    ready: async () => undefined,
    isAuthenticated: () => signedIn,
    getIdentity: identity,
    signIn: async () => {
      signedIn = true;
      sessionStorage.setItem("e2e-signed-in", "1");
      notify();
      return identity();
    },
    signOut: async () => {
      signedIn = false;
      sessionStorage.removeItem("e2e-signed-in");
      notify();
    },
    subscribe: (l: () => void) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
  } as SignInClient;
}
