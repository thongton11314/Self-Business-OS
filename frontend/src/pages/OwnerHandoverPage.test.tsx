import { Principal } from "@icp-sdk/core/principal";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { HandoverKeepAs, HandoverStatus, type HandoverView } from "../bindings/organization/organization";
import { OwnerHandoverScreen, timeLeft, type HandoverActions } from "./OwnerHandoverPage";

const owner = Principal.fromText("aaaaa-aa");
const minh = Principal.fromText("2vxsx-fae");
const HOUR = 3_600_000_000_000n;
const T0 = 1_800_000_000_000_000_000n;

const view = (v: Partial<HandoverView>): HandoverView => ({
  id: 4n,
  from: owner,
  from_name: "Thong",
  to: minh,
  to_name: "Minh Do",
  keep_as: HandoverKeepAs.Admin,
  status: HandoverStatus.Offered,
  started_at_ns: T0,
  offer_ends_ns: T0 + 168n * HOUR,
  ...v,
});

function show(me: Principal, isOwner: boolean, handover?: HandoverView) {
  const actions: HandoverActions = {
    start: vi.fn(async () => view({})),
    accept: vi.fn(async () => view({ status: HandoverStatus.Accepted })),
    cancel: vi.fn(async () => view({ status: HandoverStatus.Cancelled })),
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnerHandoverScreen
        me={me.toText()}
        isOwner={isOwner}
        handover={handover}
        candidates={[{ principal: minh, name: "Minh Do", email: "minh@example.com", email_confirmed: true }]}
        now={T0 + 25n * HOUR}
        actions={actions}
      />
    </QueryClientProvider>,
  );
  return actions;
}

test("time left is days and hours", () => {
  expect(timeLeft(T0 + 70n * HOUR, T0)).toEqual({ days: 2, hours: 22 });
  expect(timeLeft(T0, T0 + HOUR)).toEqual({ days: 0, hours: 0 });
});

test("the owner starts a handover choosing what they keep", async () => {
  const a = show(owner, true);
  fireEvent.change(screen.getByLabelText("New owner"), { target: { value: minh.toText() } });
  fireEvent.change(screen.getByLabelText("You after the handover"), { target: { value: HandoverKeepAs.Leave } });
  fireEvent.click(screen.getByRole("button", { name: "Start the handover" }));
  await waitFor(() => expect(a.start).toHaveBeenCalledWith(minh.toText(), HandoverKeepAs.Leave));
});

test("the new owner sees the offer and can accept or decline", async () => {
  const a = show(minh, false, view({}));
  expect(screen.getByText("Thong wants to hand you the organization")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Accept with my authenticator code" }));
  await waitFor(() => expect(a.accept).toHaveBeenCalledWith(4n));
  expect(screen.getByRole("button", { name: "Decline" })).toBeTruthy();
  expect(screen.queryByText("Start a handover")).toBeNull();
});

test("during the wait both see the time left and the owner can cancel", async () => {
  const a = show(owner, true, view({ status: HandoverStatus.Accepted, accepted_at_ns: T0 + HOUR, effective_at_ns: T0 + 73n * HOUR }));
  expect(screen.getByText("72-hour wait · 2 days 0 hours left")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Accept/ })).toBeNull();
  expect(screen.queryByText("Start a handover")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel the handover" }));
  await waitFor(() => expect(a.cancel).toHaveBeenCalledWith(4n));
});

test("a refusal asking for a code shows its words without the prefix", async () => {
  const a = show(owner, true);
  vi.mocked(a.start).mockRejectedValueOnce(new Error("code-required: enter the code from your authenticator app"));
  fireEvent.change(screen.getByLabelText("New owner"), { target: { value: minh.toText() } });
  fireEvent.click(screen.getByRole("button", { name: "Start the handover" }));
  expect((await screen.findByRole("alert")).textContent).toBe("enter the code from your authenticator app");
});

test("an ended handover says how it ended", () => {
  show(minh, false, view({ status: HandoverStatus.Done, closed_at_ns: T0 }));
  expect(screen.getByText("The handover is done: Minh Do is the owner.")).toBeTruthy();
});

test("a candidate without a confirmed email is marked, and the rule is explained", () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnerHandoverScreen
        me={owner.toText()}
        isOwner
        candidates={[{ principal: minh, name: "Minh Do", email: "minh@example.com", email_confirmed: false }]}
        now={T0}
        actions={{ start: vi.fn(), accept: vi.fn(), cancel: vi.fn() }}
      />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("option", { name: "Minh Do · minh@example.com · email not confirmed" })).toBeTruthy();
  expect(screen.getByText(/Nobody can be invited or granted Owner directly/)).toBeTruthy();
});
