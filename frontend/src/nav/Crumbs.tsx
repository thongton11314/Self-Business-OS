// One breadcrumb style for sub-pages (#371): "Admin ›", "People ›" and so on
// above the page ("Settings ›" for admin pages, 0067), a real link back to the place it belongs to in the grouped
// menu (#386).
import { Link } from "@tanstack/react-router";
import { useT } from "../i18n";

export type CrumbParent = "admin" | "home" | "people" | "insights" | "accounting";

const TO: Record<CrumbParent, string> = { admin: "/admin", home: "/home", people: "/admin/people", insights: "/insights", accounting: "/accounting" };

export function Crumbs({ parent }: { parent: CrumbParent }) {
  const { t } = useT();
  const label = { admin: t("menu.settings"), home: t("home.title"), people: t("menu.people"), insights: t("menu.insights"), accounting: t("menu.accounting") }[parent];
  return (
    <nav aria-label={t("crumbs.label")} className="mb-2 text-sm text-slate-600 dark:text-slate-400">
      <Link to={TO[parent]} className="underline-offset-2 hover:underline">
        {label}
      </Link>
      <span aria-hidden="true"> ›</span>
    </nav>
  );
}
