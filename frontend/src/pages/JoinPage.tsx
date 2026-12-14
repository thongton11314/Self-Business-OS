// Joining the team (#71): open the invite link (/join#<code>) or scan the QR code,
// sign in, and the invite is redeemed. The code travels in the fragment, so it
// never reaches a server log or a Referer header. A suffix such as `.google`
// names the sign-in button the invite's address most likely uses (#393).
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { ApiFailure, ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { JoinedTeam } from "../bindings/organization/organization";
import { isProvider, signInEnding, type Provider } from "../auth/attributes";
import { isWay, type SignInWay } from "../auth/ways";
import { roleLabel } from "../nav/roles-label";
import { Centered, SignInPage } from "./SignInPage";

const CODE_KEY = "bos.join";
const WAY_KEY = "bos.joinWay";

/** Reads the invite code from the link once, then keeps it for this tab only. */
export function takeJoinCode(): string | undefined {
  const fromHash = window.location.hash.replace(/^#/, "").trim();
  const m = /^([0-9a-fA-F]{64})(?:\.([a-z]+))?$/.exec(fromHash);
  if (m) {
    sessionStorage.setItem(CODE_KEY, m[1]);
    if (isWay(m[2]) && m[2] !== "passkey") sessionStorage.setItem(WAY_KEY, m[2]);
    else sessionStorage.removeItem(WAY_KEY);
    history.replaceState(null, "", window.location.pathname);
  }
  return sessionStorage.getItem(CODE_KEY) ?? undefined;
}

/** The sign-in button the invite link points to, if it names one. */
export function joinWay(): SignInWay | undefined {
  const w = sessionStorage.getItem(WAY_KEY);
  return isWay(w) ? w : undefined;
}

export function JoinPage() {
  const auth = useAuth();
  const [code] = useState(takeJoinCode);
  if (!code) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">Invite link missing</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">Open the whole link from your invite email, or scan the QR code again.</p>
      </Centered>
    );
  }
  if (auth.state !== "signed-in") {
    return <SignInPage title="Join your team" lead="Sign in to accept your invite. It takes one tap." suggested={joinWay()} shareEmail />;
  }
  return <Redeem code={code} />;
}

/** The canister's refusal when the sign-in isn't the invited email's account (#394). */
const WRONG_ACCOUNT = /^this invite is for /i;
// Someone who already has a role (0048): one role per person.
const ON_TEAM = /^you already /i;

const PROVIDERS: readonly Provider[] = ["google", "apple", "microsoft"];
const PROVIDER_NAME: Record<Provider, string> = { google: "Google", apple: "Apple", microsoft: "Microsoft" };

