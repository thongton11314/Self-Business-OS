// Admin > Business setup (#74; mockup board 17): companies and their offices and
// locations, then the catalogs, then the owner's loans and past years.
// Nothing is deleted: companies and locations are archived and can be restored.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import {
  BasisKey,
  EntityTypeKey,
  NodeKindKey,
  type NewLegalEntity,
  type NewUnit,
  type NodeView,
} from "../bindings/organization/organization";
import { managesOrganization } from "../setup/steps";
import { useMe, useNodes } from "../shell/data";
import { AccessMode, RoleKey } from "../bindings/organization/organization";
import { CatalogsSection } from "./CatalogsSection";
import { LoansSection, PastYearsSection } from "./OwnerMoneySections";

const input = "rounded-md border border-slate-300 px-2 py-1 text-sm dark:border-slate-700 dark:bg-slate-900";
const button = "rounded-md border border-slate-300 px-2 py-1 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";
const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";

export const MONTHS = [
  "January",
  "February",
  "March",
  "April",
  "May",
  "June",
  "July",
  "August",
  "September",
  "October",
  "November",
  "December",
];

export const UNIT_LABEL: Partial<Record<NodeKindKey, string>> = {
  [NodeKindKey.Location]: "Location",
  [NodeKindKey.HeadOffice]: "Head office",
  [NodeKindKey.HoldingOffice]: "Holding office",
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
  setAddress: (id: bigint, address: string) => Promise<unknown>;
  setArchived: (id: bigint, archived: boolean) => Promise<unknown>;
};

export function BusinessSetupPage() {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const nodes = useNodes(true);
  const me = useMe();
  const zones = useQuery({ queryKey: ["time_zones"], enabled: !!api, queryFn: () => api!.time_zones() });
  const refresh = () =>
    Promise.all([qc.invalidateQueries({ queryKey: ["nodes", principal] }), qc.invalidateQueries({ queryKey: ["setup", principal] })]);
  const m = useMutation({
    mutationFn: (f: () => Promise<unknown>) => f(),
    onSuccess: refresh,
  });
  const actions: BusinessActions = {
    addCompany: (c) => m.mutateAsync(async () => ok(await api!.create_legal_entity(c))),
    addUnit: (u) => m.mutateAsync(async () => ok(await api!.create_unit(u))),
    setAddress: (id, address) => m.mutateAsync(async () => ok(await api!.update_node(id, { address }))),
    setArchived: (id, archived) =>
      m.mutateAsync(async () => ok(await (archived ? api!.archive_node(id) : api!.restore_node(id)))),
  };
  if (nodes.isLoading) return <p>Loading…</p>;
  if (nodes.error) return <p role="alert">{nodes.error.message}</p>;
  const canEdit = managesOrganization(me.data?.grants ?? [], nodes.data ?? []);
  // Loans and past years are the owner's alone; others never call for them.
  const rootId = nodes.data?.find((n) => n.kind === NodeKindKey.Organization)?.id;
  const isOwner = (me.data?.grants ?? []).some((g) => g.role === RoleKey.Owner && g.mode === AccessMode.Operate && g.node_id === rootId);
  return (
    <>
      <BusinessSetupScreen nodes={nodes.data ?? []} zones={zones.data ?? []} actions={actions} />
      <div className="mt-10 max-w-5xl">
        <CatalogsSection canEdit={canEdit} />
      </div>
      {isOwner && (
        <div className="mt-10 max-w-5xl space-y-10">
          <LoansSection />
          <PastYearsSection nodes={nodes.data ?? []} />
        </div>
      )}
    </>
  );
}

export function BusinessSetupScreen({ nodes, zones, actions }: { nodes: readonly NodeView[]; zones: readonly string[]; actions: BusinessActions }) {
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity);
  const root = nodes.find((n) => n.kind === NodeKindKey.Organization);
  return (
    <section className="max-w-4xl space-y-10">
      <div>
        <p className="text-sm text-slate-500">Admin › Business setup</p>
        <h1 className="text-2xl font-semibold">Business setup</h1>
      </div>
      <div>
        <h2 className="text-lg font-semibold">Companies</h2>
        <p className="text-sm text-slate-500">Each legal entity, with its fiscal year and time zone. Archived ones stay on old records.</p>
        <ul className="mt-3 divide-y divide-slate-200 dark:divide-slate-800">
          {companies.map((c) => (
            <CompanyRow key={c.id.toString()} company={c} units={nodes.filter((n) => n.parent_id === c.id)} actions={actions} />
          ))}
          {companies.length === 0 && <li className="py-3 text-sm text-slate-500">No companies yet. Add your first one below.</li>}
        </ul>
        <CompanyForm zones={zones} defaultZone={root?.time_zone} onAdd={actions.addCompany} />
      </div>
      <div>
        <h2 className="text-lg font-semibold">Offices and locations</h2>
        <p className="text-sm text-slate-500">Type the street address for now; map search comes later.</p>
        {companies.some((c) => !c.archived) ? (
          <UnitForm companies={companies.filter((c) => !c.archived)} zones={zones} onAdd={actions.addUnit} />
        ) : (
          <p className="mt-3 text-sm text-slate-500">Add a company first.</p>
        )}
      </div>
    </section>
  );
}

