// Bills to pay (board 145, decision 0098): which group a bill falls in, the
// tiles above the list, and the chip filters. Pure, so the screen and tests share it.
import { BillKind, BillStatus, type BillView } from "../bindings/organization/organization";

export type Group = "late" | "week" | "later";
export type Filter = "toPay" | "waiting" | "drafts" | "paid" | "all" | "byVendor";

const DAY = 86_400_000;

/** Days from `on` to the due date: negative when late. */
export function daysToDue(due: string, on: string): number {
  return Math.round((Date.parse(due) - Date.parse(on)) / DAY);
}

/** Still owed on a posted bill (credits included: a vendor's credit is "to pay" back to us). */
export function owed(b: Pick<BillView, "total_cents" | "paid_cents">): bigint {
  return b.total_cents > b.paid_cents ? b.total_cents - b.paid_cents : 0n;
}

/** A bill still to pay: posted with something owed. */
export function isToPay(b: BillView): boolean {
  return b.status === BillStatus.Posted && owed(b) > 0n;
}

/** Late, due in the next 7 days, or later. A bill without a due date goes to Later. */
export function groupOf(b: Pick<BillView, "due_date">, on: string): Group {
  if (!b.due_date) return "later";
  const d = daysToDue(b.due_date, on);
  if (d < 0) return "late";
  if (d <= 7) return "week";
  return "later";
}

export interface Tile {
  cents: bigint;
  count: number;
  /** Late: the most days late; Next 7 days: the next due date. */
  oldestDays?: number;
  next?: string;
}

/** The tiles: what's late, due in 7 days and later (bills only; credits are not owed out). */
export function tiles(bills: readonly BillView[], on: string): Record<Group, Tile> & { waiting: number } {
  const out: Record<Group, Tile> = { late: { cents: 0n, count: 0 }, week: { cents: 0n, count: 0 }, later: { cents: 0n, count: 0 } };
  for (const b of bills) {
    if (!isToPay(b) || b.kind === BillKind.Credit) continue;
    const g = groupOf(b, on);
    const tile = out[g];
    tile.cents += owed(b);
    tile.count += 1;
    if (g === "late") tile.oldestDays = Math.max(tile.oldestDays ?? 0, -daysToDue(b.due_date, on));
    if (g === "week" && (!tile.next || b.due_date < tile.next)) tile.next = b.due_date;
  }
  return { ...out, waiting: bills.filter((b) => b.status === BillStatus.Submitted).length };
}

/** The bills a chip shows. "To pay" is oldest due first; the others newest first, as the canister lists them. */
export function filtered(bills: readonly BillView[], filter: Filter): BillView[] {
  switch (filter) {
    case "toPay":
      return bills.filter(isToPay).sort((a, b) => (a.due_date < b.due_date ? -1 : a.due_date > b.due_date ? 1 : 0));
    case "waiting":
      return bills.filter((b) => b.status === BillStatus.Submitted);
    case "drafts":
      return bills.filter((b) => b.status === BillStatus.Draft);
    case "paid":
      return bills.filter((b) => b.status === BillStatus.Paid);
    default:
      return [...bills];
  }
}

/** Narrow by place and by a search on the vendor's name or their invoice number. */
export function narrowed(bills: readonly BillView[], place: bigint | undefined, search: string): BillView[] {
  const q = search.trim().toLowerCase();
  return bills.filter((b) => (place === undefined || b.unit_id === place) && (!q || b.vendor_name.toLowerCase().includes(q) || (b.vendor_ref ?? "").toLowerCase().includes(q)));
}

/** Another bill (not void) from the same vendor with the same invoice number, checked before saving. */
export function sameNumber(bills: readonly BillView[], vendor: bigint, ref: string): BillView | undefined {
  const r = ref.trim().toLowerCase();
  if (!r) return undefined;
  return bills.find((b) => b.vendor_id === vendor && b.status !== BillStatus.Void && (b.vendor_ref ?? "").trim().toLowerCase() === r);
}

/** The due date from a bill date and the vendor's terms. */
export function dueFrom(billDate: string, termsDays: number): string {
  const d = new Date(`${billDate}T12:00:00Z`);
  if (Number.isNaN(d.getTime())) return "";
  d.setUTCDate(d.getUTCDate() + termsDays);
  return d.toISOString().slice(0, 10);
}
