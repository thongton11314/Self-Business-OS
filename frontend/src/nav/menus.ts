// Role-shaped menus (decision 0016). Pure functions, so every role's menu is unit tested.
import { RoleKey } from "../bindings/organization/enums";

/** The release this build ships; items from later releases stay hidden. */
export const CURRENT_RELEASE = 1;

export type MenuId = "home" | "today" | "time" | "expenses" | "insights" | "locations" | "sales" | "booking" | "bank" | "books" | "bills" | "ask" | "tasks" | "reports" | "admin" | "me" | "more";

export interface MenuItem {
  id: MenuId;
  label: string;
  path: string;
  /** First release the screen ships in. */
  release: number;
}

/** Every screen in the menus, in the order they appear. */
export const ITEMS: readonly MenuItem[] = [
  { id: "home", label: "Home", path: "/home", release: 1 },
  { id: "today", label: "Today", path: "/today", release: 1 },
  { id: "time", label: "Time", path: "/time", release: 1 },
  { id: "expenses", label: "Expenses", path: "/expenses", release: 1 },
  { id: "insights", label: "Insights", path: "/insights", release: 1 },
  { id: "locations", label: "Locations", path: "/locations", release: 1 },
  { id: "sales", label: "Sales", path: "/sales", release: 1 },
  { id: "booking", label: "Booking", path: "/booking", release: 2 },
  { id: "bank", label: "Bank", path: "/bank", release: 1 },
  { id: "books", label: "Books", path: "/books", release: 1 },
  { id: "bills", label: "Bills and invoices", path: "/bills", release: 1 },
  { id: "ask", label: "Ask", path: "/ask", release: 1 },
  { id: "tasks", label: "Tasks", path: "/tasks", release: 1 },
  { id: "reports", label: "Reports", path: "/reports", release: 1 },
  { id: "admin", label: "Admin", path: "/admin", release: 1 },
  { id: "me", label: "Me", path: "/me", release: 1 },
  { id: "more", label: "More", path: "/more", release: 1 },
];

const MANAGER_DESKTOP: MenuId[] = ["home", "insights", "locations", "sales", "booking", "tasks", "reports", "admin"];
const ACCOUNTING: MenuId[] = ["bank", "books", "bills"];
// Staff land on Today (decision 0046 Q3); their tasks show there, with a link to the full list.
const STAFF: MenuId[] = ["today", "time", "expenses", "ask", "me"];
const MANAGER_PHONE: MenuId[] = ["home", "tasks", "ask", "reports", "more"];

/** Desktop menu items each role brings. A person with several roles gets the union. */
const DESKTOP_BY_ROLE: Record<RoleKey, MenuId[]> = {
  [RoleKey.Owner]: MANAGER_DESKTOP,
  [RoleKey.Admin]: MANAGER_DESKTOP,
  [RoleKey.LocationManager]: MANAGER_DESKTOP,
  [RoleKey.HrManager]: MANAGER_DESKTOP,
  [RoleKey.FinanceController]: [...MANAGER_DESKTOP, ...ACCOUNTING],
  [RoleKey.Accountant]: ["home", ...ACCOUNTING, "tasks", "reports"],
  [RoleKey.Cpa]: ["home", "books", "reports"],
  [RoleKey.Staff]: STAFF,
};

function visible(ids: Set<MenuId>, release: number): MenuItem[] {
  return ITEMS.filter((i) => ids.has(i.id) && i.release <= release);
}

/** The desktop side menu for these roles (empty when there are none). */
export function desktopMenu(roles: readonly RoleKey[], release = CURRENT_RELEASE): MenuItem[] {
  const ids = new Set<MenuId>();
  for (const r of roles) for (const id of DESKTOP_BY_ROLE[r]) ids.add(id);
  return visible(ids, release);
}

/** True when the person only works as staff (the phone-first self-service app). */
export function isStaffOnly(roles: readonly RoleKey[]): boolean {
  return roles.length > 0 && roles.every((r) => r === RoleKey.Staff);
}

/** The phone bottom bar: five items, shaped by role. */
export function phoneBar(roles: readonly RoleKey[]): MenuItem[] {
  if (roles.length === 0) return [];
  const ids = isStaffOnly(roles) ? STAFF : MANAGER_PHONE;
  return ids.map((id) => ITEMS.find((i) => i.id === id)!);
}

/** What "More" lists on a phone: desktop items that aren't on the bar (Me is listed by the page itself). */
export function moreMenu(roles: readonly RoleKey[], release = CURRENT_RELEASE): MenuItem[] {
  const bar = new Set(phoneBar(roles).map((i) => i.id));
  return desktopMenu(roles, release).filter((i) => !bar.has(i.id) && i.id !== "me");
}

/** Where a person lands after signing in. */
export function homePath(roles: readonly RoleKey[]): string {
  return desktopMenu(roles)[0]?.path ?? "/no-access";
}

/** Every path any menu can link to in this release (for the router). */
export function allPaths(release = CURRENT_RELEASE): string[] {
  return ITEMS.filter((i) => i.release <= release).map((i) => i.path);
}

// ---------------------------------------------------------------------------
// Grouped desktop menu (#386, decision 0044, board 43): one place for every
// screen, grouped by what you do. Routes don't move, so old links still work;
// the phone bars above stay as in 0016 and "More" lists these groups.

