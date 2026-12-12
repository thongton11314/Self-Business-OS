// Session length per role (design doc, Access: staff and managers 8 hours; Admin,
// HR and Owner 1 hour by default). The canister only sees the caller, so the
// length is enforced by the sign-in's expiry (pre-production review S14). The
// admin portal makes these adjustable (1 to 24 hours) in a later issue.
import { RoleKey } from "../bindings/organization/organization";

export const HOUR_MS = 60 * 60 * 1000;
export const DEFAULT_HOURS = 8;
export const PRIVILEGED_HOURS = 1;

const PRIVILEGED: ReadonlySet<RoleKey> = new Set([RoleKey.Owner, RoleKey.Admin, RoleKey.HrManager]);

/** How long a sign-in may last for someone holding these roles. */
export function sessionHours(roles: readonly RoleKey[]): number {
  return roles.some((r) => PRIVILEGED.has(r)) ? PRIVILEGED_HOURS : DEFAULT_HOURS;
}

const KEY = "bos.session";

export interface SessionRecord {
  /** When this sign-in started (ms since epoch). */
  startedAtMs: number;
  /** Hours asked for at sign-in. */
  hours: number;
  /** The person held a 1-hour role last time on this device. */
  privileged: boolean;
  /** Whose roles `privileged` describes. */
  principal?: string;
}

export function readSession(store: Storage = localStorage): SessionRecord | undefined {
  try {
    const v = JSON.parse(store.getItem(KEY) ?? "null");
    if (v && typeof v.startedAtMs === "number" && typeof v.hours === "number") return v;
  } catch {
    // ignore a damaged record
  }
  return undefined;
}

export function writeSession(rec: SessionRecord, store: Storage = localStorage): void {
  store.setItem(KEY, JSON.stringify(rec));
}

/**
 * Hours to ask for at sign-in. The signed delegation is what limits a stolen
 * session, so it is 1 hour unless this device has seen that the person holds no
 * 1-hour role. A staff member's first sign-in on a new device is therefore 1 hour.
 */
export function hoursToRequest(store: Storage = localStorage): number {
  const rec = readSession(store);
  return rec && !rec.privileged ? DEFAULT_HOURS : PRIVILEGED_HOURS;
}

/**
 * True when a sign-in got the longer length on the strength of someone else's
 * roles (another account on a shared device): the app signs out and the next
 * sign-in asks for 1 hour.
 */
export function longerThanVerified(rec: SessionRecord | undefined, hours: number, principal: string): boolean {
  return hours > PRIVILEGED_HOURS && rec?.principal !== principal;
}

/** When this sign-in must end for these roles (ms since epoch). */
export function sessionEndsAt(rec: SessionRecord, roles: readonly RoleKey[]): number {
  return rec.startedAtMs + Math.min(rec.hours, sessionHours(roles)) * HOUR_MS;
}
