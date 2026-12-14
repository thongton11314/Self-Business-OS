import { useState } from "react";
import { useAuth } from "../auth/auth";
import { Logo } from "../shell/Logo";
import { ThemeToggle } from "../shell/ThemeToggle";
import { LanguageSwitch } from "../i18n/LanguageSwitch";
import { useT } from "../i18n";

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

export function SignInPage({ title, lead }: { title?: string; lead?: string }) {
  const { signIn, notice } = useAuth();
  const { t } = useT();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  return (
    <Centered>
      <Logo size={48} />
      <h1 className="mt-4 text-2xl font-semibold">{title ?? t("app.name")}</h1>
      <p className="mt-2 text-slate-600 dark:text-slate-400">{lead ?? t("signIn.lead")}</p>
      {notice && <p className="mt-4 rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-100">{notice}</p>}
      <button
        type="button"
        disabled={busy}
        className="mt-6 w-full rounded-md bg-teal-600 px-4 py-2 font-medium text-white hover:bg-teal-700 disabled:opacity-60"
        onClick={async () => {
          setBusy(true);
          setError(undefined);
          try {
            await signIn();
          } catch {
            setError(t("signIn.failed"));
          } finally {
            setBusy(false);
          }
        }}
      >
        {t("signIn.button")}
      </button>
      {error && (
        <p role="alert" className="mt-3 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </Centered>
  );
}
