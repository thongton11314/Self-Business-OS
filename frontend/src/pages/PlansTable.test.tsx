import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { NodeKindKey, type NodeView } from "../bindings/organization/organization";
import { PlacesTable } from "./PlansOverview";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <a href="/plans">{children}</a> }));

const place = (id: bigint, name: string): NodeView => ({ id, name, kind: NodeKindKey.Location, legal_entity_id: 2n, time_zone: "America/Chicago", archived: false });

test("Plans is one table, and Start all starts every place without a plan (#579)", async () => {
  const start_budget = vi.fn(async (unit: bigint) => ({ __kind__: "Ok" as const, Ok: unit * 10n }));
  const fill_budget_from_last_year = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  const api = {
    budget_versions: async () => ({ __kind__: "Ok" as const, Ok: { versions: [], can_draft: true } }),
    start_budget,
    fill_budget_from_last_year,
  };
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <AuthValueProvider value={{ api, principal: "p" } as unknown as Auth}>
        <PlacesTable units={[place(5n, "Lotus Petal Frisco"), place(6n, "Lotus Petal Richardson")]} yearOf={() => 2027} />
      </AuthValueProvider>
    </QueryClientProvider>,
  );
  expect(screen.getByRole("table")).toBeInTheDocument();
  expect(screen.getByRole("rowheader", { name: "Lotus Petal Frisco" })).toBeInTheDocument();
  fireEvent.click(await screen.findByRole("button", { name: "Start all 2 from last year +5%" }));
  await waitFor(() => expect(start_budget).toHaveBeenCalledTimes(2));
  await waitFor(() => expect(fill_budget_from_last_year).toHaveBeenCalledWith(50n, 5));
});
