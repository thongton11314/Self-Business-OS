import { Link } from "@tanstack/react-router";
import type { RoleKey } from "../bindings/organization/organization";
import { useAuth } from "../auth/auth";
import { AppLink } from "../nav/AppLink";
import { moreGroups, type MenuItem } from "../nav/menus";
import { ThemeToggle } from "../shell/ThemeToggle";
import { MeProfile } from "./MeProfile";
import { useT, type MessageKey } from "../i18n";
import { CodeSetup } from "../security/CodeSetup";
import { EmailConfirm } from "../security/EmailConfirm";
import { MyHoldings } from "../people/HeldItems";
import { MyLicenses } from "../people/Licenses";
import { MyHrDocs } from "../people/HrDocs";
import { MyChanges } from "../people/JobChanges";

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

/** Phone "More": the rest of the grouped menu (#386). */
export function MorePage({ roles }: { roles: readonly RoleKey[] }) {
  const { t } = useT();
  return (
    <section>
      <h1 className="text-2xl font-semibold">{t("more.title")}</h1>
      <ul className="mt-4 divide-y divide-slate-200 dark:divide-slate-800">
        {moreGroups(roles).map((g) => (
          <li key={g.id}>
            <AppLink path={g.path} className="block py-3">
              {t(`menu.${g.id}` as MessageKey)}
            </AppLink>
            {g.children.length > 0 && (
              <ul className="-mt-1 mb-2 flex flex-wrap gap-x-4 pl-3 text-sm">
                {g.children.map((c) => (
                  <li key={c.id}>
                    <AppLink path={c.path} className="block py-2 text-slate-600 dark:text-slate-300">
                      {t(`menu.sub.${c.id}` as MessageKey)}
                    </AppLink>
                  </li>
                ))}
              </ul>
            )}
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
  // Staff never need the raw sign-in ID (#421): Owner and Admin see it, everyone
  // else finds it under "Technical details" if a manager asks for it.
  const seesId = roles.some((r) => r === "Owner" || r === "Admin");
  return (
    <section className="max-w-lg">
      <h1 className="text-2xl font-semibold">{t("me.title")}</h1>
      <dl className="mt-4 space-y-3 text-sm">
        {seesId && (
          <div>
            <dt className="text-slate-500">{t("me.signInId")}</dt>
            <dd className="break-all font-mono text-xs">{principal}</dd>
          </div>
        )}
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
      <AppLink path="/me/training" className="mt-4 flex min-h-11 items-center justify-between rounded-md border border-slate-200 px-3 text-sm font-medium dark:border-slate-700">
        {t("myTrain.title")}
        <span aria-hidden="true">›</span>
      </AppLink>
      {!seesId && (
        <details className="mt-4 text-sm">
          <summary className="cursor-pointer text-slate-500">{t("me.technical")}</summary>
          <p className="mt-2 text-slate-500">{t("me.signInId")}</p>
          <p className="break-all font-mono text-xs">{principal}</p>
        </details>
      )}
      <button type="button" className="mt-6 rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700" onClick={() => signOut()}>
        {t("shell.signOut")}
      </button>
      <MeProfile />
      <MyHoldings />
      <MyLicenses />
      <MyHrDocs />
      <MyChanges />
      <EmailConfirm />
      <CodeSetup />
    </section>
  );
}
