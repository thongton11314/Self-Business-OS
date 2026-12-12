// Joining the team (#71): open the invite link (/join#<code>) or scan the QR code,
// sign in, and the invite is redeemed. The code travels in the fragment, so it
// never reaches a server log or a Referer header.
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { ApiFailure, ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import type { JoinedTeam } from "../bindings/organization/organization";
import { roleLabel } from "../nav/roles-label";
import { Centered, SignInPage } from "./SignInPage";

const CODE_KEY = "bos.join";

/** Reads the invite code from the link once, then keeps it for this tab only. */
export function takeJoinCode(): string | undefined {
  const fromHash = window.location.hash.replace(/^#/, "").trim();
  if (/^[0-9a-fA-F]{64}$/.test(fromHash)) {
    sessionStorage.setItem(CODE_KEY, fromHash);
    history.replaceState(null, "", window.location.pathname);
  }
  return sessionStorage.getItem(CODE_KEY) ?? undefined;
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
    return <SignInPage title="Join your team" lead="Sign in with a passkey to accept your invite." />;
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
      <button
        type="button"
        className="mt-6 w-full rounded-md bg-teal-600 px-4 py-2 font-medium text-white hover:bg-teal-700"
        onClick={() => navigate({ to: "/" })}
      >
        Continue
      </button>
    </Centered>
  );
}
