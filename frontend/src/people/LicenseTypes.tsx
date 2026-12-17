// License types the owner and HR shape themselves (#706, decision 0096,
// boards 138 to 140): grouped and filtered, each with its own issuer, holder
// (a person, each place or the business), how long it lasts, reminder days, a
// renewal note and the job titles or places that need it, including "any one
// of". Types made with "Something else" wait in New to review; Merge folds a
// duplicate into another type without losing a license.
import { useMemo, useState } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { LicensePhoto } from "../bindings/organization/enums";
import { type JobTitleView, type LicenseTypeInput, type LicenseTypeView, type NodeView } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { Button, FIELD } from "../ui/controls";
import { StatusChip } from "../ui/StatusChip";

export type TypesApi = Pick<Api, "save_license_type" | "merge_license_types">;
type T = ReturnType<typeof useT>["t"];
export type Holder = "person" | "place" | "business";

export const TYPES_KEY = ["licenses"];
const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const label = "text-xs font-medium text-slate-600 dark:text-slate-300";
/** Reminder days offered as chips; any other number can be typed. */
export const DAY_CHOICES = [120, 90, 60, 30, 14, 7];
export const MAX_REMINDERS = 4;

export const holderOf = (x: Pick<LicenseTypeView, "for_place" | "for_business">): Holder => (x.for_business ? "business" : x.for_place ? "place" : "person");

/** A type as it is saved, from what the canister returned, with changes. */
export function typeInput(x: LicenseTypeView, change: Partial<LicenseTypeInput> = {}): LicenseTypeInput {
  return {
    id: x.id,
    company_id: x.company_id,
    name: x.name,
    for_place: x.for_place,
    for_business: x.for_business,
    archived: x.archived,
    title_ids: x.title_ids,
    place_ids: x.place_ids,
    any_of: x.any_of,
    group: x.group,
    issuer: x.issuer,
    short_name: x.short_name,
    expires: x.expires,
    valid_months: x.valid_months,
    remind_days: x.remind_days,
    renew_note: x.renew_note,
    photo: x.photo,
    ask_issued_on: x.ask_issued_on,
    ...change,
  };
}

/** "Every 2 years", "Every 6 months", "Never" or "Runs out". */
export function lasts(x: Pick<LicenseTypeView, "expires" | "valid_months">, t: T): string {
  if (!x.expires) return t("lic.never");
  const m = x.valid_months;
  if (m === 0) return t("lic.runsOut");
  if (m % 12 === 0) return m === 12 ? t("lic.everyYear") : t("lic.everyYears", { n: m / 12 });
  return t("lic.everyMonths", { n: m });
}

/** Today plus a type's usual length, as YYYY-MM-DD, to suggest an expiry. */
export function suggestExpiry(months: number, today = new Date()): string | undefined {
  if (months <= 0) return undefined;
  const d = new Date(Date.UTC(today.getFullYear(), today.getMonth() + months, today.getDate()));
  return d.toISOString().slice(0, 10);
}

/** Common types for a nail salon in Texas, offered once a company has few types. */
export const STARTERS: readonly { name: string; group: string; issuer: string; holder: Holder; months: number; days: number[]; note?: string }[] = [
  {
    name: "Manicurist",
    group: "Professional",
    issuer: "Texas TDLR",
    holder: "person",
    months: 24,
    days: [90, 30, 7],
    note: "4 hours of classes before renewing (1 sanitation, 1 human trafficking, 2 related).",
  },
  { name: "Operator (cosmetology)", group: "Professional", issuer: "Texas TDLR", holder: "person", months: 24, days: [90, 30, 7], note: "4 hours of classes before renewing." },
  { name: "Esthetician", group: "Professional", issuer: "Texas TDLR", holder: "person", months: 24, days: [60, 30, 7] },
  { name: "Salon establishment", group: "Place permits", issuer: "Texas TDLR", holder: "place", months: 24, days: [90, 30] },
  { name: "Certificate of occupancy", group: "Place permits", issuer: "City", holder: "place", months: 0, days: [] },
  { name: "Sales and use tax permit", group: "Business", issuer: "Texas Comptroller", holder: "business", months: 0, days: [] },
  { name: "General liability insurance", group: "Business", issuer: "Insurer", holder: "business", months: 12, days: [60, 30, 7] },
  { name: "CPR and first aid", group: "Health and safety", issuer: "Red Cross or AHA", holder: "person", months: 24, days: [30] },
];

