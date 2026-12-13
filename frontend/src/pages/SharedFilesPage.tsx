// Files someone shared by link (/share#<code>, #80). The visitor signs in with
// a passkey (no account needed) so the download opens to them alone; every
// download is logged for the business. The code stays in the fragment, so it
// never reaches a server log.
import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { ApiFailure, ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { button } from "../books/style";
import { saveSharedFile, sizeText } from "../shares/save";
import { when } from "../shares/ShareFilesTab";
import { Centered, SignInPage } from "./SignInPage";

const KEY = "bos.share";

/** Reads the code from the link once, then keeps it for this tab only. */
export function takeShareCode(): string | undefined {
  const fromHash = window.location.hash.replace(/^#/, "").trim().toLowerCase();
  if (/^[0-9a-f]{64}$/.test(fromHash)) {
    sessionStorage.setItem(KEY, fromHash);
    history.replaceState(null, "", window.location.pathname);
  }
  return sessionStorage.getItem(KEY) ?? undefined;
}

export function SharedFilesPage() {
  const auth = useAuth();
  const [code] = useState(takeShareCode);
  if (!code) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">Link missing</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">Open the whole link you were sent.</p>
      </Centered>
    );
  }
  if (auth.state === "loading") return <Centered>Loading…</Centered>;
  if (auth.state !== "signed-in") {
    return <SignInPage title="Shared files" lead="Sign in with a passkey to download. You don't need an account." />;
  }
  return <Shared code={code} />;
}

function Shared({ code }: { code: string }) {
  const { api, files } = useAuth();
  const shared = useQuery({ queryKey: ["shared-files", code], retry: false, queryFn: async () => ok(await api!.view_shared_files(code)) });
  const [error, setError] = useState<string>();
  const get = useMutation({
    mutationFn: async ({ id, name }: { id: bigint; name: string }) => saveSharedFile(api!, files!, code, id, name),
    onSuccess: () => setError(undefined),
    onError: (e) => setError(e instanceof ApiFailure ? e.message : e instanceof Error ? e.message : "The download failed. Try again."),
  });
  if (shared.isError) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">This link doesn't work</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">
          {shared.error instanceof ApiFailure ? shared.error.message : "It may have expired or been turned off."} Ask the business for a new one.
        </p>
      </Centered>
    );
  }
  const s = shared.data;
  if (!s) return <Centered>Loading…</Centered>;
  return (
    <main className="mx-auto max-w-2xl p-6">
      <p className="text-sm text-slate-500">{s.company_name}</p>
      <h1 className="text-2xl font-semibold">{s.label}</h1>
      <p className="text-sm text-slate-600 dark:text-slate-400">Works until {when(s.expires_at_ns)}. Downloads are logged.</p>
      <ul className="mt-4 divide-y divide-slate-200 dark:divide-slate-800">
        {s.files.map((f) => (
          <li key={String(f.file_id)} className="flex items-center justify-between py-2">
            <span>
              {f.name} <span className="text-sm text-slate-500">({sizeText(f.size)})</span>
            </span>
            <button className={button} disabled={get.isPending} onClick={() => get.mutate({ id: f.file_id, name: f.name })}>
              Download
            </button>
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="mt-2 text-sm text-red-600">
          {error}
        </p>
      )}
    </main>
  );
}
