import { useState } from "react";
import { useAuth } from "../auth/auth";
import { WAYS, lastWay, type SignInWay } from "../auth/ways";
import { Logo } from "../shell/Logo";
import { ThemeToggle } from "../shell/ThemeToggle";
import { LanguageSwitch } from "../i18n/LanguageSwitch";
import { useT, type MessageKey } from "../i18n";

export function Centered({ children }: { children: React.ReactNode }) {
  return (
    <main className="flex min-h-screen items-center justify-center bg-white p-6 text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <div className="absolute top-3 right-3 flex items-center gap-2">
        <LanguageSwitch />
        <ThemeToggle />
      </div>
      <div className="w-full max-w-sm text-center">{children}</div>
    </main>
  );
}

const WAY_LABEL: Record<SignInWay, MessageKey> = {
  google: "signIn.way.google",
  apple: "signIn.way.apple",
  microsoft: "signIn.way.microsoft",
  passkey: "signIn.way.passkey",
};

/** The full-size choices; a passkey is a small link under them (#421). */
const LISTED = WAYS.filter((w): w is Exclude<SignInWay, "passkey"> => w !== "passkey");

const WAY_NOTE: Record<Exclude<SignInWay, "passkey">, MessageKey> = {
  google: "signIn.wayNote.google",
  apple: "signIn.wayNote.apple",
  microsoft: "signIn.wayNote.microsoft",
};

const PROVIDER_NAME: Record<Exclude<SignInWay, "passkey">, string> = { google: "Google", apple: "Apple", microsoft: "Microsoft" };

const primaryBtn = "w-full min-h-14 rounded-xl bg-teal-600 px-4 text-lg font-semibold text-white hover:bg-teal-700 disabled:opacity-60";
const otherBtn =
  "flex w-full min-h-14 flex-col items-start justify-center rounded-xl border border-slate-300 bg-white px-4 text-left font-medium hover:bg-slate-50 disabled:opacity-60 dark:border-slate-700 dark:bg-slate-900 dark:hover:bg-slate-800";
const linkBtn = "min-h-11 px-2 font-semibold text-teal-700 hover:underline dark:text-teal-300";

/**
 * Sign-in (#393, decision 0046 Q1): one big button for the way this device used last
 * (or the one an invite points to), the other ways a tap away, and plain help.
 */
export function SignInPage({ title, lead, suggested, shareEmail = false }: { title?: string; lead?: string; suggested?: SignInWay; shareEmail?: boolean }) {
  const { signIn, notice } = useAuth();
  const { t } = useT();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [remembered] = useState(lastWay);
  // A passkey opens Internet Identity's own page, with its "Create new identity"
  // button (#421): never the first thing offered when joining, and a small link
  // otherwise, unless this device signed in with one last time.
  const primary = suggested ?? (shareEmail && remembered === "passkey" ? undefined : remembered);
  const [view, setView] = useState<"main" | "other" | "help">(primary ? "main" : "other");

  const go = (way: SignInWay) => {
    setBusy(true);
    setError(undefined);
    // signIn opens the sign-in window, so it runs straight from the tap.
    (shareEmail ? signIn(way, { shareEmail }) : signIn(way)).catch(() => setError(t("signIn.failed"))).finally(() => setBusy(false));
  };

  const hint =
    primary && suggested === primary && primary !== "passkey" ? t("signIn.inviteHint", { provider: PROVIDER_NAME[primary] }) : primary && primary === remembered ? t("signIn.lastUsed") : undefined;

  return (
    <Centered>
      <Logo size={48} />
      <h1 className="mt-4 text-2xl font-semibold">{title ?? t("app.name")}</h1>
      <p className="mt-2 text-slate-600 dark:text-slate-400">{lead ?? t("signIn.lead")}</p>
      {notice && <p className="mt-4 rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">{notice}</p>}

      {view === "main" && primary && (
        <div className="mt-6 flex flex-col gap-3">
          <button type="button" disabled={busy} className={primaryBtn} onClick={() => go(primary)}>
            {t(WAY_LABEL[primary])}
          </button>
          {hint && <p className="text-sm text-slate-600 dark:text-slate-400">{hint}</p>}
          <button type="button" className={otherBtn + " items-center"} onClick={() => setView("other")}>
            {t("signIn.otherWays")}
          </button>
        </div>
      )}

      {view === "other" && (
        <div className="mt-6 flex flex-col gap-2">
          {primary && <p className="mb-1 text-sm text-slate-600 dark:text-slate-400">{t("signIn.pickJoined")}</p>}
          {LISTED.map((w) => (
            <button key={w} type="button" disabled={busy} className={otherBtn} onClick={() => go(w)}>
              {t(WAY_LABEL[w])}
              <span className="text-sm font-normal text-slate-600 dark:text-slate-400">{t(WAY_NOTE[w])}</span>
            </button>
          ))}
          {!shareEmail && primary !== "passkey" && (
            <button type="button" disabled={busy} className={linkBtn + " mt-1"} onClick={() => go("passkey")}>
              {t("signIn.passkeyLink")}
            </button>
          )}
          {primary && (
            <button type="button" className={linkBtn} onClick={() => setView("main")}>
              {t("signIn.back")}
            </button>
          )}
        </div>
      )}

      {/* Joining: the invite's own account is all anyone needs (#421). */}
      {shareEmail && view !== "help" && <p className="mt-4 text-sm text-slate-600 dark:text-slate-400">{t("signIn.noOtherAccount")}</p>}

      {view === "help" && (
        <div className="mt-6 flex flex-col gap-3 text-left">
          <p className="rounded-xl bg-teal-50 p-3 text-sm font-semibold text-slate-800 dark:bg-teal-950 dark:text-slate-200">{t("signIn.noOtherAccount")}</p>
          {(
            [
              ["signIn.help.newPhoneQ", "signIn.help.newPhoneA"],
              ["signIn.help.whichQ", "signIn.help.whichA"],
              ["signIn.help.stuckQ", "signIn.help.stuckA"],
            ] as const
          ).map(([q, a]) => (
            <div key={q} className="rounded-xl border border-slate-200 p-3 dark:border-slate-700">
              <p className="font-semibold">{t(q)}</p>
              <p className="mt-1 text-sm text-slate-700 dark:text-slate-300">{t(a)}</p>
            </div>
          ))}
          <p className="rounded-xl bg-teal-50 p-3 text-sm text-slate-700 dark:bg-teal-950 dark:text-slate-300">{t("signIn.noPasswords")}</p>
          <button type="button" className={linkBtn} onClick={() => setView(primary ? "main" : "other")}>
            {t("signIn.back")}
          </button>
        </div>
      )}

      {view !== "help" && (
        <button type="button" className={linkBtn + " mt-3"} onClick={() => setView("help")}>
          {t("signIn.help")}
        </button>
      )}
      {error && (
        <p role="alert" className="mt-3 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </Centered>
  );
}
