// Client job sites (#330; board 40): addresses on a client's record, shown on
// the locations map. Pins are placed on the map page, from the address search
// or by hand; nobody's live location is ever stored.
import { useEffect, useState, type FormEvent } from "react";
import { Link } from "@tanstack/react-router";
import type { ClientView, JobSiteInput, JobSiteView } from "../bindings/organization/organization";
import { button, input, primary } from "../books/style";
import { useT } from "../i18n";

export type JobSiteActions = {
  list: (clientId: bigint) => Promise<JobSiteView[]>;
  save: (s: JobSiteInput) => Promise<unknown>;
  archive: (siteId: bigint) => Promise<unknown>;
};

const blank = (client: bigint): JobSiteInput => ({ id: 0n, client_id: client, name: "", address: "", next_visit_note: "" });

export function JobSitesPanel({ client, canEdit, actions, onClose }: { client: ClientView; canEdit: boolean; actions: JobSiteActions; onClose: () => void }) {
  const { t } = useT();
  const [sites, setSites] = useState<JobSiteView[]>();
  const [form, setForm] = useState<JobSiteInput>();
  const [error, setError] = useState<string>();
  const [stamp, setStamp] = useState(0);
  const { list } = actions;
  useEffect(() => {
    list(client.id).then(setSites, (e: Error) => setError(e.message));
  }, [client.id, list, stamp]);
  async function run(f: () => Promise<unknown>) {
    setError(undefined);
    try {
      await f();
      setForm(undefined);
      setStamp((n) => n + 1);
    } catch (e) {
      setError((e as Error).message);
    }
  }
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (form) void run(() => actions.save(form));
  };
  const edit = (s: JobSiteView) => setForm({ id: s.id, client_id: s.client_id, name: s.name, address: s.address, next_visit_on: s.next_visit_on, next_visit_note: s.next_visit_note });
  const visit = form?.next_visit_on ?? "";
  return (
    <section aria-label={t("inv.sitesFor", { name: client.name })} className="mt-3 space-y-2 rounded border border-slate-200 p-3 text-sm dark:border-slate-800">
      <div className="flex items-center justify-between">
        <h3 className="font-semibold">{t("sites.title", { name: client.name })}</h3>
        <button className={button} onClick={onClose}>
          {t("sites.close")}
        </button>
      </div>
      {sites === undefined && !error && <p className="text-slate-500">{t("sites.loading")}</p>}
      {sites?.length === 0 && <p className="text-slate-500">{t("sites.none")}</p>}
      <ul className="divide-y divide-slate-200 dark:divide-slate-800">
        {(sites ?? []).map((s) => (
          <li key={String(s.id)} className="flex items-start justify-between gap-2 py-1">
            <span>
              <span className="font-medium">{s.name}</span> · {s.address}
              <span className="block text-slate-500">
                {s.next_visit_on ? t("loc.nextVisit", { date: s.next_visit_on, note: s.next_visit_note ? `· ${s.next_visit_note}` : "" }) : t("sites.noVisit")}
                {s.lat_e6 === undefined && ` · ${t("sites.notOnMap")}`}
              </span>
            </span>
            {canEdit && s.can_edit && (
              <span className="shrink-0 space-x-1">
                <button className={button} onClick={() => edit(s)} aria-label={t("sites.editName", { name: s.name })}>
                  {t("bill.edit")}
                </button>
                <button className={button} onClick={() => void run(() => actions.archive(s.id))} aria-label={t("sites.archiveName", { name: s.name })}>
                  {t("sites.archive")}
                </button>
              </span>
            )}
          </li>
        ))}
      </ul>
      {canEdit && !form && (
        <button className={button} onClick={() => setForm(blank(client.id))}>
          {t("sites.add")}
        </button>
      )}
      {form && (
        <form onSubmit={submit} className="grid gap-2 sm:grid-cols-2">
          <label>
            {t("sites.name")}
            <input className={input} value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} required maxLength={80} />
          </label>
          <label>
            {t("sites.address")}
            <input className={input} value={form.address} onChange={(e) => setForm({ ...form, address: e.target.value })} required maxLength={200} />
          </label>
          <label>
            {t("sites.nextVisit")}
            <input className={input} type="date" value={visit} onChange={(e) => setForm({ ...form, next_visit_on: e.target.value || undefined })} />
          </label>
          <label>
            {t("sites.visitNote")}
            <input className={input} value={form.next_visit_note} onChange={(e) => setForm({ ...form, next_visit_note: e.target.value })} maxLength={80} placeholder={t("sites.visitNoteEG")} />
          </label>
          <span className="space-x-2 sm:col-span-2">
            <button type="submit" className={primary}>
              {t("sites.save")}
            </button>
            <button type="button" className={button} onClick={() => setForm(undefined)}>
              {t("checks.cancel")}
            </button>
          </span>
        </form>
      )}
      {error && <p className="text-red-700">{error}</p>}
      <p className="text-xs text-slate-500">
        {t("sites.placeOn")}{" "}
        <Link to="/locations" className="underline">
          {t("sites.mapLink")}
        </Link>
        . {t("sites.whoSees")}
      </p>
    </section>
  );
}
