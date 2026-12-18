// Team directory and job records (#76; design doc "People and HR", mockup board 12).
// HR adds people and changes jobs per company; location managers see their own
// location's team; admins see everyone. The canister decides what each person
// sees, including personal fields, which never appear in the list.
import { PersonPay } from "./PayStubs";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { HiringPanel, PersonHr } from "../people/Hiring";
import { PersonHolds } from "../people/HeldItems";
import { PersonHrDocs } from "../people/HrDocs";
import { PersonHistory } from "../people/JobChanges";
import { PersonPromote } from "../people/Promote";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { JobMove, PersonMoves, moveFromLink, type MoveApi } from "../people/MoveJob";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, PayTypeKey, type JobInputView, type JobTitleView, type JobView, type NodeView, type PersonInputView, type PersonView } from "../bindings/organization/organization";
import { useNodes } from "../shell/data";
import { useScope } from "../shell/Shell";
import { HrKeys, Sensitive } from "../people/Sensitive";
import { getLang, translate, useT } from "../i18n";
import { Avatar } from "../people/Avatar";
import { shortId } from "../people/names";
import { searchPeople, type Matched } from "../people/search";
import { STATES, WorkStyleKey, ZONES, stateZone, useWorkStyle } from "../setup/workStyle";
import { FIELD, PRIMARY, SECONDARY } from "../ui/controls";

const input = FIELD;
const button = SECONDARY;
const primary = PRIMARY;

/** Pay type names in the current language (read when shown). */
export const PAY_LABEL = Object.defineProperties({} as Record<PayTypeKey, string>, {
  [PayTypeKey.Hourly]: { enumerable: true, get: () => translate(getLang(), "people.pay.hourly") },
  [PayTypeKey.Salary]: { enumerable: true, get: () => translate(getLang(), "people.pay.salary") },
});

/** "" → undefined, so optional fields are left out. */
export const opt = (s: string): string | undefined => (s.trim() === "" ? undefined : s.trim());

/** Where a job is: "Location, Company" or just the company. */
export function placeName(j: Pick<JobView, "company_id" | "location_id">, nodes: readonly NodeView[]): string {
  const name = (id: bigint) => nodes.find((n) => n.id === id)?.name ?? `#${id}`;
  return j.location_id === undefined ? name(j.company_id) : `${name(j.location_id)}, ${name(j.company_id)}`;
}

/** The title shown for a job, marking archived titles. */
export function titleText(j: JobView): string {
  if (!j.job_title) return "";
  return j.title_archived ? translate(getLang(), "people.archivedTitle", { title: j.job_title }) : j.job_title;
}

/**
 * People to show: current staff, or everyone when `former` is on, at `place` if set.
 * People with access but no job, like the owner or a Global Admin who added
 * themselves on Me (#389), show too while no place is picked (#725): the
 * canister only lists them to people who can see where they have access.
 */
export function filterPeople(people: readonly PersonView[], former: boolean, place: bigint | undefined, nodes: readonly NodeView[]): PersonView[] {
  const under = (id: bigint): boolean => {
    if (place === undefined) return true;
    for (let at: bigint | undefined = id; at !== undefined; at = nodes.find((n) => n.id === at)?.parent_id) {
      if (at === place) return true;
    }
    return false;
  };
  const out: PersonView[] = [];
  for (const p of people) {
    const jobs = p.jobs.filter((j) => (former || j.current) && under(j.location_id ?? j.company_id));
    if (jobs.length > 0 || (p.jobs.length === 0 && place === undefined)) out.push({ ...p, jobs });
  }
  return out;
}

/** `?person=<id>` opens that person (#731), for example "Add my job" from My work. */
export function personFromLink(search: string): bigint | undefined {
  const v = new URLSearchParams(search).get("person") ?? "";
  return /^\d+$/.test(v) ? BigInt(v) : undefined;
}

export type PeopleActions = {
  savePerson: (p: PersonInputView) => Promise<unknown>;
  saveJob: (j: JobInputView) => Promise<unknown>;
  open: (id: bigint) => Promise<PersonView>;
};

