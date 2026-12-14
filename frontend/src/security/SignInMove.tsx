// Moving a lost sign-in to a new device (#376, decision 0043). The owner makes a
// one-time link for a person; they sign in on the new device and open it, and
// their access and directory record move there.
import { Principal } from "@icp-sdk/core/principal";
import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { SignInMoveStarted } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { appOrigin, qrDataUrl } from "../pages/InvitationsPage";
import { LinkShare } from "../pages/LinkShare";

const button = "rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700 disabled:opacity-60";

/** "New device" on a person's access row, for the owner. */
export function MoveSignIn({ api, principal, name }: { api: Pick<Api, "start_sign_in_move">; principal: string; name: string }) {
  const { t } = useT();
  const [started, setStarted] = useState<SignInMoveStarted>();
  const start = useMutation({
    mutationFn: async () => ok(await api.start_sign_in_move(Principal.fromText(principal), appOrigin())),
    onSuccess: setStarted,
  });
  if (started) return <MoveLink started={started} name={name} onDone={() => setStarted(undefined)} />;
  return (
    <span className="inline-flex flex-col items-end gap-1">
      <button type="button" className={button} disabled={start.isPending} title={t("move.help")} onClick={() => start.mutate()}>
        {t("move.button")}
      </button>
      {start.error && (
        <span role="alert" className="max-w-xs text-xs text-red-700 dark:text-red-400">
          {start.error.message.replace(/^code-(setup-)?required:\s*/, "")}
        </span>
      )}
    </span>
  );
}

export function MoveLink({ started, name, onDone }: { started: SignInMoveStarted; name: string; onDone: () => void }) {
  const { t } = useT();
  const [copied, setCopied] = useState(false);
  return (
    <div role="dialog" aria-label={t("move.ready", { name })} className="mt-2 rounded-lg border border-teal-300 p-4 text-center text-sm dark:border-teal-800">
      <h3 className="font-medium">{t("move.ready", { name })}</h3>
      <p className="mt-1">{started.emailed_to ? t("move.emailed", { address: started.emailed_to }) : t("move.notEmailed")}</p>
      <img src={qrDataUrl(started.link)} alt={t("move.qrAlt")} className="mx-auto mt-3 h-48 w-48 bg-white p-2" />
      <p className="mt-1 text-xs text-slate-500">{t("move.once")}</p>
      <button
        type="button"
        className={`${button} mt-2`}
        onClick={async () => {
          await navigator.clipboard?.writeText(started.link);
          setCopied(true);
        }}
      >
        {copied ? t("invite.copied") : t("invite.copy")}
      </button>
      <LinkShare link={started.link} message="move.smsBody" />
      <button type="button" className="mt-3 block w-full text-sm text-teal-700 underline dark:text-teal-400" onClick={onDone}>
        {t("move.close")}
      </button>
    </div>
  );
}
