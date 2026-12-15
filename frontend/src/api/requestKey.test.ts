import { withRequestKey } from "./requestKey";

test("a retry after no answer sends the same key; after an answer the next save is new", async () => {
  const keys: string[] = [];
  const lost = (k: string) => {
    keys.push(k);
    return Promise.reject(new Error("connection lost"));
  };
  const answered = (k: string) => {
    keys.push(k);
    return Promise.resolve("saved");
  };
  await expect(withRequestKey("record_bill_payment", [4n, 10_000n], lost)).rejects.toThrow("connection lost");
  await expect(withRequestKey("record_bill_payment", [4n, 10_000n], answered)).resolves.toBe("saved");
  expect(keys[1]).toBe(keys[0]);
  expect(keys[0]).toMatch(/^[0-9a-f-]{36}$/);
  // Saving the same payment again on purpose gets a new key.
  await withRequestKey("record_bill_payment", [4n, 10_000n], answered);
  expect(keys[2]).not.toBe(keys[1]);
  // A different request is a different key.
  await withRequestKey("record_bill_payment", [4n, 20_000n], answered);
  expect(keys[3]).not.toBe(keys[2]);
});
