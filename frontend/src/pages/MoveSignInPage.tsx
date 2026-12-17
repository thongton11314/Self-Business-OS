// Opening a sign-in move link (#376): /move-sign-in#<code>, signed in on the new
// device. The code travels in the fragment, so it never reaches a server log or
// a Referer header. Signing in with Google, Apple or Microsoft shares the
// verified email; if it isn't the person's, the move waits for the owner or a
// Global Admin to let the new sign-in in (decision 0099).
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, useState } from "react";
import { ApiFailure, ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { signInEnding } from "../auth/attributes";
import type { SignInMoved } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { Centered, SignInPage } from "./SignInPage";

const CODE_KEY = "bos.moveSignIn";

/** Reads the code from the link once, then keeps it for this tab only. */
export function takeMoveCode(): string | undefined {
  const fromHash = window.location.hash.replace(/^#/, "").trim();
  if (/^[0-9a-fA-F]{64}$/.test(fromHash)) {
    sessionStorage.setItem(CODE_KEY, fromHash);
    history.replaceState(null, "", window.location.pathname);
  }
  return sessionStorage.getItem(CODE_KEY) ?? undefined;
}

export function MoveSignInPage() {
  const auth = useAuth();
  const { t } = useT();
  const [code] = useState(takeMoveCode);
  if (!code) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">{t("move.missingTitle")}</h1>
        <p className="mt-2 text-slate-600 dark:text-slate-400">{t("move.missing")}</p>
      </Centered>
    );
  }
  if (auth.state !== "signed-in") {
    return <SignInPage title={t("move.signInTitle")} lead={t("move.signInLead")} shareEmail />;
  }
  return <Redeem code={code} />;
}

function Redeem({ code }: { code: string }) {
  const { api, principal } = useAuth();
  const { t } = useT();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const [moved, setMoved] = useState<SignInMoved>();
  const [error, setError] = useState<string>();
  const started = useRef(false);

  useEffect(() => {
    if (started.current || !api) return;
    started.current = true;
    (async () => {
      try {
        const m = ok(await api.redeem_sign_in_move(code));
        sessionStorage.removeItem(CODE_KEY);
        setMoved(m);
        await qc.invalidateQueries();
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
        <h1 className="text-2xl font-semibold">{t("move.failedTitle")}</h1>
        <p role="alert" className="mt-3 text-slate-700 dark:text-slate-300">
          {error}
        </p>
        <p className="mt-2 text-sm text-slate-500">{t("move.nothingChanged")}</p>
      </Centered>
    );
  }
  if (!moved) return <Centered>{t("move.working")}</Centered>;
  if (moved.held) {
    return (
      <Centered>
        <h1 className="text-2xl font-semibold">{t("move.heldPageTitle")}</h1>
        <p className="mt-3">{t("move.heldPage")}</p>
        {principal && <p className="mt-3">{t("move.heldEnding", { ending: signInEnding(principal) })}</p>}
        <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">{t("move.heldThen")}</p>
      </Centered>
    );
  }
  return (
    <Centered>
      <h1 className="text-2xl font-semibold">{t("move.doneTitle", { org: moved.organization })}</h1>
      <p className="mt-3">{t("move.done")}</p>
      {moved.waiting > 0 && <p className="mt-2 text-sm text-amber-800 dark:text-amber-300">{t("move.waiting")}</p>}
      <p className="mt-2 text-sm text-slate-600 dark:text-slate-400">{t("move.setUpAgain")}</p>
      <button type="button" className="mt-6 w-full rounded-md bg-teal-600 px-4 py-2 font-medium text-white hover:bg-teal-700" onClick={() => navigate({ to: "/" })}>
        {t("move.continue")}
      </button>
    </Centered>
  );
}
