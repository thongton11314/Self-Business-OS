// Business setup catalogs (#74 part 2; mockup board 17): job titles, business
// lines and programs. Owner and admins add, change and archive; nothing is
// deleted. The canister checks every value and permission.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent, type ReactNode } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { CatalogKey, PayTypeKey, ProgramKindKey, RoleKey, type BusinessLineView, type CatalogsView, type JobTitleView, type ProgramView } from "../bindings/organization/organization";
import { ROLE_LABEL, isDelayed } from "../nav/roles";
import { dollars, parseDollars } from "./AdminPage";
import { formatDate, getLang, translate, useT, type MessageKey, type Vars } from "../i18n";

const tr = (key: MessageKey, vars?: Vars) => translate(getLang(), key, vars);

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

export const PROGRAM_KIND_LABEL: Record<ProgramKindKey, MessageKey> = {
  [ProgramKindKey.Promotion]: "money.kind.promotion",
  [ProgramKindKey.Campaign]: "money.kind.campaign",
  [ProgramKindKey.Launch]: "money.kind.launch",
  [ProgramKindKey.NewLocation]: "money.kind.newLocation",
  [ProgramKindKey.HiringPush]: "money.kind.hiringPush",
  [ProgramKindKey.Loyalty]: "money.kind.loyalty",
  [ProgramKindKey.Membership]: "money.kind.membership",
};

/** Roles a title can suggest: never Owner or Admin, which are given one person at a time. */
export const TITLE_ROLES = (Object.values(RoleKey) as RoleKey[]).filter((r) => !isDelayed(r));

/** "25" or "25%" → 2500 basis points; "" → undefined; null when not a number. */
export function parsePercent(text: string): number | undefined | null {
  const t = text.replace(/[%\s]/g, "");
  if (t === "") return undefined;
  if (!/^-?\d+(\.\d{1,2})?$/.test(t)) return null;
  return Math.round(Number(t) * 100);
}

export function percent(bp: number | undefined): string {
  return bp === undefined ? "" : `${bp / 100}%`;
}

const money = (c: bigint | undefined) => (c === undefined ? "" : dollars(c));
const centsText = (c: bigint | undefined) => (c === undefined ? "" : (Number(c) / 100).toFixed(2).replace(/\.00$/, ""));

export function payBand(t: JobTitleView): string {
  if (t.pay_min_cents === undefined && t.pay_max_cents === undefined) return "";
  const unit = " " + tr(t.pay_type === PayTypeKey.Hourly ? "money.anHour" : "money.aYear");
  const parts = [t.pay_min_cents, t.pay_max_cents].filter((c): c is bigint => c !== undefined).map((c) => dollars(c).replace(/\.00$/, ""));
  return parts.join("–") + unit;
}

export function programDates(p: ProgramView): string {
  if (!p.starts_on && !p.ends_on) return tr("money.ongoing");
  return `${p.starts_on ? formatDate(getLang(), p.starts_on) : "…"} – ${p.ends_on ? formatDate(getLang(), p.ends_on) : tr("money.open")}`;
}

export type CatalogActions = {
  saveTitle: (t: JobTitleView) => Promise<unknown>;
  saveLine: (l: BusinessLineView) => Promise<unknown>;
  saveProgram: (p: ProgramView) => Promise<unknown>;
  archive: (c: CatalogKey, id: bigint, archived: boolean) => Promise<unknown>;
};

export function CatalogsSection({ canEdit }: { canEdit: boolean }) {
  const { t } = useT();
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const key = ["catalogs", principal];
  const q = useQuery({ queryKey: key, enabled: !!api, queryFn: async () => ok(await api!.list_catalogs()) });
  const m = useMutation({ mutationFn: (f: () => Promise<unknown>) => f(), onSuccess: () => qc.invalidateQueries({ queryKey: key }) });
  const actions: CatalogActions = {
    saveTitle: (t) => m.mutateAsync(async () => ok(await api!.save_job_title(t))),
    saveLine: (l) => m.mutateAsync(async () => ok(await api!.save_business_line(l))),
    saveProgram: (p) => m.mutateAsync(async () => ok(await api!.save_program(p))),
    archive: (c, id, archived) => m.mutateAsync(async () => ok(await api!.archive_catalog_item(c, id, archived))),
  };
  if (q.isLoading) return <p>{t("money.loadingCatalogs")}</p>;
  if (q.error) return <p role="alert">{q.error.message}</p>;
  return <CatalogsScreen catalogs={q.data!} canEdit={canEdit} actions={actions} />;
}

