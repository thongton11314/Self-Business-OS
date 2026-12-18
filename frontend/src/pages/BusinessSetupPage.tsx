// Admin > Business setup (#74; mockup board 17): companies and their offices and
// locations, regions and districts (#703), then the catalogs, then the owner's loans and past years.
// Nothing is deleted: companies and locations are archived and can be restored.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { AddressSearch, plainAddress } from "../map/LocationsPage";
import { loadGoogleMaps, type Found, type Google } from "../map/google";
import { zoneForAddress } from "../map/zones";
import { useAuth } from "../auth/auth";
import { BasisKey, EntityTypeKey, MapProviderKey, NodeKindKey, type NewLegalEntity, type NewUnit, type NodeView } from "../bindings/organization/organization";
import { managesOrganization } from "../setup/steps";
import { useMe, useNodes } from "../shell/data";
import { AccessMode, RoleKey } from "../bindings/organization/organization";
import { CatalogsSection } from "./CatalogsSection";
import { RegionsSection } from "../setup/RegionsSection";
import { LoansSection, PastYearsSection } from "./OwnerMoneySections";
import { dateLocale, useT, type MessageKey } from "../i18n";
import { useSetWorkStyle, useTeamByState, useWorkStyle, WorkStyleKey } from "../setup/workStyle";
import { STYLE_LABEL, WorkStylePicker } from "../setup/WorkStylePicker";
import { FIELD, PRIMARY, SECONDARY } from "../ui/controls";

const input = FIELD;
const button = SECONDARY;
const primary = PRIMARY;

/** Month 1 to 12 by name in the current language. */
export function monthName(m: number): string {
  return new Date(2024, m - 1, 1).toLocaleDateString(dateLocale(), { month: "long" });
}

export const UNIT_LABEL: Partial<Record<NodeKindKey, MessageKey>> = {
  [NodeKindKey.Location]: "biz.unit.location",
  [NodeKindKey.HeadOffice]: "biz.unit.headOffice",
  [NodeKindKey.HoldingOffice]: "biz.unit.holdingOffice",
};
const ADD_UNIT: Partial<Record<NodeKindKey, MessageKey>> = {
  [NodeKindKey.Location]: "biz.add.location",
  [NodeKindKey.HeadOffice]: "biz.add.headOffice",
  [NodeKindKey.HoldingOffice]: "biz.add.holdingOffice",
};

/** Unit kinds a company can hold: a holding office only under a holding company. */
export function unitKindsFor(company: NodeView | undefined): NodeKindKey[] {
  const kinds = [NodeKindKey.Location, NodeKindKey.HeadOffice];
  if (company?.entity?.entity_type === EntityTypeKey.Holding) kinds.push(NodeKindKey.HoldingOffice);
  return kinds;
}

export type BusinessActions = {
  addCompany: (c: NewLegalEntity) => Promise<unknown>;
  addUnit: (u: NewUnit) => Promise<unknown>;
  /** Pins a new location where Google found it and records the owner's confirmation (#545). */
  pinFound?: (id: bigint, f: Found) => Promise<unknown>;
  setAddress: (id: bigint, address: string) => Promise<unknown>;
  rename: (id: bigint, name: string) => Promise<unknown>;
  setArchived: (id: bigint, archived: boolean) => Promise<unknown>;
};

export function BusinessSetupPage() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const nodes = useNodes(true);
  const me = useMe();
  const { t } = useT();
  const zones = useQuery({ queryKey: ["time_zones"], enabled: !!api, queryFn: () => api!.time_zones() });
  // The Google key, for adding a location by search (#545); only admins get one with no places yet.
  const map = useQuery({ queryKey: ["locations_map", principal], enabled: !!api, queryFn: async () => ok(await api!.locations_map()), retry: false });
  const refresh = () => Promise.all([qc.invalidateQueries({ queryKey: ["nodes", principal] }), qc.invalidateQueries({ queryKey: ["setup", principal] })]);
  const m = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onSuccess: refresh,
  });
  const actions: BusinessActions = {
    addCompany: (c) => m.mutateAsync(async () => ok(await api!.create_legal_entity(c))),
    addUnit: (u) => m.mutateAsync(async () => ok(await api!.create_unit(u))),
    pinFound: async (id, f) => {
      ok(await api!.set_map_pin(id, BigInt(Math.round(f.at.lat * 1e6)), BigInt(Math.round(f.at.lng * 1e6)), true));
      if (f.placeId) ok(await api!.confirm_place_owner(id, f.placeId));
      await qc.invalidateQueries({ queryKey: ["locations_map", principal] });
    },
    setAddress: (id, address) => m.mutateAsync(async () => ok(await api!.update_node(id, { address }))),
    rename: (id, name) => m.mutateAsync(async () => ok(await api!.update_node(id, { name: name.trim() }))),
    setArchived: (id, archived) => m.mutateAsync(async () => ok(await (archived ? api!.archive_node(id) : api!.restore_node(id)))),
  };
  if (nodes.isLoading) return <p>{t("biz.loading")}</p>;
  if (nodes.error) return <p role="alert">{nodes.error.message}</p>;
  const canEdit = managesOrganization(me.data?.grants ?? [], nodes.data ?? []);
  const google = map.data?.provider === MapProviderKey.Google ? map.data.google_key : undefined;
  return (
    <>
      <BusinessSetupScreen nodes={nodes.data ?? []} zones={zones.data ?? []} actions={actions} google={google ? () => loadGoogleMaps(google) : undefined} />
      <RegionsSection nodes={nodes.data ?? []} manages={canEdit} />
      {canEdit && <WorkStyleSection />}
    </>
  );
}

