import { RoleKey } from "../bindings/organization/organization";
import { desktopMenu, homePath, isStaffOnly, moreMenu, phoneBar } from "./menus";

const labels = (items: { label: string }[]) => items.map((i) => i.label);

describe("role-shaped menus (decision 0016)", () => {
  test("staff get the self-service bottom bar", () => {
    expect(labels(phoneBar([RoleKey.Staff]))).toEqual(["Time", "Expenses", "Ask", "Tasks", "Me"]);
    expect(labels(desktopMenu([RoleKey.Staff]))).toEqual(["Time", "Expenses", "Ask", "Tasks", "Me"]);
    expect(homePath([RoleKey.Staff])).toBe("/time");
  });

  test("the owner's desktop menu, with Booking hidden until Release 2", () => {
    expect(labels(desktopMenu([RoleKey.Owner]))).toEqual([
      "Home",
      "Insights",
      "Locations",
      "Sales",
      "Tasks",
      "Reports",
      "Admin",
    ]);
    expect(labels(desktopMenu([RoleKey.Owner], 2))).toContain("Booking");
  });

  test("owners and managers get Home, Tasks, Ask, Reports, More on a phone", () => {
    for (const r of [RoleKey.Owner, RoleKey.Admin, RoleKey.LocationManager, RoleKey.Accountant]) {
      expect(labels(phoneBar([r]))).toEqual(["Home", "Tasks", "Ask", "Reports", "More"]);
    }
  });

  test("the accountant adds Bank, Books, and Bills and invoices", () => {
    expect(labels(desktopMenu([RoleKey.Accountant]))).toEqual([
      "Home",
      "Bank",
      "Books",
      "Bills and invoices",
      "Tasks",
      "Reports",
    ]);
    expect(labels(desktopMenu([RoleKey.Owner, RoleKey.Accountant]))).toEqual([
      "Home",
      "Insights",
      "Locations",
      "Sales",
      "Bank",
      "Books",
      "Bills and invoices",
      "Tasks",
      "Reports",
      "Admin",
    ]);
  });

  test("the CPA sees books and reports only", () => {
    expect(labels(desktopMenu([RoleKey.Cpa]))).toEqual(["Home", "Books", "Reports"]);
  });

  test("a person with no grant gets no menu", () => {
    expect(desktopMenu([])).toEqual([]);
    expect(phoneBar([])).toEqual([]);
    expect(homePath([])).toBe("/no-access");
    expect(isStaffOnly([])).toBe(false);
  });

  test("More lists what doesn't fit on the phone bar", () => {
    expect(labels(moreMenu([RoleKey.Owner]))).toEqual(["Insights", "Locations", "Sales", "Admin"]);
  });

  test("a manager who also clocks in gets the manager bar, and More lists Me once", () => {
    const roles = [RoleKey.Staff, RoleKey.LocationManager];
    expect(labels(phoneBar(roles))[0]).toBe("Home");
    expect(labels(moreMenu(roles))).not.toContain("Me");
  });
});
