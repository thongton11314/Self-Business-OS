// Role-shaped menus (decision 0016). Pure functions, so every role's menu is unit tested.
import { RoleKey } from "../bindings/organization/enums";

/** The release this build ships; items from later releases stay hidden. */
export const CURRENT_RELEASE = 1;

export type MenuId =
  "home" | "today" | "time" | "expenses" | "insights" | "locations" | "sales" | "booking" | "bank" | "books" | "bills" | "accounting" | "ask" | "tasks" | "reports" | "admin" | "me" | "more";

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
  // Accounting › Start here (#642, board 126); Accountant tools sits under it.
  { id: "accounting", label: "Accounting", path: "/accounting", release: 1 },
  { id: "ask", label: "Ask", path: "/ask", release: 1 },
  // Tasks folded into Home's Needs you (0078, #607); /tasks still opens it.
  { id: "tasks", label: "Needs you", path: "/home/needs-you", release: 1 },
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
// Owners work their list from Home's card, so Time takes the slot (0078, board 103).
const OWNER_PHONE: MenuId[] = ["home", "time", "ask", "reports", "more"];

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
  const ids = isStaffOnly(roles) ? STAFF : roles.includes(RoleKey.Owner) || roles.includes(RoleKey.Admin) ? OWNER_PHONE : MANAGER_PHONE;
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
// Grouped desktop menu (#386, decision 0044; regrouped by the work in 0067,
// board 60, #532): one place for every screen, grouped as QuickBooks and Xero
// do. Routes don't move, so old links still work; a sub-item may open a tab
// (`/bills?tab=invoices`). The phone bars above stay as in 0016 and "More"
// lists these groups.

export type GroupId = "home" | "today" | "tasks" | "sales" | "expenses" | "bank" | "people" | "insights" | "reports" | "accounting" | "settings" | "time" | "ask" | "me";

export type SubId =
  | "homeOverview"
  | "needsYou"
  | "salesToday"
  | "customers"
  | "invoices"
  | "clients"
  | "booking"
  | "bills"
  | "vendors"
  | "claims"
  | "inbox"
  | "recordMoney"
  | "bankAccounts"
  | "reconcile"
  | "team"
  | "joining"
  | "items"
  | "licenses"
  | "documents"
  | "changes"
  | "training"
  | "time"
  | "reviews"
  | "payroll"
  | "overview"
  | "dashboards"
  | "oversight"
  | "map"
  | "plans"
  | "accountingStart"
  | "accountantTools"
  | "chart"
  | "journals"
  | "periods"
  | "ownerMoney"
  | "setup"
  | "lists"
  | "access"
  | "ownership"
  | "roles"
  | "approvals"
  | "integrations"
  | "askSettings"
  | "alerts"
  | "security"
  | "operations"
  | "audit";

export interface MenuSub {
  id: SubId;
  path: string;
}

export interface MenuGroup {
  id: GroupId;
  /** Where the group's own link goes: its first sub-item, or its screen. */
  path: string;
  children: MenuSub[];
}

const SUB_PATH: Record<SubId, string> = {
  homeOverview: "/home",
  needsYou: "/home/needs-you",
  salesToday: "/sales?tab=day",
  customers: "/sales?tab=customers",
  invoices: "/bills?tab=invoices",
  clients: "/bills?tab=clients",
  booking: "/booking",
  bills: "/bills?tab=bills",
  vendors: "/bills?tab=vendors",
  claims: "/expenses",
  inbox: "/bank?tab=inbox",
  recordMoney: "/bank?tab=record",
  bankAccounts: "/bank?tab=accounts",
  reconcile: "/bank?tab=reconcile",
  team: "/admin/people",
  joining: "/people/joining",
  items: "/people/items",
  licenses: "/people/licenses",
  documents: "/people/documents",
  changes: "/people/changes",
  training: "/people/training",
  time: "/time",
  reviews: "/people/reviews",
  payroll: "/admin/payroll",
  overview: "/insights",
  dashboards: "/dashboards",
  oversight: "/oversight",
  map: "/locations",
  plans: "/plans",
  accountingStart: "/accounting",
  accountantTools: "/accounting/tools",
  chart: "/books?tab=accounts",
  journals: "/books?tab=journals",
  periods: "/books?tab=periods",
  ownerMoney: "/accounting/loans",
  setup: "/admin/business",
  lists: "/admin/lists",
  access: "/admin/access",
  ownership: "/admin/owner",
  roles: "/admin/roles",
  approvals: "/admin/approvals",
  integrations: "/admin/integrations",
  askSettings: "/admin/ask",
  alerts: "/admin/alerts",
  security: "/admin/security",
  operations: "/admin/operations",
  audit: "/admin/audit",
};

