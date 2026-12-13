import { RoleKey } from "../bindings/organization/organization";
import { HOUR_MS, hoursToRequest, longerThanVerified, readSession, sessionEndsAt, sessionHours, writeSession } from "./session";

beforeEach(() => localStorage.clear());

test("owner, admin and HR sessions last 1 hour; everyone else 8", () => {
  expect(sessionHours([RoleKey.Owner])).toBe(1);
  expect(sessionHours([RoleKey.Admin])).toBe(1);
  expect(sessionHours([RoleKey.HrManager])).toBe(1);
  expect(sessionHours([RoleKey.Staff, RoleKey.LocationManager, RoleKey.Accountant, RoleKey.Cpa])).toBe(8);
  expect(sessionHours([RoleKey.Staff, RoleKey.Owner])).toBe(1);
});

test("1 hour is asked for until the device knows the person holds no 1-hour role", () => {
  expect(hoursToRequest()).toBe(1);
  writeSession({ startedAtMs: 0, hours: 1, privileged: false });
  expect(hoursToRequest()).toBe(8);
  writeSession({ startedAtMs: 0, hours: 8, privileged: true });
  expect(hoursToRequest()).toBe(1);
});

test("the session ends at the shorter of what was asked and what the role allows", () => {
  const rec = { startedAtMs: 1_000, hours: 8, privileged: false };
  expect(sessionEndsAt(rec, [RoleKey.Owner])).toBe(1_000 + HOUR_MS);
  expect(sessionEndsAt(rec, [RoleKey.Staff])).toBe(1_000 + 8 * HOUR_MS);
});

test("the length set by the admins is asked for next time and cuts this session", () => {
  writeSession({ startedAtMs: 0, hours: 1, privileged: false, principal: "owner", allowedHours: 12 });
  expect(hoursToRequest()).toBe(12);
  writeSession({ startedAtMs: 0, hours: 1, privileged: false, allowedHours: 99 });
  expect(hoursToRequest()).toBe(24);
  const rec = { startedAtMs: 1_000, hours: 8, privileged: false };
  expect(sessionEndsAt(rec, [RoleKey.Staff], 4)).toBe(1_000 + 4 * HOUR_MS);
  expect(sessionEndsAt(rec, [RoleKey.Owner], 12)).toBe(1_000 + 8 * HOUR_MS);
});

test("another account on the device can't ride on the last person's 8 hours", () => {
  const staff = { startedAtMs: 0, hours: 8, privileged: false, principal: "staff" };
  expect(longerThanVerified(staff, 8, "staff")).toBe(false);
  expect(longerThanVerified(staff, 8, "owner")).toBe(true);
  expect(longerThanVerified(staff, 1, "owner")).toBe(false);
  expect(longerThanVerified(undefined, 8, "owner")).toBe(true);
});

test("a damaged record is ignored", () => {
  localStorage.setItem("bos.session", "{not json");
  expect(readSession()).toBeUndefined();
});
