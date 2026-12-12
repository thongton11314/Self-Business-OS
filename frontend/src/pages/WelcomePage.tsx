// The owner's first sign-in: redeem the one-time invite from the welcome link
// (/welcome#<code>). The code travels in the fragment, so it never reaches a
// server log or a Referer header.
import { useQueryClient, useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { Centered, SignInPage } from "./SignInPage";

const CODE_KEY = "bos.invite";

/** Reads the invite code from the link once, then keeps it for this tab only. */
export function takeInviteCode(): string | undefined {
  const fromHash = window.location.hash.replace(/^#/, "").trim();
  if (/^[0-9a-fA-F]{64}$/.test(fromHash)) {
    sessionStorage.setItem(CODE_KEY, fromHash);
    history.replaceState(null, "", window.location.pathname);
  }
  return sessionStorage.getItem(CODE_KEY) ?? undefined;
}

export function WelcomePage() {
  const auth = useAuth();
  const [code] = useState(takeInviteCode);
  if (!code) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">Invite link missing</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">Open the full link from your invite.</p>
      </Centered>
    );
  }
  if (auth.state !== "signed-in") {
    return <SignInPage title="Welcome to Business OS" lead="Sign in with a passkey to set up your business. You'll be its owner." />;
  }
  return <SetupForm code={code} />;
}

function SetupForm({ code }: { code: string }) {
  const { api } = useAuth();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const zones = useQuery({ queryKey: ["time_zones"], queryFn: () => api!.time_zones() });
  const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const [name, setName] = useState("");
  const [zone, setZone] = useState<string>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const list = zones.data ?? [];
  const selected = zone ?? (list.includes(browserZone) ? browserZone : list[0]);

  if (zones.isError) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">Name your business</h1>
        <p role="alert" className="mt-4 text-sm text-red-700 dark:text-red-400">
          Couldn't load the time zones. Check your connection and try again.
        </p>
        <button
          type="button"
          className="mt-4 rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700"
          onClick={() => zones.refetch()}
        >
          Try again
        </button>
      </Centered>
    );
  }

  return (
    <Centered>
      <h1 className="text-2xl font-semibold">Name your business</h1>
      <form
        className="mt-6 space-y-4 text-left"
        onSubmit={async (e) => {
          e.preventDefault();
          if (!selected) return;
          setBusy(true);
          setError(undefined);
          try {
            ok(await api!.redeem_owner_invite({ code, organization_name: name.trim(), time_zone: selected }));
            sessionStorage.removeItem(CODE_KEY);
            await queryClient.invalidateQueries();
            await navigate({ to: "/" });
          } catch (err) {
            setError(err instanceof Error ? err.message : "That didn't work. Please try again.");
          } finally {
            setBusy(false);
          }
        }}
      >
        <label className="block text-sm">
          Business name
          <input
            required
            maxLength={120}
            value={name}
            onChange={(e) => setName(e.target.value)}
            className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 dark:border-slate-700 dark:bg-slate-900"
          />
        </label>
        <label className="block text-sm">
          Time zone
          <select
            value={selected ?? ""}
            onChange={(e) => setZone(e.target.value)}
            className="mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 dark:border-slate-700 dark:bg-slate-900"
          >
            {list.map((z) => (
              <option key={z}>{z}</option>
            ))}
          </select>
        </label>
        <button
          type="submit"
          disabled={busy || !name.trim() || !selected}
          className="w-full rounded-md bg-teal-600 px-4 py-2 font-medium text-white hover:bg-teal-700 disabled:opacity-60"
        >
          Become the owner
        </button>
        {error && <p role="alert" className="text-sm text-red-700 dark:text-red-400">{error}</p>}
      </form>
    </Centered>
  );
}
