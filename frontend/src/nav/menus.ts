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
