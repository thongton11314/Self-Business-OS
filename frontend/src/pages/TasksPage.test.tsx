import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { vi } from "vitest";
import { TaskKindKey, type TaskView } from "../bindings/organization/organization";
import { AddReminder, dueLabel, TaskList, UNDO_MS } from "./TasksPage";
import { loadVietnamese, setLanguage } from "../i18n";

function withRouter(ui: ReactNode) {
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: () => <>{ui}</> });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const claim: TaskView = {
  key: "claim:4",
  kind: TaskKindKey.Claim,
  id: 4n,
  title: "Expense claim from Ann: $30.00 at Corner Cafe",
  since_ns: 1n,
  due_date: "2026-12-15",
  late: true,
  path: "/expenses",
};
const reminder: TaskView = { key: "task:2", kind: TaskKindKey.Reminder, id: 2n, title: "Order napkins", since_ns: 2n, due_date: "2026-12-20", late: false };

test("due dates read as a day", () => {
  expect(dueLabel("2026-12-15")).toBe("Due Tue, Dec 15");
});

test("approvals link to where they are decided and reminders can be finished", async () => {
  const finish_task = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  withRouter(<TaskList api={{ finish_task } as never} tasks={[claim, reminder]} />);
  const row = await screen.findByRole("listitem", { name: claim.title });
  expect(row).toHaveTextContent("Late · Due Tue, Dec 15");
  expect(screen.getByRole("link", { name: claim.title })).toHaveAttribute("href", "/expenses");
  expect(screen.getByText("2 open · 1 late")).toBeInTheDocument();
  expect(screen.getAllByRole("button", { name: "Done" })).toHaveLength(1);
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  await waitFor(() => expect(finish_task).toHaveBeenCalledWith(2n));
});

test("bills and mentions open the exact tab and record (#365)", async () => {
  const bill: TaskView = { key: "bill:7", kind: TaskKindKey.Bill, id: 7n, title: "Bill from Acme", since_ns: 1n, late: false, path: "/bills?tab=bills&bill=7" };
  const mention: TaskView = { key: "task:3", kind: TaskKindKey.Mention, id: 3n, title: "Ann mentioned you", since_ns: 1n, late: false, record: "directive:2", path: "/oversight?tab=directives" };
  withRouter(<TaskList api={{ finish_task: vi.fn() } as never} tasks={[bill, mention]} />);
  expect(await screen.findByRole("link", { name: bill.title })).toHaveAttribute("href", "/bills?tab=bills&bill=7");
  expect(screen.getByRole("link", { name: mention.title })).toHaveAttribute("href", "/oversight?tab=directives");
});

test("an empty inbox says so", async () => {
  withRouter(<TaskList api={{} as never} tasks={[]} />);
  expect(await screen.findByText(/Nothing waits for you/)).toBeInTheDocument();
});

test("a reminder is added with an optional due date", async () => {
  const add_reminder = vi.fn(async () => ({ __kind__: "Ok" as const, Ok: 9n }));
  withRouter(<AddReminder api={{ add_reminder } as never} />);
  const add = await screen.findByRole("button", { name: "Add reminder" });
  expect(add).toBeDisabled();
  fireEvent.change(screen.getByLabelText("What"), { target: { value: "Call the landlord" } });
  fireEvent.click(add);
  await waitFor(() => expect(add_reminder).toHaveBeenCalledWith({ title: "Call the landlord", due_date: undefined }));
});

test("given a task ticked done, when the save is in flight, then it is already gone, and a failure puts it back with a message (#44)", async () => {
  let fail!: (e: Error) => void;
  const finish_task = vi.fn(() => new Promise<never>((_, reject) => (fail = reject)));
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  qc.setQueryData(["tasks", "me"], [claim, reminder]);
  function Inbox() {
    const tasks = useQuery({ queryKey: ["tasks", "me"], queryFn: async () => [claim, reminder] as readonly TaskView[] });
    return <TaskList api={{ finish_task } as never} tasks={tasks.data ?? []} />;
  }
  const root = createRootRoute({ component: Outlet });
  const page = createRoute({ getParentRoute: () => root, path: "/", component: Inbox });
  const router = createRouter({ routeTree: root.addChildren([page]), history: createMemoryHistory({ initialEntries: ["/"] }) });
  render(
    <QueryClientProvider client={qc}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );

  fireEvent.click(await screen.findByRole("button", { name: "Done" }));
  await waitFor(() => expect(screen.queryByRole("listitem", { name: reminder.title })).not.toBeInTheDocument());
  expect(finish_task).toHaveBeenCalledWith(2n);

  fail(new Error("The canister said no."));
  expect(await screen.findByRole("listitem", { name: reminder.title })).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("Couldn't mark it done, so it's back on the list. The canister said no.");
});

