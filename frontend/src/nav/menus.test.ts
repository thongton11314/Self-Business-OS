import { RoleKey } from "../bindings/organization/organization";
import { SETTINGS_SUBS, currentPlace, desktopMenu, homePath, isStaffOnly, menuGroups, moreGroups, moreMenu, phoneBar, sectionHeadings, splitPath } from "./menus";

const labels = (items: { label: string }[]) => items.map((i) => i.label);

describe("role-shaped menus (decision 0016)", () => {
  test("staff get the self-service bottom bar", () => {
    expect(labels(phoneBar([RoleKey.Staff]))).toEqual(["Today", "Time", "Expenses", "Ask", "Me"]);
    expect(labels(desktopMenu([RoleKey.Staff]))).toEqual(["Today", "Time", "Expenses", "Ask", "Me"]);
    expect(homePath([RoleKey.Staff])).toBe("/today");
  });

  test("the owner's desktop menu, with Booking hidden until Release 2", () => {
    expect(labels(desktopMenu([RoleKey.Owner]))).toEqual(["Home", "Insights", "Locations", "Sales", "Needs you", "Reports", "Admin"]);
    expect(labels(desktopMenu([RoleKey.Owner], 2))).toContain("Booking");
  });

  test("managers get Home, Needs you, Ask, Reports, More on a phone; owners get Time in place of Needs you (0078)", () => {
    for (const r of [RoleKey.LocationManager, RoleKey.Accountant]) {
      expect(labels(phoneBar([r]))).toEqual(["Home", "Needs you", "Ask", "Reports", "More"]);
    }
    // A Global Admin gets the owner's phone bar (0088).
    for (const r of [RoleKey.Owner, RoleKey.Admin]) expect(labels(phoneBar([r]))).toEqual(["Home", "Time", "Ask", "Reports", "More"]);
  });

  test("the accountant adds Bank, Books, and Bills and invoices", () => {
    expect(labels(desktopMenu([RoleKey.Accountant]))).toEqual(["Home", "Bank", "Books", "Bills and invoices", "Needs you", "Reports"]);
    expect(labels(desktopMenu([RoleKey.Owner, RoleKey.Accountant]))).toEqual(["Home", "Insights", "Locations", "Sales", "Bank", "Books", "Bills and invoices", "Needs you", "Reports", "Admin"]);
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
    expect(labels(moreMenu([RoleKey.Owner]))).toEqual(["Insights", "Locations", "Sales", "Needs you", "Admin"]);
  });

  test("a manager who also clocks in gets the manager bar, and More lists Me once", () => {
    const roles = [RoleKey.Staff, RoleKey.LocationManager];
    expect(labels(phoneBar(roles))[0]).toBe("Home");
    expect(labels(moreMenu(roles))).not.toContain("Me");
  });
});

