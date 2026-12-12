import { Link } from "@tanstack/react-router";
import type { RoleKey } from "../bindings/organization/organization";
import { useAuth } from "../auth/auth";
import { moreMenu, type MenuItem } from "../nav/menus";
import { ThemeToggle } from "../shell/ThemeToggle";

/** A screen whose features arrive with their own Release 1 issue. */
export function PlaceholderPage({ item }: { item: MenuItem }) {
  return (
    <section>
      <h1 className="text-2xl font-semibold">{item.label}</h1>
      <p className="mt-2 text-slate-600 dark:text-slate-400">This screen is being built. It arrives with its Release 1 feature.</p>
    </section>
  );
}

/** Phone "More": the rest of the desktop menu. */
export function MorePage({ roles }: { roles: readonly RoleKey[] }) {
  return (
    <section>
      <h1 className="text-2xl font-semibold">More</h1>
      <ul className="mt-4 divide-y divide-slate-200 dark:divide-slate-800">
        {moreMenu(roles).map((i) => (
          <li key={i.id}>
            <Link to={i.path} className="block py-3">
              {i.label}
            </Link>
          </li>
        ))}
        <li>
          <Link to="/me" className="block py-3">
            Me
          </Link>
        </li>
      </ul>
    </section>
  );
}

const ROLE_LABEL: Record<RoleKey, string> = {
  Owner: "Owner",
  Admin: "Admin",
  FinanceController: "Finance controller",
  Accountant: "Accountant",
  HrManager: "HR manager",
  LocationManager: "Location manager",
  Staff: "Staff",
  Cpa: "CPA",
} as Record<RoleKey, string>;

export function MePage({ roles }: { roles: readonly RoleKey[] }) {
  const { principal, signOut } = useAuth();
  return (
    <section className="max-w-lg">
      <h1 className="text-2xl font-semibold">Me</h1>
      <dl className="mt-4 space-y-3 text-sm">
        <div>
          <dt className="text-slate-500">Sign-in ID</dt>
          <dd className="break-all font-mono text-xs">{principal}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Roles</dt>
          <dd>{roles.map((r) => ROLE_LABEL[r]).join(", ")}</dd>
        </div>
        <div className="flex items-center justify-between">
          <dt className="text-slate-500">Appearance</dt>
          <dd>
            <ThemeToggle />
          </dd>
        </div>
      </dl>
      <button type="button" className="mt-6 rounded-md border border-slate-300 px-3 py-1.5 text-sm dark:border-slate-700" onClick={() => signOut()}>
        Sign out
      </button>
    </section>
  );
}
