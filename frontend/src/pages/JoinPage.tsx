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
    return <SignInPage title="Join your team" lead="Sign in to accept your invite. It takes one tap." suggested={joinWay()} />;
  }
  return <Redeem code={code} />;
}

function Redeem({ code }: { code: string }) {
  const { api } = useAuth();
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [joined, setJoined] = useState<JoinedTeam>();
  const [error, setError] = useState<string>();
  const started = useRef(false);

  useEffect(() => {
    if (started.current || !api) return;
    started.current = true;
    (async () => {
      try {
        const j = ok(await api.redeem_invite(code));
        sessionStorage.removeItem(CODE_KEY);
        setJoined(j);
        await queryClient.invalidateQueries();
      } catch (e) {
        const msg = e instanceof ApiFailure ? e.message : "Couldn't reach Business OS. Check your connection and open the link again.";
        if (e instanceof ApiFailure) sessionStorage.removeItem(CODE_KEY);
        setError(msg.charAt(0).toUpperCase() + msg.slice(1) + (msg.endsWith(".") ? "" : "."));
      }
    })();
  }, [api, code, queryClient]);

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
