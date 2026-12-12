import { useState } from "react";
import { useAuth } from "../auth/auth";
import { Centered } from "./SignInPage";

/** A signed-in person with no grant: nothing to show but who they are. */
export function NoAccessPage() {
  const { principal, signOut } = useAuth();
  const [copied, setCopied] = useState(false);
  return (
    <Centered>
      <h1 className="text-2xl font-semibold">No access yet</h1>
      <p className="mt-2 text-slate-600 dark:text-slate-400">
        You're signed in, but nobody has given you access to this business. Send your sign-in ID to the owner or an
        admin so they can invite you.
      </p>
      <code className="mt-4 block break-all rounded-md bg-slate-100 p-3 text-xs dark:bg-slate-900">{principal}</code>
      <div className="mt-4 flex justify-center gap-2">
        <button
          type="button"
          className="rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700"
          onClick={async () => {
            await navigator.clipboard?.writeText(principal ?? "");
            setCopied(true);
          }}
        >
          {copied ? "Copied" : "Copy ID"}
        </button>
        <button type="button" className="rounded-md px-3 py-1.5 text-sm" onClick={() => signOut()}>
          Sign out
        </button>
      </div>
    </Centered>
  );
}
