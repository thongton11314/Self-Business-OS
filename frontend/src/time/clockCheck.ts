// Clock-in check (#444, decision 0057): Face ID or a fingerprint through a
// passkey for this app, or a small front-camera photo. The face never leaves the
// phone: the canister keeps only the passkey's public key and checks each
// signature over a one-time challenge it gave out.
import type { Api } from "../api/organization";
import { ok } from "../api/organization";
import type { ClockProof, NewFaceId } from "../bindings/organization/organization";
import { shrinkImage } from "../api/files";

const KEY = "bos.clockFaceId";

/** Credential ids set up on this phone, per person (base64). */
function stored(): Record<string, string[]> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, string[]>;
  } catch {
    return {};
  }
}

const b64 = (b: Uint8Array) => btoa(String.fromCharCode(...b));
const unb64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

/** This phone's Face ID keys for the person that the canister still knows. */
export function keysOnThisPhone(who: string | undefined, known: readonly Uint8Array[]): Uint8Array[] {
  if (!who) return [];
  const mine = new Set(stored()[who] ?? []);
  return known.filter((k) => mine.has(b64(k)));
}

function remember(who: string, id: Uint8Array) {
  const all = stored();
  all[who] = [...new Set([...(all[who] ?? []), b64(id)])];
  localStorage.setItem(KEY, JSON.stringify(all));
}

/** Whether this phone can check a face, finger or screen lock. */
export async function faceIdAvailable(): Promise<boolean> {
  try {
    return typeof PublicKeyCredential !== "undefined" && (await PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable());
  } catch {
    return false;
  }
}

const buf = (b: Uint8Array) => b as BufferSource;

/** Sets up Face ID on this phone once: a passkey for clocking in. */
export async function setUpFaceId(api: Api, who: string, name: string): Promise<Uint8Array> {
  const challenge = ok(await api.clock_check_challenge(true));
  const userId = crypto.getRandomValues(new Uint8Array(16));
  const cred = (await navigator.credentials.create({
    publicKey: {
      challenge: buf(challenge),
      rp: { name: "Business OS" },
      user: { id: buf(userId), name: `${name} · clock-in`, displayName: name },
      pubKeyCredParams: [{ type: "public-key", alg: -7 }],
      authenticatorSelection: { authenticatorAttachment: "platform", userVerification: "required", residentKey: "discouraged" },
      attestation: "none",
      timeout: 60_000,
    },
  })) as PublicKeyCredential | null;
  if (!cred) throw new Error("Face ID wasn't set up.");
  const res = cred.response as AuthenticatorAttestationResponse;
  const spki = res.getPublicKey();
  if (!spki) throw new Error("This phone can't use Face ID here.");
  const key: NewFaceId = {
    credential_id: new Uint8Array(cred.rawId),
    public_key: new Uint8Array(spki),
    authenticator_data: new Uint8Array(res.getAuthenticatorData()),
    client_data_json: new Uint8Array(res.clientDataJSON),
  };
  ok(await api.add_clock_face_id(key));
  remember(who, key.credential_id);
  return key.credential_id;
}

/** Asks the phone for Face ID and returns the signed answer for the clock-in. */
export async function faceIdProof(api: Api, keys: readonly Uint8Array[]): Promise<ClockProof> {
  const challenge = ok(await api.clock_check_challenge(false));
  const cred = (await navigator.credentials.get({
    publicKey: {
      challenge: buf(challenge),
      allowCredentials: keys.map((id) => ({ type: "public-key" as const, id: buf(id) })),
      userVerification: "required",
      timeout: 60_000,
    },
  })) as PublicKeyCredential | null;
  if (!cred) throw new Error("Face ID didn't finish.");
  const res = cred.response as AuthenticatorAssertionResponse;
  return {
    __kind__: "FaceId",
    FaceId: {
      credential_id: new Uint8Array(cred.rawId),
      authenticator_data: new Uint8Array(res.authenticatorData),
      client_data_json: new Uint8Array(res.clientDataJSON),
      signature: new Uint8Array(res.signature),
    },
  };
}

/** About 30 KB: enough for a manager to see who it is. */
export const PHOTO_TARGET_BYTES = 30 * 1024;

/** A front-camera photo, shrunk small, for the clock-in. */
export async function photoProof(file: Blob, shrink: (f: Blob) => Promise<Blob> = (f) => shrinkImage(f, undefined, undefined, PHOTO_TARGET_BYTES)): Promise<ClockProof> {
  const small = await shrink(file);
  return { __kind__: "Photo", Photo: new Uint8Array(await small.arrayBuffer()) };
}

export const skipped = (reason: string): ClockProof => ({ __kind__: "Skipped", Skipped: reason });

export { b64 as toBase64, unb64 as fromBase64 };
