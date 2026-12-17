import { PosTender } from "../bindings/organization/organization";
import { parseCsv } from "./batch";
import { applyPosMapping, guessPosMapping, posCalls, tenderOf } from "./posfile";

const csv = `Ticket,Date,Item,Net,Tax,Tip,Payment,Fee,Refund
A1,05/01/2026,Haircut,50.00,4.00,10.00,Visa,1.50,
A1,05/01/2026,Color,"1,200.00",96.00,,Visa,,
A2,05/02/2026,Trim,20.00,1.60,,Cash,,(21.60)
,05/02/2026,Trim,20.00,,,Cash,,
A3,13/40/2026,Trim,20.00,,,Cash,,
A4,05/02/2026,Trim,abc,,,Cash,,`;

test("a mapped file gives sale lines and names the bad ones", () => {
  const rows = parseCsv(csv);
  const m = guessPosMapping(Object.keys(rows[0]));
  expect(m).toMatchObject({ sale_id: "Ticket", date: "Date", item: "Item", net: "Net", tax: "Tax", tip: "Tip", tender: "Payment", fee: "Fee", refund: "Refund" });
  const out = applyPosMapping(rows, m);
  expect(out.rows).toHaveLength(3);
  expect(out.rows[0]).toMatchObject({ sale_id: "A1", day: "2026-05-01", net_cents: 5000n, tax_cents: 400n, tip_cents: 1000n, fee_cents: 150n, tender: PosTender.Card });
  expect(out.rows[1].net_cents).toBe(120000n);
  expect(out.rows[2]).toMatchObject({ tender: PosTender.Cash, refund_cents: 2160n });
  expect(out.bad.map((b) => [b.line, b.reason])).toEqual([
    [5, "no sale id"],
    [6, "the date doesn't match the format"],
    [7, "an amount isn't a number"],
  ]);
});

test("tenders and calls", () => {
  expect(tenderOf("MasterCard")).toBe(PosTender.Card);
  expect(tenderOf("CASH")).toBe(PosTender.Cash);
  expect(tenderOf("Gift card")).toBe(PosTender.Other);
  expect(tenderOf("Store credit")).toBe(PosTender.Other);
  expect(tenderOf("")).toBe(PosTender.Card);
  expect(tenderOf("Voucher")).toBe(PosTender.Other);
  const rows = parseCsv(csv);
  const lines = applyPosMapping(rows, guessPosMapping(Object.keys(rows[0]))).rows;
  const calls = posCalls(lines, 2);
  expect(calls.map((c) => c.map((r) => r.sale_id))).toEqual([["A1", "A1"], ["A2"]]);
});

test("customer columns ride along when the file has them (#675)", () => {
  const rows = parseCsv(`Ticket,Date,Item,Net,Customer ID,Customer Name,Email,Phone
B1,05/01/2026,Haircut,50.00,C-7,Ana Lopez,ana@example.com,(214) 555-0101
B2,05/01/2026,Trim,20.00,,,,`);
  const m = guessPosMapping(Object.keys(rows[0]));
  expect(m).toMatchObject({ sale_id: "Ticket", customer_ref: "Customer ID", customer_name: "Customer Name", customer_email: "Email", customer_phone: "Phone" });
  const out = applyPosMapping(rows, m).rows;
  expect(out[0]).toMatchObject({ customer_ref: "C-7", customer_name: "Ana Lopez", customer_email: "ana@example.com", customer_phone: "(214) 555-0101" });
  expect([out[1].customer_ref, out[1].customer_name, out[1].customer_email, out[1].customer_phone]).toEqual([undefined, undefined, undefined, undefined]);
  // A file without customer columns sends none.
  const plain = applyPosMapping(parseCsv(csv), guessPosMapping(Object.keys(parseCsv(csv)[0]))).rows;
  expect(plain[0].customer_email).toBeUndefined();
});
