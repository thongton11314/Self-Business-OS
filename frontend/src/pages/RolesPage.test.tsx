import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { PermissionGroup, RoleKey, type PermissionInfoView, type RoleView, type RolesPage } from "../bindings/organization/organization";
import { canSwitch, diffs, roleTag, RolesScreen, type RoleActions } from "./RolesPage";
import { loadVietnamese, setLanguage } from "../i18n";

const P = (key: string, group: PermissionGroup, approval = false): PermissionInfoView => ({ key, group, approval });
const PERMS = [
  P("time.approve", PermissionGroup.Everyday, true),
  P("reports.read", PermissionGroup.Everyday),
  P("cash.operate", PermissionGroup.Everyday),
  P("cash.review", PermissionGroup.OwnerOnly, true),
  P("ledger.post", PermissionGroup.OwnerOnly),
  P("org.manage", PermissionGroup.Locked),
];

const role = (base: RoleKey, defaults: string[], v: Partial<RoleView> = {}): RoleView => ({
  role: { __kind__: "BuiltIn", BuiltIn: base },
  base,
  name: { Owner: "Owner", Admin: "Global Admin", LocationManager: "Location manager", Staff: "Staff", Accountant: "Accountant" }[base as string] ?? base,
  fixed: base === RoleKey.Owner || base === RoleKey.Admin,
  permissions: defaults,
  defaults,
  pending: [],
  people: 2,
  ...v,
});

const ALL = PERMS.map((p) => p.key);
function data(over: Partial<Record<RoleKey, Partial<RoleView>>> = {}, custom: RoleView[] = []): RolesPage {
  return {
    permissions: PERMS,
    roles: [
      role(RoleKey.Owner, ALL, over[RoleKey.Owner]),
      role(RoleKey.Admin, ["org.manage"], over[RoleKey.Admin]),
      role(RoleKey.Accountant, ["ledger.post", "reports.read"], over[RoleKey.Accountant]),
      role(RoleKey.LocationManager, ["time.approve", "cash.operate"], over[RoleKey.LocationManager]),
      role(RoleKey.Staff, ["cash.operate"], over[RoleKey.Staff]),
      ...custom,
    ],
  };
}

function actions(): RoleActions {
  return {
    setPermission: vi.fn(async () => ({ id: 1n, effective_from_ns: 0n })),
    cancel: vi.fn(async () => {}),
    reset: vi.fn(async () => 1),
    create: vi.fn(async () => 7n),
    remove: vi.fn(async () => {}),
  };
}

function show(d: RolesPage, isOwner: boolean, a = actions()) {
  const view = render(
    <QueryClientProvider client={new QueryClient()}>
      <RolesScreen data={d} isOwner={isOwner} actions={a} />
    </QueryClientProvider>,
  );
  return { a, view };
}

const pick = (name: RegExp) => fireEvent.click(within(screen.getByRole("navigation", { name: "Roles" })).getByRole("button", { name }));
const toggle = (label: string) => screen.getByRole("checkbox", { name: new RegExp(label) });

test("an admin switches off Approve timesheets for location managers", async () => {
  const { a } = show(data(), false);
  pick(/Location manager/);
  fireEvent.click(toggle("Approve timesheets"));
  await waitFor(() => expect(a.setPermission).toHaveBeenCalledWith({ __kind__: "BuiltIn", BuiltIn: RoleKey.LocationManager }, "time.approve", false));
});

test("a changed role shows Changed and appears on Changes from default with Undo", async () => {
  const d = data({ [RoleKey.LocationManager]: { permissions: ["cash.operate"] } });
  const { a } = show(d, false);
  expect(within(screen.getByRole("button", { name: /Location manager/ })).getByText("Changed")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: /Changes from default \(1\)/ }));
  const row = screen.getByRole("row", { name: /Location manager Approve timesheets On Off/ });
  fireEvent.click(within(row).getByRole("button", { name: /Undo/ }));
  await waitFor(() => expect(a.setPermission).toHaveBeenCalledWith({ __kind__: "BuiltIn", BuiltIn: RoleKey.LocationManager }, "time.approve", true));
});

test("an admin sees owner-only permissions but can't change them", () => {
  show(data(), false);
  pick(/Accountant/);
  expect(toggle("Post to the books")).toBeDisabled();
  expect(toggle("Post to the books")).toBeChecked();
  expect(toggle("See reports")).toBeEnabled();
});

test("the owner can change owner-only permissions", () => {
  show(data(), true);
  pick(/Accountant/);
  expect(toggle("Review cash drawers")).toBeEnabled();
});

test("an owner change waiting 24 hours shows a banner with Cancel change", async () => {
  const pending = [{ id: 5n, permission: "cash.review", allowed: true, effective_from_ns: 1_900_000_000_000_000_000n, created_by: "owner" }];
  const { a } = show(data({ [RoleKey.Accountant]: { pending } }), true);
  const banner = screen.getByText(/Waiting 24 hours:/).closest("div")!;
  expect(banner).toHaveTextContent('the owner gave Accountant "Review cash drawers"');
  fireEvent.click(within(banner).getByRole("button", { name: "Cancel change" }));
  await waitFor(() => expect(a.cancel).toHaveBeenCalledWith(5n));
  expect(within(screen.getByRole("button", { name: /Accountant/ })).getByText("Waiting")).toBeInTheDocument();
});

