import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { PosProvider, PosTender, type PosConnectionView } from "../bindings/organization/organization";
import { PosImport, type PosImportActions } from "./PosImport";

const place: PosConnectionView = { unit_id: 21n, unit_name: "Location 2", provider: PosProvider.File, square_location_id: undefined, default_business_line_id: undefined, last_posted_day: undefined };
const csv = "Ticket,Date,Item,Net,Tax,Payment\nA1,05/01/2026,Haircut,50.00,4.00,Visa\nA1,05/01/2026,Color,30.00,2.40,Visa\nA2,05/02/2026,Trim,20.00,1.60,Cash\nA3,bad,Trim,20.00,,Cash\n";

function file(text: string, name = "sales.csv") {
  const f = new File([text], name, { type: "text/csv" });
  Object.defineProperty(f, "arrayBuffer", { value: async () => new TextEncoder().encode(text).buffer });
  return f;
}

test("maps a file, saves the mapping and sends whole sales", async () => {
  const actions: PosImportActions = {
    mapping: vi.fn(async () => undefined),
    saveMapping: vi.fn(async () => {}),
    importLines: vi.fn(async () => ({ sales_seen: 2, sales_new: 1, customers_added: 0, customers_matched: 0 })),
  };
  render(<PosImport places={[place]} actions={actions} />);
  fireEvent.change(screen.getByLabelText(/Sales file/), { target: { files: [file(csv)] } });
  expect(await screen.findByText(/3 lines ready, 2 sales, 1 skipped/)).toBeInTheDocument();
  expect(screen.getByRole("list", { name: "Skipped lines" })).toHaveTextContent("Line 5: the date doesn't match the format");
  fireEvent.click(screen.getByRole("button", { name: "Import sales" }));
  await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("2 sales read, 1 new, 1 already imported"));
  expect(actions.saveMapping).toHaveBeenCalledWith(21n, expect.stringContaining('"sale_id":"Ticket"'));
  const sent = (actions.importLines as ReturnType<typeof vi.fn>).mock.calls[0][1];
  expect(sent).toHaveLength(3);
  expect(sent[2]).toMatchObject({ sale_id: "A2", tender: PosTender.Cash, net_cents: 2000n, tax_cents: 160n });
});

test("no file places shows how to set one up", () => {
  render(<PosImport places={[]} actions={{ mapping: vi.fn(), saveMapping: vi.fn(), importLines: vi.fn() }} />);
  expect(screen.getByText(/sets a place's point of sale to File import/)).toBeInTheDocument();
});
