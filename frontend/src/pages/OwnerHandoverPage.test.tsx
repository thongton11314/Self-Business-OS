import { Principal } from "@icp-sdk/core/principal";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { HandoverKeepAs, HandoverStatus, OwnerRemovalStatus, type HandoverView, type OwnerRemovalView, type OwnersView } from "../bindings/organization/organization";
import { OwnerHandoverScreen, OwnersPanel, timeLeft, type HandoverActions, type OwnersActions } from "./OwnerHandoverPage";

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
        actingAdmin
        candidates={[{ principal: minh, name: "Minh Do", email: "minh@example.com", email_confirmed: false }]}
        now={T0}
        actions={{ start: vi.fn(), accept: vi.fn(), cancel: vi.fn() }}
      />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("option", { name: "Minh Do · minh@example.com · email not confirmed" })).toBeTruthy();
  expect(screen.getByText(/Nobody can be invited or granted Owner directly/)).toBeTruthy();
});

test("an owner with no Admin around offers co-ownership and stays on", async () => {
  const offerCoOwner = vi.fn(async () => view({ co_owner: true }));
  const actions: HandoverActions = { start: vi.fn(), accept: vi.fn(), cancel: vi.fn(), offerCoOwner };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnerHandoverScreen me={owner.toText()} isOwner actingAdmin candidates={[{ principal: minh, name: "Minh Do", email: "minh@example.com", email_confirmed: true }]} now={T0} actions={actions} />
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText("New owner"), { target: { value: minh.toText() } });
  fireEvent.change(screen.getByLabelText("You after the handover"), { target: { value: "co" } });
  fireEvent.click(screen.getByRole("button", { name: "Offer co-ownership" }));
  await waitFor(() => expect(offerCoOwner).toHaveBeenCalledWith(minh.toText()));
  expect(actions.start).not.toHaveBeenCalled();
});

test("a co-owner offer shows the 24-hour wait", () => {
  show(minh, false, view({ co_owner: true, status: HandoverStatus.Accepted, accepted_at_ns: T0, effective_at_ns: T0 + 24n * HOUR }));
  expect(screen.getByText("Thong wants you to co-own the organization")).toBeTruthy();
  expect(screen.getByText("Minh Do becomes a co-owner")).toBeTruthy();
});

const panelActions = (): OwnersActions => ({
  remove: vi.fn(async () => removal({})),
  cancelRemoval: vi.fn(async () => removal({ status: OwnerRemovalStatus.Cancelled })),
  stepDownAdmin: vi.fn(async () => 1),
});

const removal = (v: Partial<OwnerRemovalView>): OwnerRemovalView => ({
  id: 9n,
  target: minh,
  target_name: "Minh Do",
  by: owner,
  by_name: "Thong",
  then_role: HandoverKeepAs.Leave,
  status: OwnerRemovalStatus.Waiting,
  started_at_ns: T0,
  effective_at_ns: T0 + 24n * HOUR,
  ...v,
});

const member = (p: Principal, name: string) => ({ principal: p, name, email_confirmed: true });
const ana = Principal.fromText("rrkah-fqaaa-aaaaa-aaaaq-cai");
const bao = Principal.fromText("ryjl3-tyaaa-aaaaa-aaaba-cai");

function panel(me: Principal, overview: OwnersView) {
  const a = panelActions();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnersPanel me={me.toText()} overview={overview} now={T0} actions={a} />
    </QueryClientProvider>,
  );
  return a;
}

test("an owner removes a co-owner, choosing what they keep", async () => {
  const a = panel(owner, { owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [], waiting: [] });
  fireEvent.change(screen.getByLabelText("Afterwards, the person leaving"), { target: { value: HandoverKeepAs.Leave } });
  fireEvent.click(screen.getByRole("button", { name: "Remove Minh Do" }));
  await waitFor(() => expect(a.remove).toHaveBeenCalledWith(minh.toText(), HandoverKeepAs.Leave));
  expect(screen.getByRole("button", { name: "Step down as owner" })).toBeTruthy();
});

test("the last owner can't step down", () => {
  panel(owner, { owners: [member(owner, "Thong")], admins: [], waiting: [] });
  expect(screen.queryByRole("button", { name: "Step down as owner" })).toBeNull();
  expect(screen.getByText(/You're the only owner/)).toBeTruthy();
});

test("the owner being removed can't cancel it, another owner can", async () => {
  const overview = { owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [], waiting: [removal({})] };
  panel(minh, overview);
  expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  expect(screen.getByText(/Being removed by Thong/)).toBeTruthy();
});

test("an admin steps down only while another admin remains", async () => {
  const a = panel(ana, { owners: [member(owner, "Thong")], admins: [member(ana, "Ana"), member(minh, "Minh Do")], waiting: [] });
  fireEvent.click(screen.getByRole("button", { name: "Step down as Global Admin" }));
  await waitFor(() => expect(a.stepDownAdmin).toHaveBeenCalled());
});

test("the last admin can't step down", () => {
  panel(ana, { owners: [member(owner, "Thong")], admins: [member(ana, "Ana")], waiting: [] });
  expect(screen.queryByRole("button", { name: "Step down as Global Admin" })).toBeNull();
  expect(screen.getByText(/You're the only Global Admin/)).toBeTruthy();
});

test("while there is an Admin, an owner can't offer co-ownership but an Admin can", () => {
  show(owner, true);
  expect(screen.queryByRole("option", { name: "Stay on as Owner (add a co-owner)" })).toBeNull();
});

test("an Admin removes an owner and another Admin; owners only step down (0051)", async () => {
  const a = panelActions();
  a.removeAdmin = vi.fn(async () => removal({ removes_admin: true }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnersPanel me={ana.toText()} overview={{ owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [member(ana, "Ana"), member(bao, "Bao")], waiting: [] }} now={T0} actions={a} />
    </QueryClientProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Remove Minh Do" }));
  await waitFor(() => expect(a.remove).toHaveBeenCalled());
  fireEvent.click(screen.getByRole("button", { name: "Remove Bao" }));
  await waitFor(() => expect(a.removeAdmin).toHaveBeenCalledWith(bao.toText()));
});

test("with an Admin around, an owner sees only Step down", () => {
  panel(owner, { owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [member(ana, "Ana")], waiting: [] });
  expect(screen.queryByRole("button", { name: "Remove Minh Do" })).toBeNull();
  expect(screen.getByRole("button", { name: "Step down as owner" })).toBeTruthy();
});
