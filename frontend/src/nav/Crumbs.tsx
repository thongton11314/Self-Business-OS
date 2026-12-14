// One breadcrumb style for sub-pages (#371): "Admin ›" (or "Home ›") above the
// page, a real link back to the screen it belongs to.
import { Link } from "@tanstack/react-router";
import { useT } from "../i18n";

export function Crumbs({ parent }: { parent: "admin" | "home" }) {
  const { t } = useT();
  return (
    <nav aria-label={t("crumbs.label")} className="mb-2 text-sm text-slate-600 dark:text-slate-400">
      <Link to={parent === "admin" ? "/admin" : "/home"} className="underline-offset-2 hover:underline">
        {parent === "admin" ? t("menu.admin") : t("home.title")}
      </Link>
      <span aria-hidden="true"> ›</span>
    </nav>
  );
}
