import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import type { SavedViewView, WhichView } from "../bindings/organization/organization";
import { SavedViews, setViewParam, viewLink, viewParam, type ViewsApi } from "./SavedViews";

const which: WhichView = { __kind__: "Template", Template: "owner" };
const v = (x: Partial<SavedViewView>): SavedViewView => ({ id: 1n, name: "Region North, this month", which, filter: {}, shared: true, owner_name: "Thong", mine: true, created_at_ns: 0n, ...x });

afterEach(() => setViewParam(undefined));

function show(views: SavedViewView[], openId?: bigint) {
  const api = {
    saved_views: vi.fn(async () => ({ __kind__: "Ok", Ok: views })),
    save_view: vi.fn(async () => ({ __kind__: "Ok", Ok: 9n })),
    delete_saved_view: vi.fn(async () => ({ __kind__: "Ok", Ok: null })),
  } as unknown as ViewsApi & { saved_views: ReturnType<typeof vi.fn>; save_view: ReturnType<typeof vi.fn>; delete_saved_view: ReturnType<typeof vi.fn> };
  const onOpen = vi.fn();
  render(
    <QueryClientProvider client={new QueryClient()}>
      <SavedViews api={api} which={which} filter={{ period: 202612 }} openId={openId} onOpen={onOpen} />
    </QueryClientProvider>,
  );
  return { api, onOpen };
}

test("links carry only the view id", () => {
  expect(viewLink(12n, "https://app.example")).toBe("https://app.example/dashboards?view=12");
  expect(viewParam("?view=12")).toBe(12n);
  expect(viewParam("?view=abc")).toBeUndefined();
  expect(viewParam("")).toBeUndefined();
});

test("views list who can open them and open on click", async () => {
  const { onOpen } = show([v({}), v({ id: 2n, name: "Q4", shared: false }), v({ id: 3n, name: "Cash clients", mine: false, owner_name: "Lan Pham" })]);
  expect(await screen.findByText("Shared by Lan Pham")).toBeTruthy();
  expect(screen.getAllByText("Only me").length).toBeGreaterThan(1);
  expect(screen.getAllByRole("button", { name: /^Delete / })).toHaveLength(2);
  fireEvent.click(screen.getByRole("button", { name: /^Q4/ }));
  expect(onOpen).toHaveBeenCalledWith(expect.objectContaining({ id: 2n }));
  expect(window.location.search).toContain("view=2");
});

test("saving keeps the current filters and the chosen audience", async () => {
  const { api } = show([]);
  await screen.findByText("No saved views yet.");
  fireEvent.change(screen.getByLabelText("Name"), { target: { value: "December" } });
  fireEvent.change(screen.getByLabelText("Who can open it"), { target: { value: "link" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(api.save_view).toHaveBeenCalledWith({ which, name: "December", filter: { period: 202612 }, shared: true }));
  await waitFor(() => expect(window.location.search).toContain("view=9"));
});

test("copy link works only for an open shared view", async () => {
  const writeText = vi.fn(async () => {});
  Object.assign(navigator, { clipboard: { writeText } });
  show([v({})], 1n);
  const copy = await screen.findByRole("button", { name: "Copy link" });
  await waitFor(() => expect((copy as HTMLButtonElement).disabled).toBe(false));
  fireEvent.click(copy);
  await waitFor(() => expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/dashboards?view=1`));
});

test("deleting your view removes it", async () => {
  const { api } = show([v({})]);
  fireEvent.click(await screen.findByRole("button", { name: "Delete Region North, this month" }));
  await waitFor(() => expect(api.delete_saved_view).toHaveBeenCalledWith(1n));
});