function ArchiveButton({ node, actions }: { node: NodeView; actions: BusinessActions }) {
  const [busy, setBusy] = useState(false);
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
      {node.archived ? "Restore" : "Archive"}
    </button>
  );
}

function CompanyRow({ company, units, actions }: { company: NodeView; units: NodeView[]; actions: BusinessActions }) {
  const e = company.entity;
  return (
    <li className="py-3" data-testid={`company-${company.id}`}>
      <div className="flex items-start justify-between gap-3">
        <div>
          <p className="font-medium">
            {company.name}
            {company.archived && <span className="ml-2 text-xs text-slate-500">Archived</span>}
          </p>
          <p className="text-sm text-slate-500">
            {e?.entity_type === EntityTypeKey.Holding ? "Holding company" : "Company"}
            {e && ` · fiscal year starts ${MONTHS[e.fiscal_year_start_month - 1]}`}
            {` · ${company.time_zone}`}
            {e?.tax_id && ` · tax id ${e.tax_id}`}
          </p>
        </div>
        <ArchiveButton node={company} actions={actions} />
      </div>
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
            {unit.name} <span className="text-slate-500">· {UNIT_LABEL[unit.kind]}</span>
            {unit.archived && <span className="ml-2 text-xs text-slate-500">Archived</span>}
          </p>
          {!editing && <p className="text-slate-500">{unit.address ?? "No address yet"}</p>}
        </div>
        <div className="flex gap-2">
          {!editing && !unit.archived && (
            <button type="button" className={button} onClick={() => setEditing(true)}>
              Edit address
            </button>
          )}
          <ArchiveButton node={unit} actions={actions} />
        </div>
      </div>
      {editing && (
        <form onSubmit={save} className="mt-2 flex flex-wrap gap-2">
          <label className="sr-only" htmlFor={`addr-${unit.id}`}>
            Address for {unit.name}
          </label>
          <input id={`addr-${unit.id}`} className={`${input} min-w-64 flex-1`} value={address} maxLength={300} onChange={(e) => setAddress(e.target.value)} />
          <button type="submit" className={button}>
            Save
          </button>
          <button type="button" className={button} onClick={() => setEditing(false)}>
            Cancel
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
      <h3 className="font-medium sm:col-span-2">Add a company</h3>
      <label className="grid gap-1 text-sm">
        Legal name
        <input className={input} value={name} required maxLength={120} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        Type
        <select className={input} value={type} onChange={(e) => setType(e.target.value as EntityTypeKey)}>
          <option value={EntityTypeKey.Company}>Company</option>
          <option value={EntityTypeKey.Holding}>Holding company</option>
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        Tax id (optional)
        <input className={input} value={taxId} placeholder="12-3456789" maxLength={20} onChange={(e) => setTaxId(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        Fiscal year starts
        <select className={input} value={month} onChange={(e) => setMonth(Number(e.target.value))}>
          {MONTHS.map((m, i) => (
            <option key={m} value={i + 1}>
              {m}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        Time zone
        <select className={input} value={tz} onChange={(e) => setZone(e.target.value)}>
          {zones.map((z) => (
            <option key={z}>{z}</option>
          ))}
        </select>
      </label>
      <div className="flex items-end">
        <button type="submit" className={primary} disabled={busy || !tz}>
          Add company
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

function UnitForm({ companies, zones, onAdd }: { companies: NodeView[]; zones: readonly string[]; onAdd: BusinessActions["addUnit"] }) {
  const [companyId, setCompanyId] = useState(companies[0].id);
  const company = companies.find((c) => c.id === companyId) ?? companies[0];
  const kinds = unitKindsFor(company);
  const [kind, setKind] = useState(NodeKindKey.Location);
  const [name, setName] = useState("");
  const [zone, setZone] = useState("");
  const [address, setAddress] = useState("");
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const k = kinds.includes(kind) ? kind : NodeKindKey.Location;
  const tz = zone || company.time_zone;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await onAdd({ legal_entity_id: company.id, kind: k, name, time_zone: tz, address: address.trim() || undefined });
      setName("");
      setAddress("");
      setError(undefined);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit} className="mt-4 grid gap-3 rounded-lg border border-slate-200 p-4 sm:grid-cols-2 dark:border-slate-800">
      <h3 className="font-medium sm:col-span-2">Add an office or location</h3>
      <label className="grid gap-1 text-sm">
        Company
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
        Kind
        <select className={input} value={k} onChange={(e) => setKind(e.target.value as NodeKindKey)}>
          {kinds.map((x) => (
            <option key={x} value={x}>
              {UNIT_LABEL[x]}
            </option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm">
        Name
        <input className={input} value={name} required maxLength={120} onChange={(e) => setName(e.target.value)} />
      </label>
      <label className="grid gap-1 text-sm">
        Time zone
        <select className={input} value={tz} onChange={(e) => setZone(e.target.value)}>
          {zones.map((z) => (
            <option key={z}>{z}</option>
          ))}
        </select>
      </label>
      <label className="grid gap-1 text-sm sm:col-span-2">
        Street address
        <input className={input} value={address} maxLength={300} placeholder="12 Pike St, Seattle, WA 98101" onChange={(e) => setAddress(e.target.value)} />
      </label>
      <div>
        <button type="submit" className={primary} disabled={busy}>
          Add {UNIT_LABEL[k]?.toLowerCase()}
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
