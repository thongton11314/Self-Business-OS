import { AccessMode, NodeKindKey, RoleKey } from "../bindings/organization/organization";
import { Principal } from "@icp-sdk/core/principal";
import { assignableAt, assignableRoles, modesFor } from "../nav/roles";
import { adminLinks, dollars, endOfDayNs, parseDollars } from "./AdminPage";

test("dollar amounts parse to cents", () => {
  expect(parseDollars("1,250.5")).toBe(125_050n);
  expect(parseDollars("$500")).toBe(50_000n);
  expect(parseDollars("")).toBeUndefined();
  expect(parseDollars("12.345")).toBeNull();
  expect(parseDollars("-3")).toBeNull();
  expect(dollars(undefined)).toBe("No limit");
  expect(dollars(250_000n)).toBe("$2,500.00");
});

test("grants end at the close of the last day", () => {
  const ns = endOfDayNs("2027-01-31");
  const d = new Date(Number(ns / 1_000_000n));
  expect([d.getFullYear(), d.getMonth(), d.getDate(), d.getHours(), d.getMinutes()]).toEqual([2027, 0, 31, 23, 59]);
});

test("delegation and modes mirror the canister", () => {
  expect(assignableRoles([RoleKey.LocationManager])).toEqual([RoleKey.Staff]);
  expect(assignableRoles([RoleKey.Admin])).not.toContain(RoleKey.Admin);
  expect(assignableRoles([RoleKey.Owner])).toContain(RoleKey.Owner);
  expect(assignableRoles([RoleKey.Staff, RoleKey.Accountant])).toEqual([]);
  expect(modesFor(RoleKey.Cpa)).toEqual(["Oversee"]);
  expect(modesFor(RoleKey.Owner)).toEqual(["Operate", "Oversee"]);
});

test("delegation counts only operate grants at the place or above it", () => {
  const n = (id: number, parent?: number) => ({
    id: BigInt(id),
    parent_id: parent === undefined ? undefined : BigInt(parent),
    name: `n${id}`,
    kind: NodeKindKey.LegalEntity,
    time_zone: "America/Chicago",
    archived: false,
  });
  const nodes = [n(1), n(2, 1), n(3, 1)];
  const g = (role: RoleKey, node: number, mode: AccessMode) => ({
    id: 1n,
    principal: Principal.anonymous(),
    role,
    node_id: BigInt(node),
    mode,
    valid_from_ns: 0n,
  });
  // Owner oversee at the organization, Admin operate at Company A (2) only.
  const mine = [g(RoleKey.Owner, 1, AccessMode.Oversee), g(RoleKey.Admin, 2, AccessMode.Operate)];
  expect(assignableAt(mine, nodes, 2n)).toContain(RoleKey.Accountant);
  expect(assignableAt(mine, nodes, 3n)).toEqual([]);
  expect(assignableAt(mine, nodes, 1n)).toEqual([]);
});

test("the owner role fits only the organization and a location manager only a location", async () => {
  const { fitsPlace } = await import("../nav/roles");
  expect(fitsPlace(RoleKey.Owner, NodeKindKey.LegalEntity)).toBe(false);
  expect(fitsPlace(RoleKey.Owner, NodeKindKey.Organization)).toBe(true);
  expect(fitsPlace(RoleKey.LocationManager, NodeKindKey.Organization)).toBe(false);
  expect(fitsPlace(RoleKey.LocationManager, NodeKindKey.Location)).toBe(true);
  expect(fitsPlace(RoleKey.Accountant, NodeKindKey.LegalEntity)).toBe(true);
  // A region or district takes oversee roles only (#315).
  expect(fitsPlace(RoleKey.FinanceController, NodeKindKey.Region)).toBe(true);
  expect(fitsPlace(RoleKey.Cpa, NodeKindKey.District)).toBe(true);
  expect(fitsPlace(RoleKey.Accountant, NodeKindKey.Region)).toBe(false);
  expect(fitsPlace(RoleKey.Owner, NodeKindKey.Region)).toBe(false);
});

test("admin links follow the roles held", () => {
  expect(adminLinks([RoleKey.Owner]).map((l) => l.label)).toEqual([
    "Business setup",
    "Guided setup",
    "Team",
    "Team time",
    "Payroll",
    "Invitations",
    "Roles",
    "Access review",
    "Owner",
    "Integrations",
    "Dashboards",
    "Operations",
    "Audit trail",
  ]);
  expect(adminLinks([RoleKey.Admin]).map((l) => l.to)).toEqual([
    "/admin/business",
    "/setup",
    "/admin/people",
    "/time",
    "/admin/invitations",
    "/admin/roles",
    "/admin/integrations",
    "/admin/dashboards",
    "/admin/operations",
    "/admin/audit",
  ]);
  expect(adminLinks([RoleKey.LocationManager]).map((l) => l.label)).toEqual(["Team", "Team time", "Invitations"]);
  expect(adminLinks([RoleKey.HrManager]).map((l) => l.label)).toEqual(["Team", "Team time", "Payroll"]);
  expect(adminLinks([RoleKey.Accountant])).toEqual([]);
  expect(adminLinks([RoleKey.FinanceController]).map((l) => l.label)).toContain("Audit trail");
});
