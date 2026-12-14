import { Link } from "@tanstack/react-router";
import type { RoleKey } from "../bindings/organization/organization";
import { useAuth } from "../auth/auth";
import { moreMenu, type MenuItem } from "../nav/menus";
import { ThemeToggle } from "../shell/ThemeToggle";
import { MeProfile } from "./MeProfile";
import { useT, type MessageKey } from "../i18n";
import { CodeSetup } from "../security/CodeSetup";
import { EmailConfirm } from "../security/EmailConfirm";

/** A screen whose features arrive with their own Release 1 issue. */
export function PlaceholderPage({ item }: { item: MenuItem }) {
  const { t } = useT();
  return (
    <section>
      <h1 className="text-2xl font-semibold">{t(`menu.${item.id}` as MessageKey)}</h1>
      <p className="mt-2 text-slate-600 dark:text-slate-400">{t("placeholder.body")}</p>
    </section>
  );
}

/** Phone "More": the rest of the desktop menu. */
export function MorePage({ roles }: { roles: readonly RoleKey[] }) {
  const { t } = useT();
  return (
    <section>
      <h1 className="text-2xl font-semibold">{t("more.title")}</h1>
      <ul className="mt-4 divide-y divide-slate-200 dark:divide-slate-800">
        {moreMenu(roles).map((i) => (
          <li key={i.id}>
            <Link to={i.path} className="block py-3">
              {t(`menu.${i.id}` as MessageKey)}
            </Link>
          </li>
        ))}
        <li>
          <Link to="/me" className="block py-3">
            {t("menu.me")}
          </Link>
        </li>
      </ul>
    </section>
  );
}

export function MePage({ roles }: { roles: readonly RoleKey[] }) {
  const { principal, signOut } = useAuth();
  const { t } = useT();
  return (
    <section className="max-w-lg">
      <h1 className="text-2xl font-semibold">{t("me.title")}</h1>
      <dl className="mt-4 space-y-3 text-sm">
        <div>
          <dt className="text-slate-500">{t("me.signInId")}</dt>
          <dd className="break-all font-mono text-xs">{principal}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("me.roles")}</dt>
          <dd>{roles.map((r) => t(`role.${r}` as MessageKey)).join(", ")}</dd>
        </div>
        <div className="flex items-center justify-between">
          <dt className="text-slate-500">{t("me.appearance")}</dt>
          <dd>
            <ThemeToggle />
          </dd>
        </div>
      </dl>
      <button type="button" className="mt-6 rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700" onClick={() => signOut()}>
        {t("shell.signOut")}
      </button>
      <MeProfile />
      <EmailConfirm />
      <CodeSetup />
    </section>
  );
}
