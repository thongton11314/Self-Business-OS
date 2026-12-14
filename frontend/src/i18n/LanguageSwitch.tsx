// The language picker for screens before sign-in (#270). After sign-in the
// person's profile language wins; they change it on Me.
import { setLanguage, useT, type Lang } from ".";

export function LanguageSwitch() {
  const { t, lang } = useT();
  return (
    <select
      aria-label={t("lang.label")}
      className="rounded-md border border-slate-300 bg-white px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900"
      value={lang}
      onChange={(e) => setLanguage(e.target.value as Lang)}
    >
      <option value="en">{t("lang.en")}</option>
      <option value="vi">{t("lang.vi")}</option>
    </select>
  );
}
