// Authenticator codes (#288): the canister refuses a high-risk change with a
// message starting "code-required:" or "code-setup-required:" when the caller's
// role requires codes. `ok()` reports that here and the shell asks for a code.
export const CODE_REQUIRED = "code-required:";
export const SETUP_REQUIRED = "code-setup-required:";
export const CODE_EVENT = "bos:code-needed";

export type CodeNeed = "code" | "setup";

/** The kind of code a refusal asks for, if any. */
export function codeNeed(denied: string): CodeNeed | undefined {
  if (denied.startsWith(SETUP_REQUIRED)) return "setup";
  if (denied.startsWith(CODE_REQUIRED)) return "code";
  return undefined;
}

export function announceCodeNeed(need: CodeNeed): void {
  if (typeof window !== "undefined") window.dispatchEvent(new CustomEvent<CodeNeed>(CODE_EVENT, { detail: need }));
}

/** RFC 4648 base32 without padding, as authenticator apps expect. */
export function base32(bytes: Uint8Array): string {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  let bits = 0;
  let value = 0;
  let out = "";
  for (const b of bytes) {
    value = (value << 8) | b;
    bits += 8;
    while (bits >= 5) {
      out += alphabet[(value >>> (bits - 5)) & 31];
      bits -= 5;
    }
  }
  if (bits > 0) out += alphabet[(value << (5 - bits)) & 31];
  return out;
}

/** The otpauth link an authenticator app reads from the QR code. */
export function otpauthUrl(secret: Uint8Array, account: string): string {
  const label = encodeURIComponent(`Business OS:${account}`);
  return `otpauth://totp/${label}?secret=${base32(secret)}&issuer=Business%20OS&algorithm=SHA1&digits=6&period=30`;
}
