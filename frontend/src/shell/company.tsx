// One company picker (#578, decision 0074): the top bar's scope says which
// company the money screens show. When the top bar is on the whole
// organization, a screen that needs one company asks once inline, and that
// answer moves the top bar to the company.
import { useQuery } from "@tanstack/react-query";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { NodeKindKey } from "../bindings/organization/enums";
import type { NodeView } from "../bindings/organization/organization";
import { input } from "../books/style";
import { pathToRoot } from "../nav/scope";
import { useScope, useSetScope } from "./Shell";
import { useT } from "../i18n";

/** The last company picked on this device: an id only, nothing personal. */
export const COMPANY_KEY = "bos.company";

/** Companies the person can see, not archived. */
export function companiesOf(nodes: readonly NodeView[]): NodeView[] {
  return nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
}

/** The company a scope sits in: itself when it is a company, its company when it is a place inside one. */
export function companyAt(nodes: readonly NodeView[], scope: bigint | undefined): bigint | undefined {
  const at = nodes.find((n) => n.id === scope);
  return at?.kind === NodeKindKey.LegalEntity ? at.id : at?.legal_entity_id;
}

/** The company with the most sales this month, if any place sold anything (#567). */
export function busiestCompany(places: readonly { company_id: bigint; revenue_cents: bigint }[]): bigint | undefined {
  const sums = new Map<bigint, bigint>();
  for (const p of places) if (p.revenue_cents > 0n) sums.set(p.company_id, (sums.get(p.company_id) ?? 0n) + p.revenue_cents);
  let best: bigint | undefined;
  for (const [id, cents] of sums) if (best === undefined || cents > sums.get(best)!) best = id;
  return best;
}

/**
 * Which company to show: the top bar's company, else the one last picked on
 * this device, else the busiest, else the first. A remembered or busiest
 * company the person can no longer see is skipped.
 */
export function chooseCompany(companies: readonly NodeView[], fromScope?: bigint, remembered?: bigint, busiest?: bigint): bigint | undefined {
  const has = (id?: bigint) => id !== undefined && companies.some((c) => c.id === id);
  if (has(fromScope)) return fromScope;
  if (has(remembered)) return remembered;
  if (has(busiest)) return busiest;
  return companies[0]?.id;
}

/** A company with a location or office under it; a holding company with none is empty (#743). */
function hasPlaces(nodes: readonly NodeView[], company: bigint): boolean {
  return nodes.some((n) => !n.archived && n.id !== company && n.legal_entity_id === company && n.kind !== NodeKindKey.LegalEntity);
}

/** Whether a place sits under the top bar's scope; the whole organization holds everything. */
export function underScope(nodes: readonly NodeView[], scope: bigint | undefined, place: bigint): boolean {
  const at = nodes.find((n) => n.id === scope);
  if (!at || at.kind === NodeKindKey.Organization) return true;
  return pathToRoot(nodes, place).includes(at.id);
}

/**
 * Where a page's own place picker starts (#743): the top-bar place when the
 * list has it, else the first place in the company the money screens show (a
 * location before the company itself), else the first in the list.
 */
export function startPlace(places: readonly NodeView[], nodes: readonly NodeView[], scope: bigint | undefined, company: bigint | undefined): bigint | undefined {
  const atScope = places.find((p) => p.id === scope);
  if (atScope && atScope.kind !== NodeKindKey.LegalEntity) return atScope.id;
  const inCompany = places.filter((p) => companyAt(nodes, p.id) === company);
  return (inCompany.find((p) => p.kind !== NodeKindKey.LegalEntity) ?? inCompany[0] ?? places[0])?.id;
}

function readRemembered(): bigint | undefined {
  try {
    const v = localStorage.getItem(COMPANY_KEY);
    return v && /^\d+$/.test(v) ? BigInt(v) : undefined;
  } catch {
    return undefined;
  }
}

/** The company a money screen works on, and whether it should ask (top bar on the whole organization). */
export function useCompany(nodes: readonly NodeView[]) {
  const { api, principal } = useAuth();
  const scope = useScope();
  const setScope = useSetScope();
  const companies = companiesOf(nodes);
  const fromScope = companyAt(nodes, scope);
  const inScope = fromScope !== undefined && companies.some((c) => c.id === fromScope);
  const remembered = readRemembered();
  const knowsOne = inScope || (remembered !== undefined && companies.some((c) => c.id === remembered));
  // Only when nothing else says which company: the same cached call Home makes.
  const home = useQuery({
    queryKey: ["home", principal],
    enabled: !!api && !knowsOne && companies.length > 1,
    queryFn: async () => ok(await api!.home_view()),
    retry: false,
  });
  // Last resort, the first company with places: never an empty holding company (#743).
  const ordered = [...companies.filter((c) => hasPlaces(nodes, c.id)), ...companies.filter((c) => !hasPlaces(nodes, c.id))];
  const company = chooseCompany(ordered, fromScope, remembered, busiestCompany(home.data?.places ?? []));
  return {
    company,
    companies,
    /** The top bar is on the organization and there is more than one company. */
    ask: !inScope && companies.length > 1,
    choose: (id: bigint) => {
      try {
        localStorage.setItem(COMPANY_KEY, id.toString());
      } catch {
        // Private windows may refuse storage; the top bar still moves.
      }
      setScope(id);
    },
  };
}

/** The start of a page's own place picker, from the top bar (#743). */
export function useStartPlace(places: readonly NodeView[], nodes: readonly NodeView[]): bigint | undefined {
  const scope = useScope();
  const { company } = useCompany(nodes);
  return startPlace(places, nodes, scope, company);
}

/** The inline question shown only while the top bar is on the whole organization. */
export function CompanyAsk({ pick, onPick }: { pick: ReturnType<typeof useCompany>; onPick?: () => void }) {
  const { t } = useT();
  if (!pick.ask) return null;
  return (
    <label className="flex items-center gap-2 text-sm">
      {t("company.which")}
      <select
        className={input}
        value={pick.company?.toString() ?? ""}
        onChange={(e) => {
          pick.choose(BigInt(e.target.value));
          onPick?.();
        }}
      >
        {pick.companies.map((c) => (
          <option key={c.id.toString()} value={c.id.toString()}>
            {c.name}
          </option>
        ))}
      </select>
    </label>
  );
}
