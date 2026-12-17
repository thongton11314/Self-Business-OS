import { Principal } from "@icp-sdk/core/principal";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { AccessMode, InviteEmail, InviteStatus, NodeKindKey, RoleKey, type InviteView, type NodeView } from "../bindings/organization/organization";
import { assignableRoles, inviteRoles } from "../nav/roles-label";
import { InvitationsScreen, inviteLine, placesFor, qrDataUrl } from "./InvitationsPage";
import { loadVietnamese, setLanguage } from "../i18n";

const node = (id: bigint, name: string, kind: NodeKindKey): NodeView => ({ id, name, kind, time_zone: "America/Chicago", archived: false });
const NODES = [node(1n, "Sample Org", NodeKindKey.Organization), node(2n, "Company A", NodeKindKey.LegalEntity), node(3n, "Location 1", NodeKindKey.Location)];
const me = Principal.fromText("aaaaa-aa");
const other = Principal.fromText("2vxsx-fae");

const invite = (v: Partial<InviteView>): InviteView => ({
  id: 1n,
  role: RoleKey.Staff,
  node_id: 3n,
  mode: AccessMode.Operate,
  status: InviteStatus.Open,
  expires_at_ns: 0n,
  created_by: other,
  created_at_ns: 0n,
  ...v,
});

function show(held: RoleKey[], invites: InviteView[] = [], adminsExist = false) {
  const actions = {
    create: vi.fn(async () => ({ id: 9n, status: InviteStatus.Open, code: "c".repeat(64), link: `https://x.icp0.io/join#${"c".repeat(64)}`, expires_at_ns: 0n, emailed: false })),
    approve: vi.fn(async () => ({ id: 1n, status: InviteStatus.Open, expires_at_ns: 0n, emailed: true, link: "https://x.icp0.io/join#abc" })),
    revoke: vi.fn(async () => {}),
    letIn: vi.fn(async () => {}),
    bulk: { check: vi.fn(async () => []), send: vi.fn(async () => []) },
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <InvitationsScreen me={me.toText()} held={held} adminsExist={adminsExist} nodes={NODES} invites={invites} listAt={3n} onListAt={() => {}} actions={actions} />
    </QueryClientProvider>,
  );
  return actions;
}

test("roles you can invite follow the delegation rule", () => {
  expect(assignableRoles([RoleKey.LocationManager])).toEqual([RoleKey.Staff]);
  expect(assignableRoles([RoleKey.Admin])).not.toContain(RoleKey.Admin);
  // Owner is added on top of these by `inviteRoles` (decision 0095).
  expect(assignableRoles([RoleKey.Owner])).not.toContain(RoleKey.Owner);
  expect(assignableRoles([RoleKey.Owner])).toContain(RoleKey.Admin);
  expect(assignableRoles([RoleKey.Staff])).toEqual([]);
  expect(placesFor(RoleKey.LocationManager, NODES).map((n) => n.name)).toEqual(["Location 1"]);
  expect(placesFor(RoleKey.Owner, NODES).map((n) => n.name)).toEqual(["Sample Org"]);
  // Staff only at an office or location (#673).
  expect(placesFor(RoleKey.Staff, NODES).map((n) => n.name)).toEqual(["Location 1"]);
});

test("a manager invites staff and gets a QR code for the link", async () => {
  const actions = show([RoleKey.LocationManager]);
  const roleSelect = screen.getByLabelText("Role");
  expect(
    within(roleSelect)
      .getAllByRole("option")
      .map((o) => o.textContent),
  ).toEqual(["Staff"]);
  fireEvent.click(screen.getByRole("button", { name: "Create invite" }));
  await waitFor(() => expect(actions.create).toHaveBeenCalled());
  const req = (actions.create.mock.calls[0] as unknown[])[0] as { role: RoleKey; mode: AccessMode; email?: string };
  expect(req.role).toBe(RoleKey.Staff);
  expect(req.mode).toBe(AccessMode.Operate);
  expect(req.email).toBeUndefined();
  const img = await screen.findByAltText("Invite QR code");
  expect(img.getAttribute("src")).toMatch(/^data:image\/svg\+xml/);
  expect(screen.getByRole("button", { name: "Copy link" })).toBeInTheDocument();
});

test("staff can't invite anyone", () => {
  show([RoleKey.Staff]);
  expect(screen.getByText("Your role can't invite people.")).toBeInTheDocument();
});

