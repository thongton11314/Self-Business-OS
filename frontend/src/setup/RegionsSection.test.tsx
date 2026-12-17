import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeKindKey, type GroupView, type NodeView } from "../bindings/organization/organization";
import { GroupTree, treeLines, type GroupActions } from "./RegionsSection";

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