export type GroupId = "home" | "today" | "tasks" | "insights" | "plans" | "sales" | "booking" | "people" | "money" | "reports" | "admin" | "time" | "expenses" | "ask" | "me";

export type SubId = "overview" | "dashboards" | "oversight" | "map" | "team" | "time" | "payroll" | "bank" | "bills" | "books" | "setup" | "integrations" | "operations" | "audit";

export interface MenuSub {
  id: SubId;
  path: string;
}

export interface MenuGroup {
  id: GroupId;
  /** Where the group's own link goes: its main screen, or its first sub-item. */
  path: string;
  children: MenuSub[];
}

const SUB_PATH: Record<SubId, string> = {
  overview: "/insights",
  dashboards: "/dashboards",
  oversight: "/oversight",
  map: "/locations",
  team: "/admin/people",
  time: "/time",
  payroll: "/admin/payroll",
  bank: "/bank",
  bills: "/bills",
  books: "/books",
  setup: "/admin/business",
  integrations: "/admin/integrations",
  operations: "/admin/operations",
  audit: "/admin/audit",
};

const GROUP_ORDER: GroupId[] = ["home", "today", "tasks", "insights", "plans", "sales", "booking", "people", "money", "reports", "admin", "time", "expenses", "ask", "me"];
const SUB_ORDER: Record<string, SubId[]> = {
  insights: ["overview", "dashboards", "oversight", "map"],
  people: ["team", "time", "payroll"],
  money: ["bank", "bills", "books"],
  admin: ["setup", "integrations", "operations", "audit"],
};
const GROUP_PATH: Partial<Record<GroupId, string>> = { plans: "/plans", people: "/admin/people", money: "/bank" };
const GROUP_RELEASE: Partial<Record<GroupId, number>> = { booking: 2 };

type Shape = Partial<Record<GroupId, SubId[]>>;
const MANAGING: Shape = { home: [], tasks: [], insights: ["overview", "dashboards", "oversight", "map"], plans: [], sales: [], booking: [], people: ["team", "time"], reports: [], admin: [] };
const MONEY: Shape = { money: ["bank", "bills", "books"] };
const ADMIN_SUBS: Shape = { admin: ["setup", "integrations", "operations", "audit"] };

/** Groups and sub-items each role brings. A person with several roles gets the union. */
const GROUPS_BY_ROLE: Record<RoleKey, Shape[]> = {
  [RoleKey.Owner]: [MANAGING, { people: ["payroll"] }, MONEY, ADMIN_SUBS],
  [RoleKey.Admin]: [MANAGING, ADMIN_SUBS],
  [RoleKey.LocationManager]: [MANAGING],
  [RoleKey.HrManager]: [MANAGING, { people: ["payroll"] }],
  [RoleKey.FinanceController]: [MANAGING, MONEY, { admin: ["audit"] }],
  [RoleKey.Accountant]: [{ home: [], tasks: [] }, MONEY, { reports: [] }],
  [RoleKey.Cpa]: [{ home: [], money: ["books"], reports: [] }],
  [RoleKey.Staff]: [{ today: [], time: [], expenses: [], ask: [], me: [] }],
};

/**
 * Technical settings an owner doesn't see while the organization has an Admin (0051).
 * Integrations stays: the owner pastes every outside key there (0020, 0066).
 */
export const SETTINGS_SUBS: SubId[] = ["operations"];

/** The grouped desktop menu for these roles (empty when there are none), less any `hide` items. */
export function menuGroups(roles: readonly RoleKey[], release = CURRENT_RELEASE, hide: readonly SubId[] = []): MenuGroup[] {
  const subs = new Map<GroupId, Set<SubId>>();
  for (const r of roles)
    for (const shape of GROUPS_BY_ROLE[r])
      for (const [g, list] of Object.entries(shape) as [GroupId, SubId[]][]) {
        const set = subs.get(g) ?? new Set<SubId>();
        list.filter((s) => !hide.includes(s)).forEach((s) => set.add(s));
        subs.set(g, set);
      }
  // A manager who also clocks in finds Time under People, not twice.
  if (subs.get("people")?.has("time")) subs.delete("time");
  // Staff-only menus keep the phone bar's order (0016).
  const order: GroupId[] = subs.has("home") ? GROUP_ORDER : ["today", "time", "expenses", "ask", "me", ...GROUP_ORDER];
  return [...new Set(order)]
    .filter((g) => subs.has(g) && (GROUP_RELEASE[g] ?? 1) <= release)
    .map((g) => {
      const children = (SUB_ORDER[g] ?? []).filter((s) => subs.get(g)!.has(s)).map((s) => ({ id: s, path: SUB_PATH[s] }));
      // The group's link opens its main screen, or its first sub-item when the
      // person can't open that one (the CPA's Money is only Books).
      const own = GROUP_PATH[g] ?? ITEMS.find((i) => i.id === g)?.path;
      const path = children.length > 0 && !children.some((c) => c.path === own) && GROUP_PATH[g] ? children[0].path : (own ?? children[0]?.path ?? "/");
      return { id: g, path, children };
    });
}

/** Phone "More": the groups that aren't on the bar (Me is listed by the page itself). */
export function moreGroups(roles: readonly RoleKey[], release = CURRENT_RELEASE): MenuGroup[] {
  const bar = new Set<string>(phoneBar(roles).map((i) => i.id));
  return menuGroups(roles, release).filter((g) => !bar.has(g.id) && g.id !== "me");
}