test("an admin sees the waiting banner without Cancel", () => {
  const pending = [{ id: 5n, permission: "cash.review", allowed: true, effective_from_ns: 1_900_000_000_000_000_000n, created_by: "owner" }];
  show(data({ [RoleKey.Accountant]: { pending } }), false);
  const banner = screen.getByText(/Waiting 24 hours:/).closest("div")!;
  expect(within(banner).queryByRole("button")).toBeNull();
});

test("nothing on Owner or Admin can be changed", () => {
  show(data(), true);
  for (const name of [/^Owner/, /^Global Admin/]) {
    pick(name);
    expect(screen.getByText(/This role can't be changed/)).toBeInTheDocument();
    for (const s of screen.getAllByRole("checkbox")) expect(s).toBeDisabled();
    expect(screen.queryByRole("button", { name: "Reset to default" })).toBeNull();
  }
});

test("Staff and roles copied from Staff can't be given approvals", () => {
  const shiftLead = role(RoleKey.Staff, ["cash.operate"], { role: { __kind__: "Custom", Custom: 3n }, name: "Shift lead", people: 0 });
  show(data({}, [shiftLead]), true);
  pick(/^Staff/);
  expect(toggle("Approve timesheets")).toBeDisabled();
  expect(toggle("Review cash drawers")).toBeDisabled();
  expect(toggle("Run the cash drawer")).toBeEnabled();
  pick(/Shift lead/);
  expect(toggle("Approve timesheets")).toBeDisabled();
});

test("Reset to default resets the role", async () => {
  const { a } = show(data({ [RoleKey.LocationManager]: { permissions: ["cash.operate"] } }), false);
  pick(/Location manager/);
  fireEvent.click(screen.getByRole("button", { name: "Reset to default" }));
  await waitFor(() => expect(a.reset).toHaveBeenCalledWith({ __kind__: "BuiltIn", BuiltIn: RoleKey.LocationManager }));
  expect(await screen.findByRole("status")).toHaveTextContent("Location manager is back to its defaults.");
});

test("a custom role held by someone can't be deleted; one held by nobody can", async () => {
  const held = role(RoleKey.Staff, ["cash.operate"], { role: { __kind__: "Custom", Custom: 3n }, name: "Shift lead", people: 6 });
  const free = role(RoleKey.Staff, ["cash.operate"], { role: { __kind__: "Custom", Custom: 4n }, name: "Floater", people: 0 });
  const { a } = show(data({}, [held, free]), false);
  pick(/Shift lead/);
  expect(screen.getByRole("button", { name: "Delete role" })).toBeDisabled();
  expect(screen.getByText(/6 people hold this role/)).toBeInTheDocument();
  pick(/Floater/);
  fireEvent.click(screen.getByRole("button", { name: "Delete role" }));
  await waitFor(() => expect(a.remove).toHaveBeenCalledWith(4n));
});

test("a new role is copied from a built-in role", async () => {
  const { a } = show(data(), false);
  pick(/Location manager/);
  fireEvent.click(screen.getByRole("button", { name: "Copy as new role" }));
  const form = screen.getByRole("form", { name: "New role" });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "Shift lead" } });
  expect(within(form).getByLabelText("Copy from")).toHaveValue(RoleKey.LocationManager);
  fireEvent.click(within(form).getByRole("button", { name: "Create role" }));
  await waitFor(() => expect(a.create).toHaveBeenCalledWith("Shift lead", RoleKey.LocationManager));
});

test("a refused change shows the canister's reason", async () => {
  const a = actions();
  vi.mocked(a.setPermission).mockRejectedValueOnce(new Error("only the owner changes money permissions"));
  show(data(), false, a);
  pick(/Location manager/);
  fireEvent.click(toggle("Approve timesheets"));
  expect(await screen.findByRole("alert")).toHaveTextContent("only the owner changes money permissions");
});

test("tags and switch rules mirror the canister", () => {
  const lm = role(RoleKey.LocationManager, ["time.approve"]);
  expect(roleTag(lm)).toBe("Default");
  expect(roleTag({ ...lm, permissions: [] })).toBe("Changed");
  expect(diffs({ ...lm, permissions: ["reports.read"] })).toEqual([
    { key: "reports.read", was: false, now: true },
    { key: "time.approve", was: true, now: false },
  ]);
  const staff = role(RoleKey.Staff, []);
  expect(canSwitch(staff, PERMS[0], true)).toBe(false);
  expect(canSwitch({ ...staff, permissions: ["time.approve"] }, PERMS[0], true)).toBe(true);
  expect(canSwitch(lm, PERMS[5], true)).toBe(false);
});

test("in Vietnamese, the Roles screen reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show(data(), true);
    expect(screen.getByRole("heading", { name: "Vai trò và quyền hạn" })).toBeInTheDocument();
    expect(screen.getByRole("navigation", { name: "Vai trò" })).toHaveTextContent("Nhân viên");
  } finally {
    setLanguage("en");
  }
});