export function CatalogsScreen({ catalogs, canEdit, actions }: { catalogs: CatalogsView; canEdit: boolean; actions: CatalogActions }) {
  const { t } = useT();
  return (
    <div className="space-y-10">
      <Catalog
        title={t("money.jobTitles")}
        note={t("money.titlesNote")}
        newLabel={t("money.newTitle")}
        canEdit={canEdit}
        head={[t("money.title"), t("money.payBand"), t("money.payType"), t("money.billable"), t("money.pricePerHour"), t("money.costRate"), t("money.defaultAppRole")]}
        items={catalogs.job_titles}
        cells={(x) => [
          x.name,
          payBand(x),
          x.pay_type === PayTypeKey.Hourly ? t("money.hourly") : t("money.salary"),
          x.billable ? t("money.yes") : t("money.no"),
          money(x.bill_rate_cents),
          money(x.cost_rate_cents),
          ROLE_LABEL[x.default_role],
        ]}
        form={(x, done) => <TitleForm item={x} onSave={actions.saveTitle} done={done} />}
        onArchive={(x) => actions.archive(CatalogKey.JobTitle, x.id!, !x.archived)}
        footer={t("money.titlesFooter")}
      />
      <Catalog
        title={t("money.businessLines")}
        note={t("money.linesNote")}
        newLabel={t("money.newLine")}
        canEdit={canEdit}
        head={[t("money.businessLine"), t("money.started"), t("money.manager"), t("money.targetMargin"), t("money.growthPlanning"), t("money.marginPlanning")]}
        items={catalogs.business_lines}
        cells={(l) => [
          l.planned ? t("money.plannedName", { name: l.name }) : l.name,
          l.started_on ? (l.planned ? t("money.plannedOn", { date: formatDate(getLang(), l.started_on) }) : formatDate(getLang(), l.started_on)) : "",
          l.manager ?? "",
          percent(l.target_margin_bp),
          l.growth_bp === undefined ? t("money.fromActuals") : t("money.settingYear", { pct: percent(l.growth_bp) }),
          l.plan_margin_bp === undefined ? t("money.fromActuals") : t("money.setting", { pct: percent(l.plan_margin_bp) }),
        ]}
        form={(l, done) => <LineForm item={l} onSave={actions.saveLine} done={done} />}
        onArchive={(l) => actions.archive(CatalogKey.BusinessLine, l.id!, !l.archived)}
        footer={t("money.linesFooter")}
      />
      <Catalog
        title={t("money.programs")}
        note={t("money.programsNote")}
        newLabel={t("money.newProgram")}
        canEdit={canEdit}
        head={[t("money.program"), t("money.type"), t("money.dates"), t("money.budget"), t("money.appliesTo")]}
        items={catalogs.programs}
        cells={(p) => [p.name, t(PROGRAM_KIND_LABEL[p.kind]), programDates(p), money(p.budget_cents), p.applies_to]}
        form={(p, done) => <ProgramForm item={p} onSave={actions.saveProgram} done={done} />}
        onArchive={(p) => actions.archive(CatalogKey.Program, p.id!, !p.archived)}
        footer={t("money.programsFooter")}
      />
    </div>
  );
}

