// The Ask side panel (#388, board 46).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { AskOutcome } from "../bindings/organization/organization";
import { AskScreen } from "./Ask";
import { lookingAt } from "./AskPanel";

test("the panel names the screen and its filters", () => {
  const t = (k: string) => ({ "menu.bills": "Bills and invoices" })[k] ?? k;
  expect(lookingAt("/bills?tab=bills&location=12", t as never)).toBe("Bills and invoices · tab: bills · location: 12");
  expect(lookingAt("/admin/payroll", t as never)).toBe("/admin/payroll");
});

test("a question from the panel goes with the screen's address", async () => {
  const ask = vi.fn(async () => ({
    __kind__: "Ok" as const,
    Ok: { outcome: AskOutcome.Answered, answer: "Two can wait.", placeholders: [], links: [], drafts: [], scenarios: [], steps: [], follow_ups: [] },
  }));
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/bills", component: () => <AskScreen api={{ ask, save_scenario: vi.fn() } as never} screen="/bills?tab=bills" compact /> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/bills"] }) });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  expect(screen.queryByRole("heading", { level: 1 })).not.toBeInTheDocument();
  fireEvent.change(await screen.findByLabelText("Your question"), { target: { value: "Which of these can wait?" } });
  fireEvent.click(screen.getByRole("button", { name: "Ask" }));
  await waitFor(() => expect(ask).toHaveBeenCalledWith({ question: "Which of these can wait?", follow_up: undefined, screen: "/bills?tab=bills" }));
  expect(await screen.findByText("Two can wait.")).toBeInTheDocument();
});
