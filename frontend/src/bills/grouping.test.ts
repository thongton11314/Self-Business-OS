import { BillKind, BillStatus, type BillView } from "../bindings/organization/organization";
import { dueFrom, filtered, groupOf, narrowed, sameNumber, tiles } from "./grouping";

const b = (over: Partial<BillView>): BillView => ({
  id: 1n,
  legal_entity_id: 9n,
  vendor_id: 3n,
  vendor_name: "Glossworks",
  kind: BillKind.Bill,
  status: BillStatus.Posted,
  bill_date: "2026-12-01",
  due_date: "2026-12-20",
  unit_id: 5n,
  total_cents: 10_000n,
  paid_cents: 0n,
  lines: [],
  created_by: "p",
  ...over,
});

test("bills group as late, due in the next 7 days, or later", () => {
  expect(groupOf(b({ due_date: "2026-12-16" }), "2026-12-17")).toBe("late");
  expect(groupOf(b({ due_date: "2026-12-17" }), "2026-12-17")).toBe("week");
  expect(groupOf(b({ due_date: "2026-12-24" }), "2026-12-17")).toBe("week");
  expect(groupOf(b({ due_date: "2026-12-25" }), "2026-12-17")).toBe("later");
  expect(groupOf(b({ due_date: "" }), "2026-12-17")).toBe("later");
});

test("tiles add up what's still owed, leave out credits, paid and waiting bills, and count what waits", () => {
  const all = [
    b({ id: 1n, due_date: "2026-12-07", paid_cents: 2_000n }),
    b({ id: 2n, due_date: "2026-12-10" }),
    b({ id: 3n, due_date: "2026-12-19" }),
    b({ id: 4n, due_date: "2027-01-30" }),
    b({ id: 5n, kind: BillKind.Credit, due_date: "2026-12-07" }),
    b({ id: 6n, status: BillStatus.Paid, paid_cents: 10_000n }),
    b({ id: 7n, status: BillStatus.Submitted }),
  ];
  const t = tiles(all, "2026-12-17");
  expect(t.late).toEqual({ cents: 18_000n, count: 2, oldestDays: 10 });
  expect(t.week).toEqual({ cents: 10_000n, count: 1, next: "2026-12-19" });
  expect(t.later.count).toBe(1);
  expect(t.waiting).toBe(1);
});

test("To pay lists posted bills with something owed, oldest due first", () => {
  const all = [b({ id: 1n, due_date: "2026-12-20" }), b({ id: 2n, due_date: "2026-12-01" }), b({ id: 3n, status: BillStatus.Paid, paid_cents: 10_000n })];
  expect(filtered(all, "toPay").map((x) => x.id)).toEqual([2n, 1n]);
  expect(filtered(all, "paid").map((x) => x.id)).toEqual([3n]);
});

test("search finds a vendor or their invoice number; a place narrows the list", () => {
  const all = [b({ id: 1n, vendor_ref: "GW-11" }), b({ id: 2n, vendor_name: "Power & Light", unit_id: 6n })];
  expect(narrowed(all, undefined, "gw-1").map((x) => x.id)).toEqual([1n]);
  expect(narrowed(all, undefined, "power").map((x) => x.id)).toEqual([2n]);
  expect(narrowed(all, 6n, "").map((x) => x.id)).toEqual([2n]);
});

test("a repeated invoice number from the same vendor is found; void bills and other vendors are not", () => {
  const all = [b({ id: 1n, vendor_ref: "A-1" }), b({ id: 2n, vendor_ref: "B-1", status: BillStatus.Void }), b({ id: 3n, vendor_id: 4n, vendor_ref: "C-1" })];
  expect(sameNumber(all, 3n, " a-1 ")?.id).toBe(1n);
  expect(sameNumber(all, 3n, "B-1")).toBeUndefined();
  expect(sameNumber(all, 3n, "C-1")).toBeUndefined();
  expect(sameNumber(all, 3n, "")).toBeUndefined();
});

test("the due date is the bill date plus the vendor's terms", () => {
  expect(dueFrom("2026-12-14", 14)).toBe("2026-12-28");
  expect(dueFrom("2026-12-20", 30)).toBe("2027-01-19");
  expect(dueFrom("", 30)).toBe("");
});
