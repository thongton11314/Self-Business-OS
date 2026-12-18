import { Principal } from "@icp-sdk/core/principal";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import {
  AccessMode,
  HandoverKeepAs,
  HandoverStatus,
  InviteStatus,
  OwnerRemovalStatus,
  RoleKey,
  type HandoverView,
  type InviteView,
  type OwnerRemovalView,
  type OwnersView,
} from "../bindings/organization/organization";
import { OwnerHandoverScreen, OwnerInvites, OwnersPanel, endedRecently, timeLeft, type HandoverActions, type OwnersActions } from "./OwnerHandoverPage";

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

function show(me: Principal, isOwner: boolean, handover?: HandoverView, isAdmin = false) {
  const actions: HandoverActions = {
    add: vi.fn(async () => view({ co_owner: true })),
    accept: vi.fn(async () => view({ status: HandoverStatus.Accepted })),
    cancel: vi.fn(async () => view({ status: HandoverStatus.Cancelled })),
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnerHandoverScreen
        me={me.toText()}
        isOwner={isOwner}
        isAdmin={isAdmin}
        handover={handover}
        candidates={[
          { principal: minh, name: "Minh Do", email: "minh@example.com", email_confirmed: true },
          { principal: Principal.fromText("ryjl3-tyaaa-aaaaa-aaaba-cai"), name: "Em Vo", email: "em@example.com", email_confirmed: false },
        ]}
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

test("an owner adds an owner; there is no handover choice any more (0094)", async () => {
  const a = show(owner, true);
  expect(screen.getByRole("heading", { name: "Owners and Global Admins", level: 1 })).toBeTruthy();
  expect(screen.queryByLabelText("You after the handover")).toBeNull();
  fireEvent.change(screen.getByLabelText("New owner"), { target: { value: minh.toText() } });
  fireEvent.click(screen.getByRole("button", { name: "Send owner offer" }));
  await waitFor(() => expect(a.add).toHaveBeenCalledWith(minh.toText()));
});

test("a Global Admin adds an owner too; staff see only the rule", () => {
  show(owner, false, undefined, true);
  expect(screen.getByRole("button", { name: "Send owner offer" })).toBeTruthy();
});

test("someone who is neither sees who can add owners", () => {
  show(minh, false);
  expect(screen.queryByRole("button", { name: "Send owner offer" })).toBeNull();
  expect(screen.getByText("Only an owner or a Global Admin adds owners.")).toBeTruthy();
});

test("a candidate without a confirmed email can't be picked", () => {
  show(owner, true);
  const em = screen.getByRole("option", { name: "Em Vo · em@example.com · email not confirmed" }) as HTMLOptionElement;
  expect(em.disabled).toBe(true);
});

test("the new owner sees the offer, with no wait after accepting", async () => {
  const a = show(minh, false, view({ co_owner: true, keep_as: HandoverKeepAs.Admin }));
  expect(screen.getByText("Thong wants to add you as an owner")).toBeTruthy();
  expect(screen.queryByText(/hour wait/)).toBeNull();
  expect(screen.getByText("Minh Do becomes an owner")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Accept with my authenticator code" }));
  await waitFor(() => expect(a.accept).toHaveBeenCalledWith(4n));
  expect(screen.getByRole("button", { name: "Decline" })).toBeTruthy();
});

test("while an offer is open the adder can cancel and can't add another", async () => {
  const a = show(owner, true, view({ co_owner: true }));
  expect(screen.getByText("Adding Minh Do as an owner")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Send owner offer" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel the handover" }));
  await waitFor(() => expect(a.cancel).toHaveBeenCalledWith(4n));
});

test("a full handover opened before 0094 still shows its 72-hour wait", () => {
  show(owner, true, view({ status: HandoverStatus.Accepted, accepted_at_ns: T0 + HOUR, effective_at_ns: T0 + 73n * HOUR }));
  expect(screen.getByText("72-hour wait · 2 days 0 hours left")).toBeTruthy();
});

test("a refusal asking for a code shows its words without the prefix", async () => {
  const a = show(owner, true);
  vi.mocked(a.add).mockRejectedValueOnce(new Error("code-required: enter the code from your authenticator app"));
  fireEvent.change(screen.getByLabelText("New owner"), { target: { value: minh.toText() } });
  fireEvent.click(screen.getByRole("button", { name: "Send owner offer" }));
  expect((await screen.findByRole("alert")).textContent).toBe("enter the code from your authenticator app");
});

test("a finished offer says so", () => {
  show(minh, false, view({ co_owner: true, status: HandoverStatus.Done, closed_at_ns: T0 }));
  expect(screen.getByText("Done: Minh Do is now an owner.")).toBeTruthy();
});

// #744: a handover from before 0094, or an offer that closed weeks ago, is old news.
test("an old or full handover shows no banner", () => {
  show(owner, true, view({ status: HandoverStatus.Done, closed_at_ns: T0 }));
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.queryByText(/The handover is done/)).toBeNull();
  expect(endedRecently({ co_owner: true, closed_at_ns: T0 }, T0 + 8n * 24n * HOUR)).toBe(false);
  expect(endedRecently({ co_owner: true, closed_at_ns: T0 }, T0 + 6n * 24n * HOUR)).toBe(true);
  expect(endedRecently({ co_owner: true, closed_at_ns: undefined }, T0)).toBe(false);
});