/** Settings tabs in their three groups (0102): the menu and the Settings home show these headings. */
export type SettingsSection = "business" | "people" | "app";
export const SETTINGS_SECTION: Partial<Record<SubId, SettingsSection>> = {
  setup: "business",
  lists: "business",
  access: "people",
  ownership: "people",
  roles: "people",
  approvals: "people",
  integrations: "app",
  askSettings: "app",
  alerts: "app",
  security: "app",
  operations: "app",
  audit: "app",
};

/** The section heading to show before each item: only on its section's first item, and only when the items span two sections or more. */
export function sectionHeadings(children: readonly MenuSub[]): Map<SubId, SettingsSection> {
  const out = new Map<SubId, SettingsSection>();
  const sections = new Set(children.map((c) => SETTINGS_SECTION[c.id]).filter((x) => x !== undefined));
  if (sections.size < 2) return out;
  let last: SettingsSection | undefined;
  for (const c of children) {
    const s = SETTINGS_SECTION[c.id];
    if (s && s !== last) out.set(c.id, s);
    last = s;
  }
  return out;
}

/** Screens a sub-item also stands for, so the menu marks it there: the accountant screens sit under Accountant tools (#642). */
export const SUB_ALSO: Partial<Record<SubId, string[]>> = {
  accountantTools: ["/books", "/bank?tab=rules", "/bank?tab=import", "/bank?tab=checks"],
  bills: ["/bills?tab=repeating"],
  // Dashboards builder opens from Insights › Dashboards; inviting and the 90-day review belong to People and access (0102).
  dashboards: ["/admin/dashboards"],
  access: ["/admin/invitations", "/admin/access-review"],
};

/** The tab a screen opens on when the address names none, so the menu marks the right item. */
const DEFAULT_TAB: Record<string, string> = { "/sales": "day", "/bills": "bills", "/bank": "inbox", "/books": "journals" };

// Settings is last: the menu shows it at the bottom, under Pinned.
const GROUP_ORDER: GroupId[] = ["home", "today", "tasks", "sales", "expenses", "bank", "people", "insights", "reports", "accounting", "time", "ask", "me", "settings"];
const SUB_ORDER: Partial<Record<GroupId, SubId[]>> = {
  home: ["homeOverview", "needsYou"],
  // Consumer businesses first (0071): invoicing a business client comes last.
  sales: ["salesToday", "customers", "booking", "invoices", "clients"],
  expenses: ["bills", "vendors", "claims"],
  // Bank's four places (#642): rules, imports and checks moved to Accountant tools.
  bank: ["inbox", "recordMoney", "reconcile", "bankAccounts"],
  people: ["team", "joining", "items", "licenses", "documents", "changes", "training", "time", "reviews", "payroll"],
  insights: ["overview", "dashboards", "oversight", "map", "plans"],
  accounting: ["accountingStart", "accountantTools", "ownerMoney"],
  // One job per tab (0102): your business, people, then the app.
  settings: ["setup", "lists", "access", "ownership", "roles", "approvals", "integrations", "askSettings", "alerts", "security", "operations", "audit"],
};
/** Groups whose link isn't their first sub-item: Settings opens its home, which lists every tab (0102). */
const GROUP_PATH: Partial<Record<GroupId, string>> = { settings: "/admin" };
const SUB_RELEASE: Partial<Record<SubId, number>> = { booking: 2 };

type Shape = Partial<Record<GroupId, SubId[]>>;
const MANAGING: Shape = {
  // Tasks is Home › Needs you (0078).
  home: ["homeOverview", "needsYou"],
  sales: ["salesToday", "customers", "booking"],
  expenses: ["claims"],
  people: ["team", "joining", "items", "licenses", "training", "time", "reviews"],
  insights: ["overview", "dashboards", "oversight", "map", "plans"],
  reports: [],
  settings: [],
};
const MONEY: Shape = {
  sales: ["invoices", "clients"],
  expenses: ["bills", "vendors"],
  bank: ["inbox", "recordMoney", "reconcile", "bankAccounts"],
  accounting: ["accountingStart", "accountantTools"],
};
// Every Settings tab: the owner and Global Admins (0088). The Settings home lists the same tabs.
const ADMIN_SETTINGS: SubId[] = ["setup", "lists", "access", "ownership", "roles", "approvals", "integrations", "askSettings", "alerts", "security", "operations", "audit"];

/** Groups and sub-items each role brings. A person with several roles gets the union. */
const GROUPS_BY_ROLE: Record<RoleKey, Shape[]> = {
  [RoleKey.Owner]: [MANAGING, { people: ["documents", "changes", "payroll"] }, MONEY, { accounting: ["ownerMoney"], settings: ADMIN_SETTINGS }],
  // Global Admin holds every Owner permission (0088): the same menu.
  [RoleKey.Admin]: [MANAGING, { people: ["documents", "changes", "payroll"] }, MONEY, { accounting: ["ownerMoney"], settings: ADMIN_SETTINGS }],
  [RoleKey.LocationManager]: [MANAGING, { settings: ["access"] }],
  [RoleKey.HrManager]: [MANAGING, { people: ["documents", "changes", "payroll"] }],
  [RoleKey.FinanceController]: [MANAGING, MONEY, { settings: ["audit"] }],
  [RoleKey.Accountant]: [{ home: ["homeOverview", "needsYou"] }, MONEY, { reports: [] }],
  [RoleKey.Cpa]: [{ home: [], accounting: ["accountantTools"], reports: [] }],
  [RoleKey.Staff]: [{ today: [], time: [], expenses: [], ask: [], me: [] }],
};