test("the list shows status, delivery problems, and approve only for others' invites", async () => {
  const actions = show(
    [RoleKey.Owner],
    [
      invite({ id: 1n, status: InviteStatus.AwaitingApproval, email: "a@example.com" }),
      invite({ id: 2n, status: InviteStatus.AwaitingApproval, created_by: me }),
      invite({ id: 3n, status: InviteStatus.Expired }),
    ],
  );
  expect(screen.getAllByRole("button", { name: "Approve" })).toHaveLength(1);
  expect(screen.getByText(/QR code · Staff at Location 1 · Expired/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  await waitFor(() => expect(actions.approve).toHaveBeenCalledWith(1n));
  expect(inviteLine(invite({ email: "b@example.com", email_state: InviteEmail.Failed }), new Map([[3n, "Location 1"]]))).toMatch(/email could not be delivered/);
});

test("QR codes encode the link", () => {
  expect(decodeURIComponent(qrDataUrl("https://x.icp0.io/join#abc"))).toContain("<svg");
});

test("in Vietnamese, invitations read in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show([RoleKey.Owner]);
    expect(screen.getByRole("heading", { name: "Lời mời" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Tạo lời mời" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});

test("the spreadsheet tab opens the upload and keeps its address", () => {
  show([RoleKey.Owner]);
  fireEvent.click(screen.getByRole("button", { name: "From a spreadsheet" }));
  expect(screen.getByText("Download the template")).toBeTruthy();
  expect(window.location.search).toContain("tab=spreadsheet");
  fireEvent.click(screen.getByRole("button", { name: "One person" }));
  expect(window.location.search).not.toContain("tab=");
});

test("someone waiting on a link with no email is let in, and a used invite says how they signed in", async () => {
  const joiner = Principal.fromText("2vxsx-fae");
  const actions = show([RoleKey.Owner], [invite({ id: 4n, joined_by: joiner }), invite({ id: 5n, status: InviteStatus.Redeemed, email: "c@example.com", joined_with: "google" })]);
  expect(screen.getByText(/opened by the sign-in ending sxfae, waiting for you to let them in/)).toBeInTheDocument();
  expect(screen.getByText(/joined with Google/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Let in" }));
  await waitFor(() => expect(actions.letIn).toHaveBeenCalledWith(4n));
});

test("Owner is under Role for owners and Global Admins only, with the safeguard note (0095)", () => {
  expect(inviteRoles([RoleKey.Owner], false)).toEqual(expect.arrayContaining([RoleKey.Owner, RoleKey.Admin]));
  // An owner chooses Global Admin only while there is none.
  expect(inviteRoles([RoleKey.Owner], true)).not.toContain(RoleKey.Admin);
  expect(inviteRoles([RoleKey.Owner], true)).toContain(RoleKey.Owner);
  expect(inviteRoles([RoleKey.Admin], true)).toEqual(expect.arrayContaining([RoleKey.Owner, RoleKey.Admin]));
  expect(inviteRoles([RoleKey.LocationManager], false)).toEqual([RoleKey.Staff]);
  expect(inviteRoles([RoleKey.HrManager], false)).not.toContain(RoleKey.Owner);
  show([RoleKey.Owner]);
  expect(screen.getByText(/only an owner or a Global Admin can choose Owner/)).toBeInTheDocument();
});

test("a manager sees no safeguard note and no Owner", () => {
  show([RoleKey.LocationManager]);
  expect(screen.queryByText(/can choose Owner/)).toBeNull();
});

test("inviting an owner: the whole business, an email, no end date or approval", async () => {
  const actions = show([RoleKey.Owner], [], true);
  fireEvent.change(screen.getByLabelText("Role"), { target: { value: RoleKey.Owner } });
  expect(screen.getByText(/This adds an owner/)).toBeInTheDocument();
  expect(
    within(screen.getByLabelText("Place"))
      .getAllByRole("option")
      .map((o) => o.textContent),
  ).toEqual(["Sample Org"]);
  expect(screen.queryByText(/Ask someone else to approve/)).toBeNull();
  const email = screen.getByPlaceholderText("name@example.com");
  expect(email).toBeRequired();
  fireEvent.change(email, { target: { value: "lan@example.com" } });
  fireEvent.click(screen.getByRole("button", { name: "Create invite" }));
  await waitFor(() => expect(actions.create).toHaveBeenCalled());
  const req = (actions.create.mock.calls[0] as unknown[])[0] as { role: RoleKey; node_id: bigint; needs_approval: boolean; grant_valid_to_ns?: bigint; email?: string };
  expect(req).toMatchObject({ role: RoleKey.Owner, node_id: 1n, needs_approval: false, email: "lan@example.com" });
  expect(req.grant_valid_to_ns).toBeUndefined();
});
