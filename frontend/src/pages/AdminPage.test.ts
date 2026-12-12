import { RoleKey } from "../bindings/organization/organization";
import { assignableRoles, modesFor } from "../nav/roles";
import { dollars, endOfDayNs, parseDollars } from "./AdminPage";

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