function Catalog<T extends { id?: bigint; name: string; archived: boolean }>({
  title,
  note,
  newLabel,
  canEdit,
  head,
  items,
  cells,
  form,
  onArchive,
  footer,
}: {
  title: string;
  note: string;
  newLabel: string;
  canEdit: boolean;
  head: string[];
  items: T[];
  cells: (t: T) => string[];
  form: (t: T | undefined, done: () => void) => ReactNode;
  onArchive: (t: T) => Promise<unknown>;
  footer: string;
}) {
  const { t } = useT();
  // "new", an item id, or nothing open.
  const [open, setOpen] = useState<string>();
  const [showArchived, setShowArchived] = useState(false);
  const shown = items.filter((x) => showArchived || !x.archived);
  const archivedCount = items.length - items.filter((x) => !x.archived).length;
  return (
    <section aria-label={title}>
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold">{title}</h2>
          <p className="text-sm text-slate-500">{note}</p>
        </div>
        {canEdit && open !== "new" && (
          <button type="button" className={button} onClick={() => setOpen("new")}>
            + {newLabel}
          </button>
        )}
      </div>
      {open === "new" && <div className="mt-3">{form(undefined, () => setOpen(undefined))}</div>}
      <div className="mt-3 overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead className="text-slate-500">
            <tr>
              {head.map((h) => (
                <th key={h} className="py-1 pr-3 font-normal">
                  {h}
                </th>
              ))}
              <th className="py-1" />
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-200 dark:divide-slate-800">
            {shown.map((x) => {
              const id = x.id!.toString();
              return open === id ? (
                <tr key={id}>
                  <td colSpan={head.length + 1} className="py-2">
                    {form(x, () => setOpen(undefined))}
                  </td>
                </tr>
              ) : (
                <tr key={id} className={x.archived ? "text-slate-500" : ""}>
                  {cells(x).map((c, i) => (
                    <td key={i} className="py-2 pr-3">
                      {c}
                      {i === 0 && x.archived && <span className="ml-2 text-xs">{t("money.archived")}</span>}
                    </td>
                  ))}
                  <td className="whitespace-nowrap py-2 text-right">
                    {canEdit && !x.archived && (
                      <button type="button" className={`${button} mr-2`} onClick={() => setOpen(id)} aria-label={t("money.editName", { name: x.name })}>
                        {t("money.edit")}
                      </button>
                    )}
                    {canEdit && <ArchiveButton archived={x.archived} name={x.name} onClick={() => onArchive(x)} />}
                  </td>
                </tr>
              );
            })}
            {shown.length === 0 && (
              <tr>
                <td colSpan={head.length + 1} className="py-3 text-slate-500">
                  {t("money.noneYet")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      <p className="mt-2 text-xs text-slate-500">{footer}</p>
      {archivedCount > 0 && (
        <button type="button" className="mt-1 text-xs underline" onClick={() => setShowArchived((v) => !v)}>
          {showArchived ? t("books.hideArchived") : t("books.showArchived", { n: archivedCount })}
        </button>
      )}
    </section>
  );
}

function ArchiveButton({ archived, name, onClick }: { archived: boolean; name: string; onClick: () => Promise<unknown> }) {
  const { t } = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  return (
    <>
      <button
        type="button"
        className={button}
        disabled={busy}
        aria-label={t(archived ? "money.restoreName" : "money.archiveName", { name })}
        onClick={() => {
          setBusy(true);
          onClick()
            .then(() => setError(undefined))
            .catch((e: Error) => setError(e.message))
            .finally(() => setBusy(false));
        }}
      >
        {archived ? t("books.restore") : t("books.archive")}
      </button>
      {error && (
        <span role="alert" className="ml-2 text-red-700 dark:text-red-400">
          {error}
        </span>
      )}
    </>
  );
}

/** Shared form shell: save, cancel, error. `build` returns the item or an error message. */
function FormShell<T>({ build, onSave, done, children }: { build: () => T | string; onSave: (t: T) => Promise<unknown>; done: () => void; children: ReactNode }) {
  const { t } = useT();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const item = build();
    if (typeof item === "string") return setError(item);
    setBusy(true);
    try {
      await onSave(item);
      done();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} className="grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-3 dark:border-slate-800">
      {children}
      <div className="flex items-end gap-2 sm:col-span-3">
        <button type="submit" className={primary} disabled={busy}>
          {t("money.save")}
        </button>
        <button type="button" className={button} onClick={done}>
          {t("money.cancel")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-3 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}

function Field({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
  return (
    <label className={`grid gap-1 text-sm ${wide ? "sm:col-span-3" : ""}`}>
      {label}
      {children}
    </label>
  );
}

/** Dollar text → cents, undefined for blank, or an error string. */
function amount(text: string, what: string): bigint | undefined | string {
  const v = parseDollars(text);
  return v === null ? tr("money.err.dollars", { what }) : v;
}

function TitleForm({ item, onSave, done }: { item?: JobTitleView; onSave: CatalogActions["saveTitle"]; done: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(item?.name ?? "");
  const [payType, setPayType] = useState(item?.pay_type ?? PayTypeKey.Hourly);
  const [min, setMin] = useState(centsText(item?.pay_min_cents));
  const [max, setMax] = useState(centsText(item?.pay_max_cents));
  const [billable, setBillable] = useState(item?.billable ?? true);
  const [bill, setBill] = useState(centsText(item?.bill_rate_cents));
  const [cost, setCost] = useState(centsText(item?.cost_rate_cents));
  const [role, setRole] = useState(item?.default_role ?? RoleKey.Staff);
  const build = (): JobTitleView | string => {
    const vals = [amount(min, t("money.payFrom")), amount(max, t("money.payTo")), amount(bill, t("money.pricePerHour")), amount(cost, t("money.costRate"))];
    const bad = vals.find((v) => typeof v === "string");
    if (typeof bad === "string") return bad;
    const [a, b, c, d] = vals as (bigint | undefined)[];
    return { id: item?.id, name, pay_type: payType, pay_min_cents: a, pay_max_cents: b, billable, bill_rate_cents: c, cost_rate_cents: d, default_role: role, archived: false };
  };
  return (
    <FormShell build={build} onSave={onSave} done={done}>
      <Field label={t("money.title")}>
        <input className={input} value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={t("money.payType")}>
        <select className={input} value={payType} onChange={(e) => setPayType(e.target.value as PayTypeKey)}>
          <option value={PayTypeKey.Hourly}>{t("money.hourly")}</option>
          <option value={PayTypeKey.Salary}>{t("money.salary")}</option>
        </select>
      </Field>
      <Field label={t("money.defaultAppRole")}>
        <select className={input} value={role} onChange={(e) => setRole(e.target.value as RoleKey)}>
          {TITLE_ROLES.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </select>
      </Field>
      <Field label={payType === PayTypeKey.Hourly ? t("money.payFromHour") : t("money.payFromYear")}>
        <input className={input} value={min} inputMode="decimal" onChange={(e) => setMin(e.target.value)} />
      </Field>
      <Field label={payType === PayTypeKey.Hourly ? t("money.payToHour") : t("money.payToYear")}>
        <input className={input} value={max} inputMode="decimal" onChange={(e) => setMax(e.target.value)} />
      </Field>
      <label className="flex items-end gap-2 text-sm">
        <input type="checkbox" checked={billable} onChange={(e) => setBillable(e.target.checked)} />
        {t("money.billable")}
      </label>
      <Field label={t("money.pricePerHour")}>
        <input className={input} value={bill} inputMode="decimal" onChange={(e) => setBill(e.target.value)} />
      </Field>
      <Field label={t("money.costRatePerHour")}>
        <input className={input} value={cost} inputMode="decimal" onChange={(e) => setCost(e.target.value)} />
      </Field>
    </FormShell>
  );
}

function pct(text: string, what: string): number | undefined | string {
  const v = parsePercent(text);
  return v === null ? tr("money.err.percent", { what }) : v;
}

function LineForm({ item, onSave, done }: { item?: BusinessLineView; onSave: CatalogActions["saveLine"]; done: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(item?.name ?? "");
  const [started, setStarted] = useState(item?.started_on ?? "");
  const [manager, setManager] = useState(item?.manager ?? "");
  const [planned, setPlanned] = useState(item?.planned ?? false);
  const [target, setTarget] = useState(percent(item?.target_margin_bp));
  const [growth, setGrowth] = useState(percent(item?.growth_bp));
  const [margin, setMargin] = useState(percent(item?.plan_margin_bp));
  const build = (): BusinessLineView | string => {
    const vals = [pct(target, t("money.targetMargin")), pct(growth, t("money.growthPlanning")), pct(margin, t("money.marginPlanning"))];
    const bad = vals.find((v) => typeof v === "string");
    if (typeof bad === "string") return bad;
    const [tm, g, m] = vals as (number | undefined)[];
    return {
      id: item?.id,
      name,
      started_on: started || undefined,
      manager: manager.trim() || undefined,
      planned,
      target_margin_bp: tm,
      growth_bp: g,
      plan_margin_bp: m,
      archived: false,
    };
  };
  return (
    <FormShell build={build} onSave={onSave} done={done}>
      <Field label={t("money.businessLine")}>
        <input className={input} value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={planned ? t("money.plannedStart") : t("money.started")}>
        <input type="date" className={input} value={started} onChange={(e) => setStarted(e.target.value)} />
      </Field>
      <Field label={t("money.manager")}>
        <input className={input} value={manager} maxLength={200} onChange={(e) => setManager(e.target.value)} />
      </Field>
      <label className="flex items-end gap-2 text-sm">
        <input type="checkbox" checked={planned} onChange={(e) => setPlanned(e.target.checked)} />
        {t("money.plannedNotStartedYet")}
      </label>
      <Field label={t("money.targetMargin")}>
        <input className={input} value={target} placeholder="25%" onChange={(e) => setTarget(e.target.value)} />
      </Field>
      <span />
      <Field label={t("money.growthAYearFor")}>
        <input className={input} value={growth} placeholder={t("money.fromActuals")} onChange={(e) => setGrowth(e.target.value)} />
      </Field>
      <Field label={t("money.marginForPlanningBlank")}>
        <input className={input} value={margin} placeholder={t("money.fromActuals")} onChange={(e) => setMargin(e.target.value)} />
      </Field>
    </FormShell>
  );
}

function ProgramForm({ item, onSave, done }: { item?: ProgramView; onSave: CatalogActions["saveProgram"]; done: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(item?.name ?? "");
  const [kind, setKind] = useState(item?.kind ?? ProgramKindKey.Promotion);
  const [starts, setStarts] = useState(item?.starts_on ?? "");
  const [ends, setEnds] = useState(item?.ends_on ?? "");
  const [budget, setBudget] = useState(centsText(item?.budget_cents));
  const [applies, setApplies] = useState(item?.applies_to ?? "");
  const [owner, setOwner] = useState(item?.owner_name ?? "");
  const build = (): ProgramView | string => {
    const b = amount(budget, t("money.budget"));
    if (typeof b === "string") return b;
    if (starts && ends && ends < starts) return t("money.err.endBeforeStart");
    return {
      id: item?.id,
      name,
      kind,
      starts_on: starts || undefined,
      ends_on: ends || undefined,
      budget_cents: b,
      applies_to: applies.trim(),
      owner_name: owner.trim() || undefined,
      archived: false,
    };
  };
  return (
    <FormShell build={build} onSave={onSave} done={done}>
      <Field label={t("money.program")}>
        <input className={input} value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={t("money.type")}>
        <select className={input} value={kind} onChange={(e) => setKind(e.target.value as ProgramKindKey)}>
          {(Object.keys(PROGRAM_KIND_LABEL) as ProgramKindKey[]).map((k) => (
            <option key={k} value={k}>
              {t(PROGRAM_KIND_LABEL[k])}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("money.budget")}>
        <input className={input} value={budget} inputMode="decimal" onChange={(e) => setBudget(e.target.value)} />
      </Field>
      <Field label={t("money.starts")}>
        <input type="date" className={input} value={starts} onChange={(e) => setStarts(e.target.value)} />
      </Field>
      <Field label={t("money.endsBlankOpenOr")}>
        <input type="date" className={input} value={ends} onChange={(e) => setEnds(e.target.value)} />
      </Field>
      <Field label={t("money.owner")}>
        <input className={input} value={owner} maxLength={200} onChange={(e) => setOwner(e.target.value)} />
      </Field>
      <Field label={t("money.appliesTo")} wide>
        <input className={input} value={applies} maxLength={200} placeholder={t("money.firstVisitOfA")} onChange={(e) => setApplies(e.target.value)} />
      </Field>
    </FormShell>
  );
}
