import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { AccessMode, RoleKey, type AccessReviewView } from "../bindings/organization/organization";
import { AccessReviewScreen, type ReviewActions } from "./AccessReviewPage";

const NS = (iso: string) => BigInt(Date.parse(iso)) * 1_000_000n;
const grant = (id: bigint, name: string, removable = true) => ({
  grant_id: id,
  principal: `p-${id}`,
  person_name: name,
  role: RoleKey.LocationManager,
  role_name: "Location manager",
  node_id: 3n,
  node_name: "Westside",
  mode: AccessMode.Operate,
  valid_from_ns: NS("2026-01-05T12:00:00Z"),
  granted_by: "owner",
  last_active_ns: undefined,
  removable,
});
const data: AccessReviewView = {
  due_ns: NS("2026-12-01T12:00:00Z"),
  grants: [grant(1n, "Owner Ona", false), grant(2n, "Mia Tran")],
  history: [],
};

function show(actions: ReviewActions, onDone = vi.fn()) {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AccessReviewScreen data={data} now={NS("2026-12-14T12:00:00Z")} actions={actions} onDone={onDone} />
    </QueryClientProvider>,
  );
  return onDone;
}

test("lists every grant, says the review is due and the owner's own access stays", () => {
  show({ finish: vi.fn() });
  expect(screen.getByText(/has been due since/)).toBeTruthy();
  expect(screen.getByText("Mia Tran")).toBeTruthy();
  expect(screen.getByText("Yours")).toBeTruthy();
  expect(screen.getAllByText("None yet")).toHaveLength(2);
  expect(screen.getByText("No reviews yet.")).toBeTruthy();
});

test("ticking Remove and finishing sends those grants and shows the result", async () => {
  const finish = vi.fn().mockResolvedValue({ completed_at_ns: 1n, completed_by: "owner", kept: 1, removed: 1 });
  const onDone = show({ finish });
  fireEvent.click(screen.getByLabelText("Remove"));
  fireEvent.click(screen.getByRole("button", { name: "Finish review and remove 1" }));
  await waitFor(() => expect(finish).toHaveBeenCalledWith([2n]));
  expect(await screen.findByText("Review saved: 1 kept, 1 removed.")).toBeTruthy();
  expect(onDone).toHaveBeenCalled();
});

test("the owner resets someone's authenticator codes from the review", async () => {
  const resetCodes = vi.fn().mockResolvedValue(null);
  const actions: ReviewActions = { finish: vi.fn(), resetCodes };
  const qc = new QueryClient();
  render(
    <QueryClientProvider client={qc}>
      <AccessReviewScreen data={data} now={NS("2026-11-01T00:00:00Z")} actions={actions} onDone={() => {}} />
    </QueryClientProvider>,
  );
  const buttons = screen.getAllByRole("button", { name: "Reset codes" });
  expect(buttons).toHaveLength(1); // not on the owner's own row
  fireEvent.click(buttons[0]);
  await waitFor(() => expect(resetCodes).toHaveBeenCalledWith("p-2"));
  expect(await screen.findByRole("button", { name: "Codes reset" })).toBeInTheDocument();
});

test("two grants for one person and place say how they differ (#519)", () => {
  const both: AccessReviewView = { ...data, grants: [grant(1n, "Owner Ona", false), { ...grant(3n, "Owner Ona", false), mode: AccessMode.Oversee }] };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AccessReviewScreen data={both} now={NS("2026-12-14T12:00:00Z")} actions={{ finish: vi.fn() }} onDone={vi.fn()} />
    </QueryClientProvider>,
  );
  expect(screen.getByText("Location manager · Operate")).toBeTruthy();
  expect(screen.getByText("Location manager · Oversee")).toBeTruthy();
});
