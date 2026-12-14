// Me: confirm your email by a one-time link (#369, decision 0042). Owners and
// anyone taking over ownership need one; owner alerts go only there. The link's
// code only travels by email, so opening it proves the mailbox is yours.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { useT } from "../i18n";
import type { MyEmailView } from "../bindings/organization/organization";

const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700 disabled:opacity-60";
const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
export const EMAIL_KEY = ["my_email_status"];

export function EmailConfirm() {
  const { api } = useAuth();
  const status = useQuery({ queryKey: EMAIL_KEY, enabled: !!api, queryFn: async () => ok(await api!.my_email_status()), retry: false });
  if (!api || !status.data) return null;
  return <EmailConfirmView api={api} status={status.data} />;
}

export function EmailConfirmView({ api, status }: { api: Pick<Api, "send_email_confirmation">; status: MyEmailView }) {
  const { t } = useT();
  const qc = useQueryClient();
  const confirmed = status.confirmed;
  const pending = status.pending;
  const [editing, setEditing] = useState(!confirmed);
  const [address, setAddress] = useState(pending ?? status.work_email ?? "");
  const send = useMutation({
    mutationFn: async () => ok(await api.send_email_confirmation(address.trim(), window.location.origin)),
    onSuccess: () => {
      setEditing(false);
      void qc.invalidateQueries({ queryKey: EMAIL_KEY });
    },
  });
  return (
    <section aria-labelledby="email-confirm" className="mt-8">
      <h2 id="email-confirm" className="text-lg font-semibold">
        {t("emailConfirm.heading")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{confirmed ? t("emailConfirm.confirmed", { address: confirmed }) : t("emailConfirm.why")}</p>
      {pending && (
        <p role="status" className="mt-1 text-sm">
          {t("emailConfirm.sent", { address: pending })}
        </p>
      )}
      {editing ? (
        <form
          className="mt-2 flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            send.mutate();
          }}
        >
          <label className="flex flex-col gap-1 text-sm">
            <span className="text-slate-600 dark:text-slate-400">{t("emailConfirm.address")}</span>
            <input type="email" required className={input} value={address} onChange={(e) => setAddress(e.target.value)} />
          </label>
          <button type="submit" className={button} disabled={send.isPending || !address.trim()}>
            {t("emailConfirm.send")}
          </button>
        </form>
      ) : (
        <button type="button" className={`${button} mt-2`} onClick={() => setEditing(true)}>
          {confirmed ? t("emailConfirm.change") : t("emailConfirm.sendAgain")}
        </button>
      )}
      {send.error && (
        <p role="alert" className="mt-1 text-sm text-red-700 dark:text-red-400">
          {send.error.message}
        </p>
      )}
    </section>
  );
}
