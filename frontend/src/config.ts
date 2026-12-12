// Where the canisters are. The frontend canister serves their ids in the `ic_env`
// cookie (icp-cli sets PUBLIC_CANISTER_ID:<name> for every canister in the
// environment), so one build works for staging and production. Local dev can set
// VITE_ORGANIZATION_CANISTER_ID instead.
import { safeGetCanisterEnv } from "@icp-sdk/core/agent/canister-env";

type Env = {
  readonly ["PUBLIC_CANISTER_ID:organization"]?: string;
  readonly ["PUBLIC_CANISTER_ID:frontend"]?: string;
};

function env(): Env | undefined {
  try {
    return safeGetCanisterEnv<Env>();
  } catch {
    return undefined;
  }
}

export function organizationCanisterId(): string | undefined {
  return env()?.["PUBLIC_CANISTER_ID:organization"] ?? import.meta.env.VITE_ORGANIZATION_CANISTER_ID;
}

/**
 * The origin Internet Identity derives principals for (#37). Pinned to the
 * frontend canister's own icp0.io address, so a person keeps the same principal
 * (and so the same grants) whichever address they open the app from. A custom
 * domain later lists itself in /.well-known/ii-alternative-origins.
 */
export function derivationOrigin(): string | undefined {
  const fromBuild = import.meta.env.VITE_II_DERIVATION_ORIGIN;
  if (fromBuild) return fromBuild;
  const frontend = env()?.["PUBLIC_CANISTER_ID:frontend"];
  return frontend ? `https://${frontend}.icp0.io` : undefined;
}
