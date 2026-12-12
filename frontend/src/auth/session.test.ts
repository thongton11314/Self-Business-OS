import { RoleKey } from "../bindings/organization/organization";
import { HOUR_MS, hoursToRequest, readSession, sessionEndsAt, sessionHours, writeSession } from "./session";

beforeEach(() => localStorage.clear());

test("owner, admin and HR sessions last 1 hour; everyone else 8", () => {
  expect(sessionHours([RoleKey.Owner])).toBe(1);
  expect(sessionHours([RoleKey.Admin])).toBe(1);
  expect(sessionHours([RoleKey.HrManager])).toBe(1);
  expect(sessionHours([RoleKey.Staff, RoleKey.LocationManager, RoleKey.Accountant, RoleKey.Cpa])).toBe(8);
  expect(sessionHours([RoleKey.Staff, RoleKey.Owner])).toBe(1);
});

test("a device that saw a 1-hour role asks for 1 hour next time", () => {
  expect(hoursToRequest()).toBe(8);
  writeSession({ startedAtMs: 0, hours: 8, privileged: true });
  expect(hoursToRequest()).toBe(1);
});

test("the session ends at the shorter of what was asked and what the role allows", () => {
  const rec = { startedAtMs: 1_000, hours: 8, privileged: false };
  expect(sessionEndsAt(rec, [RoleKey.Owner])).toBe(1_000 + HOUR_MS);
  expect(sessionEndsAt(rec, [RoleKey.Staff])).toBe(1_000 + 8 * HOUR_MS);
});

test("a damaged record is ignored", () => {
  localStorage.setItem("bos.session", "{not json");
  expect(readSession()).toBeUndefined();
});