/** Settings › Lists (0102): business lines, job titles and programs, moved from Business profile. */
export function ListsPage() {
  const nodes = useNodes(true);
  const me = useMe();
  const { t } = useT();
  const canEdit = managesOrganization(me.data?.grants ?? [], nodes.data ?? []);
  return (
    <section className="max-w-5xl">
      <h1 className="text-2xl font-semibold">{t("menu.sub.lists")}</h1>
      <p className="mt-1 mb-6 text-slate-600 dark:text-slate-400">{t("settings.job.lists")}</p>
      <CatalogsSection canEdit={canEdit} />
    </section>
  );
}

/** Accounting › Loans and past years (0102): money records for the owner and Global Admins, moved out of Settings. */
export function OwnerMoneyPage() {
  const nodes = useNodes(true);
  const me = useMe();
  const { t } = useT();
  const rootId = nodes.data?.find((n) => n.kind === NodeKindKey.Organization)?.id;
  const isOwner = (me.data?.grants ?? []).some((g) => (g.role === RoleKey.Owner || g.role === RoleKey.Admin) && g.mode === AccessMode.Operate && g.node_id === rootId);
  return (
    <section className="max-w-5xl space-y-10">
      <div>
        <h1 className="text-2xl font-semibold">{t("menu.sub.ownerMoney")}</h1>
        <p className="mt-1 text-slate-600 dark:text-slate-400">{t("ownerMoney.help")}</p>
      </div>
      {isOwner ? (
        <>
          <LoansSection />
          <PastYearsSection nodes={nodes.data ?? []} />
        </>
      ) : (
        <p className="text-slate-600 dark:text-slate-400">{t("ownerMoney.ownersOnly")}</p>
      )}
    </section>
  );
}

/** How the business works (0056, board 53): changeable any time. */
function WorkStyleSection() {
  const { t } = useT();
  const style = useWorkStyle();
  const set = useSetWorkStyle();
  const team = useTeamByState(!!style.data && style.data !== WorkStyleKey.Places);
  if (style.isLoading) return null;
  return (
    <section id="work-style" className="mt-10 max-w-5xl">
      <h2 className="text-lg font-semibold">{t("workStyle.title")}</h2>
      <p className="mb-3 text-sm text-slate-600 dark:text-slate-400">{style.data ? t("workStyle.now", { style: t(STYLE_LABEL[style.data]) }) : t("workStyle.notPicked")}</p>
      <WorkStylePicker key={style.data ?? "none"} current={style.data ?? null} busy={set.isPending} error={set.error?.message} onSave={(k) => set.mutateAsync(k)} remoteJobs={team.data?.remote ?? 0} />
    </section>
  );
}