function starterInput(s: (typeof STARTERS)[number], company: bigint): LicenseTypeInput {
  return {
    id: undefined,
    company_id: company,
    name: s.name,
    for_place: s.holder !== "person",
    for_business: s.holder === "business",
    archived: false,
    title_ids: new BigUint64Array(),
    place_ids: BigUint64Array.from(s.holder === "business" ? [company] : []),
    any_of: [],
    group: s.group,
    issuer: s.issuer,
    expires: s.months > 0,
    valid_months: s.months,
    remind_days: Uint32Array.from(s.days),
    renew_note: s.note ?? "",
    photo: LicensePhoto.Optional,
    ask_issued_on: false,
  };
}

/** Start from a list: tick the common types that apply; each becomes an ordinary type. */
function Starters({ api, company, existing, onDone }: { api: TypesApi; company: bigint; existing: LicenseTypeView[]; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const have = new Set(existing.filter((x) => x.company_id === company).map((x) => x.name.toLowerCase()));
  const offered = STARTERS.filter((s) => !have.has(s.name.toLowerCase()));
  const [picked, setPicked] = useState<string[]>(offered.filter((s) => s.group === "Professional" || s.holder === "place").map((s) => s.name));
  const add = useMutation({
    mutationFn: async () => {
      for (const s of offered.filter((x) => picked.includes(x.name))) ok(await api.save_license_type(starterInput(s, company)));
    },
    onSuccess: onDone,
    onSettled: () => qc.invalidateQueries({ queryKey: TYPES_KEY }),
  });
  return (
    <section className={`${card} space-y-2`} aria-labelledby="lic-start">
      <h2 id="lic-start" className="font-semibold">
        {t("lic.startTitle")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("lic.startHelp")}</p>
      {offered.length === 0 ? (
        <p className="text-sm">{t("lic.startNone")}</p>
      ) : (
        <ul className="grid gap-1 text-sm sm:grid-cols-2">
          {offered.map((s) => (
            <li key={s.name}>
              <label className="flex min-h-11 items-center gap-2">
                <input type="checkbox" checked={picked.includes(s.name)} onChange={(e) => setPicked(e.target.checked ? [...picked, s.name] : picked.filter((x) => x !== s.name))} />
                <span>
                  {s.name} <span className="text-xs text-slate-500">· {s.issuer}</span>
                </span>
              </label>
            </li>
          ))}
        </ul>
      )}
      <div className="flex gap-2">
        <Button variant="primary" disabled={add.isPending || picked.length === 0 || offered.length === 0} onClick={() => add.mutate()}>
          {t("lic.startAdd", { n: offered.filter((x) => picked.includes(x.name)).length })}
        </Button>
        <Button onClick={onDone}>{t("lic.cancel")}</Button>
      </div>
      {add.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {add.error.message}
        </p>
      )}
    </section>
  );
}

