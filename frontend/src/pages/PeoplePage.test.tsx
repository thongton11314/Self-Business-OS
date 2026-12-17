import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NodeKindKey, PayTypeKey, type JobView, type NodeView, type PersonView } from "../bindings/organization/organization";
import { PeopleScreen, filterPeople, personFromLink, placeName, titleText, type PeopleActions } from "./PeoplePage";
import { loadVietnamese, setLanguage } from "../i18n";
import { pressable } from "../test-utils";

const node = (id: bigint, kind: NodeKindKey, name: string, parent?: bigint, entity?: bigint): NodeView => ({
  id,
  kind,
  name,
  parent_id: parent,
  legal_entity_id: entity,
  time_zone: "America/Chicago",
  archived: false,
});
const nodes = [
  node(1n, NodeKindKey.Organization, "Org"),
  node(2n, NodeKindKey.LegalEntity, "Company A", 1n, 2n),
  node(3n, NodeKindKey.Location, "North", 2n, 2n),
  node(4n, NodeKindKey.Location, "South", 2n, 2n),
];

const job = (j: Partial<JobView> = {}): JobView => ({
  id: 10n,
  person_id: 1n,
  company_id: 2n,
  location_id: 3n,
  job_title: "Nail tech",
  title_archived: false,
  start_date: "2026-01-05",
  pay_type: PayTypeKey.Hourly,
  current: true,
  ...j,
});
const person = (p: Partial<PersonView> = {}): PersonView => ({ id: 1n, display_name: "Ann", jobs: [job()], can_manage: true, ...p });

const people = [
  person(),
  person({ id: 2n, display_name: "Bao", jobs: [job({ id: 11n, person_id: 2n, location_id: 4n })] }),
  person({ id: 3n, display_name: "Cam", jobs: [job({ id: 12n, person_id: 3n, current: false, end_date: "2026-03-31" })] }),
];

function show() {
  const actions: PeopleActions = {
    savePerson: vi.fn(async () => {}),
    saveJob: vi.fn(async () => {}),
    open: vi.fn(async (id: bigint) => ({ ...people.find((p) => p.id === id)!, personal: { legal_name: "Ann Legal" } })),
  };
  render(<PeopleScreen people={people} nodes={nodes} titles={[]} actions={actions} />);
  return actions;
}

test("names places and titles plainly", () => {
  expect(placeName(job(), nodes)).toBe("North, Company A");
  expect(placeName(job({ location_id: undefined }), nodes)).toBe("Company A");
  expect(titleText(job({ title_archived: true }))).toBe("Nail tech (archived title)");
});

test("hides former staff and filters by place", () => {
  expect(filterPeople(people, false, undefined, nodes).map((p) => p.display_name)).toEqual(["Ann", "Bao"]);
  expect(filterPeople(people, true, undefined, nodes)).toHaveLength(3);
  expect(filterPeople(people, false, 4n, nodes).map((p) => p.display_name)).toEqual(["Bao"]);
  expect(filterPeople(people, false, 2n, nodes)).toHaveLength(2);
});

