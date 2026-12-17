// Licenses for people, places and the business with expiry reminders (#587,
// board 94; flexible types #706, decision 0096, boards 138 to 140):
// People › Licenses has three tabs: the licenses (soonest expiry first,
// filters by group, type, place and status, a view grouped by type, who lacks
// a required one, CSV export, adding and checking), the license types
// (LicenseTypes.tsx) and New to review. Adding a license can name a type
// nobody set up yet ("Something else"). Me shows your own and lets you add a
// renewal for HR to check. Only a number's last 4 characters are ever kept.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey } from "../bindings/organization/enums";
import { type JobTitleView, type LicenseTypeView, type LicenseView, type MissingLicenseView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { holderOf, lasts, ReviewTab, suggestExpiry, TypesTab, type Holder } from "./LicenseTypes";
import { shortDate, useT } from "../i18n";
import { toCsv } from "../search/csv";
import { useNodes } from "../shell/data";
import { Button, FIELD } from "../ui/controls";
import { StatusChip, type Tone } from "../ui/StatusChip";

export type LicenseApi = Pick<Api, "license_types" | "save_license_type" | "merge_license_types" | "licenses" | "save_license" | "check_license">;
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

export type Status = "attention" | "expired" | "soon" | "unchecked" | "valid";

/** Whether a license fits a status filter: expired, within 60 days, waiting for HR, or fine. */
export function hasStatus(l: Pick<LicenseView, "days_left" | "checked">, s: Status | ""): boolean {
  const d = l.days_left === undefined ? undefined : Number(l.days_left);
  const expired = d !== undefined && d < 0;
  const soon = d !== undefined && d >= 0 && d <= 60;
  switch (s) {
    case "":
      return true;
    case "expired":
      return expired;
    case "soon":
      return soon;
    case "unchecked":
      return !l.checked;
    case "attention":
      return expired || soon || !l.checked;
    case "valid":
      return !expired && !soon && l.checked;
  }
}

/** Counts per type for the grouped view: on file, running out, expired, missing. */
export function countsByType(rows: readonly LicenseView[], missing: readonly MissingLicenseView[], types: readonly LicenseTypeView[]) {
  const out = new Map<string, { type_id: bigint; name: string; on_file: number; soon: number; expired: number; missing: number; review: boolean }>();
  const row = (id: bigint, name: string) => {
    const k = String(id);
    if (!out.has(k)) out.set(k, { type_id: id, name, on_file: 0, soon: 0, expired: 0, missing: 0, review: types.find((x) => x.id === id)?.review ?? false });
    return out.get(k)!;
  };
  for (const l of rows) {
    const r = row(l.type_id, l.type_name);
    r.on_file += 1;
    if (hasStatus(l, "soon")) r.soon += 1;
    if (hasStatus(l, "expired")) r.expired += 1;
  }
  for (const m of missing) row(m.type_id, m.type_name).missing += 1;
  return [...out.values()].sort((a, b) => b.expired + b.missing + b.soon - (a.expired + a.missing + a.soon) || a.name.localeCompare(b.name));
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

const blank = { type: "", holder: "", issuer: "", number: "", expires: "", issued: "", newName: "", newHolder: "person" as Holder };
/** The type picker's value for "Something else". */
export const NEW = "new";

/** Expiry, issue date and "usually good for" hint, as the type asks. */
function DateFields({ type, f, setF }: { type?: LicenseTypeView; f: typeof blank; setF: (f: typeof blank) => void }) {
  const { t } = useT();
  const suggested = type ? suggestExpiry(type.valid_months) : undefined;
  return (
    <>
      {(!type || type.expires) && (
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.expires")}</span>
          <input type="date" className={FIELD} value={f.expires} onChange={(e) => setF({ ...f, expires: e.target.value })} />
          {suggested && !f.expires && (
            <button type="button" className="text-left text-xs text-teal-700 underline dark:text-teal-400" onClick={() => setF({ ...f, expires: suggested })}>
              {t("lic.useSuggested", { lasts: lasts(type!, t), date: shortDate(suggested) })}
            </button>
          )}
        </label>
      )}
      {type?.ask_issued_on && (
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.issuedOn")}</span>
          <input type="date" className={FIELD} value={f.issued} onChange={(e) => setF({ ...f, issued: e.target.value })} />
        </label>
      )}
    </>
  );
}

/** Add a license: a person's (HR, checked at once), a place's or the business's, of any type or "Something else". */
function AddLicense({
  api,
  types,
  people,
  places,
  companies,
  onDone,
}: {
  api: LicenseApi;
  types: LicenseTypeView[];
  people: PersonView[];
  places: NodeView[];
  companies: NodeView[];
  onDone: () => void;
}) {
  const { t } = useT();
  const qc = useQueryClient();
  const [f, setF] = useState(blank);
  const [company, setCompany] = useState(companies[0] ? String(companies[0].id) : "");
  const isNew = f.type === NEW;
  const type = types.find((x) => String(x.id) === f.type);
  const holder: Holder = isNew ? f.newHolder : type ? holderOf(type) : "person";
  const companyId = isNew ? BigInt(company || "0") : type?.company_id;
  const save = useMutation({
    mutationFn: async () =>
      ok(
        await api.save_license({
          type_id: isNew ? 0n : BigInt(f.type),
          person_id: holder === "person" ? BigInt(f.holder) : undefined,
          place_id: holder === "business" ? companyId : holder === "place" ? BigInt(f.holder) : undefined,
          issuer: f.issuer.trim(),
          number: f.number.trim(),
          expires_on: f.expires || undefined,
          file_id: undefined,
          issued_on: f.issued || undefined,
          new_type: isNew ? { company_id: companyId!, name: f.newName.trim(), for_business: holder === "business" } : undefined,
        }),
      ),
    onSuccess: () => {
      setF(blank);
      onDone();
    },
    onSettled: () => qc.invalidateQueries({ queryKey: LICENSE_KEY }),
  });
  const holders =
    holder === "place"
      ? places.filter((p) => p.legal_entity_id === companyId || p.id === companyId).map((p) => ({ id: p.id, name: p.name }))
      : people.filter((p) => companyId === undefined || p.jobs.some((j) => j.current && j.company_id === companyId)).map((p) => ({ id: p.id, name: p.display_name }));
  const groups = new Map<string, LicenseTypeView[]>();
  for (const x of types.filter((y) => !y.archived)) groups.set(x.group, [...(groups.get(x.group) ?? []), x]);
  const holderLabel: Record<Holder, string> = { person: t("lic.holderPerson"), place: t("lic.holderPlace"), business: t("lic.holderBusiness") };
  const issuerNeeded = !type?.issuer;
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
        <select className={FIELD} required value={f.type} onChange={(e) => setF({ ...f, type: e.target.value, holder: "", issuer: "" })}>
          <option value="">{t("lic.pickType")}</option>
          {[...groups.entries()].map(([g, xs]) =>
            g ? (
              <optgroup key={g} label={g}>
                {xs.map((x) => (
                  <option key={String(x.id)} value={String(x.id)}>
                    {x.name}
                  </option>
                ))}
              </optgroup>
            ) : (
              xs.map((x) => (
                <option key={String(x.id)} value={String(x.id)}>
                  {x.name}
                </option>
              ))
            ),
          )}
          <option value={NEW}>{t("lic.somethingElse")}</option>
        </select>
      </label>
      {isNew && (
        <>
          <label className="flex flex-col gap-1 text-sm">
            <span className={label}>{t("lic.newName")}</span>
            <input className={FIELD} required maxLength={80} value={f.newName} onChange={(e) => setF({ ...f, newName: e.target.value })} />
          </label>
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
            <span className={label}>{t("lic.heldBy")}</span>
            <select className={FIELD} value={f.newHolder} onChange={(e) => setF({ ...f, newHolder: e.target.value as Holder, holder: "" })}>
              {(["person", "place", "business"] as const).map((h) => (
                <option key={h} value={h}>
                  {holderLabel[h]}
                </option>
              ))}
            </select>
          </label>
        </>
      )}
      {holder !== "business" && (
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{holder === "place" ? t("lic.place") : t("lic.person")}</span>
          <select className={FIELD} required value={f.holder} onChange={(e) => setF({ ...f, holder: e.target.value })}>
            <option value="">{t("lic.pickHolder")}</option>
            {holders.map((h) => (
              <option key={String(h.id)} value={String(h.id)}>
                {h.name}
              </option>
            ))}
          </select>
        </label>
      )}
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.issuer")}</span>
        <input className={FIELD} required={issuerNeeded} maxLength={80} placeholder={type?.issuer} value={f.issuer} onChange={(e) => setF({ ...f, issuer: e.target.value })} />
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.number")}</span>
        <input className={FIELD} required maxLength={40} autoComplete="off" value={f.number} onChange={(e) => setF({ ...f, number: e.target.value })} />
      </label>
      <DateFields type={type} f={f} setF={setF} />
      <Button type="submit" variant="primary" disabled={save.isPending || !f.type || (holder !== "business" && !f.holder) || (isNew && !f.newName.trim())}>
        {t("lic.save")}
      </Button>
      <p className="w-full text-xs text-slate-500">{isNew ? t("lic.somethingElseHelp") : t("lic.last4Help")}</p>
      {save.error && (
        <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
          {save.error.message}
        </p>
      )}
    </form>
  );
}

type Tab = "list" | "types" | "review";

export function LicensesScreen({ api, nodes, people, titles }: { api: LicenseApi; nodes: NodeView[]; people: PersonView[]; titles: JobTitleView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [tab, setTab] = useTabParam<Tab>(["list", "types", "review"], "list");
  const [place, setPlace] = useState("");
  const [group, setGroup] = useState("");
  const [typeFilter, setTypeFilter] = useState("");
  const [status, setStatus] = useState<Status | "">("");
  const [byType, setByType] = useState(false);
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
  const allTypes = types.data ?? [];
  const groupOf = (id: bigint) => allTypes.find((x) => x.id === id)?.group ?? "";
  const fits = (id: bigint) => (!group || groupOf(id) === group) && (!typeFilter || String(id) === typeFilter);
  const rows = (list.data?.licenses ?? []).filter((l) => fits(l.type_id) && hasStatus(l, status));
  const missing = (list.data?.missing ?? []).filter((m) => fits(m.type_id) && (status === "" || status === "attention"));
  const groups = [...new Set(allTypes.map((x) => x.group).filter(Boolean))].sort();
  const review = allTypes.filter((x) => x.review && !x.archived).length;
  const tabs: [Tab, string][] = [
    ["list", t("lic.tabList", { n: list.data?.licenses.length ?? 0 })],
    ["types", t("lic.tabTypes", { n: allTypes.filter((x) => !x.archived).length })],
    ["review", review ? t("lic.tabReviewN", { n: review }) : t("lic.tabReview")],
  ];
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-2">
        <h1 className="flex-1 text-2xl font-semibold">{t("lic.title")}</h1>
        {tab === "list" && (
          <Button variant="primary" onClick={() => setAdding((a) => !a)}>
            {t("lic.add")}
          </Button>
        )}
      </div>
      <Tabs tabs={tabs} value={tab} onChange={setTab} label={t("lic.title")} />
      {tab === "types" && <TypesTab api={api} types={allTypes} companies={companies} titles={titles} places={places} />}
      {tab === "review" && <ReviewTab api={api} types={allTypes} companies={companies} titles={titles} places={places} />}
      {tab === "list" && (
        <>
          <div className="flex flex-wrap items-end gap-2">
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.group")}</span>
              <select className={FIELD} value={group} onChange={(e) => setGroup(e.target.value)}>
                <option value="">{t("lic.allGroups")}</option>
                {groups.map((g) => (
                  <option key={g} value={g}>
                    {g}
                  </option>
                ))}
              </select>
            </label>
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.type")}</span>
              <select className={FIELD} value={typeFilter} onChange={(e) => setTypeFilter(e.target.value)}>
                <option value="">{t("lic.allTypes")}</option>
                {allTypes
                  .filter((x) => !x.archived && (!group || x.group === group))
                  .map((x) => (
                    <option key={String(x.id)} value={String(x.id)}>
                      {x.name}
                    </option>
                  ))}
              </select>
            </label>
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
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.status")}</span>
              <select className={FIELD} value={status} onChange={(e) => setStatus(e.target.value as Status | "")}>
                <option value="">{t("lic.statusAll")}</option>
                <option value="attention">{t("lic.statusAttention")}</option>
                <option value="expired">{t("lic.expired")}</option>
                <option value="soon">{t("lic.statusSoon")}</option>
                <option value="unchecked">{t("lic.statusUnchecked")}</option>
                <option value="valid">{t("lic.valid")}</option>
              </select>
            </label>
            <label className="flex min-h-11 items-center gap-2 text-sm">
              <input type="checkbox" checked={byType} onChange={(e) => setByType(e.target.checked)} />
              {t("lic.groupByType")}
            </label>
            <Button disabled={rows.length === 0} onClick={() => download(licensesCsv(rows), "licenses.csv")}>
              {t("lic.export")}
            </Button>
          </div>
          {adding && <AddLicense api={api} types={allTypes} people={people} places={places} companies={companies} onDone={() => setAdding(false)} />}
          {list.error && <p role="alert">{list.error.message}</p>}
          {missing.length > 0 && !byType && (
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
          {list.data && byType && (
            <section className={card} aria-label={t("lic.groupByType")}>
              <table className="w-full text-sm">
                <thead>
                  <tr className="text-left text-xs text-slate-500">
                    <th className="py-1">{t("lic.type")}</th>
                    <th>{t("lic.colOnFile")}</th>
                    <th>{t("lic.statusSoon")}</th>
                    <th>{t("lic.expired")}</th>
                    <th>{t("lic.colMissing")}</th>
                  </tr>
                </thead>
                <tbody>
                  {countsByType(rows, missing, allTypes).map((r) => (
                    <tr key={String(r.type_id)} className="border-t border-slate-100 dark:border-slate-900">
                      <td className="py-2">
                        <button
                          type="button"
                          className="font-medium underline-offset-2 hover:underline"
                          onClick={() => {
                            setTypeFilter(String(r.type_id));
                            setByType(false);
                          }}
                        >
                          {r.name}
                        </button>{" "}
                        {r.review && <StatusChip tone="wait">{t("lic.new")}</StatusChip>}
                      </td>
                      <td>{r.on_file}</td>
                      <td>{r.soon ? <StatusChip tone="wait">{String(r.soon)}</StatusChip> : 0}</td>
                      <td>{r.expired ? <StatusChip tone="bad">{String(r.expired)}</StatusChip> : 0}</td>
                      <td>{r.missing ? <StatusChip tone="bad">{String(r.missing)}</StatusChip> : 0}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </section>
          )}
          {list.data && !byType && (
            <section className={card} aria-label={t("lic.title")}>
              {rows.length === 0 ? (
                <p className="text-sm">{list.data.licenses.length === 0 ? t("lic.none") : t("lic.noneMatch")}</p>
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
        </>
      )}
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

/** Me: your licenses, and add a renewal (or one nobody set up yet) for HR to check. */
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
  const isNew = f.type === NEW;
  const type = types.data?.find((x) => String(x.id) === f.type);
  const save = useMutation({
    mutationFn: async () =>
      ok(
        await api.save_license({
          type_id: isNew ? 0n : BigInt(f.type),
          person_id: person,
          place_id: undefined,
          issuer: f.issuer.trim(),
          number: f.number.trim(),
          expires_on: f.expires || undefined,
          file_id: undefined,
          issued_on: f.issued || undefined,
          new_type: isNew ? { company_id: company!, name: f.newName.trim(), for_business: false } : undefined,
        }),
      ),
    onSuccess: () => {
      setF(blank);
      setOpen(false);
    },
    onSettled: () => qc.invalidateQueries({ queryKey: LICENSE_KEY }),
  });
  const rows = mine.data ?? [];
  const canAdd = person !== undefined && company !== undefined;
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
                <option value={NEW}>{t("lic.somethingElse")}</option>
              </select>
            </label>
            {isNew && (
              <label className="flex flex-col gap-1 text-sm">
                <span className={label}>{t("lic.newName")}</span>
                <input className={FIELD} required maxLength={80} value={f.newName} onChange={(e) => setF({ ...f, newName: e.target.value })} />
              </label>
            )}
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.issuer")}</span>
              <input className={FIELD} required={!type?.issuer} maxLength={80} placeholder={type?.issuer} value={f.issuer} onChange={(e) => setF({ ...f, issuer: e.target.value })} />
            </label>
            <label className="flex flex-col gap-1 text-sm">
              <span className={label}>{t("lic.number")}</span>
              <input className={FIELD} required maxLength={40} autoComplete="off" value={f.number} onChange={(e) => setF({ ...f, number: e.target.value })} />
            </label>
            <DateFields type={type} f={f} setF={setF} />
            <Button type="submit" variant="primary" disabled={save.isPending || !f.type || (isNew && !f.newName.trim())}>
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
