// Session length per role (design doc, Access: staff and managers 8 hours; Admin,
// HR and Owner 1 hour by default). The canister only sees the caller, so the
// length is enforced by the sign-in's expiry (pre-production review S14). Admins
// set each role's length (1 to 24 hours) in Admin, Operations (#73); the canister
// returns the caller's own length (the shortest of their roles) with whoami.
import { RoleKey } from "../bindings/organization/enums";

export const HOUR_MS = 60 * 60 * 1000;
export const DEFAULT_HOURS = 8;
export const PRIVILEGED_HOURS = 1;
export const MAX_HOURS = 24;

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
  /** The length the canister set for that person, to ask for next time. */
  allowedHours?: number;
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
  if (!rec) return PRIVILEGED_HOURS;
  if (typeof rec.allowedHours === "number") return Math.min(MAX_HOURS, Math.max(PRIVILEGED_HOURS, Math.floor(rec.allowedHours)));
  return rec.privileged ? PRIVILEGED_HOURS : DEFAULT_HOURS;
}

/**
 * True when a sign-in got the longer length on the strength of someone else's
 * roles (another account on a shared device): the app signs out and the next
 * sign-in asks for 1 hour.
 */
export function longerThanVerified(rec: SessionRecord | undefined, hours: number, principal: string): boolean {
  return hours > PRIVILEGED_HOURS && rec?.principal !== principal;
}

/** Shown on the sign-in screen when the last sign-in had to start over. */
export const SOMEONE_ELSE = "This device was last used by someone else. Please sign in once more.";

/**
 * Records a finished sign-in. False when it asked for longer than 1 hour for a
 * person this device hasn't seen: their roles aren't known yet, so the caller
 * signs out and they start over at 1 hour.
 */
export function recordSignIn(principal: string, hours: number, store: Storage = localStorage): boolean {
  const before = readSession(store);
  if (longerThanVerified(before, hours, principal)) {
    writeSession({ startedAtMs: Date.now(), hours: PRIVILEGED_HOURS, privileged: true }, store);
    return false;
  }
  writeSession({ startedAtMs: Date.now(), hours, privileged: before?.privileged ?? true, principal }, store);
  return true;
}

/** When this sign-in must end (ms since epoch): the hours asked for at sign-in,
 * cut to the length set for the person's roles (`allowed`, from the canister). */
export function sessionEndsAt(rec: SessionRecord, roles: readonly RoleKey[], allowed?: number): number {
  return rec.startedAtMs + Math.min(rec.hours, allowed ?? sessionHours(roles)) * HOUR_MS;
}
