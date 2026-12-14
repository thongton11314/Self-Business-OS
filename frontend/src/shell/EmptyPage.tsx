// A screen with nothing to show yet (#366): it keeps its heading, says why in
// plain words and, where setup is the answer, links straight to it.
import { Link } from "@tanstack/react-router";
import { useT } from "../i18n";

export function EmptyPage({ title, message, setup = false }: { title: string; message: string; setup?: boolean }) {
  const { t } = useT();
  return (
    <section className="max-w-2xl space-y-3">
      <h1 className="text-2xl font-semibold">{title}</h1>
      <p className="text-slate-600 dark:text-slate-400">{message}</p>
      {setup && (
        <Link to="/admin/business" className="inline-block rounded-md bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">
          {t("empty.addCompany")}
        </Link>
      )}
    </section>
  );
}

/** A short note above a screen whose numbers wait for the first company. */
export function NoCompanyNote() {
  const { t } = useT();
  return (
    <p className="rounded-md border border-slate-200 p-3 text-sm text-slate-600 dark:border-slate-800 dark:text-slate-400">
      {t("empty.noNumbersYet")}{" "}
      <Link to="/admin/business" className="font-medium text-teal-700 underline dark:text-teal-300">
        {t("empty.addCompany")}
      </Link>
    </p>
  );
}
