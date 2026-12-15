import { Principal } from "@icp-sdk/core/principal";
import { QueryClient } from "@tanstack/react-query";
import { STORE_KEY, keepCopy, restoreCopy, wipeCopy } from "./persist";

function client() {
  return new QueryClient({ defaultOptions: { queries: { retry: false } } });
}

beforeEach(() => {
  sessionStorage.clear();
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

function saveFrom(qc: QueryClient, who: string, release: string) {
  const stop = keepCopy(qc, who, release);
  qc.setQueryData(["home"], { total_cents: 12_345n, photo: new Uint8Array([1, 2, 3]) });
  qc.setQueryData(["person_sensitive", "7"], { sealed: new Uint8Array([9]) });
  qc.setQueryData(["sensitive_open", "7"], { tax_id: "secret" });
  qc.setQueryData(["my_pay_stubs", who], [{ net_cents: 98_765n }]);
  qc.setQueryData(["payroll-register", "1", "2026-12-07"], { rows: [{ gross_cents: 54_321n }] });
  vi.advanceTimersByTime(1_500);
  stop();
}

test("a reload shows the last data at once, bigints and bytes intact", () => {
  saveFrom(client(), "alice", "r1");
  const fresh = client();
  expect(restoreCopy(fresh, "alice", "r1")).toBe(true);
  expect(fresh.getQueryData(["home"])).toEqual({ total_cents: 12_345n, photo: new Uint8Array([1, 2, 3]) });
});

test("private details, key state and pay figures are never copied", () => {
  saveFrom(client(), "alice", "r1");
  const raw = sessionStorage.getItem(STORE_KEY) ?? "";
  expect(raw).not.toContain("person_sensitive");
  expect(raw).not.toContain("sensitive_open");
  expect(raw).not.toContain("secret");
  expect(raw).not.toContain("98765");
  expect(raw).not.toContain("54321");
  expect(raw).not.toContain("payroll");
});

test("someone else signing in gets nothing and the copy is dropped", () => {
  saveFrom(client(), "alice", "r1");
  const fresh = client();
  expect(restoreCopy(fresh, "bob", "r1")).toBe(false);
  expect(fresh.getQueryData(["home"])).toBeUndefined();
  expect(sessionStorage.getItem(STORE_KEY)).toBeNull();
});

test("a new release does not use the old copy", () => {
  saveFrom(client(), "alice", "r1");
  const fresh = client();
  expect(restoreCopy(fresh, "alice", "r2")).toBe(false);
  expect(sessionStorage.getItem(STORE_KEY)).toBeNull();
});

test("sign-out wipes the copy", () => {
  saveFrom(client(), "alice", "r1");
  wipeCopy();
  expect(restoreCopy(client(), "alice", "r1")).toBe(false);
});

test("full or blocked storage runs without the copy", () => {
  const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new DOMException("full", "QuotaExceededError");
  });
  expect(() => saveFrom(client(), "alice", "r1")).not.toThrow();
  set.mockRestore();
  expect(restoreCopy(client(), "alice", "r1")).toBe(false);
});

test("a damaged copy is dropped", () => {
  sessionStorage.setItem(STORE_KEY, "{not json");
  expect(restoreCopy(client(), "alice", "r1")).toBe(false);
  expect(sessionStorage.getItem(STORE_KEY)).toBeNull();
});

test("sign-in IDs come back as principals, so restored screens can read them (#382)", () => {
  const qc = client();
  const stop = keepCopy(qc, "alice", "r1");
  qc.setQueryData(["grants", "alice", "1"], [{ id: 1n, principal: Principal.fromText("aaaaa-aa") }]);
  vi.advanceTimersByTime(1_500);
  stop();
  const fresh = client();
  expect(restoreCopy(fresh, "alice", "r1")).toBe(true);
  const [g] = fresh.getQueryData<{ id: bigint; principal: Principal }[]>(["grants", "alice", "1"])!;
  expect(g.principal.toText()).toBe("aaaaa-aa");
  expect(g.id).toBe(1n);
});

test("maps and sets come back as maps and sets, so Admin can read people's names after a reload (#479)", () => {
  const qc = client();
  const stop = keepCopy(qc, "alice", "r1");
  qc.setQueryData(["people", "names", "alice"], new Map([["aaaaa-aa", { name: "Ann Lee", total: 3n }]]));
  qc.setQueryData(["roles", "alice"], new Set(["Owner", "Staff"]));
  vi.advanceTimersByTime(1_500);
  stop();
  const fresh = client();
  expect(restoreCopy(fresh, "alice", "r1")).toBe(true);
  const names = fresh.getQueryData<Map<string, { name: string; total: bigint }>>(["people", "names", "alice"])!;
  expect(names).toBeInstanceOf(Map);
  expect(names.get("aaaaa-aa")).toEqual({ name: "Ann Lee", total: 3n });
  const roles = fresh.getQueryData<Set<string>>(["roles", "alice"])!;
  expect(roles).toBeInstanceOf(Set);
  expect(roles.has("Owner")).toBe(true);
});