export function BusinessSetupScreen({ nodes, zones, actions, google }: { nodes: readonly NodeView[]; zones: readonly string[]; actions: BusinessActions; google?: () => Promise<Google> }) {
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity);
  const root = nodes.find((n) => n.kind === NodeKindKey.Organization);
  const { t } = useT();
  return (
    <section className="max-w-4xl space-y-10">
      <div>
        <h1 className="text-2xl font-semibold">{t("biz.title")}</h1>
      </div>
      {root && <OrganizationBlock root={root} actions={actions} />}
      <div>
        <h2 className="text-lg font-semibold">{t("biz.companies")}</h2>
        <p className="text-sm text-slate-500">{t("biz.companiesHelp")}</p>
        <ul className="mt-3 divide-y divide-slate-200 dark:divide-slate-800">
          {companies.map((c) => (
            <CompanyRow key={c.id.toString()} company={c} units={nodes.filter((n) => n.parent_id === c.id)} actions={actions} />
          ))}
          {companies.length === 0 && <li className="py-3 text-sm text-slate-500">{t("biz.noCompanies")}</li>}
        </ul>
        <CompanyForm zones={zones} defaultZone={root?.time_zone} onAdd={actions.addCompany} />
      </div>
      <div>
        <h2 className="text-lg font-semibold">{t("biz.units")}</h2>
        <p className="text-sm text-slate-500">{t("biz.unitsHelp")}</p>
        {companies.some((c) => !c.archived) ? (
          <UnitForm companies={companies.filter((c) => !c.archived)} zones={zones} onAdd={actions.addUnit} google={google} onPin={actions.pinFound} />
        ) : (
          <p className="mt-3 text-sm text-slate-500">{t("biz.companyFirst")}</p>
        )}
      </div>
    </section>
  );
}

function OrganizationBlock({ root, actions }: { root: NodeView; actions: BusinessActions }) {
  const [renaming, setRenaming] = useState(false);
  const { t } = useT();
  return (
    <div data-testid="organization">
      <h2 className="text-lg font-semibold">{t("biz.organization")}</h2>
      <p className="text-sm text-slate-500">{t("biz.organizationHelp")}</p>
      <div className="mt-3 flex items-start justify-between gap-3">
        <p className="font-medium">{root.name}</p>
        {!renaming && <RenameButton onClick={() => setRenaming(true)} />}
      </div>
      {renaming && <RenameForm node={root} actions={actions} onDone={() => setRenaming(false)} />}
    </div>
  );
}

function RenameButton({ onClick }: { onClick: () => void }) {
  const { t } = useT();
  return (
    <button type="button" className={button} onClick={onClick}>
      {t("biz.rename")}
    </button>
  );
}

