// Sharing the provider's verified email at sign-in (#394, decision 0046 Q2).
// Internet Identity signs the Google, Apple or Microsoft account's verified
// email together with a single-use nonce from our canister; the bundle rides
// on one call (`sender_info`) and the canister checks it and keeps it beside
// the sign-in. It never decides what the person may do.
import { scopedKeys, type SignedAttributes } from "@icp-sdk/auth/client";
import type { Identity } from "@icp-sdk/core/agent";
import { AttributesIdentity } from "@icp-sdk/core/identity";
import { Principal } from "@icp-sdk/core/principal";
import { ok, organizationApi, publicApi } from "../api/organization";
import type { SignInWay } from "./ways";

/** Internet Identity's backend canister, which signs attribute bundles. */
export const INTERNET_IDENTITY = "rdmx6-jaaaa-aaaaa-aaadq-cai";

export type Provider = Exclude<SignInWay, "passkey">;

export const isProvider = (w: SignInWay | undefined): w is Provider => w === "google" || w === "apple" || w === "microsoft";

/** The one attribute we ask for: the provider's verified email. */
export const emailKeys = (p: Provider): string[] => scopedKeys({ openIdProvider: p, keys: ["verified_email"] });

/** A fresh single-use nonce from the canister (asked before sign-in, so anonymously). */
export async function nonce(): Promise<Uint8Array> {
  const api = await publicApi();
  return Uint8Array.from(ok(await api._internet_identity_sign_in_start()));
}

/** Hands the signed bundle to the canister on a call made as `identity`. */
export async function finish(identity: Identity, attributes: SignedAttributes): Promise<void> {
  const wrapped = new AttributesIdentity({ inner: identity, attributes, signer: { canisterId: Principal.fromText(INTERNET_IDENTITY) } });
  const api = await organizationApi(wrapped);
  ok(await api._internet_identity_sign_in_finish());
}

/** The last five characters of a sign-in, so a manager can check it is the right person. */
export const signInEnding = (principal: string) => principal.replace(/-/g, "").slice(-5);