export function PeoplePage() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const people = useQuery({ queryKey: ["people", principal], enabled: !!api, queryFn: async () => ok(await api!.list_people(null)) });
  const nodes = useNodes(true);
  const scope = useScope();
  const { t } = useT();
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, queryFn: async () => ok(await api!.list_catalogs()) });
  const style = useWorkStyle();
  const m = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["people", principal] }),
  });
  const actions: PeopleActions = {
    savePerson: (p) => m.mutateAsync(async () => ok(await api!.save_person(p))),
    saveJob: (j) => m.mutateAsync(async () => ok(await api!.save_job(j))),
    open: async (id) => ok(await api!.get_person(id)),
  };
  if (people.isLoading || nodes.isLoading) return <p>{t("people.loading")}</p>;
  if (people.error) return <p role="alert">{people.error.message}</p>;
  return (
    <>
      <PeopleScreen
        people={people.data ?? []}
        nodes={nodes.data ?? []}
        titles={(catalogs.data?.job_titles ?? []).filter((x) => !x.archived)}
        actions={actions}
        hiring={<HiringPanel nodes={nodes.data ?? []} titles={(catalogs.data?.job_titles ?? []).filter((x) => !x.archived)} />}
        personExtra={(p) => (
          <>
            <PersonPromote person={p} />
            <PersonHr person={p} />
            <PersonHolds person={p} />
            <PersonHrDocs person={p} />
            <PersonHistory person={p} titles={(catalogs.data?.job_titles ?? []).filter((x) => !x.archived)} />
          </>
        )}
        moves={api ? { api, link: moveFromLink(window.location.search) } : undefined}
        initialQuery={new URLSearchParams(window.location.search).get("q") ?? ""}
        openPerson={personFromLink(window.location.search)}
        startPlace={scope}
        remoteByDefault={style.data === WorkStyleKey.Remote}
        privateDetails={(p) => (
          <>
            <PersonSensitive person={p} nodes={nodes.data ?? []} />
            <PersonPay person={p} nodes={nodes.data ?? []} />
          </>
        )}
      />
      {api && (
        <div className="mt-6 space-y-2">
          <HrKeys api={api} companies={(nodes.data ?? []).filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived)} />
        </div>
      )}
    </>
  );
}

