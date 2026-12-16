import { RoleKey } from "../bindings/organization/organization";
import { SETTINGS_SUBS, desktopMenu, homePath, isStaffOnly, menuGroups, moreGroups, moreMenu, phoneBar } from "./menus";

const labels = (items: { label: string }[]) => items.map((i) => i.label);

describe("role-shaped menus (decision 0016)", () => {
  test("staff get the self-service bottom bar", () => {
    expect(labels(phoneBar([RoleKey.Staff]))).toEqual(["Today", "Time", "Expenses", "Ask", "Me"]);
    expect(labels(desktopMenu([RoleKey.Staff]))).toEqual(["Today", "Time", "Expenses", "Ask", "Me"]);
    expect(homePath([RoleKey.Staff])).toBe("/today");
  });

  test("the owner's desktop menu, with Booking hidden until Release 2", () => {
    expect(labels(desktopMenu([RoleKey.Owner]))).toEqual(["Home", "Insights", "Locations", "Sales", "Tasks", "Reports", "Admin"]);
    expect(labels(desktopMenu([RoleKey.Owner], 2))).toContain("Booking");
  });

  test("owners and managers get Home, Tasks, Ask, Reports, More on a phone", () => {
    for (const r of [RoleKey.Owner, RoleKey.Admin, RoleKey.LocationManager, RoleKey.Accountant]) {
      expect(labels(phoneBar([r]))).toEqual(["Home", "Tasks", "Ask", "Reports", "More"]);
    }
  });

  test("the accountant adds Bank, Books, and Bills and invoices", () => {
    expect(labels(desktopMenu([RoleKey.Accountant]))).toEqual(["Home", "Bank", "Books", "Bills and invoices", "Tasks", "Reports"]);
    expect(labels(desktopMenu([RoleKey.Owner, RoleKey.Accountant]))).toEqual(["Home", "Insights", "Locations", "Sales", "Bank", "Books", "Bills and invoices", "Tasks", "Reports", "Admin"]);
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

describe("grouped menus (#386, decision 0044, board 43)", () => {
  const shape = (groups: ReturnType<typeof menuGroups>) => groups.map((g) => (g.children.length ? `${g.id}(${g.children.map((c) => c.id).join(",")})` : g.id));

  test("the owner sees every group", () => {
    expect(shape(menuGroups([RoleKey.Owner]))).toEqual([
      "home",
      "tasks",
      "insights(overview,dashboards,oversight,map)",
      "plans",
      "sales",
      "people(team,time,payroll)",
      "money(bank,bills,books)",
      "reports",
      "admin(setup,integrations,operations,audit)",
    ]);
  });

  test("a location manager gets People without Payroll and no Money", () => {
    expect(shape(menuGroups([RoleKey.LocationManager]))).toEqual(["home", "tasks", "insights(overview,dashboards,oversight,map)", "plans", "sales", "people(team,time)", "reports", "admin"]);
  });

  test("HR adds Payroll; a finance controller adds Money and the audit trail", () => {
    expect(
      menuGroups([RoleKey.HrManager])
        .find((g) => g.id === "people")
        ?.children.map((c) => c.id),
    ).toEqual(["team", "time", "payroll"]);
    const fc = menuGroups([RoleKey.FinanceController]);
    expect(fc.find((g) => g.id === "money")?.children.map((c) => c.id)).toEqual(["bank", "bills", "books"]);
    expect(fc.find((g) => g.id === "admin")?.children.map((c) => c.id)).toEqual(["audit"]);
  });

  test("the accountant gets Home, Tasks, Money and Reports", () => {
    expect(shape(menuGroups([RoleKey.Accountant]))).toEqual(["home", "tasks", "money(bank,bills,books)", "reports"]);
  });

  test("the CPA's Money is Books only, and the group link opens it", () => {
    const money = menuGroups([RoleKey.Cpa]).find((g) => g.id === "money")!;
    expect(money.children.map((c) => c.id)).toEqual(["books"]);
    expect(money.path).toBe("/books");
  });

  test("staff keep their five screens", () => {
    expect(shape(menuGroups([RoleKey.Staff]))).toEqual(["today", "time", "expenses", "ask", "me"]);
  });

  test("a manager who clocks in finds Time under People, not twice", () => {
    const groups = menuGroups([RoleKey.Staff, RoleKey.LocationManager]);
    expect(groups.map((g) => g.id)).not.toContain("time");
    expect(groups.map((g) => g.id)).toEqual(expect.arrayContaining(["expenses", "ask", "me"]));
  });

  test("every sub-item points at a real screen, so old links keep working", () => {
    const paths = new Set(menuGroups([RoleKey.Owner]).flatMap((g) => [g.path, ...g.children.map((c) => c.path)]));
    expect(paths).toEqual(
      new Set([
        "/home",
        "/tasks",
        "/insights",
        "/dashboards",
        "/oversight",
        "/locations",
        "/plans",
        "/sales",
        "/admin/people",
        "/time",
        "/admin/payroll",
        "/bank",
        "/bills",
        "/books",
        "/reports",
        "/admin",
        "/admin/business",
        "/admin/integrations",
        "/admin/operations",
        "/admin/audit",
      ]),
    );
  });

  test("More on a phone lists the groups that aren't on the bar", () => {
    expect(moreGroups([RoleKey.Owner]).map((g) => g.id)).toEqual(["insights", "plans", "sales", "people", "money", "admin"]);
  });
});

test("an owner's menu leaves out Operations but keeps Integrations while there is an Admin (0051, 0066)", () => {
  const admin = menuGroups([RoleKey.Owner], undefined, SETTINGS_SUBS).find((g) => g.id === "admin");
  expect(admin?.children.map((c) => c.id)).toEqual(["setup", "integrations", "audit"]);
});
