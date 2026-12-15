import { RoleKey } from "../bindings/organization/enums";
import { translate } from "../i18n";
import { addressOf, canOpen, MAX_RECENT, recentOf, recordVisit, titleOf, toggled } from "./pins";

const t = (k: Parameters<typeof translate>[1]) => translate("en", k);

beforeEach(() => localStorage.clear());

test("screens are named by the menus, with the tab", () => {
  expect(titleOf("/bank?tab=inbox", [RoleKey.Owner], t)).toBe("Bank · Inbox");
  expect(titleOf("/admin/payroll", [RoleKey.Owner], t)).toBe("Payroll");
  expect(titleOf("/time?tab=time-off", [RoleKey.Staff], t)).toBe("Time · Time off");
  expect(titleOf("/bank", [RoleKey.Staff], t)).toBeUndefined();
  expect(addressOf("/bank", "?tab=inbox&id=4")).toBe("/bank?tab=inbox");
});

test("a screen someone can no longer open is hidden", () => {
  expect(canOpen("/bank?tab=inbox", [RoleKey.Owner])).toBe(true);
  expect(canOpen("/bank?tab=inbox", [RoleKey.Staff])).toBe(false);
  expect(canOpen("/admin/audit", [RoleKey.Accountant])).toBe(false);
  expect(canOpen("/books", [RoleKey.Cpa])).toBe(true);
  expect(canOpen("/bankrupt", [RoleKey.Owner])).toBe(false);
});

test("recent screens are per person, newest first, without repeats, capped", () => {
  for (let i = 0; i < MAX_RECENT + 2; i++) recordVisit("ann", { path: `/p${i}`, title: `P${i}` });
  recordVisit("ann", { path: "/p3", title: "P3" });
  recordVisit("ann", { path: "/home", title: "Home" });
  const r = recentOf("ann");
  expect(r).toHaveLength(MAX_RECENT);
  expect(r[0].path).toBe("/p3");
  expect(r.filter((p) => p.path === "/p3")).toHaveLength(1);
  expect(recentOf("bao")).toEqual([]);
  localStorage.setItem("bos.recent", "not json");
  expect(recentOf("ann")).toEqual([]);
});

test("pinning twice unpins", () => {
  const a = { path: "/bank", title: "Bank" };
  expect(toggled([], a)).toEqual([a]);
  expect(toggled([a], a)).toEqual([]);
});
