import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { AskOutcome, BasisKey, StatementKind, type AskReply, type AssistantOverview } from "../bindings/organization/organization";
import { linkFilters } from "../pages/ReportsPage";
import { AskScreen, restore, route } from "./Ask";
import { AskSettingsForm, usageText } from "./AskSettings";

function withRouter(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/ask", component: () => <>{ui}</> });
  const reports = createRoute({ getParentRoute: () => root, path: "/reports", component: () => <p>Reports screen</p> });
  const router = createRouter({ routeTree: root.addChildren([page, reports]), history: createMemoryHistory({ initialEntries: ["/ask"] }) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

test("placeholders are put back in the browser", () => {
  const ps = [
    { token: "[P1]", value: "Alex Example" },
    { token: "[P2]", value: "alex@example.com" },
  ];
  expect(restore("[P1] wrote from [P2]; [P1] again. [P9] stays.", ps)).toBe("Alex Example wrote from alex@example.com; Alex Example again. [P9] stays.");
});

test("links split into a route and its search", () => {
  expect(route("/reports?kind=pnl&scope=c3&from=202601&to=202612")).toEqual({
    to: "/reports",
    search: { kind: "pnl", scope: "c3", from: "202601", to: "202612" },
  });
  expect(route("/")).toEqual({ to: "/", search: {} });
});

test("Reports reads filters from an Ask link and ignores bad ones", () => {
  expect(linkFilters("?kind=balance_sheet&scope=u7&from=202601&to=202606&basis=cash")).toEqual({
    scope: "u7",
    from: 202601,
    to: 202606,
    view: StatementKind.BalanceSheet,
    basis: BasisKey.Cash,
  });
  expect(linkFilters("?kind=nope&scope=x1&from=2026&to=abc")).toEqual({ scope: undefined, from: undefined, to: undefined, view: undefined, basis: undefined });
});

test("asking shows the answer with names put back, and Open this goes to the screen", async () => {
  const reply: AskReply = {
    outcome: AskOutcome.Answered,
    answer: "Sales were $12,400 last month. [P1] approved the most.",
    placeholders: [{ token: "[P1]", value: "Alex Example" }],
    links: [{ label: "Open the profit and loss", path: "/reports?kind=pnl&scope=org&from=202611&to=202611" }],
    drafts: [],
  };
  const ask = vi.fn().mockResolvedValue({ __kind__: "Ok", Ok: reply });
  const router = withRouter(<AskScreen api={{ ask }} />);
  fireEvent.click(await screen.findByRole("button", { name: "How did we do last month?" }));
  expect(await screen.findByText("Sales were $12,400 last month. Alex Example approved the most.")).toBeTruthy();
  expect(ask).toHaveBeenCalledWith({ question: "How did we do last month?" });
  fireEvent.click(screen.getByRole("button", { name: "Open the profit and loss" }));
  await waitFor(() => expect(router.state.location.pathname).toBe("/reports"));
  expect(router.state.location.search).toMatchObject({ kind: "pnl", scope: "org" });
});

test("a paused reply is shown as a plain sentence", async () => {
  const reply: AskReply = { outcome: AskOutcome.Paused, answer: "Ask is paused until the owner sets a monthly spend limit in Admin.", placeholders: [], links: [], drafts: [] };
  const ask = vi.fn().mockResolvedValue({ __kind__: "Ok", Ok: reply });
  withRouter(<AskScreen api={{ ask }} />);
  fireEvent.change(await screen.findByLabelText("Your question"), { target: { value: "Any news?" } });
  fireEvent.click(screen.getByRole("button", { name: "Ask" }));
  expect(await screen.findByText(/paused until the owner/)).toBeTruthy();
});

const overview = (over: Partial<AssistantOverview> = {}): AssistantOverview => ({
  month: "2026-12",
  spent_micros: 420_000n,
  questions: 14,
  connected: true,
  can_set_cap: true,
  models: [
    { id: "claude-opus-5-5", name: "Claude Opus 5.5", input_cents_per_million: 400n, output_cents_per_million: 2000n },
    { id: "claude-haiku-5-5", name: "Claude Haiku 5.5", input_cents_per_million: 10n, output_cents_per_million: 50n },
  ],
  settings: { enabled: true, model: "claude-opus-5-5", daily_limit: 30, monthly_cap_cents: 2000n, roles_off: [] },
  ...over,
});

test("usage reads as a sentence, and a $0 limit says Ask is paused", () => {
  expect(usageText(overview())).toBe("This month (2026-12): 14 questions, about $0.42 of $20.00.");
  expect(usageText(overview({ settings: { ...overview().settings, monthly_cap_cents: 0n } }))).toMatch(/Paused/);
});

test("an owner saves the limit, model and roles", () => {
  const onSave = vi.fn();
  render(<AskSettingsForm overview={overview()} saving={false} onSave={onSave} />);
  fireEvent.change(screen.getByLabelText("Monthly spend limit (US dollars)"), { target: { value: "35.50" } });
  fireEvent.change(screen.getByLabelText("Model"), { target: { value: "claude-haiku-5-5" } });
  fireEvent.click(screen.getByLabelText("Staff"));
  fireEvent.click(screen.getByRole("button", { name: "Save Ask settings" }));
  expect(onSave).toHaveBeenCalledWith({ enabled: true, daily_limit: 30, monthly_cap_cents: 3550n, model: "claude-haiku-5-5", roles_off: ["staff"] });
});

test("an admin can't change the limit or the model", () => {
  const onSave = vi.fn();
  render(<AskSettingsForm overview={overview({ can_set_cap: false })} saving={false} onSave={onSave} />);
  expect((screen.getByLabelText("Monthly spend limit (US dollars)") as HTMLInputElement).disabled).toBe(true);
  expect((screen.getByLabelText("Model") as HTMLSelectElement).disabled).toBe(true);
  fireEvent.change(screen.getByLabelText("Questions per person per day"), { target: { value: "10" } });
  fireEvent.click(screen.getByRole("button", { name: "Save Ask settings" }));
  expect(onSave).toHaveBeenCalledWith({ enabled: true, daily_limit: 10, monthly_cap_cents: 2000n, model: "claude-opus-5-5", roles_off: [] });
});
