// Salary, date of birth and home address, sealed in the browser with vetKeys
// (#78; design doc "vetKeys key handling"). Fields are encrypted with
// identity-based encryption to the company's HR identity and to the person's
// own; the canister only stores ciphertext. Keys come from the canister
// encrypted to a one-time transport key, are checked against the canister's
// public key, live in memory only, and are dropped on sign-out.
import { DerivedPublicKey, EncryptedVetKey, IbeCiphertext, IbeIdentity, IbeSeed, TransportSecretKey, type VetKey } from "@dfinity/vetkeys";
import { ok, type Api } from "../api/organization";
import { cache } from "./keys";

export { forgetKeys, hrIdentity, personIdentity } from "./keys";

export type VaultApi = Pick<Api, "sensitive_public_key" | "sensitive_key">;

/** What is sealed: all optional. Pay is in cents per hour or per year. */
export interface SensitiveFields {
  pay_cents?: number;
  pay_per?: "hour" | "year";
  date_of_birth?: string;
  home_address?: string;
}

const keys = cache.keys as Map<string, VetKey>;

async function dpk(api: VaultApi): Promise<DerivedPublicKey> {
  if (!cache.publicKey) cache.publicKey = DerivedPublicKey.deserialize(ok(await api.sensitive_public_key()).public_key);
  return cache.publicKey as DerivedPublicKey;
}

/** Seals fields to an identity (no key needed to encrypt). */
export async function seal(api: VaultApi, identity: Uint8Array, f: SensitiveFields): Promise<Uint8Array> {
  return sealJson(api, identity, f);
}

/** Seals any JSON value to an identity, such as a review's text (#536). */
export async function sealJson(api: VaultApi, identity: Uint8Array, value: unknown): Promise<Uint8Array> {
  const msg = new TextEncoder().encode(JSON.stringify(value));
  return IbeCiphertext.encrypt(await dpk(api), IbeIdentity.fromBytes(identity), msg, IbeSeed.random()).serialize();
}

/** The company's HR key (a version, or the current one) or the caller's own. Cached for the session. */
export async function key(api: VaultApi, target: { company: bigint; version?: number } | "me"): Promise<{ vetKey: VetKey; version: number }> {
  const want = target === "me" ? { __kind__: "Me" as const, Me: null } : { __kind__: "Company" as const, Company: { company_id: target.company, version: target.version } };
  const cacheKey = target === "me" ? "me" : `hr:${target.company}:v${target.version ?? "current"}`;
  const hit = keys.get(cacheKey);
  if (hit) return { vetKey: hit, version: target === "me" ? 1 : (target.version ?? Number(cacheKey.split(":v")[1])) };
  const tsk = TransportSecretKey.random();
  const k = ok(await api.sensitive_key(want, tsk.publicKeyBytes()));
  const vetKey = EncryptedVetKey.deserialize(k.encrypted_key).decryptAndVerify(tsk, await dpk(api), k.identity);
  keys.set(cacheKey, vetKey);
  if (target !== "me") keys.set(`hr:${target.company}:v${k.version}`, vetKey);
  return { vetKey, version: k.version };
}

export function open(vetKey: VetKey, ciphertext: Uint8Array): SensitiveFields {
  return openJson(vetKey, ciphertext) as SensitiveFields;
}

/** Opens a JSON value sealed with `sealJson`. */
export function openJson(vetKey: VetKey, ciphertext: Uint8Array): unknown {
  const plain = IbeCiphertext.deserialize(ciphertext).decrypt(vetKey);
  return JSON.parse(new TextDecoder().decode(plain));
}
