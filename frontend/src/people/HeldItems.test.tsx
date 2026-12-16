import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { HeldItemKind, HoldingStatus, NodeKindKey, type HeldItemView, type HoldingView, type JobView, type NodeView } from "../bindings/organization/organization";
import { HeldItemsScreen, itemName, MyHoldingsScreen, PersonHoldsScreen } from "./HeldItems";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

const holding = (id: bigint, label: string, kind: HeldItemKind, more: Partial<HoldingView> = {}): HoldingView => ({
  id,
  item_id: id + 100n,
  kind,
  label,
  place_id: 3n,
  place: "Plano",
  person_id: 9n,
  person: "Anh Le",
  given_by: "manager",
  given_at_ns: 1n,
  given_on: "2026-12-01",
  status: HoldingStatus.Held,
  ...more,
});

const item = (id: bigint, label: string, kind: HeldItemKind, more: Partial<HeldItemView> = {}): HeldItemView => ({
  id,
  place_id: 3n,
  place: "Plano",
  kind,
  label,
  archived: false,
  ...more,
});

const job: JobView = { id: 40n, location_id: 3n, company_id: 2n, title_archived: false, pay_type: "Hourly" as never, start_date: "2026-01-05", person_id: 9n, current: true };

function fakeApi(items: HeldItemView[] = [], holds: HoldingView[] = []) {
  return {
    held_items: vi.fn(async () => okv(items)),
    save_held_item: vi.fn(async () => okv(7n)),
    give_held_item: vi.fn(async () => okv(8n)),
    close_holding: vi.fn(async () => okv(null)),
    person_holdings: vi.fn(async () => okv(holds)),
  };
}

test("a card shows only its last 4 digits", () => {
  expect(itemName({ label: "Supplies card", card_last4: "4821" })).toBe("Supplies card ••4821");
  expect(itemName({ label: "Front door key" })).toBe("Front door key");
});

test("a person's page lists what they hold, hands out a free item and takes one back", async () => {
  const api = fakeApi(
    [item(1n, "Back door key", HeldItemKind.Key), item(2n, "Tablet", HeldItemKind.Equipment, { holding: holding(5n, "Tablet", HeldItemKind.Equipment) })],
    [holding(5n, "Supplies card", HeldItemKind.Card, { card_last4: "4821", confirmed_at_ns: 2n }), holding(6n, "Apron", HeldItemKind.Uniform, { status: HoldingStatus.Returned })],
  );
  wrap(<PersonHoldsScreen api={api as never} person={{ id: 9n, jobs: [job] }} canManage />);
  expect(await screen.findByText("Supplies card ••4821")).toBeInTheDocument();
  expect(screen.getByText(/Company card · Plano · given Dec 1 · They have it/)).toBeInTheDocument();
  expect(screen.getAllByText("Returned").length).toBeGreaterThan(0);
  // Only items nobody holds are offered.
  const form = screen.getByRole("form", { name: "Hand out an item" });
  await waitFor(() => expect(within(form).getAllByRole("option")).toHaveLength(2));
  fireEvent.change(within(form).getByLabelText("Item"), { target: { value: "1" } });
  fireEvent.click(within(form).getByRole("button", { name: "Hand out an item" }));
  await waitFor(() => expect(api.give_held_item).toHaveBeenCalledWith(1n, 9n));
  // Not returned asks what happened.
  fireEvent.click(screen.getByRole("button", { name: "Not returned" }));
  const nr = screen.getByRole("form", { name: "Supplies card not returned" });
  fireEvent.change(within(nr).getByLabelText("What happened"), { target: { value: "Kept it" } });
  fireEvent.click(within(nr).getByRole("button", { name: "Not returned" }));
  await waitFor(() => expect(api.close_holding).toHaveBeenCalledWith(5n, "NotReturned", "Kept it"));
});

test("someone who can't manage sees the list without actions", async () => {
  const api = fakeApi([], [holding(5n, "Front door key", HeldItemKind.Key)]);
  wrap(<PersonHoldsScreen api={api as never} person={{ id: 9n, jobs: [job] }} canManage={false} />);
  expect(await screen.findByText("Front door key")).toBeInTheDocument();
  expect(screen.queryByRole("button")).toBeNull();
  expect(screen.queryByRole("form")).toBeNull();
});

const places: NodeView[] = [{ id: 3n, kind: NodeKindKey.Location, name: "Plano", parent_id: 2n, legal_entity_id: 2n, time_zone: "America/Chicago", archived: false }];

test("a place's list shows who holds each item, or that nobody does, and adds an item", async () => {
  const api = fakeApi([
    item(1n, "Front door key", HeldItemKind.Key, { holding: holding(5n, "Front door key", HeldItemKind.Key) }),
    item(2n, "Supplies card", HeldItemKind.Card, { card_last4: "4821" }),
    item(3n, "Tablet", HeldItemKind.Equipment, { last_status: HoldingStatus.NotReturned, last_holder: "Bo Tran" }),
  ]);
  wrap(<HeldItemsScreen api={api as never} places={places} />);
  expect(await screen.findByText("3 items · 1 held · 2 free")).toBeInTheDocument();
  expect(screen.getByText(/Anh Le, since Dec 1/)).toBeInTheDocument();
  expect(screen.getAllByText("Unassigned").length).toBeGreaterThan(0);
  expect(screen.getAllByText("Not returned by Bo Tran").length).toBeGreaterThan(0);

  fireEvent.click(screen.getByRole("button", { name: "Add an item" }));
  const form = screen.getByRole("form", { name: "Add an item" });
  fireEvent.change(within(form).getByLabelText("Kind"), { target: { value: HeldItemKind.Card } });
  fireEvent.change(within(form).getByLabelText("Name"), { target: { value: "Gas card" } });
  fireEvent.change(within(form).getByLabelText("Card's last 4 digits"), { target: { value: "1234" } });
  fireEvent.change(within(form).getByLabelText("Value ($)"), { target: { value: "$50" } });
  fireEvent.click(within(form).getByRole("button", { name: "Save item" }));
  await waitFor(() => expect(api.save_held_item).toHaveBeenCalledWith(expect.objectContaining({ place_id: 3n, kind: HeldItemKind.Card, label: "Gas card", card_last4: "1234", value_cents: 5_000n })));
});

test("Me lists your items and you say you have them", async () => {
  const api = {
    my_holdings: vi.fn(async () => okv([holding(5n, "Front door key", HeldItemKind.Key), holding(6n, "Apron", HeldItemKind.Uniform, { status: HoldingStatus.Returned })])),
    confirm_holding: vi.fn(async () => okv(null)),
  };
  wrap(<MyHoldingsScreen api={api as never} />);
  expect(await screen.findByRole("heading", { name: "Items you hold" })).toBeInTheDocument();
  expect(screen.queryByText("Apron")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "I have Front door key" }));
  await waitFor(() => expect(api.confirm_holding).toHaveBeenCalledWith(5n));
});