/**
 * Technical settings an owner doesn't see while the organization has an Admin (0051, 0088):
 * Roles, and what was Operations, now Security and App health (0102).
 * Connections stays: the owner pastes every outside key there (0020, 0066).
 */
export const SETTINGS_SUBS: SubId[] = ["roles", "security", "operations"];

/** The grouped desktop menu for these roles (empty when there are none), less any `hide` items. */
export function menuGroups(roles: readonly RoleKey[], release = CURRENT_RELEASE, hide: readonly SubId[] = []): MenuGroup[] {
  const subs = new Map<GroupId, Set<SubId>>();
  for (const r of roles)
    for (const shape of GROUPS_BY_ROLE[r])
      for (const [g, list] of Object.entries(shape) as [GroupId, SubId[]][]) {
        const set = subs.get(g) ?? new Set<SubId>();
        list.filter((s) => !hide.includes(s) && (SUB_RELEASE[s] ?? 1) <= release).forEach((s) => set.add(s));
        subs.set(g, set);
      }
  // A manager who also clocks in finds Time under People, not twice.
  if (subs.get("people")?.has("time")) subs.delete("time");
  // Staff-only menus keep the phone bar's order (0016).
  const order: GroupId[] = subs.has("home") ? GROUP_ORDER : ["today", "time", "expenses", "ask", "me", ...GROUP_ORDER];
  return [...new Set(order)]
    .filter((g) => subs.has(g))
    .map((g) => {
      const children = (SUB_ORDER[g] ?? []).filter((s) => subs.get(g)!.has(s)).map((s) => ({ id: s, path: SUB_PATH[s] }));
      const tools = g === "accounting" && toolsFirst(roles) && children.some((c) => c.id === "accountantTools");
      const path = tools ? SUB_PATH.accountantTools : (GROUP_PATH[g] ?? children[0]?.path ?? ITEMS.find((i) => i.id === g)?.path ?? "/");
      return { id: g, path, children };
    });
}

/** Accountants, the finance controller and a CPA open Accounting on Accountant tools; an owner opens Start here (#642). */
function toolsFirst(roles: readonly RoleKey[]): boolean {
  return !roles.includes(RoleKey.Owner) && roles.some((r) => r === RoleKey.Accountant || r === RoleKey.FinanceController || r === RoleKey.Cpa);
}

/** Phone "More": the groups that aren't on the bar (Me is listed by the page itself). */
export function moreGroups(roles: readonly RoleKey[], release = CURRENT_RELEASE): MenuGroup[] {
  const bar = new Set<string>(phoneBar(roles).map((i) => i.id));
  return menuGroups(roles, release).filter((g) => !bar.has(g.id) && g.id !== "me");
}

/** The screen and tab a menu path opens: "/bills?tab=invoices" -> ["/bills", "invoices"]. */
export function splitPath(path: string): [string, string | null] {
  const [pathname, query = ""] = path.split("?");
  return [pathname, new URLSearchParams(query).get("tab")];
}

/**
 * Which group is in use, and which of its items is current, for this address:
 * only that group is open (0067). The closest match wins: the same screen and
 * tab, then the same screen, then a page under it (`/locations/4`).
 */
export function currentPlace(groups: readonly MenuGroup[], pathname: string, search = ""): { group: GroupId; sub?: SubId } | undefined {
  const asked = new URLSearchParams(search).get("tab") ?? DEFAULT_TAB[pathname] ?? null;
  let best: { group: GroupId; sub?: SubId; score: number; len: number } | undefined;
  const consider = (group: GroupId, path: string, sub?: SubId) => {
    const [p, tab] = splitPath(path);
    const same = pathname === p;
    if (!same && !(p !== "/" && pathname.startsWith(p + "/"))) return;
    // 3: same screen and tab; 2: same screen; 1: a page under it; 0: same screen, other tab.
    const score = !same ? 1 : tab === null ? 2 : tab === asked ? 3 : 0;
    if (!best || score > best.score || (score === best.score && p.length > best.len)) best = { group, sub, score, len: p.length };
  };
  for (const g of groups) {
    for (const c of g.children) {
      consider(g.id, c.path, c.id);
      for (const also of SUB_ALSO[c.id] ?? []) consider(g.id, also, c.id);
    }
    if (!g.children.some((c) => c.path === g.path)) consider(g.id, g.path);
  }
  if (!best) return undefined;
  return best.score >= 1 && best.sub ? { group: best.group, sub: best.sub } : { group: best.group };
}
