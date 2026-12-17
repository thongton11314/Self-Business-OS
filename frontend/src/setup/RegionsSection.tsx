// Settings › Business setup › Regions and districts (#315, decision 0035; moved
// here from Insights › Compare locations in #703, decision 0097). Regions and
// districts group locations across companies for oversight and reports; they
// hold no money. Oversee access on a group reads and reviews its locations but
// never posts, pays or approves pay. The canister decides who may change them.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey, type GroupView, type NodeView } from "../bindings/organization/organization";
import { input, primary } from "../books/style";
import { useT, type MessageKey } from "../i18n";

/** Loads the groups and wires the editor to the canister. */
export function RegionsSection({ nodes, manages }: { nodes: NodeView[]; manages: boolean }) {
  const { api, principal } = useAuth();
  const qc = useQueryClient();
  const groups = useQuery({ queryKey: ["groups", principal], enabled: !!api, queryFn: async () => ok(await api!.groups()), retry: false });
  const changed = () => {
    void qc.invalidateQueries({ queryKey: ["groups"] });
    void qc.invalidateQueries({ queryKey: ["nodes"] });
  };
  const create = useMutation({ mutationFn: async (a: { kind: NodeKindKey; name: string; parent: bigint | null }) => ok(await api!.create_group(a.kind, a.name, a.parent)), onSuccess: changed });
  const move = useMutation({ mutationFn: async (a: { unit: bigint; group: bigint | null }) => ok(await api!.set_group_member(a.unit, a.group)), onSuccess: changed });
  const remove = useMutation({ mutationFn: async (g: bigint) => ok(await api!.remove_group(g)), onSuccess: changed });
  // Someone who can't read groups (no oversee or operate on the organization) doesn't see the card.
  if (groups.error) return null;
  const actions: GroupActions = {
    create: (kind, name, parent) => create.mutateAsync({ kind, name, parent }),
    move: (unit, g) => move.mutateAsync({ unit, group: g }),
    remove: (g) => remove.mutateAsync(g),
  };
  return (
    <div id="regions" className="mt-10 max-w-4xl">
      <GroupTree groups={groups.data ?? []} nodes={nodes} manages={manages} actions={actions} />
    </div>
  );
}

type TreeLine = { id: bigint; kind: NodeKindKey; name: string; depth: number };

/** Regions, their districts and their locations, in order, for the tree card. */
export function treeLines(groups: GroupView[], places: Map<bigint, string>): TreeLine[] {
  const out: TreeLine[] = [];
  const add = (g: GroupView, depth: number) => {
    out.push({ id: g.id, kind: g.kind, name: g.name, depth });
    for (const d of groups.filter((x) => x.parent_group_id === g.id)) add(d, depth + 1);
    for (const u of g.unit_ids) out.push({ id: u, kind: NodeKindKey.Location, name: places.get(u) ?? `#${u}`, depth: depth + 1 });
  };
  for (const g of groups.filter((x) => x.parent_group_id === undefined || !groups.some((p) => p.id === x.parent_group_id))) add(g, 0);
  return out;
}

const KIND: Partial<Record<NodeKindKey, MessageKey>> = {
  [NodeKindKey.Region]: "ov.kindRegion",
  [NodeKindKey.District]: "ov.kindDistrict",
  [NodeKindKey.Location]: "ov.kindLocation",
};

export type GroupActions = {
  create: (kind: NodeKindKey, name: string, parent: bigint | null) => Promise<unknown>;
  move: (unit: bigint, group: bigint | null) => Promise<unknown>;
  remove: (group: bigint) => Promise<unknown>;
};

