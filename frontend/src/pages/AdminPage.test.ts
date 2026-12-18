import { settingsHiddenFor } from "../shell/data";
import { AccessMode, NodeKindKey, RoleKey } from "../bindings/organization/organization";
import { Principal } from "@icp-sdk/core/principal";
import { assignableAt, assignableRoles, modesFor } from "../nav/roles";
import { dollars, settingsTabs, endOfDayNs, groupGrants, parseDollars, staffAboveAPlace } from "./AdminPage";
import { namesByPrincipal, shortId } from "../people/names";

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
  // A Global Admin gives Global Admin too, never Owner (0051, 0088).
  expect(assignableRoles([RoleKey.Admin])).toContain(RoleKey.Admin);
  expect(assignableRoles([RoleKey.Admin])).not.toContain(RoleKey.Owner);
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
  // Staff only at an office or location, so they see only their own place (#673).
  expect(fitsPlace(RoleKey.Staff, NodeKindKey.Location)).toBe(true);
  expect(fitsPlace(RoleKey.Staff, NodeKindKey.HeadOffice)).toBe(true);
  expect(fitsPlace(RoleKey.Staff, NodeKindKey.LegalEntity)).toBe(false);
  expect(fitsPlace(RoleKey.Staff, NodeKindKey.Organization)).toBe(false);
});

test("an owner doesn't see Roles, Security or App health while there is a Global Admin, but keeps Connections (0088, 0066, 0102)", () => {
  const ids = settingsTabs([RoleKey.Owner], true).map((tab) => tab.id);
  for (const hidden of ["roles", "security", "operations"]) expect(ids).not.toContain(hidden);
  expect(ids).toContain("integrations");
  expect(ids).toContain("ownership");
  expect(settingsTabs([RoleKey.Admin]).map((tab) => tab.id)).toContain("integrations");
  expect(settingsTabs([RoleKey.Accountant])).toEqual([]);
  expect(settingsHiddenFor([RoleKey.Admin], 1)).toBe(false);
  expect(settingsHiddenFor([RoleKey.Owner], 0)).toBe(false);
  expect(settingsHiddenFor([RoleKey.Owner], 2)).toBe(true);
});

test("Settings tabs follow the roles held, one job each (0102)", () => {
  expect(settingsTabs([RoleKey.Owner]).map((tab) => tab.path)).toEqual([
    "/admin/business",
    "/admin/lists",
    "/admin/access",
    "/admin/owner",
    "/admin/roles",
    "/admin/approvals",
    "/admin/integrations",
    "/admin/ask",
    "/admin/alerts",
    "/admin/security",
    "/admin/operations",
    "/admin/audit",
  ]);
  expect(settingsTabs([RoleKey.Admin])).toEqual(settingsTabs([RoleKey.Owner]));
  expect(settingsTabs([RoleKey.LocationManager]).map((tab) => tab.id)).toEqual(["access"]);
  expect(settingsTabs([RoleKey.FinanceController]).map((tab) => tab.id)).toEqual(["audit"]);
  expect(settingsTabs([RoleKey.HrManager])).toEqual([]);
});

test("one row per person, role, place and dates, Operate first (#366)", () => {
  const p = Principal.anonymous();
  const g = (id: number, mode: AccessMode, role = RoleKey.Owner) => ({ id: BigInt(id), principal: p, role, node_id: 1n, mode, valid_from_ns: 0n });
  const rows = groupGrants([g(1, AccessMode.Oversee), g(2, AccessMode.Operate), g(3, AccessMode.Operate, RoleKey.Staff)]);
  expect(rows.map((r) => r.map((x) => x.id))).toEqual([[2n, 1n], [3n]]);
});

test("Staff given for a whole company is flagged to move to a place (#673)", () => {
  const p = Principal.anonymous();
  const node = (id: number, kind: NodeKindKey) => ({ id: BigInt(id), name: `n${id}`, kind, time_zone: "America/Chicago", archived: false });
  const nodes = [node(1, NodeKindKey.Organization), node(2, NodeKindKey.LegalEntity), node(3, NodeKindKey.Location), node(4, NodeKindKey.HeadOffice)];
  const g = (id: number, at: number, role = RoleKey.Staff) => ({ id: BigInt(id), principal: p, role, node_id: BigInt(at), mode: AccessMode.Operate, valid_from_ns: 0n });
  const flagged = staffAboveAPlace([g(1, 1), g(2, 2), g(3, 3), g(4, 4), g(5, 2, RoleKey.Accountant)], nodes as never);
  expect(flagged.map((x) => x.id)).toEqual([1n, 2n]);
});

test("directory names and emails stand in for sign-in IDs", () => {
  const names = namesByPrincipal([{ principal: "aaaaa-bbbbb-ccc", display_name: "Lan Tran", work_email: "lan@example.com" }, { display_name: "No sign-in yet" }] as never);
  expect(names.get("aaaaa-bbbbb-ccc")).toEqual({ name: "Lan Tran", email: "lan@example.com" });
  expect(names.size).toBe(1);
  expect(shortId("tek7g-2zmny-nzjwg-ansf7-rkxv6-jae")).toBe("tek7g…jae");
});
