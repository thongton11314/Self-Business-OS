// Small, crypto-free parts of the private-details vault (#78), so the app's
// main bundle doesn't carry the vetKeys library: identities and the in-memory
// key cache that sign-out clears. The crypto itself is in vault.ts, loaded
// only when someone opens or saves private details.

export const hrIdentity = (company: bigint, version: number) => new TextEncoder().encode(`hr:${company}:v${version}`);
export const personIdentity = (person: bigint) => new TextEncoder().encode(`person:${person}`);

/** Keys held for this session, by identity; never written to storage. */
export const cache = { keys: new Map<string, unknown>(), publicKey: undefined as unknown };

/** Drops every key held in memory (on sign-out). */
export function forgetKeys(): void {
  cache.keys.clear();
  cache.publicKey = undefined;
}
