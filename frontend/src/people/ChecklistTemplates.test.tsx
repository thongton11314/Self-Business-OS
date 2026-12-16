import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { ChecklistKind, NodeKindKey, type HrTemplateView } from "../bindings/organization/organization";
import { ChecklistTemplates, toItems, toRows, type TemplateApi } from "./ChecklistTemplates";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

const builtIn: HrTemplateView = {
  company_id: 1n,
  kind: ChecklistKind.Onboarding,
  source: "built_in",
  items: [{ item: "Equipment ready", owner_role: "location_manager", due_offset_days: -3, needs_review: false }],
};

function fakeApi() {
  return {
    list_nodes: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: [{ id: 1n, name: "Lotus Petal Nails & Spa LLC", kind: NodeKindKey.LegalEntity, archived: false }] })),
    list_catalogs: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: { job_titles: [{ id: 7n, name: "Nail technician", archived: false }], programs: [], business_lines: [] } })),
    hr_template: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: builtIn })),
    save_hr_template: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })),
  } as unknown as TemplateApi & { hr_template: ReturnType<typeof vi.fn>; save_hr_template: ReturnType<typeof vi.fn> };
}

test("rows keep the due offset as typed and only whole numbers save", () => {
  const rows = toRows(builtIn.items);
  expect(rows[0].due).toBe("-3");
  expect(toItems([{ ...rows[0], due: " 2 " }])![0].due_offset_days).toBe(2);
  expect(toItems([{ ...rows[0], due: "" }])![0].due_offset_days).toBeUndefined();
  expect(toItems([{ ...rows[0], due: "1.5" }])).toBeUndefined();
});

test("HR edits a job title's onboarding items and saves them", async () => {
  const api = fakeApi();
  wrap(<ChecklistTemplates api={api} />);
  expect(await screen.findByText("The built-in list")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Job title"), { target: { value: "7" } });
  await waitFor(() => expect(api.hr_template).toHaveBeenLastCalledWith(1n, 7n, ChecklistKind.Onboarding));
  fireEvent.click(await screen.findByRole("button", { name: "Add an item" }));
  // A blank item can't be saved; the button says why.
  expect(screen.getByText("Every item needs words")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Item 2"), { target: { value: "Training planned" } });
  fireEvent.change(screen.getAllByLabelText("Waits on")[1], { target: { value: "hr_manager" } });
  fireEvent.change(screen.getAllByLabelText("Due (days)")[1], { target: { value: "-1" } });
  fireEvent.click(screen.getAllByLabelText("HR reviews")[1]);
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() =>
    expect(api.save_hr_template).toHaveBeenCalledWith({
      company_id: 1n,
      job_title_id: 7n,
      kind: ChecklistKind.Onboarding,
      items: [
        { item: "Equipment ready", owner_role: "location_manager", due_offset_days: -3, needs_review: false },
        { item: "Training planned", owner_role: "hr_manager", due_offset_days: -1, needs_review: true, tag: undefined },
      ],
    }),
  );
  expect(await screen.findByText(/Saved\. New hires/)).toBeInTheDocument();
});