/** The tree card; owners and admins also add groups and move locations here. */
export function GroupTree({ groups, nodes, manages, actions }: { groups: GroupView[]; nodes: NodeView[]; manages: boolean; actions: GroupActions }) {
  const { t } = useT();
  const locations = nodes.filter((n) => n.kind === NodeKindKey.Location && !n.archived);
  const places = new Map(locations.map((n) => [n.id, n.name]));
  const lines = treeLines(groups, places);
  const groupOf = new Map<bigint, bigint>();
  for (const g of groups) for (const u of g.unit_ids) groupOf.set(u, g.id);
  const regions = groups.filter((g) => g.kind === NodeKindKey.Region);
  const [kind, setKind] = useState<NodeKindKey>(NodeKindKey.Region);
  const [name, setName] = useState("");
  const [parent, setParent] = useState("");
  const [error, setError] = useState("");
  const run = (p: Promise<unknown>, after?: () => void) =>
    p.then(
      () => {
        setError("");
        after?.();
      },
      (e: unknown) => setError(e instanceof Error ? e.message : String(e)),
    );
  return (
    <section aria-label={t("ov.tree")} className="space-y-2 rounded-xl border border-slate-200 p-4 dark:border-slate-700">
      <h2 className="text-base font-semibold">{t("ov.tree")}</h2>
      {lines.length === 0 ? <p className="text-sm text-slate-600 dark:text-slate-400">{t("ov.noGroups")}</p> : null}
      <ul className="space-y-0.5">
        {lines.map((l) => (
          <li
            key={`${l.kind}-${l.id}`}
            className="flex items-center gap-2 rounded-md px-2 py-1 text-sm"
            style={{ paddingLeft: `${8 + l.depth * 18}px` }}
          >
            <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[11px] font-bold text-slate-700 dark:bg-slate-800 dark:text-slate-300">{KIND[l.kind] ? t(KIND[l.kind]!) : ""}</span>
            <span>{l.name}</span>
            {manages && l.kind !== NodeKindKey.Location && !groups.some((g) => g.parent_group_id === l.id) && !groups.find((g) => g.id === l.id)?.unit_ids.length ? (
              <button type="button" className="ml-auto text-xs underline" onClick={() => void run(actions.remove(l.id))}>
                {t("ov.remove", { name: l.name })}
              </button>
            ) : null}
          </li>
        ))}
      </ul>
      <p className="text-xs text-slate-600 dark:text-slate-400">{t("ov.treeNote")}</p>
      {manages ? (
        <>
          <form
            className="flex flex-wrap items-end gap-2 border-t border-slate-200 pt-3 dark:border-slate-700"
            onSubmit={(e) => {
              e.preventDefault();
              void run(actions.create(kind, name, kind === NodeKindKey.District && parent ? BigInt(parent) : null), () => setName(""));
            }}
          >
            <label className="text-sm">
              {t("ov.addKind")}
              <select className={`${input} ml-1`} value={kind} onChange={(e) => setKind(e.target.value as NodeKindKey)}>
                <option value={NodeKindKey.Region}>{t("ov.kindRegion")}</option>
                <option value={NodeKindKey.District}>{t("ov.kindDistrict")}</option>
              </select>
            </label>
            <label className="text-sm">
              {t("ov.name")}
              <input className={`${input} ml-1 w-40`} value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            {kind === NodeKindKey.District ? (
              <label className="text-sm">
                {t("ov.underRegion")}
                <select className={`${input} ml-1`} value={parent} onChange={(e) => setParent(e.target.value)}>
                  <option value="">{t("ov.noRegion")}</option>
                  {regions.map((r) => (
                    <option key={String(r.id)} value={String(r.id)}>
                      {r.name}
                    </option>
                  ))}
                </select>
              </label>
            ) : null}
            <button type="submit" className={primary} disabled={!name.trim()}>
              {t("ov.add")}
            </button>
          </form>
          {groups.length && locations.length ? (
            <div className="space-y-1 border-t border-slate-200 pt-3 dark:border-slate-700">
              <h3 className="text-sm font-semibold">{t("ov.placeLocations")}</h3>
              {locations.map((n) => (
                <label key={String(n.id)} className="flex items-center justify-between gap-2 text-sm">
                  {n.name}
                  <select
                    className={input}
                    value={String(groupOf.get(n.id) ?? "")}
                    aria-label={t("ov.groupFor", { name: n.name })}
                    onChange={(e) => void run(actions.move(n.id, e.target.value ? BigInt(e.target.value) : null))}
                  >
                    <option value="">{t("ov.noGroup")}</option>
                    {groups.map((g) => (
                      <option key={String(g.id)} value={String(g.id)}>
                        {g.name}
                      </option>
                    ))}
                  </select>
                </label>
              ))}
              <p className="text-xs text-slate-600 dark:text-slate-400">{t("ov.moveNote")}</p>
            </div>
          ) : null}
        </>
      ) : null}
      {error ? (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      ) : null}
    </section>
  );
}