test("lists the team and opens a person with their personal fields", async () => {
  const actions = show();
  expect(screen.getByRole("button", { name: "Ann" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Cam" })).not.toBeInTheDocument();
  fireEvent.click(screen.getByLabelText("Show former staff"));
  expect(screen.getByText("Left 2026-03-31")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Ann" }));
  expect(await screen.findByRole("heading", { name: "Ann" })).toBeInTheDocument();
  expect(actions.open).toHaveBeenCalledWith(1n);
  expect(screen.getByText("Ann Legal")).toBeInTheDocument();
});

test("searches the team by name, email, phone or sign-in ID as you type (#694)", () => {
  const team = [
    person({ display_name: "Ann", work_email: "ann@shop.example", work_phone: "(512) 555-0101", principal: "rrkah-fqaaa-aaaaa-aaaaq-cai" }),
    person({ id: 2n, display_name: "Bao", work_email: "bao@shop.example", jobs: [job({ id: 11n, person_id: 2n, location_id: 4n })] }),
    person({ id: 3n, display_name: "Cam", work_phone: "512 555 0199", jobs: [job({ id: 12n, person_id: 3n, current: false, end_date: "2026-03-31" })] }),
  ];
  const actions: PeopleActions = { savePerson: vi.fn(), saveJob: vi.fn(), open: vi.fn() };
  render(<PeopleScreen people={team} nodes={nodes} titles={[]} actions={actions} />);
  const box = screen.getByLabelText("Search");
  expect(box).toHaveAttribute("placeholder", "Name, sign-in ID, phone or email");

  fireEvent.change(box, { target: { value: "ba" } });
  expect(screen.getByRole("button", { name: "Bao" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Ann" })).toBeNull();

  // Matched on email: the row says so.
  fireEvent.change(box, { target: { value: "ann@" } });
  expect(screen.getByRole("button", { name: "Ann" })).toBeInTheDocument();
  fireEvent.change(box, { target: { value: "SHOP.EXAMPLE" } });
  expect(screen.getAllByText(/^Email: /).map((e) => e.textContent)).toEqual(["Email: ann@shop.example", "Email: bao@shop.example"]);

  fireEvent.change(box, { target: { value: "555-0101" } });
  expect(screen.getByText("Phone: (512) 555-0101")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Bao" })).toBeNull();

  fireEvent.change(box, { target: { value: "fqaaa" } });
  expect(screen.getByText("Sign-in ID: rrkah…cai")).toBeInTheDocument();

  // Former staff stay hidden until shown; then they match too.
  fireEvent.change(box, { target: { value: "0199" } });
  expect(screen.getByText("Nobody matches “0199”.")).toBeInTheDocument();
  fireEvent.click(screen.getByLabelText("Show former staff"));
  expect(screen.getByRole("button", { name: "Cam" })).toBeInTheDocument();

  // Works with the place filter, and Clear brings everyone back.
  fireEvent.change(box, { target: { value: "shop" } });
  fireEvent.change(screen.getByLabelText("Place"), { target: { value: "3" } });
  expect(screen.queryByRole("button", { name: "Bao" })).toBeNull();
  fireEvent.change(screen.getByLabelText("Place"), { target: { value: "" } });
  fireEvent.change(box, { target: { value: "nobody-like-this" } });
  fireEvent.click(screen.getByRole("button", { name: "Clear search" }));
  expect(box).toHaveValue("");
  expect(screen.getAllByRole("button", { name: /^(Ann|Bao|Cam)$/ })).toHaveLength(3);
});

test("people with access but no job, like the owner, are listed and searchable (#725)", () => {
  const owner = person({ id: 9n, display_name: "Thanh", work_email: "thanh@shop.example", principal: "aaaaa-bbbbb-ccccc-ddddd-cai", jobs: [] });
  expect(filterPeople([...people, owner], false, undefined, nodes).map((p) => p.display_name)).toEqual(["Ann", "Bao", "Thanh"]);
  // Where they have access isn't known here, so a place filter leaves them out.
  expect(filterPeople([owner], false, 3n, nodes)).toEqual([]);
  const actions: PeopleActions = { savePerson: vi.fn(), saveJob: vi.fn(), open: vi.fn() };
  render(<PeopleScreen people={[...people, owner]} nodes={nodes} titles={[]} actions={actions} />);
  expect(screen.getByRole("button", { name: "Thanh" })).toBeInTheDocument();
  expect(screen.getByText("Has access, no job on file")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Search"), { target: { value: "thanh@" } });
  expect(screen.getByText("Email: thanh@shop.example")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Search"), { target: { value: "bbbbb-ccccc" } });
  expect(screen.getByRole("button", { name: "Thanh" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Ann" })).toBeNull();
});

test("?person= opens that person, for Add my job from My work (#731)", async () => {
  expect(personFromLink("?person=12")).toBe(12n);
  expect(personFromLink("?person=x")).toBeUndefined();
  expect(personFromLink("")).toBeUndefined();
  const actions: PeopleActions = { savePerson: vi.fn(), saveJob: vi.fn(), open: vi.fn(async (id: bigint) => people.find((p) => p.id === id)!) };
  render(<PeopleScreen people={people} nodes={nodes} titles={[]} actions={actions} openPerson={2n} />);
  expect(await screen.findByRole("heading", { name: "Bao" })).toBeInTheDocument();
  expect(actions.open).toHaveBeenCalledWith(2n);
});

test("opens already searched from ?q= (#694)", () => {
  const actions: PeopleActions = { savePerson: vi.fn(), saveJob: vi.fn(), open: vi.fn() };
  render(<PeopleScreen people={people} nodes={nodes} titles={[]} actions={actions} initialQuery="bao" />);
  expect(screen.getByLabelText("Search")).toHaveValue("bao");
  expect(screen.getByRole("button", { name: "Bao" })).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Ann" })).toBeNull();
});

test("adds a person with their first job", async () => {
  const actions = show();
  fireEvent.click(screen.getByRole("button", { name: "Add person" }));
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Dee" } });
  fireEvent.change(screen.getByLabelText("Location"), { target: { value: "4" } });
  fireEvent.change(screen.getByLabelText("Start date"), { target: { value: "2026-02-01" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => expect(actions.savePerson).toHaveBeenCalled());
  const arg = (actions.savePerson as ReturnType<typeof vi.fn>).mock.calls[0][0];
  expect(arg.display_name).toBe("Dee");
  expect(arg.first_job).toMatchObject({ company_id: 2n, location_id: 4n, start_date: "2026-02-01", pay_type: PayTypeKey.Hourly });
});

test("in Vietnamese, the team reads in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show();
    expect(screen.getByRole("heading", { name: "Nhân viên" })).toBeInTheDocument();
    expect(screen.getByText("Hiện cả nhân viên cũ")).toBeInTheDocument();
    expect(screen.getByLabelText("Tìm")).toHaveAttribute("placeholder", "Tên, mã đăng nhập, số điện thoại hoặc email");
  } finally {
    setLanguage("en");
  }
});

test("a remote job picks a state, takes its time zone and shows as Remote", async () => {
  const actions: PeopleActions = {
    savePerson: vi.fn(async () => {}),
    saveJob: vi.fn(async () => {}),
    open: vi.fn(async (id: bigint) => people.find((p) => p.id === id)!),
  };
  const remotePeople = [person({ jobs: [job({ location_id: undefined, remote: { state: "WA", time_zone: "America/Los_Angeles" } })] })];
  render(<PeopleScreen people={remotePeople} nodes={nodes} titles={[]} actions={actions} remoteByDefault />);
  expect(screen.getByText("Remote · WA")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Add person" }));
  // The whole business works remotely, so a new job starts as Remote.
  expect(screen.getByRole("radio", { name: "Remote" })).toHaveAttribute("aria-checked", "true");
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Dee" } });
  fireEvent.change(screen.getByLabelText("Works from (state)"), { target: { value: "AZ" } });
  expect(screen.getByLabelText("Time zone for hours and weeks")).toHaveValue("America/Phoenix");
  fireEvent.change(screen.getByLabelText("Start date"), { target: { value: "2026-02-01" } });
  fireEvent.click(screen.getByRole("button", { name: "Add" }));
  await waitFor(() => expect(actions.savePerson).toHaveBeenCalled());
  const arg = (actions.savePerson as ReturnType<typeof vi.fn>).mock.calls[0][0];
  expect(arg.first_job.remote).toEqual({ state: "AZ", time_zone: "America/Phoenix" });
  // Back at a location: the remote details go.
  fireEvent.click(await pressable("Add person"));
  fireEvent.click(screen.getByRole("radio", { name: "At a location" }));
  expect(screen.queryByLabelText("Works from (state)")).toBeNull();
});

test("the sign-in ID is read-only until Edit; changing it says a code is needed (#723)", async () => {
  const linked = person({ principal: "rrkah-fqaaa-aaaaa-aaaaq-cai" });
  const actions: PeopleActions = { savePerson: vi.fn(async () => {}), saveJob: vi.fn(async () => {}), open: vi.fn(async () => linked) };
  render(<PeopleScreen people={[linked]} nodes={nodes} titles={[]} actions={actions} />);
  fireEvent.click(screen.getByRole("button", { name: "Ann" }));
  expect(await screen.findByText("rrkah-fqaaa-aaaaa-aaaaq-cai")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Save sign-in" })).toBeNull();
  expect(screen.queryByRole("textbox", { name: "Sign-in ID (from their Me screen)" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  expect(screen.getByText(/needs your authenticator code/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("button", { name: "Save sign-in" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  fireEvent.click(screen.getByRole("button", { name: "Save sign-in" }));
  await waitFor(() => expect(actions.savePerson).toHaveBeenCalledWith(expect.objectContaining({ id: 1n, principal: "rrkah-fqaaa-aaaaa-aaaaq-cai" })));
});
