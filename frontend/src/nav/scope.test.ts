import { AccessMode, NodeKindKey, RoleKey, type GrantView, type NodeView } from "../bindings/organization/organization";
import { Principal } from "@icp-sdk/core/principal";
import { rolesAt, scopeOptions } from "./scope";

const node = (id: number, parent: number | undefined, name: string, archived = false): NodeView => ({
  id: BigInt(id),
  parent_id: parent === undefined ? undefined : BigInt(parent),
  name,
  kind: NodeKindKey.Location,
  time_zone: "America/Chicago",
  archived,
});
const grant = (role: RoleKey, nodeId: number): GrantView => ({
  id: 1n,
  principal: Principal.anonymous(),
  role,
  node_id: BigInt(nodeId),
  mode: AccessMode.Operate,
  valid_from_ns: 0n,
});

const nodes = [node(1, undefined, "Org"), node(2, 1, "Company A"), node(3, 2, "Store 1"), node(4, 2, "Store 2"), node(5, 2, "Old", true)];

test("scopes are listed in tree order, archived ones left out", () => {
  expect(scopeOptions(nodes).map((o) => o.label.trim())).toEqual(["Org", "Company A", "Store 1", "Store 2"]);
});

test("roles follow the scope", () => {
  const grants = [grant(RoleKey.Staff, 3), grant(RoleKey.LocationManager, 4)];
  expect(rolesAt(grants, nodes, 3n)).toEqual([RoleKey.Staff]);
  expect(rolesAt(grants, nodes, 4n)).toEqual([RoleKey.LocationManager]);
  expect(rolesAt(grants, nodes, 2n).sort()).toEqual([RoleKey.LocationManager, RoleKey.Staff].sort());
  expect(rolesAt([grant(RoleKey.Owner, 1)], nodes, 3n)).toEqual([RoleKey.Owner]);
});
