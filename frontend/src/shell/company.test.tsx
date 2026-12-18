import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { NodeKindKey, type NodeView } from "../bindings/organization/organization";
import { busiestCompany, chooseCompany, companyAt, CompanyAsk, COMPANY_KEY, startPlace, underScope, useCompany } from "./company";
import { ScopeProvider, SetScopeProvider } from "./Shell";

vi.mock("../auth/auth", () => ({ useAuth: () => ({ api: undefined, principal: undefined }) }));

const node = (id: bigint, kind: NodeKindKey, name: string, legal_entity_id?: bigint, parent_id?: bigint): NodeView => ({
  id,
  kind,
  name,
  legal_entity_id,
  parent_id,
  time_zone: "America/New_York",
  archived: false,
});
const ORG = node(1n, NodeKindKey.Organization, "Lotus Group");
const NAIL = node(2n, NodeKindKey.LegalEntity, "Quiet Nails LLC", undefined, 1n);
const LOTUS = node(3n, NodeKindKey.LegalEntity, "Lotus Petal LLC", undefined, 1n);
const SHOP = node(4n, NodeKindKey.Location, "Lotus Petal Main St", 3n, 3n);
const NODES = [ORG, NAIL, LOTUS, SHOP];

afterEach(() => localStorage.clear());

describe("which company a money screen shows", () => {
  it("follows the top bar when it is on a company or a place inside one", () => {
    expect(companyAt(NODES, LOTUS.id)).toBe(LOTUS.id);
    expect(companyAt(NODES, SHOP.id)).toBe(LOTUS.id);
    expect(companyAt(NODES, ORG.id)).toBeUndefined();
  });

  it("prefers the top bar, then the last pick, then the busiest, then the first", () => {
    const cos = [NAIL, LOTUS];
    expect(chooseCompany(cos, LOTUS.id, NAIL.id, NAIL.id)).toBe(LOTUS.id);
    expect(chooseCompany(cos, undefined, LOTUS.id, NAIL.id)).toBe(LOTUS.id);
    expect(chooseCompany(cos, undefined, undefined, LOTUS.id)).toBe(LOTUS.id);
    expect(chooseCompany(cos, undefined, undefined, undefined)).toBe(NAIL.id);
  });

  it("skips a remembered company the person can no longer see", () => {
    expect(chooseCompany([NAIL, LOTUS], undefined, 99n, LOTUS.id)).toBe(LOTUS.id);
  });

  it("calls the company with the most sales this month the busiest, and none when nothing sold", () => {
    const places = [
      { company_id: NAIL.id, revenue_cents: 0n },
      { company_id: LOTUS.id, revenue_cents: 120_000n },
      { company_id: LOTUS.id, revenue_cents: 30_000n },
    ];
    expect(busiestCompany(places)).toBe(LOTUS.id);
    expect(busiestCompany([{ company_id: NAIL.id, revenue_cents: 0n }])).toBeUndefined();
  });
});

function Probe() {
  const pick = useCompany(NODES);
  return (
    <>
      <CompanyAsk pick={pick} />
      <output>{pick.company?.toString()}</output>
    </>
  );
}

function wrap(scope: bigint, setScope: (id: bigint) => void, ui: ReactNode) {
  return (
    <QueryClientProvider client={new QueryClient()}>
      <ScopeProvider value={scope}>
        <SetScopeProvider value={setScope}>{ui}</SetScopeProvider>
      </ScopeProvider>
    </QueryClientProvider>
  );
}

describe("the inline company question", () => {
  it("is not shown when the top bar is on a company", () => {
    render(wrap(LOTUS.id, vi.fn(), <Probe />));
    expect(screen.queryByRole("combobox")).toBeNull();
    expect(screen.getByRole("status").textContent).toBe("3");
  });

  it("asks once on the whole organization, remembers the answer and moves the top bar", () => {
    const setScope = vi.fn();
    render(wrap(ORG.id, setScope, <Probe />));
    fireEvent.change(screen.getByRole("combobox", { name: "Company" }), { target: { value: "3" } });
    expect(setScope).toHaveBeenCalledWith(LOTUS.id);
    expect(localStorage.getItem(COMPANY_KEY)).toBe("3");
  });

  it("opens on the remembered company on the whole organization", () => {
    localStorage.setItem(COMPANY_KEY, "3");
    render(wrap(ORG.id, vi.fn(), <Probe />));
    expect(screen.getByRole("status").textContent).toBe("3");
  });
});

// #743: page place pickers start on the top bar, and never on an empty holding company.
describe("where a page's own place picker starts", () => {
  const OFFICE = node(5n, NodeKindKey.Location, "Quiet Nails Elm St", 2n, 2n);
  const ALL = [...NODES, OFFICE];
  const places = ALL.filter((n) => n.kind !== NodeKindKey.Organization);

  it("starts on the top bar's place, or the first location in the top bar's company", () => {
    expect(startPlace(places, ALL, SHOP.id, LOTUS.id)).toBe(SHOP.id);
    expect(startPlace(places, ALL, LOTUS.id, LOTUS.id)).toBe(SHOP.id);
    expect(startPlace(places, ALL, NAIL.id, NAIL.id)).toBe(OFFICE.id);
    // A list of companies only: the company itself.
    expect(startPlace([NAIL, LOTUS], ALL, LOTUS.id, LOTUS.id)).toBe(LOTUS.id);
    expect(startPlace(places, ALL, ORG.id, undefined)).toBe(NAIL.id);
  });

  it("on the whole organization, a company with places comes before an empty one", () => {
    render(wrap(ORG.id, vi.fn(), <Probe />));
    expect(screen.getByRole("status").textContent).toBe("3");
  });

  it("knows which places sit under the top bar", () => {
    expect(underScope(ALL, ORG.id, OFFICE.id)).toBe(true);
    expect(underScope(ALL, undefined, OFFICE.id)).toBe(true);
    expect(underScope(ALL, LOTUS.id, SHOP.id)).toBe(true);
    expect(underScope(ALL, LOTUS.id, OFFICE.id)).toBe(false);
    expect(underScope(ALL, SHOP.id, SHOP.id)).toBe(true);
  });
});
