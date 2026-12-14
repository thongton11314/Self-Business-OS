// Confirming an email (#369): open the link (/confirm-email#<code>) signed in as
// yourself. The code travels in the fragment, so it never reaches a server log
// or a Referer header.
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { ApiFailure, ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { useT } from "../i18n";
import { EMAIL_KEY } from "../security/EmailConfirm";
import { Centered, SignInPage } from "./SignInPage";

const CODE_KEY = "bos.confirmEmail";

/** Reads the code from the link once, then keeps it for this tab only. */
export function takeConfirmCode(): string | undefined {
  const fromHash = window.location.hash.replace(/^#/, "").trim();
  if (/^[0-9a-fA-F]{64}$/.test(fromHash)) {
    sessionStorage.setItem(CODE_KEY, fromHash);
    history.replaceState(null, "", window.location.pathname);
  }
  return sessionStorage.getItem(CODE_KEY) ?? undefined;
}

export function ConfirmEmailPage() {
  const auth = useAuth();
  const { t } = useT();
  const [code] = useState(takeConfirmCode);
  if (!code) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">{t("emailConfirm.missingTitle")}</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">{t("emailConfirm.missing")}</p>
      </Centered>
    );
  }
  if (auth.state !== "signed-in") {
    return <SignInPage title={t("emailConfirm.signInTitle")} lead={t("emailConfirm.signInLead")} />;
  }
  return <Confirm code={code} />;
}

function Confirm({ code }: { code: string }) {
  const { api } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [address, setAddress] = useState<string>();
  const [error, setError] = useState<string>();
  const started = useRef(false);

  useEffect(() => {
    if (started.current || !api) return;
    started.current = true;
    (async () => {
      try {
        const a = ok(await api.confirm_email(code));
        sessionStorage.removeItem(CODE_KEY);
        setAddress(a);
        await qc.invalidateQueries({ queryKey: EMAIL_KEY });
      } catch (e) {
        if (e instanceof ApiFailure) sessionStorage.removeItem(CODE_KEY);
        const msg = e instanceof ApiFailure ? e.message : t("emailConfirm.offline");
        setError(msg.charAt(0).toUpperCase() + msg.slice(1) + (msg.endsWith(".") ? "" : "."));
      }
    })();
  }, [api, code, qc, t]);

  if (error) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">{t("emailConfirm.failedTitle")}</h1>
        <p role="alert" className="mt-3 text-slate-700 dark:text-slate-300">
          {error}
        </p>
      </Centered>
    );
  }
  if (!address) return <Centered>{t("emailConfirm.working")}</Centered>;
  return (
    <Centered>
      <h1 className="text-2xl font-semibold">{t("emailConfirm.doneTitle")}</h1>
      <p className="mt-3">{t("emailConfirm.done", { address })}</p>
      <button type="button" className="mt-6 w-full rounded-md bg-teal-600 px-4 py-2 font-medium text-white hover:bg-teal-700" onClick={() => navigate({ to: "/me" })}>
        {t("emailConfirm.continue")}
      </button>
    </Centered>
  );
}
