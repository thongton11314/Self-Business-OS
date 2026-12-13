// Invoice arithmetic, the same as the canister's: quantities in thousandths,
// line amounts rounded half up to the cent.

/** "1.5" → 1500n thousandths; blank or bad input is null. */
export function parseQty(text: string): bigint | null {
  const m = /^(\d{1,7})(?:\.(\d{0,3}))?$/.exec(text.trim());
  if (!m) return null;
  const q = BigInt(m[1]) * 1000n + BigInt((m[2] ?? "").padEnd(3, "0") || "0");
  return q > 0n ? q : null;
}

/** 1500n → "1.5". */
export function qtyText(milli: bigint): string {
  const whole = milli / 1000n;
  const frac = (milli % 1000n).toString().padStart(3, "0").replace(/0+$/, "");
  return frac ? `${whole}.${frac}` : `${whole}`;
}

/** Quantity × price, rounded half up to the cent. */
export function lineAmount(qtyMilli: bigint, priceCents: bigint): bigint {
  return (qtyMilli * priceCents + 500n) / 1000n;
}

/** Days from `a` to `b` (YYYY-MM-DD), negative when `b` is earlier. */
export function daysBetween(a: string, b: string): number {
  return Math.round((Date.parse(`${b}T00:00:00Z`) - Date.parse(`${a}T00:00:00Z`)) / 86_400_000);
}
