// One-tap sign-in (#393, decision 0046 Q1): which button a person sees first.
// The device keeps only the name of the way last used, never who signed in.

export type SignInWay = "google" | "apple" | "microsoft" | "passkey";

export const WAYS: readonly SignInWay[] = ["google", "apple", "microsoft", "passkey"];

const KEY = "bos.signInWay";

export function isWay(v: unknown): v is SignInWay {
  return typeof v === "string" && (WAYS as readonly string[]).includes(v);
}

/** The way this device signed in with last, if any. */
export function lastWay(): SignInWay | undefined {
  const v = localStorage.getItem(KEY);
  return isWay(v) ? v : undefined;
}

export function rememberWay(way: SignInWay): void {
  localStorage.setItem(KEY, way);
}
