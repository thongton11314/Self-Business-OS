// Business setup catalogs (#74 part 2; mockup board 17): job titles, business
// lines and programs. Owner and admins add, change and archive; nothing is
// deleted. The canister checks every value and permission.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent, type ReactNode } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  CatalogKey,
  PayTypeKey,
  ProgramKindKey,
  RoleKey,
  type BusinessLineView,
  type CatalogsView,
  type JobTitleView,
  type ProgramView,
} from "../bindings/organization/organization";
import { ROLE_LABEL, isDelayed } from "../nav/roles";
import { dollars, parseDollars } from "./AdminPage";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

export const PROGRAM_KIND_LABEL: Record<ProgramKindKey, string> = {
  [ProgramKindKey.Promotion]: "Promotion",
  [ProgramKindKey.Campaign]: "Campaign",
  [ProgramKindKey.Launch]: "Launch",
  [ProgramKindKey.NewLocation]: "New location",
  [ProgramKindKey.HiringPush]: "Hiring push",
  [ProgramKindKey.Loyalty]: "Loyalty",
  [ProgramKindKey.Membership]: "Membership",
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
  const unit = t.pay_type === PayTypeKey.Hourly ? " an hour" : " a year";
  const parts = [t.pay_min_cents, t.pay_max_cents].filter((c): c is bigint => c !== undefined).map((c) => dollars(c).replace(/\.00$/, ""));
  return parts.join("–") + unit;
}

export function programDates(p: ProgramView): string {
  if (!p.starts_on && !p.ends_on) return "Ongoing";
  return `${p.starts_on ?? "…"} – ${p.ends_on ?? "open"}`;
}

export type CatalogActions = {
  saveTitle: (t: JobTitleView) => Promise<unknown>;
  saveLine: (l: BusinessLineView) => Promise<unknown>;
  saveProgram: (p: ProgramView) => Promise<unknown>;
  archive: (c: CatalogKey, id: bigint, archived: boolean) => Promise<unknown>;
};

export function CatalogsSection({ canEdit }: { canEdit: boolean }) {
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
  if (q.isLoading) return <p>Loading catalogs…</p>;
  if (q.error) return <p role="alert">{q.error.message}</p>;
  return <CatalogsScreen catalogs={q.data!} canEdit={canEdit} actions={actions} />;
}