export function PeopleScreen({
  people,
  nodes,
  titles,
  actions,
  hiring,
  personExtra,
  privateDetails,
  remoteByDefault = false,
  moves,
  initialQuery = "",
  openPerson,
  startPlace,
}: {
  /** The top bar's company or place, which the place filter starts on (#743). */
  startPlace?: bigint;
  /** A person to open first, from `?person=` in the address (#731). */
  openPerson?: bigint;
  /** A search to start with, from `?q=` in the address (#694). */
  initialQuery?: string;
  /** Moving someone to another place (#524), and an Ask link that opens it filled in. */
  moves?: { api: MoveApi; link?: ReturnType<typeof moveFromLink> };
  people: readonly PersonView[];
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  actions: PeopleActions;
  /** Hire requests (#77), when the page has a signed-in session. */
  hiring?: React.ReactNode;
  /** Checklists and last day on a person's page (#77). */
  personExtra?: (p: PersonView) => React.ReactNode;
  /** The private details section for a person (#78). */
  privateDetails?: (p: PersonView) => ReactNode;
  /** New jobs start as remote: the whole business works remotely (0056). */
  remoteByDefault?: boolean;
}) {
  const [former, setFormer] = useState(false);
  const { t } = useT();
  const [picked, setPlace] = useState<string>();
  const place = picked ?? (startPlace !== undefined && nodes.some((n) => n.id === startPlace && n.kind !== NodeKindKey.Organization) ? String(startPlace) : "");
  const [query, setQuery] = useState(initialQuery);
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<PersonView | null>(null);
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const places = nodes.filter((n) => n.kind !== NodeKindKey.Organization && !n.archived);
  const found = searchPeople(filterPeople(people, former, place ? BigInt(place) : undefined, nodes), query);
  const shown = found.map((f) => f.person);
  const matchedOn = new Map(found.map((f) => [f.person.id, f.matched]));
  const canAdd = companies.length > 0;
  const link = moves?.link;
  const first = link?.person ?? openPerson;
  useEffect(() => {
    if (first !== undefined) void actions.open(first).then(setOpen, () => undefined);
    // Opens the linked person once, when the page loads.
  }, [first]); // eslint-disable-line react-hooks/exhaustive-deps

  if (open) {
    return (
      <PersonDetail
        person={open}
        people={people}
        nodes={nodes}
        titles={titles}
        actions={actions}
        extra={personExtra?.(open)}
        privateDetails={privateDetails}
        remoteByDefault={remoteByDefault}
        moves={moves && { api: moves.api, start: link?.person === open.id ? link : undefined }}
        back={() => setOpen(null)}
        reload={async () => setOpen(await actions.open(open.id))}
      />
    );
  }
  return (
    <section className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-2xl font-semibold">{t("people.title")}</h1>
        {canAdd && !adding && (
          <button type="button" className={primary} onClick={() => setAdding(true)}>
            {t("people.add")}
          </button>
        )}
      </div>
      {adding && (
        <PersonForm
          companies={companies}
          nodes={nodes}
          titles={titles}
          people={people}
          remoteByDefault={remoteByDefault}
          onSave={async (p) => {
            await actions.savePerson(p);
            setAdding(false);
          }}
          cancel={() => setAdding(false)}
        />
      )}
      <div className="flex flex-wrap items-center gap-4 text-sm">
        <label className="flex min-w-0 grow items-center gap-2 sm:grow-0">
          {t("people.search")}
          <input type="search" className={`${input} min-w-0 grow sm:w-72`} value={query} placeholder={t("people.searchHint")} onChange={(e) => setQuery(e.target.value)} />
        </label>
        <label className="flex items-center gap-2">
          {t("people.place")}
          <select className={input} value={place} onChange={(e) => setPlace(e.target.value)}>
            <option value="">{t("people.everywhere")}</option>
            {places.map((n) => (
              <option key={n.id.toString()} value={n.id.toString()}>
                {n.name}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={former} onChange={(e) => setFormer(e.target.checked)} />
          {t("people.former")}
        </label>
      </div>
      {shown.length === 0 && query.trim() !== "" ? (
        <p className="flex flex-wrap items-center gap-3 text-slate-600 dark:text-slate-400">
          {t("people.noMatch", { query: query.trim() })}
          <button type="button" className={button} onClick={() => setQuery("")}>
            {t("people.clearSearch")}
          </button>
        </p>
      ) : shown.length === 0 ? (
        <p className="text-slate-600 dark:text-slate-400">{t("people.nobody")}</p>
      ) : (
        <div className="overflow-x-auto">
          <table className="w-full text-left text-sm">
            <thead className="text-slate-500">
              <tr>
                <th className="py-2">{t("people.col.name")}</th>
                <th>{t("people.col.title")}</th>
                <th>{t("people.col.where")}</th>
                <th>{t("people.col.manager")}</th>
                <th>{t("people.col.started")}</th>
                <th>{t("people.col.payType")}</th>
              </tr>
            </thead>
            <tbody>
              {shown.flatMap((p) => [
                ...(p.jobs.length === 0
                  ? [
                      <tr key={`${p.id}-none`} className="border-t border-slate-200 dark:border-slate-800">
                        <td className="py-2">
                          <button
                            type="button"
                            className="inline-flex items-center gap-2 text-left font-medium text-teal-700 hover:underline dark:text-teal-400"
                            onClick={async () => setOpen(await actions.open(p.id))}
                          >
                            {p.picture_file_id !== undefined && <Avatar name={p.display_name} fileId={p.picture_file_id} size="sm" />}
                            {p.display_name}
                          </button>
                          <MatchedOn person={p} matched={matchedOn.get(p.id)} />
                        </td>
                        <td className="text-slate-500 dark:text-slate-400">{t("people.noJob")}</td>
                        <td colSpan={4} />
                      </tr>,
                    ]
                  : []),
                ...p.jobs.map((j, i) => (
                  <tr key={`${p.id}-${j.id}`} className="border-t border-slate-200 dark:border-slate-800">
                    <td className="py-2">
                      {i === 0 && (
                        <button
                          type="button"
                          className="inline-flex items-center gap-2 text-left font-medium text-teal-700 hover:underline dark:text-teal-400"
                          onClick={async () => setOpen(await actions.open(p.id))}
                        >
                          {p.picture_file_id !== undefined && <Avatar name={p.display_name} fileId={p.picture_file_id} size="sm" />}
                          {p.display_name}
                        </button>
                      )}
                      {i === 0 && <MatchedOn person={p} matched={matchedOn.get(p.id)} />}
                    </td>
                    <td>{titleText(j)}</td>
                    <td>
                      {placeName(j, nodes)}
                      {j.remote && (
                        <span className="ml-2 rounded-full bg-teal-50 px-2 py-0.5 text-xs font-medium text-teal-800 dark:bg-teal-950 dark:text-teal-300">
                          {t("people.remoteTag", { state: j.remote.state })}
                        </span>
                      )}
                    </td>
                    <td>{j.manager_name ?? ""}</td>
                    <td>{j.start_date}</td>
                    <td>{j.current ? PAY_LABEL[j.pay_type] : t("people.left", { date: j.end_date ?? "" })}</td>
                  </tr>
                )),
              ])}
            </tbody>
          </table>
        </div>
      )}
      {/* The directory first; hiring after it (#517). */}
      {hiring}
    </section>
  );
}

const MATCHED_LABEL = { email: "people.matched.email", phone: "people.matched.phone", id: "people.matched.id" } as const;

/** Under the name, what a search matched when it wasn't the name (#694). */
function MatchedOn({ person, matched }: { person: PersonView; matched?: Matched }) {
  const { t } = useT();
  const value = matched === "email" ? person.work_email : matched === "phone" ? person.work_phone : matched === "id" && person.principal ? shortId(person.principal) : undefined;
  if (!value || !matched || matched === "name") return null;
  return (
    <span className="block text-xs text-slate-500 dark:text-slate-400" title={matched === "id" ? person.principal : undefined}>
      {t(MATCHED_LABEL[matched], { value })}
    </span>
  );
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="flex flex-col gap-1 text-sm">
      <span className="text-slate-600 dark:text-slate-400">{label}</span>
      {children}
    </label>
  );
}

function JobFields({
  job,
  set,
  companies,
  nodes,
  titles,
  managers,
}: {
  job: JobInputView;
  set: (j: JobInputView) => void;
  companies: readonly NodeView[];
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  managers: readonly PersonView[];
}) {
  const locations = nodes.filter((n) => n.legal_entity_id === job.company_id && n.kind !== NodeKindKey.LegalEntity && !n.archived);
  const num = (v: string) => (v === "" ? undefined : BigInt(v));
  const { t } = useT();
  return (
    <>
      <Field label={t("people.company")}>
        <select className={input} value={job.company_id.toString()} onChange={(e) => set({ ...job, company_id: BigInt(e.target.value), location_id: undefined })}>
          {companies.map((c) => (
            <option key={c.id.toString()} value={c.id.toString()}>
              {c.name}
            </option>
          ))}
        </select>
      </Field>
      <fieldset className="flex flex-col gap-1 text-sm">
        <legend className="mb-1 text-slate-600 dark:text-slate-400">{t("people.where")}</legend>
        <div role="radiogroup" aria-label={t("people.where")} className="inline-flex w-fit overflow-hidden rounded-md border border-slate-300 dark:border-slate-700">
          <button type="button" role="radio" aria-checked={!job.remote} className={`px-3 py-1 ${!job.remote ? "bg-teal-600 text-white" : ""}`} onClick={() => set({ ...job, remote: undefined })}>
            {t("people.where.onsite")}
          </button>
          <button
            type="button"
            role="radio"
            aria-checked={!!job.remote}
            className={`px-3 py-1 ${job.remote ? "bg-teal-600 text-white" : ""}`}
            onClick={() => set({ ...job, remote: job.remote ?? { state: "" } })}
          >
            {t("people.where.remote")}
          </button>
        </div>
      </fieldset>
      {job.remote && (
        <>
          <Field label={t("people.workState")}>
            <select className={input} required value={job.remote.state} onChange={(e) => set({ ...job, remote: { state: e.target.value, time_zone: stateZone(e.target.value) } })}>
              <option value="">{t("people.pickState")}</option>
              {STATES.map(([code, name]) => (
                <option key={code} value={code}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          <Field label={t("people.workZone")}>
            <select
              className={input}
              value={job.remote.time_zone ?? stateZone(job.remote.state) ?? ""}
              onChange={(e) => set({ ...job, remote: { state: job.remote!.state, time_zone: e.target.value || undefined } })}
            >
              <option value="">{t("people.zoneFromState")}</option>
              {ZONES.map(([tz, name]) => (
                <option key={tz} value={tz}>
                  {name}
                </option>
              ))}
            </select>
          </Field>
          <p className="text-xs text-slate-500 sm:col-span-2">{t("people.remoteHint")}</p>
        </>
      )}
      <Field label={job.remote ? t("people.teamPlace") : t("people.location")}>
        <select className={input} value={job.location_id?.toString() ?? ""} onChange={(e) => set({ ...job, location_id: num(e.target.value) })}>
          <option value="">{t("people.wholeCompany")}</option>
          {locations.map((l) => (
            <option key={l.id.toString()} value={l.id.toString()}>
              {l.name}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("people.jobTitle")}>
        <select
          className={input}
          value={job.job_title_id?.toString() ?? ""}
          onChange={(e) => {
            const picked = titles.find((x) => x.id?.toString() === e.target.value);
            set({ ...job, job_title_id: num(e.target.value), pay_type: picked?.pay_type ?? job.pay_type });
          }}
        >
          <option value="">{t("people.noTitle")}</option>
          {titles.map((x) => (
            <option key={x.id!.toString()} value={x.id!.toString()}>
              {x.name}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("people.manager")}>
        <select className={input} value={job.manager_id?.toString() ?? ""} onChange={(e) => set({ ...job, manager_id: num(e.target.value) })}>
          <option value="">{t("people.noManager")}</option>
          {managers.map((p) => (
            <option key={p.id.toString()} value={p.id.toString()}>
              {p.display_name}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("people.startDate")}>
        <input type="date" className={input} required value={job.start_date} onChange={(e) => set({ ...job, start_date: e.target.value })} />
      </Field>
      <Field label={t("people.payType")}>
        <select className={input} value={job.pay_type} onChange={(e) => set({ ...job, pay_type: e.target.value as PayTypeKey })}>
          <option value={PayTypeKey.Hourly}>{t("people.pay.hourly")}</option>
          <option value={PayTypeKey.Salary}>{t("people.pay.salary")}</option>
        </select>
      </Field>
    </>
  );
}

/** A new job; remote by default when the whole business works remotely (0056). */
export function newJob(company: bigint, person: bigint = 0n, remote = false): JobInputView {
  return {
    person_id: person,
    company_id: company,
    start_date: new Date().toISOString().slice(0, 10),
    pay_type: PayTypeKey.Hourly,
    remote: remote ? { state: "" } : undefined,
  };
}

function PersonForm({
  companies,
  nodes,
  titles,
  people,
  onSave,
  cancel,
  remoteByDefault = false,
}: {
  companies: readonly NodeView[];
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  people: readonly PersonView[];
  remoteByDefault?: boolean;
  onSave: (p: PersonInputView) => Promise<void>;
  cancel: () => void;
}) {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [phone, setPhone] = useState("");
  const { t } = useT();
  const [job, setJob] = useState<JobInputView>(newJob(companies[0].id, 0n, remoteByDefault));
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await onSave({ display_name: name, work_email: opt(email), work_phone: opt(phone), first_job: job });
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} aria-label={t("people.add")} className="grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-2 dark:border-slate-800">
      <Field label={t("people.name")}>
        <input className={input} required value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={t("people.workEmail")}>
        <input type="email" className={input} value={email} onChange={(e) => setEmail(e.target.value)} />
      </Field>
      <Field label={t("people.workPhone")}>
        <input className={input} value={phone} onChange={(e) => setPhone(e.target.value)} />
      </Field>
      <JobFields job={job} set={setJob} companies={companies} nodes={nodes} titles={titles} managers={people} />
      {error && (
        <p role="alert" className="text-sm text-red-600 sm:col-span-2">
          {error}
        </p>
      )}
      <div className="flex gap-2 sm:col-span-2">
        <button type="submit" className={primary} disabled={busy}>
          {t("people.addButton")}
        </button>
        <button type="button" className={button} onClick={cancel}>
          {t("people.cancel")}
        </button>
      </div>
    </form>
  );
}

function PersonDetail({
  person,
  people,
  nodes,
  titles,
  actions,
  extra,
  back,
  reload,
  privateDetails,
  remoteByDefault = false,
  moves,
}: {
  moves?: { api: MoveApi; start?: { job: bigint; to?: bigint; day?: string } };
  remoteByDefault?: boolean;
  privateDetails?: (p: PersonView) => ReactNode;
  person: PersonView;
  people: readonly PersonView[];
  nodes: readonly NodeView[];
  titles: readonly JobTitleView[];
  actions: PeopleActions;
  extra?: React.ReactNode;
  back: () => void;
  reload: () => Promise<void>;
}) {
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const [editing, setEditing] = useState<JobInputView | null>(null);
  const [error, setError] = useState("");
  const { t } = useT();
  const managers = people.filter((p) => p.id !== person.id);
  const run = async (f: () => Promise<unknown>) => {
    setError("");
    try {
      await f();
      setEditing(null);
      await reload();
    } catch (err) {
      setError((err as Error).message);
    }
  };
  const edit = (j: JobView): JobInputView => ({
    id: j.id,
    person_id: j.person_id,
    company_id: j.company_id,
    location_id: j.location_id,
    job_title_id: j.job_title_id,
    manager_id: j.manager_id,
    start_date: j.start_date,
    end_date: j.end_date,
    pay_type: j.pay_type,
    remote: j.remote ? { state: j.remote.state, time_zone: j.remote.time_zone } : undefined,
  });
  return (
    <section className="max-w-3xl space-y-5">
      <button type="button" className={button} onClick={back}>
        {t("people.back")}
      </button>
      <h1 className="text-2xl font-semibold">{person.display_name}</h1>
      <dl className="grid gap-3 text-sm sm:grid-cols-2">
        <div>
          <dt className="text-slate-500">{t("people.workEmail")}</dt>
          <dd>{person.work_email ?? "—"}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("people.workPhone")}</dt>
          <dd>{person.work_phone ?? "—"}</dd>
        </div>
        <div>
          <dt className="text-slate-500">{t("people.signsIn")}</dt>
          <dd>{person.principal ? person.personal ? <SignsInWith personId={person.id} /> : t("people.yes") : t("people.notLinked")}</dd>
        </div>
        {person.personal && (
          <>
            <div>
              <dt className="text-slate-500">{t("people.legalName")}</dt>
              <dd>{person.personal.legal_name ?? "—"}</dd>
            </div>
            <div>
              <dt className="text-slate-500">{t("people.emergency")}</dt>
              <dd>{[person.personal.emergency_name, person.personal.emergency_phone].filter(Boolean).join(", ") || "—"}</dd>
            </div>
          </>
        )}
      </dl>
      {person.can_manage && <LinkForm person={person} onSave={(p) => run(() => actions.savePerson(p))} />}
      {privateDetails?.(person)}
      <h2 className="text-lg font-semibold">{t("people.jobs")}</h2>
      {moves && <PersonMoves api={moves.api} person={person} nodes={nodes} onChanged={reload} />}
      <ul className="space-y-2 text-sm">
        {person.jobs.map((j) => (
          <li key={j.id.toString()} className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-slate-200 p-3 dark:border-slate-800">
            <span>
              <strong>{titleText(j) || t("people.noTitle")}</strong> · {placeName(j, nodes)}
              {j.remote ? ` · ${t("people.remoteTag", { state: j.remote.state })}` : ""} · {PAY_LABEL[j.pay_type]} · {t("people.since", { date: j.start_date })}
              {j.manager_name && t("people.reportsTo", { name: j.manager_name })}
              {j.end_date && t("people.lastDayLine", { date: j.end_date })}
            </span>
            {person.can_manage && (
              <button type="button" className={button} onClick={() => setEditing(edit(j))}>
                {t("people.change")}
              </button>
            )}
            {moves && (
              <JobMove api={moves.api} person={person} job={j} nodes={nodes} titles={titles} managers={managers} start={moves.start?.job === j.id ? moves.start : undefined} onChanged={reload} />
            )}
          </li>
        ))}
      </ul>
      {person.can_manage && !editing && companies.length > 0 && (
        <button type="button" className={button} onClick={() => setEditing(newJob(companies[0].id, person.id, remoteByDefault))}>
          {t("people.addJob")}
        </button>
      )}
      {editing && (
        <form
          aria-label={editing.id === undefined ? t("people.addJob") : t("people.changeJob")}
          className="grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-2 dark:border-slate-800"
          onSubmit={(e) => {
            e.preventDefault();
            void run(() => actions.saveJob(editing));
          }}
        >
          <JobFields job={editing} set={setEditing} companies={companies} nodes={nodes} titles={titles} managers={managers} />
          {editing.id !== undefined && (
            <Field label={t("people.lastDay")}>
              <input type="date" className={input} value={editing.end_date ?? ""} onChange={(e) => setEditing({ ...editing, end_date: opt(e.target.value) })} />
            </Field>
          )}
          <div className="flex gap-2 sm:col-span-2">
            <button type="submit" className={primary}>
              {t("people.saveJob")}
            </button>
            <button type="button" className={button} onClick={() => setEditing(null)}>
              {t("people.cancel")}
            </button>
          </div>
        </form>
      )}
      {error && (
        <p role="alert" className="text-sm text-red-600">
          {error}
        </p>
      )}
      {extra}
    </section>
  );
}

const PROVIDER_NAME: Record<string, string> = { google: "Google", apple: "Apple", microsoft: "Microsoft" };

/** How the person signs in (#394): the provider and its verified email, for HR and the person. */
export function SignsInWith({ personId }: { personId: bigint }) {
  const { api, principal } = useAuth();
  const { t } = useT();
  const link = useQuery({
    queryKey: ["person_identity_link", principal, String(personId)],
    enabled: !!api,
    retry: false,
    queryFn: async () => ok(await api!.person_identity_link(personId)) ?? null,
  });
  const l = link.data;
  if (!l) return <>{t("people.yes")}</>;
  return <>{t("people.signsInWith", { provider: PROVIDER_NAME[l.provider] ?? l.provider, email: l.email })}</>;
}

/** Private details (#78), for HR to open and change; others see they exist. */
function PersonSensitive({ person, nodes }: { person: PersonView; nodes: readonly NodeView[] }) {
  const { api } = useAuth();
  if (!api) return null;
  const ids = new Set(person.jobs.map((j) => j.company_id));
  const companies = nodes.filter((n) => ids.has(n.id));
  return <Sensitive api={api} personId={person.id} companies={companies} canEdit={person.can_manage} />;
}

/** HR links the person's sign-in so they can see their own profile. */
/**
 * The sign-in ID a person record is linked to: read-only until Edit (#723).
 * Changing or clearing a link needs the owner's or a Global Admin's fresh
 * authenticator code; a lost sign-in moves with New device on Access instead.
 */
function LinkForm({ person, onSave }: { person: PersonView; onSave: (p: PersonInputView) => Promise<void> }) {
  const [principal, setPrincipal] = useState(person.principal ?? "");
  const [editing, setEditing] = useState(false);
  const { t } = useT();
  // A saved change comes back as a new record: leave edit mode then.
  useEffect(() => {
    setPrincipal(person.principal ?? "");
    setEditing(false);
  }, [person.principal]);
  if (!editing) {
    return (
      <div aria-label={t("people.signInLink")} className="flex flex-wrap items-end gap-2">
        <Field label={t("people.signInId")}>
          <span className="block w-80 break-all py-1 font-mono text-xs">{person.principal || t("people.notLinked")}</span>
        </Field>
        <button type="button" className={button} onClick={() => setEditing(true)}>
          {t("people.editSignIn")}
        </button>
      </div>
    );
  }
  return (
    <form
      aria-label={t("people.signInLink")}
      className="flex flex-wrap items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        void onSave({
          id: person.id,
          display_name: person.display_name,
          work_email: person.work_email,
          work_phone: person.work_phone,
          principal: principal.trim(),
        });
      }}
    >
      <Field label={t("people.signInId")}>
        <input className={`${input} w-80 font-mono text-xs`} value={principal} onChange={(e) => setPrincipal(e.target.value)} />
      </Field>
      <button type="submit" className={button}>
        {t("people.saveSignIn")}
      </button>
      <button
        type="button"
        className={button}
        onClick={() => {
          setPrincipal(person.principal ?? "");
          setEditing(false);
        }}
      >
        {t("people.cancelSignIn")}
      </button>
      {person.principal && <p className="w-full text-xs text-amber-800 dark:text-amber-300">{t("people.signInEditNote")}</p>}
    </form>
  );
}