function Redeem({ code }: { code: string }) {
  const { api, principal, shareEmail, signOut } = useAuth();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [joined, setJoined] = useState<JoinedTeam>();
  const [error, setError] = useState<string>();
  const [wrongAccount, setWrongAccount] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [busy, setBusy] = useState(false);
  const started = useRef(-1);

  useEffect(() => {
    if (started.current === attempt || !api) return;
    started.current = attempt;
    (async () => {
      try {
        const j = ok(await api.redeem_invite(code));
        sessionStorage.removeItem(CODE_KEY);
        setError(undefined);
        setJoined(j);
        await queryClient.invalidateQueries();
      } catch (e) {
        const denied = e instanceof ApiFailure && e.error.__kind__ === "Denied" ? e.error.Denied : undefined;
        const wrong = denied !== undefined && WRONG_ACCOUNT.test(denied);
        const onTeam = denied !== undefined && ON_TEAM.test(denied);
        const msg = wrong || onTeam ? denied : e instanceof ApiFailure ? e.message : "Couldn't reach Business OS. Check your connection and open the link again.";
        // The right account can still use it, so keep the code for another try.
        if (e instanceof ApiFailure && !wrong) sessionStorage.removeItem(CODE_KEY);
        setWrongAccount(wrong);
        setError(msg.charAt(0).toUpperCase() + msg.slice(1) + (msg.endsWith(".") ? "" : "."));
      }
    })();
  }, [api, code, queryClient, attempt]);

  if (error && wrongAccount) {
    const suggested = joinWay();
    const order = suggested && isProvider(suggested) ? [suggested, ...PROVIDERS.filter((p) => p !== suggested)] : PROVIDERS;
    const share = (p: Provider) => {
      if (!shareEmail) return;
      setBusy(true);
      // Straight from the tap, so the sign-in window may open.
      shareEmail(p)
        .then(() => setAttempt((a) => a + 1))
        .catch(() => setError("Sharing your email didn't finish. Please try again."))
        .finally(() => setBusy(false));
    };
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">Use the invited account</h1>
        <p role="alert" className="mt-3 text-slate-700 dark:text-slate-300">
          {error}
        </p>
        <div className="mt-6 flex w-full flex-col gap-3">
          {order.map((p) => (
            <button
              key={p}
              type="button"
              disabled={busy}
              className="min-h-12 w-full rounded-xl border border-slate-300 px-4 font-semibold hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800"
              onClick={() => share(p)}
            >
              Continue with {PROVIDER_NAME[p]}
            </button>
          ))}
          <button type="button" disabled={busy} className="min-h-11 px-2 font-semibold text-teal-700 hover:underline dark:text-teal-300" onClick={() => void signOut()}>
            Sign out and use another account
          </button>
        </div>
        <p className="mt-4 text-sm text-slate-500">Nothing was changed. An Apple "Hide My Email" address won't match; use the account the invite was sent to.</p>
      </Centered>
    );
  }
  if (error && ON_TEAM.test(error)) {
    const owner = /own this business/i.test(error);
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">{owner ? "You already own this business" : "You're already on the team"}</h1>
        <p role="alert" className="mt-3 text-slate-700 dark:text-slate-300">
          {error}
        </p>
        {!owner && (
          <p className="mt-3 text-slate-700 dark:text-slate-300">We've told the person who invited you. A role change is made on the Access screen, so your old role ends when the new one starts.</p>
        )}
        <div className="mt-6 flex w-full flex-col gap-3">
          <button type="button" className="min-h-12 w-full rounded-xl bg-teal-600 px-4 font-semibold text-white hover:bg-teal-700" onClick={() => navigate({ to: "/" })}>
            Back to my home
          </button>
          <button type="button" className="min-h-11 px-2 font-semibold text-teal-700 hover:underline dark:text-teal-300" onClick={() => void signOut()}>
            Sign out and use another account
          </button>
        </div>
      </Centered>
    );
  }
  if (error) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">This invite can't be used</h1>
        <p role="alert" className="mt-3 text-slate-700 dark:text-slate-300">
          {error}
        </p>
        <p className="mt-2 text-sm text-slate-500">Nothing was changed.</p>
      </Centered>
    );
  }
  if (!joined) return <Centered>Accepting your invite…</Centered>;
  if (joined.waiting) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">You're almost in</h1>
        <p className="mt-3">
          The person who invited you to <strong>{joined.place}</strong> at {joined.organization} needs to let you in. They have a task for it.
        </p>
        {principal && (
          <p className="mt-3">
            If they ask, your sign-in ends in <strong className="font-mono">{signInEnding(principal)}</strong>.
          </p>
        )}
        <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">Once they do, open the app again and you're ready to go.</p>
      </Centered>
    );
  }
  const startsMs = Number(joined.starts_at_ns / 1_000_000n);
  const later = startsMs > Date.now() + 60_000;
  return (
    <Centered>
      <h1 className="text-2xl font-semibold">Welcome to {joined.organization}</h1>
      <p className="mt-3">
        You joined as <strong>{roleLabel(joined.role)}</strong> at <strong>{joined.place}</strong>.
      </p>
      {later && <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">Your access starts {new Date(startsMs).toLocaleString()}.</p>}
      <button type="button" className="mt-6 w-full rounded-md bg-teal-600 px-4 py-2 font-medium text-white hover:bg-teal-700" onClick={() => navigate({ to: "/" })}>
        Continue
      </button>
    </Centered>
  );
}
