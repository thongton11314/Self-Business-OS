// Tasks folded into Home's Needs you (0078, #607): kind chips, bulk approve for
// timesheets, Home's short list, and old /tasks links.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Navigate, Outlet, RouterProvider } from "@tanstack/react-router";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { TaskKindKey, type TaskView } from "../bindings/organization/organization";
import { groupOf, TaskList, UNDO_MS } from "./TasksPage";

function withRouter(ui: ReactNode, at = "/") {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const full = createRoute({ getParentRoute: () => root, path: "/home/needs-you", component: () => <p>Full list</p> });
  const old = createRoute({ getParentRoute: () => root, path: "/tasks", component: () => <Navigate to="/home/needs-you" search={(s: Record<string, unknown>) => s} replace /> });
  const router = createRouter({ routeTree: root.addChildren([page, full, old]), history: createMemoryHistory({ initialEntries: [at] }) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return router;
}

const task = (n: number, kind: TaskKindKey, title: string): TaskView => ({ key: `${kind}:${n}`, kind, id: BigInt(n), title, since_ns: BigInt(n), late: false });
const sheets = [task(1, TaskKindKey.Timesheet, "Timesheet from Anh Le"), task(2, TaskKindKey.Timesheet, "Timesheet from Jessica Lam")];
const claim = task(3, TaskKindKey.Claim, "Expense claim from Kim Ngo: $86.20");
const note = task(4, TaskKindKey.Reminder, "Order polish");

test("every kind belongs to a chip", () => {
  expect(groupOf(TaskKindKey.Timesheet)).toBe("approvals");
  expect(groupOf(TaskKindKey.Bill)).toBe("approvals");
  expect(groupOf(TaskKindKey.Mention)).toBe("reminders");
});

test("the chips count each kind and filter the list", async () => {
  withRouter(<TaskList api={{} as never} tasks={[...sheets, claim, note]} />);
  const approvals = await screen.findByRole("button", { name: "Approvals 3" });
  expect(screen.getByRole("button", { name: "All 4" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Reminders 1" }));
  expect(screen.queryByRole("listitem", { name: claim.title })).toBeNull();
  expect(screen.getByRole("listitem", { name: note.title })).toBeInTheDocument();
  fireEvent.click(approvals);
  expect(screen.getByRole("listitem", { name: claim.title })).toBeInTheDocument();
});

test("timesheets are approved together, each through its own decision, with one Undo", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const decide_task = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  withRouter(<TaskList api={{ decide_task, finish_task: vi.fn() } as never} tasks={[...sheets, claim]} bulk />);
  fireEvent.click(await screen.findByRole("button", { name: "Select all 2 timesheets" }));
  // Claims can't be ticked: only rows that pass every check go together.
  expect(screen.queryByRole("checkbox", { name: `Select ${claim.title}` })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Approve 2 selected" }));
  expect(screen.getByRole("status")).toHaveTextContent("2 decisions waiting to save");
  await act(async () => {
    vi.advanceTimersByTime(UNDO_MS + 10);
  });
  await waitFor(() => expect(decide_task).toHaveBeenCalledTimes(2));
  // Each approval carries its card as shown, so the canister re-checks it (0079).
  expect(decide_task).toHaveBeenCalledWith("Timesheet:1", true, "", sheets[0].title);
  expect(decide_task).toHaveBeenCalledWith("Timesheet:2", true, "", sheets[1].title);
  vi.useRealTimers();
});

test("Home's card shows a few rows and links to the rest", async () => {
  const many = Array.from({ length: 8 }, (_, i) => task(10 + i, TaskKindKey.Reminder, `Reminder ${i + 1}`));
  withRouter(<TaskList api={{} as never} tasks={many} compact={6} />);
  expect(await screen.findAllByRole("button", { name: "Done" })).toHaveLength(6);
  expect(screen.getByRole("link", { name: "See 2 more" })).toHaveAttribute("href", "/home/needs-you");
});

test("an old /tasks link opens Home › Needs you with its filter", async () => {
  const router = withRouter(null, "/tasks?tab=approvals");
  expect(await screen.findByText("Full list")).toBeInTheDocument();
  expect(router.state.location.pathname).toBe("/home/needs-you");
  expect(router.state.location.search).toEqual({ tab: "approvals" });
});