export function CatalogsScreen({ catalogs, canEdit, actions }: { catalogs: CatalogsView; canEdit: boolean; actions: CatalogActions }) {
  return (
    <div className="space-y-10">
      <Catalog
        title="Job titles"
        note="What someone is called and paid. Their app role, what they can do in Business OS, is set separately."
        newLabel="New title"
        canEdit={canEdit}
        head={["Title", "Pay band", "Pay type", "Billable", "Price per hour", "Cost rate", "Default app role"]}
        items={catalogs.job_titles}
        cells={(t) => [t.name, payBand(t), t.pay_type === PayTypeKey.Hourly ? "Hourly" : "Salary", t.billable ? "Yes" : "No", money(t.bill_rate_cents), money(t.cost_rate_cents), ROLE_LABEL[t.default_role]]}
        form={(t, done) => <TitleForm item={t} onSave={actions.saveTitle} done={done} />}
        onArchive={(t) => actions.archive(CatalogKey.JobTitle, t.id!, !t.archived)}
        footer="Changing a title's price or cost rate applies from the date you change it; past sales keep their prices."
      />
      <Catalog
        title="Business lines"
        note="Each line's revenue, costs and profit come from tags filled in automatically."
        newLabel="New business line"
        canEdit={canEdit}
        head={["Business line", "Started", "Manager", "Target margin", "Growth for planning", "Margin for planning"]}
        items={catalogs.business_lines}
        cells={(l) => [
          l.planned ? `${l.name} (planned)` : l.name,
          l.started_on ? (l.planned ? `Planned ${l.started_on}` : l.started_on) : "",
          l.manager ?? "",
          percent(l.target_margin_bp),
          l.growth_bp === undefined ? "From actuals" : `Your setting: ${percent(l.growth_bp)} a year`,
          l.plan_margin_bp === undefined ? "From actuals" : `Your setting: ${percent(l.plan_margin_bp)}`,
        ]}
        form={(l, done) => <LineForm item={l} onSave={actions.saveLine} done={done} />}
        onArchive={(l) => actions.archive(CatalogKey.BusinessLine, l.id!, !l.archived)}
        footer="Growth and margin for planning start from the last 12 months of actuals. Override any of them; Run rate and what-if uses your settings."
      />
      <Catalog
        title="Programs"
        note="Promotions, campaigns, launches and loyalty rewards. Sales, bills and time inside a program's dates and scope are tagged to it automatically."
        newLabel="New program"
        canEdit={canEdit}
        head={["Program", "Type", "Dates", "Budget", "Applies to"]}
        items={catalogs.programs}
        cells={(p) => [p.name, PROGRAM_KIND_LABEL[p.kind], programDates(p), money(p.budget_cents), p.applies_to]}
        form={(p, done) => <ProgramForm item={p} onSave={actions.saveProgram} done={done} />}
        onArchive={(p) => actions.archive(CatalogKey.Program, p.id!, !p.archived)}
        footer="Each program shows its cost and return in Insights, Programs and ROI."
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
  // "new", an item id, or nothing open.
  const [open, setOpen] = useState<string>();
  const [showArchived, setShowArchived] = useState(false);
  const shown = items.filter((t) => showArchived || !t.archived);
  const archivedCount = items.length - items.filter((t) => !t.archived).length;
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
            {shown.map((t) => {
              const id = t.id!.toString();
              return open === id ? (
                <tr key={id}>
                  <td colSpan={head.length + 1} className="py-2">
                    {form(t, () => setOpen(undefined))}
                  </td>
                </tr>
              ) : (
                <tr key={id} className={t.archived ? "text-slate-500" : ""}>
                  {cells(t).map((c, i) => (
                    <td key={i} className="py-2 pr-3">
                      {c}
                      {i === 0 && t.archived && <span className="ml-2 text-xs">Archived</span>}
                    </td>
                  ))}
                  <td className="whitespace-nowrap py-2 text-right">
                    {canEdit && !t.archived && (
                      <button type="button" className={`${button} mr-2`} onClick={() => setOpen(id)} aria-label={`Edit ${t.name}`}>
                        Edit
                      </button>
                    )}
                    {canEdit && <ArchiveButton archived={t.archived} name={t.name} onClick={() => onArchive(t)} />}
                  </td>
                </tr>
              );
            })}
            {shown.length === 0 && (
              <tr>
                <td colSpan={head.length + 1} className="py-3 text-slate-500">
                  None yet.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      <p className="mt-2 text-xs text-slate-500">{footer}</p>
      {archivedCount > 0 && (
        <button type="button" className="mt-1 text-xs underline" onClick={() => setShowArchived((v) => !v)}>
          {showArchived ? "Hide archived" : `Show archived (${archivedCount})`}
        </button>
      )}
    </section>
  );
}

function ArchiveButton({ archived, name, onClick }: { archived: boolean; name: string; onClick: () => Promise<unknown> }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string>();
  return (
    <>
      <button
        type="button"
        className={button}
        disabled={busy}
        aria-label={`${archived ? "Restore" : "Archive"} ${name}`}
        onClick={() => {
          setBusy(true);
          onClick()
            .then(() => setError(undefined))
            .catch((e: Error) => setError(e.message))
            .finally(() => setBusy(false));
        }}
      >
        {archived ? "Restore" : "Archive"}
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
          Save
        </button>
        <button type="button" className={button} onClick={done}>
          Cancel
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
  return v === null ? `${what} must be a dollar amount` : v;
}

function TitleForm({ item, onSave, done }: { item?: JobTitleView; onSave: CatalogActions["saveTitle"]; done: () => void }) {
  const [name, setName] = useState(item?.name ?? "");
  const [payType, setPayType] = useState(item?.pay_type ?? PayTypeKey.Hourly);
  const [min, setMin] = useState(centsText(item?.pay_min_cents));
  const [max, setMax] = useState(centsText(item?.pay_max_cents));
  const [billable, setBillable] = useState(item?.billable ?? true);
  const [bill, setBill] = useState(centsText(item?.bill_rate_cents));
  const [cost, setCost] = useState(centsText(item?.cost_rate_cents));
  const [role, setRole] = useState(item?.default_role ?? RoleKey.Staff);
  const build = (): JobTitleView | string => {
    const vals = [amount(min, "Pay from"), amount(max, "Pay to"), amount(bill, "Price per hour"), amount(cost, "Cost rate")];
    const bad = vals.find((v) => typeof v === "string");
    if (typeof bad === "string") return bad;
    const [a, b, c, d] = vals as (bigint | undefined)[];
    return { id: item?.id, name, pay_type: payType, pay_min_cents: a, pay_max_cents: b, billable, bill_rate_cents: c, cost_rate_cents: d, default_role: role, archived: false };
  };
  return (
    <FormShell build={build} onSave={onSave} done={done}>
      <Field label="Title">
        <input className={input} value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label="Pay type">
        <select className={input} value={payType} onChange={(e) => setPayType(e.target.value as PayTypeKey)}>
          <option value={PayTypeKey.Hourly}>Hourly</option>
          <option value={PayTypeKey.Salary}>Salary</option>
        </select>
      </Field>
      <Field label="Default app role">
        <select className={input} value={role} onChange={(e) => setRole(e.target.value as RoleKey)}>
          {TITLE_ROLES.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </select>
      </Field>
      <Field label={payType === PayTypeKey.Hourly ? "Pay from (per hour)" : "Pay from (per year)"}>
        <input className={input} value={min} inputMode="decimal" onChange={(e) => setMin(e.target.value)} />
      </Field>
      <Field label={payType === PayTypeKey.Hourly ? "Pay to (per hour)" : "Pay to (per year)"}>
        <input className={input} value={max} inputMode="decimal" onChange={(e) => setMax(e.target.value)} />
      </Field>
      <label className="flex items-end gap-2 text-sm">
        <input type="checkbox" checked={billable} onChange={(e) => setBillable(e.target.checked)} />
        Billable
      </label>
      <Field label="Price per hour">
        <input className={input} value={bill} inputMode="decimal" onChange={(e) => setBill(e.target.value)} />
      </Field>
      <Field label="Cost rate per hour">
        <input className={input} value={cost} inputMode="decimal" onChange={(e) => setCost(e.target.value)} />
      </Field>
    </FormShell>
  );
}

function pct(text: string, what: string): number | undefined | string {
  const v = parsePercent(text);
  return v === null ? `${what} must be a percentage` : v;
}

function LineForm({ item, onSave, done }: { item?: BusinessLineView; onSave: CatalogActions["saveLine"]; done: () => void }) {
  const [name, setName] = useState(item?.name ?? "");
  const [started, setStarted] = useState(item?.started_on ?? "");
  const [manager, setManager] = useState(item?.manager ?? "");
  const [planned, setPlanned] = useState(item?.planned ?? false);
  const [target, setTarget] = useState(percent(item?.target_margin_bp));
  const [growth, setGrowth] = useState(percent(item?.growth_bp));
  const [margin, setMargin] = useState(percent(item?.plan_margin_bp));
  const build = (): BusinessLineView | string => {
    const vals = [pct(target, "Target margin"), pct(growth, "Growth for planning"), pct(margin, "Margin for planning")];
    const bad = vals.find((v) => typeof v === "string");
    if (typeof bad === "string") return bad;
    const [t, g, m] = vals as (number | undefined)[];
    return {
      id: item?.id,
      name,
      started_on: started || undefined,
      manager: manager.trim() || undefined,
      planned,
      target_margin_bp: t,
      growth_bp: g,
      plan_margin_bp: m,
      archived: false,
    };
  };
  return (
    <FormShell build={build} onSave={onSave} done={done}>
      <Field label="Business line">
        <input className={input} value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label={planned ? "Planned start" : "Started"}>
        <input type="date" className={input} value={started} onChange={(e) => setStarted(e.target.value)} />
      </Field>
      <Field label="Manager">
        <input className={input} value={manager} maxLength={200} onChange={(e) => setManager(e.target.value)} />
      </Field>
      <label className="flex items-end gap-2 text-sm">
        <input type="checkbox" checked={planned} onChange={(e) => setPlanned(e.target.checked)} />
        Planned, not started yet
      </label>
      <Field label="Target margin">
        <input className={input} value={target} placeholder="25%" onChange={(e) => setTarget(e.target.value)} />
      </Field>
      <span />
      <Field label="Growth a year for planning (blank: from actuals)">
        <input className={input} value={growth} placeholder="From actuals" onChange={(e) => setGrowth(e.target.value)} />
      </Field>
      <Field label="Margin for planning (blank: from actuals)">
        <input className={input} value={margin} placeholder="From actuals" onChange={(e) => setMargin(e.target.value)} />
      </Field>
    </FormShell>
  );
}

function ProgramForm({ item, onSave, done }: { item?: ProgramView; onSave: CatalogActions["saveProgram"]; done: () => void }) {
  const [name, setName] = useState(item?.name ?? "");
  const [kind, setKind] = useState(item?.kind ?? ProgramKindKey.Promotion);
  const [starts, setStarts] = useState(item?.starts_on ?? "");
  const [ends, setEnds] = useState(item?.ends_on ?? "");
  const [budget, setBudget] = useState(centsText(item?.budget_cents));
  const [applies, setApplies] = useState(item?.applies_to ?? "");
  const [owner, setOwner] = useState(item?.owner_name ?? "");
  const build = (): ProgramView | string => {
    const b = amount(budget, "Budget");
    if (typeof b === "string") return b;
    if (starts && ends && ends < starts) return "A program can't end before it starts";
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
      <Field label="Program">
        <input className={input} value={name} required maxLength={80} onChange={(e) => setName(e.target.value)} />
      </Field>
      <Field label="Type">
        <select className={input} value={kind} onChange={(e) => setKind(e.target.value as ProgramKindKey)}>
          {(Object.keys(PROGRAM_KIND_LABEL) as ProgramKindKey[]).map((k) => (
            <option key={k} value={k}>
              {PROGRAM_KIND_LABEL[k]}
            </option>
          ))}
        </select>
      </Field>
      <Field label="Budget">
        <input className={input} value={budget} inputMode="decimal" onChange={(e) => setBudget(e.target.value)} />
      </Field>
      <Field label="Starts">
        <input type="date" className={input} value={starts} onChange={(e) => setStarts(e.target.value)} />
      </Field>
      <Field label="Ends (blank: open or ongoing)">
        <input type="date" className={input} value={ends} onChange={(e) => setEnds(e.target.value)} />
      </Field>
      <Field label="Owner">
        <input className={input} value={owner} maxLength={200} onChange={(e) => setOwner(e.target.value)} />
      </Field>
      <Field label="Applies to" wide>
        <input className={input} value={applies} maxLength={200} placeholder="First visit of a new customer" onChange={(e) => setApplies(e.target.value)} />
      </Field>
    </FormShell>
  );
}
