// Me: set up an authenticator app for high-risk changes (#288). The browser
// makes the secret and shows it once as a QR code; the canister keeps it and
// never returns it.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { useT } from "../i18n";
import { qrDataUrl } from "../pages/InvitationsPage";
import type { CodeStatusView } from "../bindings/organization/organization";
import { base32, otpauthUrl } from "./codeEvents";

const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700";

export function CodeSetup() {
  const { api, principal } = useAuth();
  const status = useQuery({ queryKey: ["my_code_status"], enabled: !!api, queryFn: async () => ok(await api!.my_code_status()), retry: false });
  if (!api || !status.data) return null;
  return <CodeSetupView api={api} status={status.data} account={principal?.slice(0, 11) ?? "me"} />;
}

export function CodeSetupView({ api, status, account }: { api: Pick<Api, "finish_code_setup">; status: CodeStatusView; account: string }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [secret, setSecret] = useState<Uint8Array | null>(null);
  const [code, setCode] = useState("");
  const finish = useMutation({
    mutationFn: async () => ok(await api.finish_code_setup(secret!, code.trim())),
    onSuccess: () => {
      setSecret(null);
      setCode("");
      void qc.invalidateQueries({ queryKey: ["my_code_status"] });
    },
  });
  const start = () => {
    const s = new Uint8Array(20);
    crypto.getRandomValues(s);
    setSecret(s);
  };
  return (
    <section aria-labelledby="codes" className="mt-8">
      <h2 id="codes" className="text-lg font-semibold">
        {t("codes.heading")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{status.enrolled ? t("codes.enrolled") : status.required ? t("codes.requiredNotSet") : t("codes.optional")}</p>
      {!secret ? (
        <button type="button" className={`${button} mt-2`} onClick={start}>
          {status.enrolled ? t("codes.replace") : t("codes.setUp")}
        </button>
      ) : (
        <form
          className="mt-3 space-y-2"
          onSubmit={(e) => {
            e.preventDefault();
            finish.mutate();
          }}
        >
          <p className="text-sm">{t("codes.scan")}</p>
          <img src={qrDataUrl(otpauthUrl(secret, account))} alt={t("codes.qrAlt")} className="h-44 w-44 bg-white" />
          <p className="text-xs text-slate-500">
            {t("codes.manualKey")} <code className="break-all">{base32(secret)}</code>
          </p>
          <input
            aria-label={t("codes.code")}
            inputMode="numeric"
            autoComplete="one-time-code"
            maxLength={6}
            className="w-32 rounded border border-slate-300 px-2 py-1 tracking-widest dark:border-slate-700 dark:bg-slate-900"
            value={code}
            onChange={(e) => setCode(e.target.value.replace(/\D/g, ""))}
          />
          <div className="flex gap-2">
            <button type="submit" className="rounded bg-teal-700 px-3 py-1 text-sm text-white" disabled={code.length !== 6 || finish.isPending}>
              {t("codes.finish")}
            </button>
            <button type="button" className={button} onClick={() => setSecret(null)}>
              {t("codes.cancel")}
            </button>
          </div>
          {finish.isError && <p className="text-sm text-red-700">{finish.error.message}</p>}
        </form>
      )}
    </section>
  );
}
