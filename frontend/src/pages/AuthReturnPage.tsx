// The page a phone signs in through (#416): the first visit goes to Internet
// Identity, and Internet Identity's return lands here again, which replays the
// flow to the end and goes back to where the person was. See auth/redirect.ts.
import { AuthClient } from "@icp-sdk/auth/client";
import { useParams } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { emailKeys, finish, isProvider, nonce } from "../auth/attributes";
import { isMode, leaveNotice, safeNext, type ReturnMode } from "../auth/redirect";
import { HOUR_MS, SOMEONE_ELSE, hoursToRequest, recordSignIn } from "../auth/session";
import { isWay, rememberWay, type SignInWay } from "../auth/ways";
import { derivationOrigin } from "../config";
import { Centered } from "./SignInPage";

/** What the return page needs from the sign-in library. */
export type ReturnClient = Pick<AuthClient, "memoize" | "signIn" | "signOut" | "getIdentity" | "requestAttributes">;

export function returnClient(way: SignInWay): ReturnClient {
  return new AuthClient({
    derivationOrigin: derivationOrigin(),
    transport: "redirect",
    ...(isProvider(way) ? { openIdProvider: way } : {}),
  });
}

/**
 * Runs the sign-in on this load: the same calls in the same order on every
 * load, so Internet Identity's return replays them. Resolves to where to go next.
 */
export async function runReturn(client: ReturnClient, way: SignInWay, search: string, share = finish): Promise<string> {
  const started = await client.memoize(() => {
    const q = new URLSearchParams(search);
    const mode = q.get("mode");
    return { mode: isMode(mode) ? mode : "sign-in", next: safeNext(q.get("next")), hours: hoursToRequest() } as { mode: ReturnMode; next: string; hours: number };
  });
  const email = isProvider(way) && started.mode !== "sign-in" ? emailKeys(way) : undefined;
  // Both asked together, so Internet Identity handles them in one visit.
  const signedIn = started.mode === "email" ? undefined : client.signIn({ maxTimeToLive: BigInt(started.hours * HOUR_MS) * 1_000_000n });
  const attributes = email ? client.requestAttributes({ keys: email, nonce }).catch(() => undefined) : undefined;
  if (signedIn) {
    const identity = await signedIn;
    if (!recordSignIn(identity.getPrincipal().toText(), started.hours)) {
      await client.signOut();
      leaveNotice(SOMEONE_ELSE);
      return "/";
    }
    rememberWay(way);
  }
  const signed = await attributes;
  // A refused bundle isn't fatal: redeeming an emailed invite then says what to do.
  if (signed) await share(await client.getIdentity(), signed).catch(() => undefined);
  return started.next;
}

export function AuthReturnPage({ makeClient = returnClient }: { makeClient?: (way: SignInWay) => ReturnClient }) {
  const { way } = useParams({ strict: false }) as { way?: string };
  const [failed, setFailed] = useState(false);
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    if (!isWay(way)) {
      window.location.replace("/");
      return;
    }
    runReturn(makeClient(way), way, window.location.search)
      // Replaced, so the back button doesn't come back through sign-in.
      .then((next) => window.location.replace(next))
      .catch(() => setFailed(true));
  }, [way, makeClient]);
  if (failed) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">Sign-in didn't finish</h1>
        <p className="mt-3 text-slate-700 dark:text-slate-300">Nothing was changed. Go back and tap your sign-in button again.</p>
        <a href="/" className="mt-6 block min-h-12 w-full rounded-xl bg-teal-600 px-4 py-3 text-center font-semibold text-white hover:bg-teal-700">
          Back to sign-in
        </a>
      </Centered>
    );
  }
  return <Centered>Signing you in…</Centered>;
}