test("in Vietnamese, an empty inbox says so in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    withRouter(<TaskList api={{} as never} tasks={[]} />);
    expect(await screen.findByText(/Không có gì đang chờ/)).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});

describe("approve and send back from Tasks (#387)", () => {
  const decided = () => vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null }));
  beforeEach(() => vi.useFakeTimers({ shouldAdvanceTime: true }));
  afterEach(() => vi.useRealTimers());

  test("Approve hides the card, waits behind Undo, then saves through decide_task", async () => {
    const decide_task = decided();
    withRouter(<TaskList api={{ finish_task: vi.fn(), decide_task } as never} tasks={[claim]} />);
    fireEvent.click(await screen.findByRole("button", { name: "Approve" }));
    expect(screen.queryByRole("listitem", { name: claim.title })).not.toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(`Approved: ${claim.title}`);
    expect(decide_task).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(UNDO_MS + 10);
    expect(decide_task).toHaveBeenCalledWith("claim:4", true, "", claim.title);
  });

  test("Undo puts it back and nothing is saved", async () => {
    const decide_task = decided();
    withRouter(<TaskList api={{ finish_task: vi.fn(), decide_task } as never} tasks={[claim]} />);
    fireEvent.click(await screen.findByRole("button", { name: "Approve" }));
    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    expect(await screen.findByRole("listitem", { name: claim.title })).toBeInTheDocument();
    await vi.advanceTimersByTimeAsync(UNDO_MS + 10);
    expect(decide_task).not.toHaveBeenCalled();
  });

  test("Send back needs a note", async () => {
    const decide_task = decided();
    withRouter(<TaskList api={{ finish_task: vi.fn(), decide_task } as never} tasks={[claim]} />);
    fireEvent.click(await screen.findByRole("button", { name: "Send back" }));
    const send = screen.getByRole("button", { name: "Send back with this note" });
    expect(send).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Why are you sending it back?"), { target: { value: "Receipt is cut off" } });
    fireEvent.click(send);
    expect(screen.getByRole("status")).toHaveTextContent("Sent back");
    await vi.advanceTimersByTimeAsync(UNDO_MS + 10);
    expect(decide_task).toHaveBeenCalledWith("claim:4", false, "Receipt is cut off", null);
  });

  test("a bill has Approve but no send-back (it's changed or voided on Bills)", async () => {
    const bill: TaskView = { key: "bill:7", kind: TaskKindKey.Bill, id: 7n, title: "Bill from Acme", since_ns: 1n, late: false, path: "/bills?tab=bills&bill=7" };
    withRouter(<TaskList api={{ finish_task: vi.fn(), decide_task: decided() } as never} tasks={[bill]} />);
    expect(await screen.findByRole("button", { name: "Approve" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Send back" })).not.toBeInTheDocument();
  });

  test("a swipe right on a phone approves", async () => {
    const decide_task = decided();
    withRouter(<TaskList api={{ finish_task: vi.fn(), decide_task } as never} tasks={[claim]} />);
    const row = await screen.findByRole("listitem", { name: claim.title });
    const card = row.lastElementChild as HTMLElement;
    fireEvent.pointerDown(card, { pointerType: "touch", clientX: 10 });
    fireEvent.pointerMove(card, { pointerType: "touch", clientX: 150 });
    fireEvent.pointerUp(card, { pointerType: "touch", clientX: 150 });
    expect(screen.getByRole("status")).toHaveTextContent("Approved");
    await vi.advanceTimersByTimeAsync(UNDO_MS + 10);
    expect(decide_task).toHaveBeenCalledWith("claim:4", true, "", claim.title);
  });

  test("a failed save brings the card back with a message", async () => {
    const decide_task = vi.fn(async () => ({ __kind__: "Err" as const, Err: { Invalid: "over your limit" } }));
    withRouter(<TaskList api={{ finish_task: vi.fn(), decide_task } as never} tasks={[claim]} />);
    fireEvent.click(await screen.findByRole("button", { name: "Approve" }));
    await vi.advanceTimersByTimeAsync(UNDO_MS + 10);
    expect(await screen.findByRole("alert")).toHaveTextContent("Couldn't save that");
    expect(screen.getByRole("listitem", { name: claim.title })).toBeInTheDocument();
  });
});