/** Inline rename: the canister trims, checks 1 to 120 characters, and audits the change. */
function RenameForm({ node, actions, onDone }: { node: NodeView; actions: BusinessActions; onDone: () => void }) {
  const { t } = useT();
  const [name, setName] = useState(node.name);
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const save = async (ev: FormEvent) => {
    ev.preventDefault();
    if (name.trim() === node.name) return onDone();
    setBusy(true);
    try {
      await actions.rename(node.id, name);
      setError(undefined);
      onDone();
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={save} className="mt-2 flex flex-wrap gap-2">
      <label className="sr-only" htmlFor={`name-${node.id}`}>
        {t("biz.nameFor", { name: node.name })}
      </label>
      <input id={`name-${node.id}`} className={`${input} min-w-64 flex-1`} value={name} maxLength={120} onChange={(e) => setName(e.target.value)} />
      <button type="submit" className={button} disabled={busy}>
        {t("biz.save")}
      </button>
      <button type="button" className={button} onClick={onDone}>
        {t("biz.cancel")}
      </button>
      {error && (
        <p role="alert" className="w-full text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}

function ArchiveButton({ node, actions }: { node: NodeView; actions: BusinessActions }) {
  const [busy, setBusy] = useState(false);
  const { t } = useT();
  return (
    <button
      type="button"
      className={button}
      disabled={busy}
      onClick={() => {
        setBusy(true);
        actions.setArchived(node.id, !node.archived).finally(() => setBusy(false));
      }}
    >
      {node.archived ? t("biz.restore") : t("biz.archive")}
    </button>
  );
}

function CompanyRow({ company, units, actions }: { company: NodeView; units: NodeView[]; actions: BusinessActions }) {
  const e = company.entity;
  const { t } = useT();
  const [renaming, setRenaming] = useState(false);
  return (
    <li className="py-3" data-testid={`company-${company.id}`}>
      <div className="flex items-start justify-between gap-3">
        <div>
          <p className="font-medium">
            {company.name}
            {company.archived && <span className="ml-2 text-xs text-slate-500">{t("biz.archived")}</span>}
          </p>
          <p className="text-sm text-slate-500">
            {e?.entity_type === EntityTypeKey.Holding ? t("biz.holding") : t("biz.company")}
            {e && t("biz.fiscalStarts", { month: monthName(e.fiscal_year_start_month) })}
            {` · ${company.time_zone}`}
            {e?.tax_id && t("biz.taxIdLine", { id: e.tax_id })}
          </p>
        </div>
        <div className="flex gap-2">
          {!renaming && !company.archived && <RenameButton onClick={() => setRenaming(true)} />}
          <ArchiveButton node={company} actions={actions} />
        </div>
      </div>
      {renaming && <RenameForm node={company} actions={actions} onDone={() => setRenaming(false)} />}
      {units.length > 0 && (
        <ul className="mt-2 space-y-2 border-l border-slate-200 pl-4 dark:border-slate-800">
          {units.map((u) => (
            <UnitRow key={u.id.toString()} unit={u} actions={actions} />
          ))}
        </ul>
      )}
    </li>
  );
}

function UnitRow({ unit, actions }: { unit: NodeView; actions: BusinessActions }) {
  const [editing, setEditing] = useState(false);
  const [renaming, setRenaming] = useState(false);
  const { t } = useT();
  const [address, setAddress] = useState(unit.address ?? "");
  const [error, setError] = useState<string>();
  const save = async (ev: FormEvent) => {
    ev.preventDefault();
    try {
      await actions.setAddress(unit.id, address);
      setEditing(false);
      setError(undefined);
    } catch (err) {
      setError((err as Error).message);
    }
  };
  return (
    <li className="text-sm" data-testid={`unit-${unit.id}`}>
      <div className="flex items-start justify-between gap-3">
        <div>
          <p>
            {unit.name} <span className="text-slate-500">· {UNIT_LABEL[unit.kind] && t(UNIT_LABEL[unit.kind]!)}</span>
            {unit.archived && <span className="ml-2 text-xs text-slate-500">{t("biz.archived")}</span>}
          </p>
          {!editing && <p className="text-slate-500">{unit.address ?? t("biz.noAddress")}</p>}
        </div>
        <div className="flex gap-2">
          {!editing && !renaming && !unit.archived && <RenameButton onClick={() => setRenaming(true)} />}
          {!editing && !renaming && !unit.archived && (
            <button type="button" className={button} onClick={() => setEditing(true)}>
              {t("biz.editAddress")}
            </button>
          )}
          <ArchiveButton node={unit} actions={actions} />
        </div>
      </div>
      {renaming && <RenameForm node={unit} actions={actions} onDone={() => setRenaming(false)} />}
      {editing && (
        <form onSubmit={save} className="mt-2 flex flex-wrap gap-2">
          <label className="sr-only" htmlFor={`addr-${unit.id}`}>
            {t("biz.addressFor", { name: unit.name })}
          </label>
          <input id={`addr-${unit.id}`} className={`${input} min-w-64 flex-1`} value={address} maxLength={300} onChange={(e) => setAddress(e.target.value)} />
          <button type="submit" className={button}>
            {t("biz.save")}
          </button>
          <button type="button" className={button} onClick={() => setEditing(false)}>
            {t("biz.cancel")}
          </button>
          {error && (
            <p role="alert" className="w-full text-red-700 dark:text-red-400">
              {error}
            </p>
          )}
        </form>
      )}
    </li>
  );
}

function CompanyForm({ zones, defaultZone, onAdd }: { zones: readonly string[]; defaultZone?: string; onAdd: BusinessActions["addCompany"] }) {
  const [name, setName] = useState("");
  const [type, setType] = useState(EntityTypeKey.Company);
  const [taxId, setTaxId] = useState("");
  const { t } = useT();
  const [month, setMonth] = useState(1);
  const [zone, setZone] = useState(defaultZone ?? "");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const tz = zone || defaultZone || zones[0] || "";
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await onAdd({
        name,
        entity_type: type,
        tax_id: taxId.trim() || undefined,
        fiscal_year_start_month: month,
        basis: BasisKey.Accrual,
        time_zone: tz,
      });
      setName("");
      setTaxId("");
      setError(undefined);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} className="mt-4 grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-2 dark:border-slate-800">
      <h3 className="font-medium sm:col-span-2">{t("biz.addCompanyTitle")}</h3>
      <label className="grid gap-1 text-sm">
        {t("biz.legalName")}
        <input className={input} value={name} required maxLength={120} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.type")}
        <select className={input} value={type} onChange={(e) => setType(e.target.value as EntityTypeKey)}>
          <option value={EntityTypeKey.Company}>{t("biz.company")}</option>
          <option value={EntityTypeKey.Holding}>{t("biz.holding")}</option>
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.taxId")}
        <input className={input} value={taxId} placeholder="12-3456789" maxLength={20} onChange={(e) => setTaxId(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.fiscalYear")}
        <select className={input} value={month} onChange={(e) => setMonth(Number(e.target.value))}>
          {[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12].map((m) => (
            <option key={m} value={m}>
              {monthName(m)}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.timeZone")}
        <select className={input} value={tz} onChange={(e) => setZone(e.target.value)}>
          {zones.map((z) => (
            <option key={z}>{z}</option>
          ))}
        </select>
      </label>
      <div className="flex items-end">
        <button type="submit" className={primary} disabled={busy || !tz}>
          {t("biz.addCompany")}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-2 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}

function UnitForm({
  companies,
  zones,
  onAdd,
  google,
  onPin,
}: {
  companies: NodeView[];
  zones: readonly string[];
  onAdd: BusinessActions["addUnit"];
  google?: () => Promise<Google>;
  onPin?: BusinessActions["pinFound"];
}) {
  const [companyId, setCompanyId] = useState(companies[0].id);
  const company = companies.find((c) => c.id === companyId) ?? companies[0];
  const kinds = unitKindsFor(company);
  const [kind, setKind] = useState(NodeKindKey.Location);
  const { t } = useT();
  const [name, setName] = useState("");
  const [zone, setZone] = useState("");
  const [address, setAddress] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  // A place picked from the Google search (board 60b): fills the form, and the
  // new location gets its pin and the owner's confirmation in the same step.
  const [found, setFound] = useState<Found>();
  const [mine, setMine] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);
  const k = kinds.includes(kind) ? kind : NodeKindKey.Location;
  const tz = zone || company.time_zone;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      const id = await onAdd({ legal_entity_id: company.id, kind: k, name, time_zone: tz, address: address.trim() || undefined });
      if (found && onPin && typeof id === "bigint") await onPin(id, found);
      setName("");
      setAddress("");
      setFound(undefined);
      setMine(false);
      setError(undefined);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} className="mt-4 grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-2 dark:border-slate-800">
      <h3 className="font-medium sm:col-span-2">{t("biz.addUnitTitle")}</h3>
      {google && (
        <div className="sm:col-span-2">
          <AddressSearch
            load={google}
            label={t("biz.searchLocation")}
            onFound={(f) => {
              setFound(f);
              setMine(false);
              if (f.name.trim()) setName(f.name.trim());
              setAddress(plainAddress(f.address));
              const z = zoneForAddress(f.address, zones);
              if (z) setZone(z);
            }}
            onTypeInstead={() => nameRef.current?.focus()}
          />
        </div>
      )}
      <label className="grid gap-1 text-sm">
        {t("biz.company")}
        <select
          className={input}
          value={company.id.toString()}
          onChange={(e) => {
            setCompanyId(BigInt(e.target.value));
            setZone("");
          }}
        >
          {companies.map((c) => (
            <option key={c.id.toString()} value={c.id.toString()}>
              {c.name}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.kind")}
        <select className={input} value={k} onChange={(e) => setKind(e.target.value as NodeKindKey)}>
          {kinds.map((x) => (
            <option key={x} value={x}>
              {t(UNIT_LABEL[x]!)}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.name")}
        <input ref={nameRef} className={input} value={name} required maxLength={120} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        {t("biz.timeZone")}
        <select className={input} value={tz} onChange={(e) => setZone(e.target.value)}>
          {zones.map((z) => (
            <option key={z}>{z}</option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm sm:col-span-2">
        {t("biz.street")}
        <input className={input} value={address} maxLength={300} placeholder="12 Pike St, Seattle, WA 98101" onChange={(e) => setAddress(e.target.value)} />
      </label>
      {found && (
        <div className="flex items-start gap-2 rounded-lg bg-slate-50 p-3 text-sm sm:col-span-2 dark:bg-slate-900">
          <input id="biz-mine" type="checkbox" aria-describedby="biz-mine-note" className="mt-0.5 h-5 w-5" checked={mine} onChange={(e) => setMine(e.target.checked)} />
          <div>
            <label htmlFor="biz-mine" className="block font-semibold">
              {t("loc.ownerConfirm")}
            </label>
            <span id="biz-mine-note" className="block text-xs text-slate-500">
              {t("biz.foundNote")}
            </span>
          </div>
        </div>
      )}
      <div>
        <button type="submit" className={primary} disabled={busy || (!!found && !mine)}>
          {t(ADD_UNIT[k]!)}
        </button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-red-700 sm:col-span-2 dark:text-red-400">
          {error}
        </p>
      )}
    </form>
  );
}
