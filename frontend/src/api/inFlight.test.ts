import { Principal } from "@icp-sdk/core/principal";
import { callKey, onceInFlight } from "./inFlight";

function fakeActor() {
  const calls: unknown[][] = [];
  const pending: Array<(v: string) => void> = [];
  const actor = {
    record_bill_payment: (...args: unknown[]) => {
      calls.push(args);
      return new Promise<string>((resolve) => pending.push(resolve));
    },
    version: "1",
  };
  return { actor, calls, pending };
}

test("a double tap reaches the canister once and both get the result", async () => {
  const { actor, calls, pending } = fakeActor();
  const api = onceInFlight(actor);
  const a = api.record_bill_payment(4n, "2026-12-15", 10_000n, 7n);
  const b = api.record_bill_payment(4n, "2026-12-15", 10_000n, 7n);
  expect(calls).toHaveLength(1);
  pending[0]("ok");
  await expect(a).resolves.toBe("ok");
  await expect(b).resolves.toBe("ok");
  // Once it has finished, the same call goes through again (a real second payment).
  void api.record_bill_payment(4n, "2026-12-15", 10_000n, 7n);
  expect(calls).toHaveLength(2);
  expect(api.version).toBe("1");
});

test("different arguments are different calls, and a failure is shared then cleared", async () => {
  const { actor, calls, pending } = fakeActor();
  const api = onceInFlight({
    ...actor,
    fail: () => Promise.reject(new Error("refused")),
  });
  void api.record_bill_payment(4n, "2026-12-15", 10_000n, 7n);
  void api.record_bill_payment(4n, "2026-12-15", 20_000n, 7n);
  expect(calls).toHaveLength(2);
  pending.forEach((r) => r("ok"));
  await expect(api.fail()).rejects.toThrow("refused");
  await expect(api.fail()).rejects.toThrow("refused");
});

test("keys tell bigints, bytes and principals apart", () => {
  expect(callKey([1n])).not.toBe(callKey([1]));
  expect(callKey([new Uint8Array([1, 2])])).not.toBe(callKey([new Uint8Array([1, 3])]));
  const p = Principal.fromText("aaaaa-aa");
  expect(callKey([{ who: p }])).toBe(callKey([{ who: Principal.fromText("aaaaa-aa") }]));
  expect(callKey([{ who: p }])).not.toBe(callKey([{ who: Principal.anonymous() }]));
});
