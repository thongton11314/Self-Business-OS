import { callKey } from "./inFlight";

/**
 * Keys for money saves that are safe to retry (#456). A save keeps its random
 * key until the canister answers, so pressing save again after a dropped
 * connection sends the same key, and the canister returns the first result
 * instead of saving a second time. Any answer, saved or refused, ends the key:
 * saving the same thing again afterwards on purpose is a new save. A different
 * request is a different key.
 */
const waiting = new Map<string, string>();

export async function withRequestKey<T>(method: string, request: unknown[], call: (key: string) => Promise<T>): Promise<T> {
  const id = `${method}:${callKey(request)}`;
  let key = waiting.get(id);
  if (!key) {
    key = crypto.randomUUID();
    waiting.set(id, key);
  }
  // A thrown error (no answer) keeps the key for the retry.
  const answer = await call(key);
  waiting.delete(id);
  return answer;
}
