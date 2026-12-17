// Licenses for people and places with expiry reminders (#587, board 94):
// People › Licenses, sorted by soonest expiry, with who lacks a required
// one, CSV export, adding and checking licenses, and the license types each
// job title or place requires. Me shows your own and lets you add a renewal
// for HR to check. Only a number's last 4 characters are ever kept.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey } from "../bindings/organization/enums";
import { type JobTitleView, type LicenseTypeView, type LicenseView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { shortDate, useT } from "../i18n";
import { toCsv } from "../search/csv";
import { useNodes } from "../shell/data";
import { Button, FIELD } from "../ui/controls";
import { StatusChip, type Tone } from "../ui/StatusChip";

export type LicenseApi = Pick<Api, "license_types" | "save_license_type" | "licenses" | "save_license" | "check_license">;
type T = ReturnType<typeof useT>["t"];

export const LICENSE_KEY = ["licenses"];
const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const label = "text-xs font-medium text-slate-600 dark:text-slate-300";

/** How soon it expires, as a chip. */
export function expiryChip(l: Pick<LicenseView, "days_left" | "expires_on">, t: T): { text: string; tone: Tone } {
  if (l.days_left === undefined) return { text: t("lic.noExpiry"), tone: "neutral" };
  const d = Number(l.days_left);
  if (d < 0) return { text: t("lic.expired"), tone: "bad" };
  if (d <= 30) return { text: t("lic.inDays", { n: d }), tone: d <= 7 ? "bad" : "wait" };
  if (d <= 60) return { text: t("lic.inDays", { n: d }), tone: "wait" };
  return { text: t("lic.valid"), tone: "good" };
}

/** The list as a spreadsheet: one row per license, numbers as their last 4 only. */
export function licensesCsv(rows: readonly LicenseView[]): string {
  return toCsv(
    ["Holder", "License", "Place", "Issuer", "Number (last 4)", "Expires", "Days left", "Checked"],
    rows.map((l) => [l.holder, l.type_name, l.place ?? "", l.issuer, l.number_last4, l.expires_on ?? "", l.days_left === undefined ? "" : String(l.days_left), l.checked ? "yes" : "no"]),
  );
}

function download(text: string, name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type: "text/csv" }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

const blank = { type: "", holder: "", issuer: "", number: "", expires: "" };

/** Add a license: a person's (HR, checked at once) or a place's. */
function AddLicense({ api, types, people, places, onDone }: { api: LicenseApi; types: LicenseTypeView[]; people: PersonView[]; places: NodeView[]; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [f, setF] = useState(blank);
  const type = types.find((x) => String(x.id) === f.type);
  const save = useMutation({
    mutationFn: async () =>
      ok(
        await api.save_license({
          type_id: BigInt(f.type),
          person_id: type?.for_place ? undefined : BigInt(f.holder),
          place_id: type?.for_place ? BigInt(f.holder) : undefined,
          issuer: f.issuer.trim(),
          number: f.number.trim(),
          expires_on: f.expires || undefined,
          file_id: undefined,
        }),
      ),
    onSuccess: () => {
      setF(blank);
      onDone();
    },
    onSettled: () => qc.invalidateQueries({ queryKey: LICENSE_KEY }),
  });
  const holders = type?.for_place
    ? places.filter((p) => p.legal_entity_id === type.company_id || p.id === type.company_id).map((p) => ({ id: p.id, name: p.name }))
    : people.filter((p) => !type || p.jobs.some((j) => j.current && j.company_id === type.company_id)).map((p) => ({ id: p.id, name: p.display_name }));
  return (
    <form
      aria-label={t("lic.add")}
      className={`${card} flex flex-wrap items-end gap-2`}
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.type")}</span>
        <select className={FIELD} required value={f.type} onChange={(e) => setF({ ...f, type: e.target.value, holder: "" })}>
          <option value="">{t("lic.pickType")}</option>
          {types
            .filter((x) => !x.archived)
            .map((x) => (
              <option key={String(x.id)} value={String(x.id)}>
                {x.name}
              </option>
            ))}
        </select>
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{type?.for_place ? t("lic.place") : t("lic.person")}</span>
        <select className={FIELD} required value={f.holder} onChange={(e) => setF({ ...f, holder: e.target.value })}>
          <option value="">{t("lic.pickHolder")}</option>
          {holders.map((h) => (
            <option key={String(h.id)} value={String(h.id)}>
              {h.name}
            </option>
          ))}
        </select>
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.issuer")}</span>
        <input className={FIELD} required maxLength={80} value={f.issuer} onChange={(e) => setF({ ...f, issuer: e.target.value })} />
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.number")}</span>
        <input className={FIELD} required maxLength={40} autoComplete="off" value={f.number} onChange={(e) => setF({ ...f, number: e.target.value })} />
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.expires")}</span>
        <input type="date" className={FIELD} value={f.expires} onChange={(e) => setF({ ...f, expires: e.target.value })} />
      </label>
      <Button type="submit" variant="primary" disabled={save.isPending || !f.type || !f.holder}>
        {t("lic.save")}
      </Button>
      <p className="w-full text-xs text-slate-500">{t("lic.last4Help")}</p>
      {save.error && (
        <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
          {save.error.message}
        </p>
      )}
    </form>
  );
}

/** License types and the job titles or places that require each. */
function Types({ api, types, companies, titles, places }: { api: LicenseApi; types: LicenseTypeView[]; companies: NodeView[]; titles: JobTitleView[]; places: NodeView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [company, setCompany] = useState(companies[0] ? String(companies[0].id) : "");
  const [name, setName] = useState("");
  const [forPlace, setForPlace] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const save = useMutation({
    mutationFn: async () =>
      ok(
        await api.save_license_type({
          id: undefined,
          company_id: BigInt(company),
          name: name.trim(),
          for_place: forPlace,
          archived: false,
          title_ids: BigUint64Array.from(forPlace ? [] : picked.map(BigInt)),
          place_ids: BigUint64Array.from(forPlace ? picked.map(BigInt) : []),
        }),
      ),
    onSuccess: () => {
      setName("");
      setPicked([]);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: LICENSE_KEY }),
  });
  const titleName = (id: bigint) => titles.find((x) => x.id === id)?.name ?? String(id);
  const placeName = (id: bigint) => places.find((x) => x.id === id)?.name ?? String(id);
  const options = forPlace
    ? places.filter((p) => p.legal_entity_id === BigInt(company || "0")).map((p) => ({ id: p.id, name: p.name }))
    : titles.filter((x) => !x.archived).map((x) => ({ id: x.id, name: x.name }));
  return (
    <section className={`${card} space-y-2`} aria-labelledby="lic-types">
      <h2 id="lic-types" className="font-semibold">
        {t("lic.types")}
      </h2>
      {types.length === 0 ? (
        <p className="text-sm text-slate-600 dark:text-slate-400">{t("lic.typesNone")}</p>
      ) : (
        <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
          {types.map((x) => (
            <li key={String(x.id)} className="py-2">
              <span className="font-medium">{x.name}</span>{" "}
              <span className="text-xs text-slate-600 dark:text-slate-400">
                {x.for_place
                  ? t("lic.requiredAt", { list: Array.from(x.place_ids).map(placeName).join(", ") || t("lic.nowhere") })
                  : t("lic.requiredFor", { list: Array.from(x.title_ids).map(titleName).join(", ") || t("lic.nobody") })}
              </span>
            </li>
          ))}
        </ul>
      )}
      <form
        aria-label={t("lic.addType")}
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          save.mutate();
        }}
      >
        {companies.length > 1 && (
          <label className="flex flex-col gap-1 text-sm">
            <span className={label}>{t("lic.company")}</span>
            <select className={FIELD} value={company} onChange={(e) => setCompany(e.target.value)}>
              {companies.map((c) => (
                <option key={String(c.id)} value={String(c.id)}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.typeName")}</span>
          <input className={FIELD} required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={forPlace}
            onChange={(e) => {
              setForPlace(e.target.checked);
              setPicked([]);
            }}
          />
          {t("lic.forPlace")}
        </label>
        <fieldset className="flex flex-wrap gap-2 text-sm">
          <legend className={label}>{forPlace ? t("lic.requiredPlaces") : t("lic.requiredTitles")}</legend>
          {options.map((o) => (
            <label key={String(o.id)} className="flex min-h-11 items-center gap-1">
              <input type="checkbox" checked={picked.includes(String(o.id))} onChange={(e) => setPicked(e.target.checked ? [...picked, String(o.id)] : picked.filter((x) => x !== String(o.id)))} />
              {o.name}
            </label>
          ))}
        </fieldset>
        <Button type="submit" disabled={save.isPending || !name.trim() || !company}>
          {t("lic.saveType")}
        </Button>
        {save.error && (
          <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
            {save.error.message}
          </p>
        )}
      </form>
    </section>
  );
}

export function LicensesScreen({ api, nodes, people, titles }: { api: LicenseApi; nodes: NodeView[]; people: PersonView[]; titles: JobTitleView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [place, setPlace] = useState("");
  const [adding, setAdding] = useState(false);
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const places = nodes.filter((n) => !n.archived && [NodeKindKey.LegalEntity, NodeKindKey.Location, NodeKindKey.HeadOffice].includes(n.kind));
  const list = useQuery({ queryKey: [...LICENSE_KEY, "list", place], queryFn: async () => ok(await api.licenses(place ? BigInt(place) : null)), retry: false });
  const types = useQuery({
    queryKey: [...LICENSE_KEY, "types", companies.map((c) => String(c.id)).join(",")],
    queryFn: async () => (await Promise.all(companies.map(async (c) => ok(await api.license_types(c.id))))).flat(),
    retry: false,
  });
  const check = useMutation({ mutationFn: async (id: bigint) => ok(await api.check_license(id)), onSettled: () => qc.invalidateQueries({ queryKey: LICENSE_KEY }) });
  const rows = list.data?.licenses ?? [];
  const missing = list.data?.missing ?? [];
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-2">
        <h1 className="flex-1 text-2xl font-semibold">{t("lic.title")}</h1>
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.place")}</span>
          <select className={FIELD} value={place} onChange={(e) => setPlace(e.target.value)}>
            <option value="">{t("lic.allPlaces")}</option>
            {places.map((n) => (
              <option key={String(n.id)} value={String(n.id)}>
                {n.name}
              </option>
            ))}
          </select>
        </label>
        <Button disabled={rows.length === 0} onClick={() => download(licensesCsv(rows), "licenses.csv")}>
          {t("lic.export")}
        </Button>
        <Button variant="primary" onClick={() => setAdding((a) => !a)}>
          {t("lic.add")}
        </Button>
      </div>
      {adding && <AddLicense api={api} types={types.data ?? []} people={people} places={places} onDone={() => setAdding(false)} />}
      {list.error && <p role="alert">{list.error.message}</p>}
      {missing.length > 0 && (
        <section className={`${card} space-y-1`} aria-labelledby="lic-missing">
          <h2 id="lic-missing" className="font-semibold">
            {t("lic.missing", { n: missing.length })}
          </h2>
          <ul className="text-sm">
            {missing.map((m, i) => (
              <li key={i}>{t("lic.missingRow", { holder: m.holder, type: m.type_name, place: m.place })}</li>
            ))}
          </ul>
        </section>
      )}
      {list.data && (
        <section className={card} aria-label={t("lic.title")}>
          {rows.length === 0 ? (
            <p className="text-sm">{t("lic.none")}</p>
          ) : (
            <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
              {rows.map((l) => {
                const chip = expiryChip(l, t);
                return (
                  <li key={String(l.id)} className="flex flex-wrap items-center gap-3 py-2">
                    <div className="min-w-0 flex-1">
                      <p className="font-medium">
                        {l.holder} · {l.type_name}
                      </p>
                      <p className="text-xs text-slate-600 dark:text-slate-400">
                        {[l.place, l.issuer, `••${l.number_last4}`, l.expires_on ? t("lic.expiresOn", { date: shortDate(l.expires_on) }) : undefined].filter(Boolean).join(" · ")}
                      </p>
                    </div>
                    <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
                    {l.checked ? (
                      <StatusChip tone="good">{t("lic.checked")}</StatusChip>
                    ) : (
                      <Button disabled={check.isPending} onClick={() => check.mutate(l.id)} aria-label={t("lic.checkFor", { holder: l.holder })}>
                        {t("lic.check")}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
          {check.error && (
            <p role="alert" className="text-sm text-red-700 dark:text-red-400">
              {check.error.message}
            </p>
          )}
          <p className="mt-2 text-xs text-slate-500">{t("lic.remindHelp")}</p>
        </section>
      )}
      <Types api={api} types={types.data ?? []} companies={companies} titles={titles} places={places} />
    </div>
  );
}

export function LicensesPage() {
  const { api, principal } = useAuth();
  const nodes = useNodes(true);
  const people = useQuery({ queryKey: ["people", principal], enabled: !!api, queryFn: async () => ok(await api!.list_people(null)) });
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, queryFn: async () => ok(await api!.list_catalogs()) });
  if (!api || !nodes.data) return null;
  return <LicensesScreen api={api} nodes={nodes.data} people={people.data ?? []} titles={catalogs.data?.job_titles ?? []} />;
}

/** Me: your licenses, and add a renewal for HR to check. */
export function MyLicensesScreen({ api, company, person }: { api: Pick<Api, "my_licenses" | "license_types" | "save_license">; company?: bigint; person?: bigint }) {
  const { t } = useT();
  const qc = useQueryClient();
  const mine = useQuery({ queryKey: [...LICENSE_KEY, "mine"], queryFn: async () => ok(await api.my_licenses()), retry: false });
  const types = useQuery({
    queryKey: [...LICENSE_KEY, "types", String(company)],
    enabled: company !== undefined,
    queryFn: async () => ok(await api.license_types(company!)).filter((x) => !x.for_place && !x.archived),
    retry: false,
  });
  const [f, setF] = useState(blank);
  const [open, setOpen] = useState(false);
  const save = useMutation({
    mutationFn: async () =>
      ok(
        await api.save_license({
          type_id: BigInt(f.type),
          person_id: person,
          place_id: undefined,
          issuer: f.issuer.trim(),
          number: f.number.trim(),
          expires_on: f.expires || undefined,
          file_id: undefined,
        }),
      ),
    onSuccess: () => {
      setF(blank);
      setOpen(false);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: LICENSE_KEY }),
  });
  const rows = mine.data ?? [];
  const canAdd = person !== undefined && (types.data?.length ?? 0) > 0;
  if (rows.length === 0 && !canAdd) return null;
  return (
    <section aria-labelledby="my-licenses" className="mt-8">
      <h2 id="my-licenses" className="text-lg font-semibold">
        {t("lic.mine")}
      </h2>
      <ul className="mt-1 divide-y divide-slate-100 text-sm dark:divide-slate-900">
        {rows.map((l) => {
          const chip = expiryChip(l, t);
          return (
            <li key={String(l.id)} className="flex items-center justify-between gap-3 py-2">
              <div className="min-w-0">
                <p className="font-medium">{l.type_name}</p>
                <p className="text-xs text-slate-600 dark:text-slate-400">
                  {[l.issuer, `••${l.number_last4}`, l.expires_on ? t("lic.expiresOn", { date: shortDate(l.expires_on) }) : undefined, l.checked ? undefined : t("lic.waitingCheck")]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </div>
              <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
            </li>
          );
        })}
      </ul>
      {canAdd &&
        (open ? (
          <form
            aria-label={t("lic.addMine")}
            className="mt-2 flex flex-wrap items-end gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              save.mutate();
            }}
          >
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.type")}</span>
              <select className={FIELD} required value={f.type} onChange={(e) => setF({ ...f, type: e.target.value })}>
                <option value="">{t("lic.pickType")}</option>
                {(types.data ?? []).map((x) => (
                  <option key={String(x.id)} value={String(x.id)}>
                    {x.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.issuer")}</span>
              <input className={FIELD} required maxLength={80} value={f.issuer} onChange={(e) => setF({ ...f, issuer: e.target.value })} />
            </label>
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.number")}</span>
              <input className={FIELD} required maxLength={40} autoComplete="off" value={f.number} onChange={(e) => setF({ ...f, number: e.target.value })} />
            </label>
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.expires")}</span>
              <input type="date" className={FIELD} value={f.expires} onChange={(e) => setF({ ...f, expires: e.target.value })} />
            </label>
            <Button type="submit" variant="primary" disabled={save.isPending || !f.type}>
              {t("lic.save")}
            </Button>
            <p className="w-full text-xs text-slate-500">{t("lic.mineHelp")}</p>
            {save.error && (
              <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
                {save.error.message}
              </p>
            )}
          </form>
        ) : (
          <Button className="mt-2" onClick={() => setOpen(true)}>
            {t("lic.addMine")}
          </Button>
        ))}
    </section>
  );
}

export function MyLicenses() {
  const { api, principal } = useAuth();
  const profile = useQuery({ queryKey: ["my_profile", principal], enabled: !!api, queryFn: async () => ok(await api!.my_profile()) });
  if (!api) return null;
  const p = profile.data?.person;
  const company = p?.jobs.find((j) => j.current)?.company_id;
  return <MyLicensesScreen api={api} company={company} person={p?.id} />;
}