describe("menus grouped by the work (0067, board 60)", () => {
  const shape = (groups: ReturnType<typeof menuGroups>) => groups.map((g) => (g.children.length ? `${g.id}(${g.children.map((c) => c.id).join(",")})` : g.id));

  test("the owner sees every group, with Settings last", () => {
    expect(shape(menuGroups([RoleKey.Owner]))).toEqual([
      "home(homeOverview,needsYou)",
      "sales(salesToday,customers,invoices,clients)",
      "expenses(bills,vendors,claims)",
      "bank(inbox,recordMoney,reconcile,bankAccounts)",
      "people(team,joining,items,licenses,documents,changes,training,time,reviews,payroll)",
      "insights(overview,dashboards,oversight,map,plans)",
      "reports",
      "accounting(accountingStart,accountantTools,ownerMoney)",
      "settings(setup,lists,access,ownership,roles,approvals,integrations,askSettings,alerts,security,operations,audit)",
    ]);
  });

  test("Booking joins Sales in Release 2", () => {
    expect(
      menuGroups([RoleKey.Owner], 2)
        .find((g) => g.id === "sales")
        ?.children.map((c) => c.id),
    ).toEqual(["salesToday", "customers", "booking", "invoices", "clients"]);
  });

  test("a location manager gets claims, no Bank, Accounting or Payroll, and can add people (0102)", () => {
    expect(shape(menuGroups([RoleKey.LocationManager]))).toEqual([
      "home(homeOverview,needsYou)",
      "sales(salesToday,customers)",
      "expenses(claims)",
      "people(team,joining,items,licenses,training,time,reviews)",
      "insights(overview,dashboards,oversight,map,plans)",
      "reports",
      "settings(access)",
    ]);
  });

  test("HR adds Payroll; a finance controller adds the money groups and the audit trail", () => {
    expect(
      menuGroups([RoleKey.HrManager])
        .find((g) => g.id === "people")
        ?.children.map((c) => c.id),
    ).toEqual(["team", "joining", "items", "licenses", "documents", "changes", "training", "time", "reviews", "payroll"]);
    const fc = shape(menuGroups([RoleKey.FinanceController]));
    expect(fc).toEqual(expect.arrayContaining(["bank(inbox,recordMoney,reconcile,bankAccounts)", "accounting(accountingStart,accountantTools)", "settings(audit)"]));
  });

  test("a Global Admin gets the owner's menu, money and People and access included (0088, 0102)", () => {
    expect(menuGroups([RoleKey.Admin])).toEqual(menuGroups([RoleKey.Owner]));
    const settings = menuGroups([RoleKey.Admin]).find((g) => g.id === "settings")!;
    expect(settings.children.map((c) => c.id)).toContain("access");
    expect(settings.children).toHaveLength(12);
    expect(settings.path).toBe("/admin");
  });

  test("the accountant gets Sales (invoices), Expenses (bills), Bank, Reports and Accounting", () => {
    expect(shape(menuGroups([RoleKey.Accountant]))).toEqual([
      "home(homeOverview,needsYou)",
      "sales(invoices,clients)",
      "expenses(bills,vendors)",
      "bank(inbox,recordMoney,reconcile,bankAccounts)",
      "reports",
      "accounting(accountingStart,accountantTools)",
    ]);
    // The group link opens its first item.
    expect(menuGroups([RoleKey.Accountant]).find((g) => g.id === "sales")?.path).toBe("/bills?tab=invoices");
  });

  test("the CPA gets Home, Reports and Accounting", () => {
    expect(shape(menuGroups([RoleKey.Cpa]))).toEqual(["home", "reports", "accounting(accountantTools)"]);
  });

  test("staff keep their five screens", () => {
    expect(shape(menuGroups([RoleKey.Staff]))).toEqual(["today", "time", "expenses", "ask", "me"]);
  });

  test("a manager who clocks in finds Time under People, not twice", () => {
    const groups = menuGroups([RoleKey.Staff, RoleKey.LocationManager]);
    expect(groups.map((g) => g.id)).not.toContain("time");
    expect(groups.map((g) => g.id)).toEqual(expect.arrayContaining(["expenses", "ask", "me"]));
  });

  test("every item points at a real screen, so old links keep working", () => {
    const screens = new Set(menuGroups([RoleKey.Owner]).flatMap((g) => [g.path, ...g.children.map((c) => c.path)].map((p) => splitPath(p)[0])));
    expect(screens).toEqual(
      new Set([
        "/home",
        "/home/needs-you",
        "/sales",
        "/bills",
        "/expenses",
        "/bank",
        "/admin/people",
        "/time",
        "/admin/payroll",
        "/people/reviews",
        "/people/training",
        "/people/joining",
        "/people/items",
        "/people/licenses",
        "/people/documents",
        "/people/changes",
        "/insights",
        "/dashboards",
        "/oversight",
        "/locations",
        "/plans",
        "/reports",
        "/accounting",
        "/accounting/tools",
        "/accounting/loans",
        "/admin",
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
      ]),
    );
  });

  test("More on a phone lists the groups that aren't on the bar", () => {
    expect(moreGroups([RoleKey.Owner]).map((g) => g.id)).toEqual(["sales", "expenses", "bank", "people", "insights", "accounting", "settings"]);
  });

  describe("only the group in use is open", () => {
    const owner = menuGroups([RoleKey.Owner]);
    test.each([
      ["/bills", "?tab=invoices", "sales", "invoices"],
      ["/bills", "?tab=bills", "expenses", "bills"],
      ["/bills", "?tab=vendors", "expenses", "vendors"],
      ["/bills", "?tab=repeating", "expenses", "bills"],
      ["/bills", "?tab=clients", "sales", "clients"],
      ["/bills", "", "expenses", "bills"],
      ["/bank", "?tab=reconcile", "bank", "reconcile"],
      ["/bank", "?tab=feeds", "bank", undefined],
      ["/books", "", "accounting", "accountantTools"],
      ["/books", "?tab=journals", "accounting", "accountantTools"],
      ["/bank", "?tab=rules", "accounting", "accountantTools"],
      ["/bank", "?tab=record", "bank", "recordMoney"],
      ["/accounting", "", "accounting", "accountingStart"],
      ["/accounting/tools", "", "accounting", "accountantTools"],
      ["/admin/people", "", "people", "team"],
      ["/admin/audit", "", "settings", "audit"],
      ["/admin", "", "settings", undefined],
      ["/admin/invitations", "", "settings", "access"],
      ["/admin/access-review", "", "settings", "access"],
      ["/admin/dashboards", "", "insights", "dashboards"],
      ["/accounting/loans", "", "accounting", "ownerMoney"],
      ["/locations/4", "", "insights", "map"],
      ["/home", "", "home", "homeOverview"],
      ["/home/needs-you", "", "home", "needsYou"],
    ])("%s%s opens %s (%s)", (path, search, group, sub) => {
      expect(currentPlace(owner, path, search)).toEqual(sub ? { group, sub } : { group });
    });

    test("a screen outside the menu opens nothing", () => {
      expect(currentPlace(owner, "/search")).toBeUndefined();
    });
  });
});

test("an owner's menu leaves out Roles, Security and App health but keeps Connections while there is a Global Admin (0088, 0066, 0102)", () => {
  const settings = menuGroups([RoleKey.Owner], undefined, SETTINGS_SUBS).find((g) => g.id === "settings");
  expect(settings?.children.map((c) => c.id)).toEqual(["setup", "lists", "access", "ownership", "approvals", "integrations", "askSettings", "alerts", "audit"]);
});

test("Settings items sit under three headings, shown only when they span two or more (0102)", () => {
  const owner = menuGroups([RoleKey.Owner]).find((g) => g.id === "settings")!;
  expect([...sectionHeadings(owner.children)]).toEqual([
    ["setup", "business"],
    ["access", "people"],
    ["integrations", "app"],
  ]);
  const manager = menuGroups([RoleKey.LocationManager]).find((g) => g.id === "settings")!;
  expect(sectionHeadings(manager.children).size).toBe(0);
  const people = menuGroups([RoleKey.Owner]).find((g) => g.id === "people")!;
  expect(sectionHeadings(people.children).size).toBe(0);
});