const panelActions = (): OwnersActions => ({
  remove: vi.fn(async () => removal({})),
  cancelRemoval: vi.fn(async () => removal({ status: OwnerRemovalStatus.Cancelled })),
  object: vi.fn(async () => removal({ objected_at_ns: T0 + HOUR })),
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

test("with a Global Admin around, an owner still removes another owner (0094) but not a Global Admin", () => {
  panel(owner, { owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [member(ana, "Ana"), member(bao, "Bao")], waiting: [] });
  expect(screen.getByRole("button", { name: "Remove Minh Do" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Remove Bao" })).toBeNull();
  expect(screen.getByRole("button", { name: "Step down as owner" })).toBeTruthy();
});

test("the owner being removed objects once; everyone sees it", async () => {
  const overview = { owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [member(ana, "Ana")], waiting: [removal({})] };
  const a = panel(minh, overview);
  fireEvent.click(screen.getByRole("button", { name: "I object" }));
  await waitFor(() => expect(a.object).toHaveBeenCalledWith(9n));
});

test("an objection shows on the row and another owner can still cancel", () => {
  panel(owner, { owners: [member(owner, "Thong"), member(minh, "Minh Do"), member(bao, "Bao")], admins: [], waiting: [removal({ by: bao, by_name: "Bao", objected_at_ns: T0 + HOUR })] });
  expect(screen.getByText(/Minh Do objected/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Cancel" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "I object" })).toBeNull();
});

test("no objecting to your own step-down", () => {
  panel(minh, { owners: [member(owner, "Thong"), member(minh, "Minh Do")], admins: [], waiting: [removal({ by: minh, by_name: "Minh Do" })] });
  expect(screen.queryByRole("button", { name: "I object" })).toBeNull();
});

const ownerInvite = (v: Partial<InviteView>): InviteView => ({
  id: 3n,
  role: RoleKey.Owner,
  node_id: 1n,
  mode: AccessMode.Operate,
  status: InviteStatus.Open,
  email: "lan@example.com",
  expires_at_ns: T0 + 100n * HOUR,
  created_by: owner,
  created_at_ns: T0,
  ...v,
});

test("owner invites not used yet show under Being added and can be cancelled (0095)", async () => {
  const onCancel = vi.fn(async () => undefined);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnerInvites
        invites={[ownerInvite({}), ownerInvite({ id: 4n, role: RoleKey.Staff, email: "staff@example.com" }), ownerInvite({ id: 5n, status: InviteStatus.Redeemed, email: "used@example.com" })]}
        now={T0}
        onCancel={onCancel}
      />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("heading", { name: "Being added" })).toBeInTheDocument();
  expect(screen.getByText("lan@example.com")).toBeInTheDocument();
  expect(screen.queryByText("staff@example.com")).toBeNull();
  expect(screen.queryByText("used@example.com")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel invite" }));
  await waitFor(() => expect(onCancel).toHaveBeenCalledWith(3n));
});

test("with no owner invites waiting, nothing shows", () => {
  const { container } = render(
    <QueryClientProvider client={new QueryClient()}>
      <OwnerInvites invites={[ownerInvite({ expires_at_ns: T0 - 1n })]} now={T0} onCancel={async () => undefined} />
    </QueryClientProvider>,
  );
  expect(container.textContent).toBe("");
});
