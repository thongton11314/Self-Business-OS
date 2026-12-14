import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { HealthKey, NodeKindKey, type ComparisonView, type GroupView, type NodeView } from "../bindings/organization/organization";
import { CompareTable, GroupTree, share, treeLines, vsBudget, type GroupActions } from "./OversightPage";

const row = (id: bigint, name: string, sales: bigint, budget: bigint | undefined, health = HealthKey.Green) => ({
  unit_id: id,
  name,
  company_id: 1n,
  company_name: "Bloom Spa LLC",
  sales_cents: sales,
  budget_sales_cents: budget,
  expense_cents: (sales * 70n) / 100n,
  labor_cents: (sales * 40n) / 100n,
  cash_cents: 1_000_000n,
  health,
  reason: health === HealthKey.Green ? undefined : "Margin is under its budget",
  open_items: 1n,
});

const north: ComparisonView = {
  group_id: 7n,
  name: "Region North",
  period: 202712,
  companies: 1,
  rows: [row(1n, "Bellevue", 3_840_000n, 3_728_000n), row(2n, "Redmond", 1_410_000n, 1_602_000n, HealthKey.Amber), row(3n, "Westside", 2_270_000n, undefined)],
  overseers: [{ principal: "lan", name: "Lan Pham", role: "Region manager" }],
  needs_look: "Redmond: Margin is under its budget.",
};

test("shares and budget gaps read as whole percents", () => {
  expect(share(40n, 100n)).toBe("40%");
  expect(share(1n, 0n)).toBe("–");
  expect(vsBudget(3_840_000n, 3_728_000n)).toBe("+3%");
  expect(vsBudget(1_410_000n, 1_602_000n)).toBe("−12%");
  expect(vsBudget(100n, undefined)).toBe("–");
});

test("Compare lists a region's three locations and their total", () => {
  render(<CompareTable data={north} />);
  expect(screen.getByRole("heading", { name: /Region North · December so far/ })).toBeInTheDocument();
  expect(screen.getByText("3 locations, 1 company")).toBeInTheDocument();
  const rows = screen.getAllByRole("row");
  expect(rows).toHaveLength(5); // header, three locations, total
  expect(within(rows[1]).getByText("Bellevue")).toBeInTheDocument();
  expect(within(rows[2]).getByText("−12%")).toBeInTheDocument();
  expect(within(rows[2]).getByText("Watch")).toBeInTheDocument();
  const total = rows[4];
  expect(within(total).getByText("Total")).toBeInTheDocument();
  expect(within(total).getByText("$75,200")).toBeInTheDocument();
  // Budget total covers only the locations that have a budget: 52,500 vs 53,300 is −1.5%.
  expect(within(total).getByText("−2%")).toBeInTheDocument();
  expect(within(total).getByText("30%")).toBeInTheDocument();
  expect(screen.getByText("Lan Pham, Region manager")).toBeInTheDocument();
  expect(screen.getByText(/never posts, pays or approves pay/)).toBeInTheDocument();
  expect(screen.getByText("Redmond: Margin is under its budget.")).toBeInTheDocument();
});

const groups: GroupView[] = [
  { id: 7n, kind: NodeKindKey.Region, name: "Region North", parent_group_id: undefined, unit_ids: BigUint64Array.from([3n]), can_compare: true },
  { id: 8n, kind: NodeKindKey.District, name: "District East", parent_group_id: 7n, unit_ids: BigUint64Array.from([1n, 2n]), can_compare: true },
  { id: 9n, kind: NodeKindKey.Region, name: "Region South", parent_group_id: undefined, unit_ids: BigUint64Array.from([]), can_compare: true },
];
const place = (id: bigint, name: string): NodeView =>
  ({ id, name, kind: NodeKindKey.Location, parent_id: 2n, legal_entity_id: 2n, time_zone: "UTC", archived: false, entity: undefined, address: undefined }) as unknown as NodeView;
const nodes = [place(1n, "Bellevue"), place(2n, "Redmond"), place(3n, "Westside")];

test("the tree nests districts under regions and locations under their group", () => {
  const lines = treeLines(groups, new Map(nodes.map((n) => [n.id, n.name])));
  expect(lines.map((l) => `${l.depth}:${l.name}`)).toEqual(["0:Region North", "1:District East", "2:Bellevue", "2:Redmond", "1:Westside", "0:Region South"]);
});

test("owners add a district under a region, move a location and remove an empty region", async () => {
  const actions: GroupActions = { create: vi.fn(async () => {}), move: vi.fn(async () => {}), remove: vi.fn(async () => {}) };
  render(<GroupTree groups={groups} nodes={nodes} manages actions={actions} />);
  fireEvent.change(screen.getByLabelText("Add a"), { target: { value: NodeKindKey.District } });
  fireEvent.change(screen.getByLabelText("named"), { target: { value: "District West" } });
  fireEvent.change(screen.getByLabelText("under"), { target: { value: "7" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => expect(actions.create).toHaveBeenCalledWith(NodeKindKey.District, "District West", 7n));
  fireEvent.change(screen.getByLabelText("Group for Westside"), { target: { value: "8" } });
  await waitFor(() => expect(actions.move).toHaveBeenCalledWith(3n, 8n));
  // Only the empty region offers removal.
  expect(screen.queryByRole("button", { name: "Remove Region North" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Remove Region South" }));
  await waitFor(() => expect(actions.remove).toHaveBeenCalledWith(9n));
});

test("others see the tree but can't change it", () => {
  const actions: GroupActions = { create: vi.fn(), move: vi.fn(), remove: vi.fn() };
  render(<GroupTree groups={groups} nodes={nodes} manages={false} actions={actions} />);
  expect(screen.getByText("District East")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Add" })).toBeNull();
  expect(screen.queryByLabelText("Group for Westside")).toBeNull();
});