/** Add or edit one license type (board 139). */
export function TypeEditor({
  api,
  editing,
  types,
  companies,
  titles,
  places,
  onDone,
}: {
  api: TypesApi;
  editing?: LicenseTypeView;
  types: LicenseTypeView[];
  companies: NodeView[];
  titles: JobTitleView[];
  places: NodeView[];
  onDone: () => void;
}) {
  const { t } = useT();
  const qc = useQueryClient();
  const [company, setCompany] = useState(String(editing?.company_id ?? companies[0]?.id ?? ""));
  const [name, setName] = useState(editing?.name ?? "");
  const [group, setGroup] = useState(editing?.group ?? "");
  const [issuer, setIssuer] = useState(editing?.issuer ?? "");
  const [short, setShort] = useState(editing?.short_name ?? "");
  const [holder, setHolder] = useState<Holder>(editing ? holderOf(editing) : "person");
  const [expires, setExpires] = useState(editing?.expires ?? true);
  const [months, setMonths] = useState(String(editing?.valid_months ?? 0));
  const [days, setDays] = useState<number[]>(editing ? Array.from(editing.remind_days) : [60, 30, 7]);
  const [otherDay, setOtherDay] = useState("");
  const [note, setNote] = useState(editing?.renew_note ?? "");
  const [issuedOn, setIssuedOn] = useState(editing?.ask_issued_on ?? false);
  const [titleIds, setTitleIds] = useState<string[]>(editing ? Array.from(editing.title_ids).map(String) : []);
  const [placeIds, setPlaceIds] = useState<string[]>(editing ? Array.from(editing.place_ids).map(String) : []);
  const [anyOf, setAnyOf] = useState<Record<string, string[]>>(() => Object.fromEntries((editing?.any_of ?? []).map((a) => [String(a.title_id), Array.from(a.type_ids).map(String)])));
  const companyId = BigInt(company || "0");
  const locked = !!editing && editing.on_file > 0;
  const groups = useMemo(() => [...new Set(types.map((x) => x.group).filter(Boolean))].sort(), [types]);
  const others = types.filter((x) => x.company_id === companyId && !x.archived && !x.for_place && x.id !== editing?.id);
  const placeOptions = places.filter((p) => p.legal_entity_id === companyId);
  const save = useMutation({
    mutationFn: async () =>
      ok(
        await api.save_license_type({
          id: editing?.id,
          company_id: companyId,
          name: name.trim(),
          for_place: holder !== "person",
          for_business: holder === "business",
          archived: editing?.archived ?? false,
          title_ids: BigUint64Array.from(holder === "person" ? titleIds.map(BigInt) : []),
          place_ids: BigUint64Array.from(holder === "place" ? placeIds.map(BigInt) : holder === "business" ? [companyId] : []),
          any_of: holder === "person" ? titleIds.filter((x) => (anyOf[x] ?? []).length > 0).map((x) => ({ title_id: BigInt(x), type_ids: BigUint64Array.from(anyOf[x].map(BigInt)) })) : [],
          group: group.trim(),
          issuer: issuer.trim(),
          short_name: short.trim(),
          expires,
          valid_months: expires ? Number(months) || 0 : 0,
          remind_days: Uint32Array.from(expires ? days : []),
          renew_note: note.trim(),
          photo: editing?.photo ?? LicensePhoto.Optional,
          ask_issued_on: issuedOn,
        }),
      ),
    onSuccess: onDone,
    onSettled: () => qc.invalidateQueries({ queryKey: TYPES_KEY }),
  });
  const toggle = (list: string[], v: string, on: boolean) => (on ? [...list, v] : list.filter((x) => x !== v));
  const holderLabel: Record<Holder, string> = { person: t("lic.holderPerson"), place: t("lic.holderPlace"), business: t("lic.holderBusiness") };
  return (
    <form
      aria-label={editing ? t("lic.editType") : t("lic.addType")}
      className={`${card} space-y-4`}
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <h2 className="font-semibold">{editing ? t("lic.editTypeNamed", { name: editing.name }) : t("lic.addType")}</h2>
      <div className="grid gap-3 sm:grid-cols-2">
        {!editing && companies.length > 1 && (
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
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.group")}</span>
          <input className={FIELD} maxLength={40} list="lic-groups" value={group} onChange={(e) => setGroup(e.target.value)} />
          <datalist id="lic-groups">
            {groups.map((g) => (
              <option key={g} value={g} />
            ))}
          </datalist>
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.usualIssuer")}</span>
          <input className={FIELD} maxLength={80} value={issuer} onChange={(e) => setIssuer(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("lic.shortName")}</span>
          <input className={FIELD} maxLength={12} value={short} onChange={(e) => setShort(e.target.value)} />
        </label>
      </div>
      <fieldset className="space-y-1 text-sm">
        <legend className={label}>{t("lic.whoHolds")}</legend>
        <div className="flex flex-wrap gap-4">
          {(["person", "place", "business"] as const).map((h) => (
            <label key={h} className="flex min-h-11 items-center gap-2">
              <input type="radio" name="lic-holder" checked={holder === h} disabled={locked} onChange={() => setHolder(h)} />
              {holderLabel[h]}
            </label>
          ))}
        </div>
        {locked && <p className="text-xs text-slate-500">{t("lic.holderLocked")}</p>}
      </fieldset>
      <div className="flex flex-wrap items-end gap-4 text-sm">
        <label className="flex min-h-11 items-center gap-2">
          <input type="checkbox" checked={!expires} onChange={(e) => setExpires(!e.target.checked)} />
          {t("lic.neverRunsOut")}
        </label>
        {expires && (
          <label className="flex flex-col gap-1">
            <span className={label}>{t("lic.goodFor")}</span>
            <select className={FIELD} value={months} onChange={(e) => setMonths(e.target.value)}>
              <option value="0">{t("lic.goodForUnknown")}</option>
              {[6, 12, 24, 36, 48, 60].map((m) => (
                <option key={m} value={String(m)}>
                  {lasts({ expires: true, valid_months: m }, t)}
                </option>
              ))}
            </select>
          </label>
        )}
      </div>
      {expires && (
        <fieldset className="space-y-1 text-sm">
          <legend className={label}>{t("lic.remindBefore")}</legend>
          <div className="flex flex-wrap items-center gap-2">
            {[...new Set([...DAY_CHOICES, ...days])]
              .sort((a, b) => b - a)
              .map((d) => (
                <label key={d} className="flex min-h-11 items-center gap-1">
                  <input
                    type="checkbox"
                    checked={days.includes(d)}
                    disabled={!days.includes(d) && days.length >= MAX_REMINDERS}
                    onChange={(e) => setDays(e.target.checked ? [...days, d].sort((a, b) => b - a) : days.filter((x) => x !== d))}
                  />
                  {t("lic.daysN", { n: d })}
                </label>
              ))}
            <input
              className={`${FIELD} w-24`}
              inputMode="numeric"
              aria-label={t("lic.otherDays")}
              placeholder={t("lic.otherDays")}
              value={otherDay}
              onChange={(e) => setOtherDay(e.target.value.replace(/\D/g, ""))}
            />
            <Button
              type="button"
              disabled={!otherDay || days.length >= MAX_REMINDERS || Number(otherDay) < 1 || Number(otherDay) > 365}
              onClick={() => {
                const n = Number(otherDay);
                if (!days.includes(n)) setDays([...days, n].sort((a, b) => b - a));
                setOtherDay("");
              }}
            >
              {t("lic.addDays")}
            </Button>
          </div>
          <p className="text-xs text-slate-500">{holder === "person" ? t("lic.remindWhoPerson") : t("lic.remindWhoOwners")}</p>
        </fieldset>
      )}
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("lic.renewNote")}</span>
        <textarea className={`${FIELD} min-h-16`} maxLength={300} value={note} onChange={(e) => setNote(e.target.value)} />
      </label>
      <label className="flex min-h-11 items-center gap-2 text-sm">
        <input type="checkbox" checked={issuedOn} onChange={(e) => setIssuedOn(e.target.checked)} />
        {t("lic.askIssuedOn")}
      </label>
      {holder === "person" && (
        <fieldset className="space-y-2 text-sm">
          <legend className={label}>{t("lic.requiredTitles")}</legend>
          <div className="flex flex-wrap gap-3">
            {titles
              .filter((x) => !x.archived)
              .map((x) => (
                <label key={String(x.id)} className="flex min-h-11 items-center gap-1">
                  <input type="checkbox" checked={titleIds.includes(String(x.id))} onChange={(e) => setTitleIds(toggle(titleIds, String(x.id), e.target.checked))} />
                  {x.name}
                </label>
              ))}
          </div>
          {titleIds.map((id) => {
            const title = titles.find((x) => String(x.id) === id);
            if (!title || others.length === 0) return null;
            return (
              <div key={id} className="rounded-md border border-slate-200 p-3 dark:border-slate-800" role="group" aria-label={t("lic.anyOfFor", { title: title.name })}>
                <p>{t("lic.anyOfHelp", { title: title.name, name: name.trim() || t("lic.thisOne") })}</p>
                <div className="flex flex-wrap gap-3">
                  {others.map((o) => (
                    <label key={String(o.id)} className="flex min-h-11 items-center gap-1">
                      <input
                        type="checkbox"
                        checked={(anyOf[id] ?? []).includes(String(o.id))}
                        onChange={(e) => setAnyOf({ ...anyOf, [id]: toggle(anyOf[id] ?? [], String(o.id), e.target.checked) })}
                      />
                      {o.name}
                    </label>
                  ))}
                </div>
              </div>
            );
          })}
        </fieldset>
      )}
      {holder === "place" && (
        <fieldset className="text-sm">
          <legend className={label}>{t("lic.requiredPlaces")}</legend>
          <div className="flex flex-wrap gap-3">
            {placeOptions.map((p) => (
              <label key={String(p.id)} className="flex min-h-11 items-center gap-1">
                <input type="checkbox" checked={placeIds.includes(String(p.id))} onChange={(e) => setPlaceIds(toggle(placeIds, String(p.id), e.target.checked))} />
                {p.name}
              </label>
            ))}
          </div>
        </fieldset>
      )}
      {holder === "business" && <p className="text-sm text-slate-600 dark:text-slate-400">{t("lic.businessHelp")}</p>}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={save.isPending || !name.trim() || !company || (expires && days.length === 0)}>
          {t("lic.saveType")}
        </Button>
        <Button type="button" onClick={onDone}>
          {t("lic.cancel")}
        </Button>
      </div>
      {save.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {save.error.message}
        </p>
      )}
    </form>
  );
}

/** Merge one type into another of the same holder. */
function MergeInto({ api, from, types, onDone }: { api: TypesApi; from: LicenseTypeView; types: LicenseTypeView[]; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const targets = types.filter((x) => x.id !== from.id && !x.archived && x.company_id === from.company_id && holderOf(x) === holderOf(from));
  const [into, setInto] = useState(targets[0] ? String(targets[0].id) : "");
  const merge = useMutation({
    mutationFn: async () => ok(await api.merge_license_types(from.id, BigInt(into))),
    onSuccess: onDone,
    onSettled: () => qc.invalidateQueries({ queryKey: TYPES_KEY }),
  });
  const target = targets.find((x) => String(x.id) === into);
  return (
    <div className="mt-2 space-y-2 rounded-md border border-sky-200 bg-sky-50 p-3 text-sm dark:border-sky-900 dark:bg-sky-950" role="group" aria-label={t("lic.mergeNamed", { name: from.name })}>
      {targets.length === 0 ? (
        <p>{t("lic.mergeNone")}</p>
      ) : (
        <>
          <label className="flex flex-col gap-1">
            <span className={label}>{t("lic.mergeInto")}</span>
            <select className={FIELD} value={into} onChange={(e) => setInto(e.target.value)}>
              {targets.map((x) => (
                <option key={String(x.id)} value={String(x.id)}>
                  {x.name}
                </option>
              ))}
            </select>
          </label>
          <p>{t("lic.mergeHelp", { n: from.on_file, from: from.name, into: target?.name ?? "" })}</p>
        </>
      )}
      <div className="flex gap-2">
        <Button variant="primary" disabled={merge.isPending || !into} onClick={() => merge.mutate()}>
          {t("lic.mergeGo", { n: from.on_file })}
        </Button>
        <Button onClick={onDone}>{t("lic.cancel")}</Button>
      </div>
      {merge.error && (
        <p role="alert" className="text-red-700 dark:text-red-400">
          {merge.error.message}
        </p>
      )}
    </div>
  );
}

/** Who needs a type, in words. */
function requiredText(x: LicenseTypeView, types: LicenseTypeView[], titles: JobTitleView[], places: NodeView[], t: T): string {
  const titleName = (id: bigint) => titles.find((y) => y.id === id)?.name ?? String(id);
  const placeName = (id: bigint) => places.find((y) => y.id === id)?.name ?? String(id);
  const typeName = (id: bigint) => types.find((y) => y.id === id)?.name ?? String(id);
  if (x.for_place) return x.place_ids.length ? Array.from(x.place_ids).map(placeName).join(", ") : t("lic.notRequired");
  if (x.title_ids.length === 0) return t("lic.notRequired");
  return Array.from(x.title_ids)
    .map((id) => {
      const alt = x.any_of.find((a) => a.title_id === id);
      return alt ? t("lic.titleAnyOf", { title: titleName(id), list: [x.name, ...Array.from(alt.type_ids).map(typeName)].join(t("lic.or")) }) : titleName(id);
    })
    .join("; ");
}

/** People › Licenses › License types (board 138). */
export function TypesTab({ api, types, companies, titles, places }: { api: TypesApi; types: LicenseTypeView[]; companies: NodeView[]; titles: JobTitleView[]; places: NodeView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [q, setQ] = useState("");
  const [group, setGroup] = useState("");
  const [holder, setHolder] = useState<"" | Holder>("");
  const [archived, setArchived] = useState(false);
  const [editing, setEditing] = useState<LicenseTypeView | "new" | undefined>();
  const [merging, setMerging] = useState<bigint | undefined>();
  const [starting, setStarting] = useState(false);
  const restore = useMutation({
    mutationFn: async (x: LicenseTypeView) => ok(await api.save_license_type(typeInput(x, { archived: !x.archived }))),
    onSettled: () => qc.invalidateQueries({ queryKey: TYPES_KEY }),
  });
  const groups = [...new Set(types.map((x) => x.group).filter(Boolean))].sort();
  const shown = types.filter(
    (x) =>
      (archived || !x.archived) &&
      (!group || x.group === group) &&
      (!holder || holderOf(x) === holder) &&
      (!q.trim() || `${x.name} ${x.issuer} ${x.group}`.toLowerCase().includes(q.trim().toLowerCase())),
  );
  const byGroup = new Map<string, LicenseTypeView[]>();
  for (const x of shown) {
    const key = x.archived ? "\u0000archived" : x.group || "\u0000other";
    byGroup.set(key, [...(byGroup.get(key) ?? []), x]);
  }
  const keys = [...byGroup.keys()].sort((a, b) => (a.startsWith("\u0000") ? 1 : 0) - (b.startsWith("\u0000") ? 1 : 0) || a.localeCompare(b));
  const holderLabel: Record<Holder, string> = { person: t("lic.holderPerson"), place: t("lic.holderPlace"), business: t("lic.holderBusiness") };
  if (editing)
    return <TypeEditor api={api} editing={editing === "new" ? undefined : editing} types={types} companies={companies} titles={titles} places={places} onDone={() => setEditing(undefined)} />;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className={label}>{t("lic.searchTypes")}</span>
          <input className={FIELD} type="search" value={q} onChange={(e) => setQ(e.target.value)} />
        </label>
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
          <span className={label}>{t("lic.heldBy")}</span>
          <select className={FIELD} value={holder} onChange={(e) => setHolder(e.target.value as "" | Holder)}>
            <option value="">{t("lic.anyone")}</option>
            {(["person", "place", "business"] as const).map((h) => (
              <option key={h} value={h}>
                {holderLabel[h]}
              </option>
            ))}
          </select>
        </label>
        <label className="flex min-h-11 items-center gap-2 text-sm">
          <input type="checkbox" checked={archived} onChange={(e) => setArchived(e.target.checked)} />
          {t("lic.showArchived")}
        </label>
        <Button onClick={() => setStarting((s) => !s)}>{t("lic.startTitle")}</Button>
        <Button variant="primary" onClick={() => setEditing("new")}>
          {t("lic.addType")}
        </Button>
      </div>
      {starting && companies[0] && <Starters api={api} company={companies[0].id} existing={types} onDone={() => setStarting(false)} />}
      {types.length === 0 && <p className="text-sm text-slate-600 dark:text-slate-400">{t("lic.typesNone")}</p>}
      {keys.map((k) => (
        <section key={k} className={card} aria-label={k === "\u0000archived" ? t("lic.archived") : k === "\u0000other" ? t("lic.noGroup") : k}>
          <h2 className="mb-1 text-xs font-semibold uppercase tracking-wide text-slate-500">
            {k === "\u0000archived" ? t("lic.archived") : k === "\u0000other" ? t("lic.noGroup") : k} · {byGroup.get(k)!.length}
          </h2>
          <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
            {byGroup.get(k)!.map((x) => (
              <li key={String(x.id)} className="py-2">
                <div className="flex flex-wrap items-start gap-3">
                  <div className="min-w-0 flex-1">
                    <p className="font-medium">
                      {x.name} {x.review && <StatusChip tone="wait">{t("lic.new")}</StatusChip>}
                    </p>
                    <p className="text-xs text-slate-600 dark:text-slate-400">
                      {[
                        x.issuer,
                        holderLabel[holderOf(x)],
                        t("lic.requiredFor", { list: requiredText(x, types, titles, places, t) }),
                        lasts(x, t),
                        x.expires && x.remind_days.length ? t("lic.remindsAt", { list: Array.from(x.remind_days).join(", ") }) : undefined,
                        x.merged_into !== undefined ? t("lic.mergedInto", { name: types.find((y) => y.id === x.merged_into)?.name ?? "" }) : undefined,
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </p>
                    {x.renew_note && <p className="text-xs text-slate-500">{x.renew_note}</p>}
                  </div>
                  <span className="text-xs text-slate-600 dark:text-slate-400">{t("lic.onFile", { n: x.on_file })}</span>
                  {!x.archived && (
                    <Button aria-label={t("lic.editNamed", { name: x.name })} onClick={() => setEditing(x)}>
                      {t("lic.edit")}
                    </Button>
                  )}
                  {!x.archived && (
                    <Button aria-label={t("lic.mergeNamed", { name: x.name })} onClick={() => setMerging(merging === x.id ? undefined : x.id)}>
                      {t("lic.merge")}
                    </Button>
                  )}
                  <Button disabled={restore.isPending} aria-label={x.archived ? t("lic.restoreNamed", { name: x.name }) : t("lic.archiveNamed", { name: x.name })} onClick={() => restore.mutate(x)}>
                    {x.archived ? t("lic.restore") : t("lic.archive")}
                  </Button>
                </div>
                {merging === x.id && <MergeInto api={api} from={x} types={types} onDone={() => setMerging(undefined)} />}
              </li>
            ))}
          </ul>
        </section>
      ))}
      {restore.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {restore.error.message}
        </p>
      )}
      <p className="text-xs text-slate-500">{t("lic.archiveHelp")}</p>
    </div>
  );
}

/** New to review: types made with "Something else"; keep, edit or fold them (board 138). */
export function ReviewTab({ api, types, companies, titles, places }: { api: TypesApi; types: LicenseTypeView[]; companies: NodeView[]; titles: JobTitleView[]; places: NodeView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [editing, setEditing] = useState<LicenseTypeView | undefined>();
  const [merging, setMerging] = useState<bigint | undefined>();
  const keep = useMutation({ mutationFn: async (x: LicenseTypeView) => ok(await api.save_license_type(typeInput(x))), onSettled: () => qc.invalidateQueries({ queryKey: TYPES_KEY }) });
  const waiting = types.filter((x) => x.review && !x.archived);
  if (editing) return <TypeEditor api={api} editing={editing} types={types} companies={companies} titles={titles} places={places} onDone={() => setEditing(undefined)} />;
  return (
    <section className={`${card} space-y-2`} aria-labelledby="lic-review">
      <h2 id="lic-review" className="font-semibold">
        {t("lic.reviewTitle")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("lic.reviewHelp")}</p>
      {waiting.length === 0 ? (
        <p className="text-sm">{t("lic.reviewNone")}</p>
      ) : (
        <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
          {waiting.map((x) => (
            <li key={String(x.id)} className="py-2">
              <div className="flex flex-wrap items-center gap-2">
                <p className="min-w-0 flex-1 font-medium">
                  {x.name} <span className="text-xs font-normal text-slate-500">· {t("lic.onFile", { n: x.on_file })}</span>
                </p>
                <Button variant="primary" disabled={keep.isPending} aria-label={t("lic.keepNamed", { name: x.name })} onClick={() => keep.mutate(x)}>
                  {t("lic.keep")}
                </Button>
                <Button aria-label={t("lic.editNamed", { name: x.name })} onClick={() => setEditing(x)}>
                  {t("lic.edit")}
                </Button>
                <Button aria-label={t("lic.foldNamed", { name: x.name })} onClick={() => setMerging(merging === x.id ? undefined : x.id)}>
                  {t("lic.fold")}
                </Button>
              </div>
              {merging === x.id && <MergeInto api={api} from={x} types={types} onDone={() => setMerging(undefined)} />}
            </li>
          ))}
        </ul>
      )}
      {keep.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {keep.error.message}
        </p>
      )}
    </section>
  );
}
