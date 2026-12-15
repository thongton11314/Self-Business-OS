import { useT } from "../i18n";
import { saveTheme, useTheme } from "./theme";

export function ThemeToggle({ className = "rounded-md px-2 py-1 text-sm text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800" }: { className?: string }) {
  const theme = useTheme();
  const { t } = useT();
  const next = theme === "dark" ? "light" : "dark";
  return (
    <button type="button" className={className} aria-label={t(next === "light" ? "theme.switchToLight" : "theme.switchToDark")} onClick={() => saveTheme(next)}>
      {theme === "dark" ? t("theme.light") : t("theme.dark")}
    </button>
  );
}
