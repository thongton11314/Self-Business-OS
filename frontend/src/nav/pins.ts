// Recent and pinned screens (#391, board 49). Pins are kept in the canister
// with the person's preferences; Recent is this device's own short list. Both
// hold only app addresses and the menu's names for them, and both hide screens
// the person's roles no longer open (the screen checks access again anyway).
import type { RoleKey } from "../bindings/organization/organization";
import type { MessageKey } from "../i18n";
import { ITEMS, menuGroups, phoneBar, splitPath, SUB_ALSO } from "./menus";

export interface Place {
  path: string;
  title: string;
}

export const MAX_RECENT = 6;
export const MAX_PINS = 12;
const RECENT = "bos.recent";
/** Screens that are never worth remembering. */
const SKIP = new Set(["/", "/home", "/more", "/search"]);

/** Every address the menus give these roles, with the message that names it. */
function named(roles: readonly RoleKey[]): [string, MessageKey][] {
  const out: [string, MessageKey][] = [];
  // A menu item that opens a tab (`/bills?tab=invoices`) names its screen, and the
  // tab joins the name below ("Bills and invoices · Invoices").
  const add = (path: string, key: MessageKey) => {
    const [pathname, tab] = splitPath(path);
    const screen = ITEMS.find((i) => i.path === pathname);
    out.push(tab !== null && screen ? [pathname, `menu.${screen.id}`] : [path, key]);
  };
  for (const g of menuGroups(roles)) {
    for (const c of g.children) {
      add(c.path, `menu.sub.${c.id}` as MessageKey);
      // The accountant screens under Accountant tools (#642) keep their own names.
      for (const also of SUB_ALSO[c.id] ?? []) add(also, `menu.${ITEMS.find((i) => i.path === splitPath(also)[0])?.id}` as MessageKey);
    }
    add(g.path, `menu.${g.id}` as MessageKey);
  }
  for (const i of phoneBar(roles)) out.push([i.path, `menu.${i.id}` as MessageKey]);
  for (const id of ["me", "ask", "tasks"] as const) out.push([ITEMS.find((i) => i.id === id)!.path, `menu.${id}`]);
  return out;
}

const under = (pathname: string, base: string) => pathname === base || pathname.startsWith(base + "/");

/** May these roles open this address? Its screen must be under one of their menus. */
export function canOpen(path: string, roles: readonly RoleKey[]): boolean {
  const pathname = path.split(/[?#]/)[0];
  return named(roles).some(([p]) => under(pathname, p));
}

/** "Bank · Inbox": the menu's name for the closest screen, and the tab if any. */
export function titleOf(path: string, roles: readonly RoleKey[], t: (k: MessageKey) => string): string | undefined {
  const [pathname, query = ""] = path.split("?");
  const match = named(roles)
    .filter(([p]) => under(pathname, p))
    .sort((a, b) => b[0].length - a[0].length)[0];
  if (!match) return undefined;
  const tab = new URLSearchParams(query).get("tab");
  const base = t(match[1]);
  if (!tab) return base;
  const words = tab.replace(/[-_]+/g, " ").trim();
  return `${base} · ${words.charAt(0).toUpperCase()}${words.slice(1)}`;
}

/** The address to remember for the current location: path and tab only. */
export function addressOf(pathname: string, search: string): string {
  const tab = new URLSearchParams(search).get("tab");
  return tab ? `${pathname}?tab=${encodeURIComponent(tab)}` : pathname;
}

type Store = Record<string, Place[]>;

function load(): Store {
  try {
    const v = JSON.parse(localStorage.getItem(RECENT) ?? "{}") as unknown;
    return v && typeof v === "object" && !Array.isArray(v) ? (v as Store) : {};
  } catch {
    return {};
  }
}

/** This person's recent screens on this device, newest first. */
export function recentOf(who: string | undefined): Place[] {
  if (!who) return [];
  const list = load()[who];
  return Array.isArray(list) ? list.filter((p) => typeof p?.path === "string" && typeof p?.title === "string").slice(0, MAX_RECENT) : [];
}

/** Notes a visit; the same address moves to the front. */
export function recordVisit(who: string | undefined, place: Place): void {
  if (!who || SKIP.has(place.path.split("?")[0])) return;
  const all = load();
  all[who] = [place, ...recentOf(who).filter((p) => p.path !== place.path)].slice(0, MAX_RECENT);
  try {
    localStorage.setItem(RECENT, JSON.stringify(all));
  } catch {
    // Storage full or off: Recent just stays as it was.
  }
}

/** Pins with this address added, or removed when it was there. */
export function toggled(pins: readonly Place[], place: Place): Place[] {
  return pins.some((p) => p.path === place.path) ? pins.filter((p) => p.path !== place.path) : [...pins, place].slice(0, MAX_PINS);
}
