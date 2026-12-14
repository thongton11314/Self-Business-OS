import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { BillingMethod, InvoiceDelivery, type ClientView, type JobSiteView } from "../bindings/organization/organization";
import { JobSitesPanel } from "./JobSites";

function wrap(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  return render(<RouterProvider router={createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) })} />);
}

const client: ClientView = {
  id: 4n,
  legal_entity_id: 1n,
  name: "Harbor Dental",
  email: "",
  billing_method: BillingMethod.Fixed,
  hourly_rate_cents: 0n,
  terms_days: 15,
  delivery: InvoiceDelivery.Link,
  unit_id: 2n,
  business_line_id: undefined,
  archived: false,
};
const site: JobSiteView = {
  id: 9n,
  client_id: 4n,
  client_name: "Harbor Dental",
  name: "Main office",
  address: "1 Sample St",
  lat_e6: undefined,
  lng_e6: undefined,
  next_visit_on: "2026-12-17",
  next_visit_note: "Cleaning 9:00",
  this_week: true,
  nearest_name: undefined,
  nearest_m: undefined,
  can_edit: true,
};

test("lists a client's sites, adds one and archives one", async () => {
  const list = vi.fn(async () => [site]);
  const save = vi.fn(async () => 10n);
  const archive = vi.fn(async () => null);
  wrap(<JobSitesPanel client={client} canEdit actions={{ list, save, archive }} onClose={() => {}} />);
  expect(await screen.findByText(/Next visit 2026-12-17 · Cleaning 9:00 · not on the map yet/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add a job site" }));
  fireEvent.change(screen.getByLabelText("Site name"), { target: { value: "Annex" } });
  fireEvent.change(screen.getByLabelText("Address"), { target: { value: "2 Sample St" } });
  fireEvent.click(screen.getByRole("button", { name: "Save site" }));
  await waitFor(() => expect(save).toHaveBeenCalledWith({ id: 0n, client_id: 4n, name: "Annex", address: "2 Sample St", next_visit_note: "" }));
  fireEvent.click(screen.getByRole("button", { name: "Archive Main office" }));
  await waitFor(() => expect(archive).toHaveBeenCalledWith(9n));
});

test("someone who only reads sees no edit buttons", async () => {
  wrap(<JobSitesPanel client={client} canEdit={false} actions={{ list: async () => [site], save: vi.fn(), archive: vi.fn() }} onClose={() => {}} />);
  await screen.findByText("Main office");
  expect(screen.queryByRole("button", { name: "Add a job site" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Archive Main office" })).toBeNull();
});
