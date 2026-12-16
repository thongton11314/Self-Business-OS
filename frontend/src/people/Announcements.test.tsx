import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { NodeKindKey, type AnnouncementView, type JobTitleView, type MyAnnouncementView, type NodeView } from "../bindings/organization/organization";
import { AnnouncementsScreen, blankDraft, toggle, type AnnouncementApi } from "./Announcements";
import { MyAnnouncementsCard, unreadOnly } from "./MyAnnouncements";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(Ok: T) => ({ __kind__: "Ok" as const, Ok });

// 2026-12-16, noon local.
const NOW = new Date(2026, 11, 16, 12).getTime();
const node = (id: bigint, kind: NodeKindKey, name: string): NodeView => ({ id, kind, name, time_zone: "America/Chicago", archived: false });
const nodes = [node(2n, NodeKindKey.LegalEntity, "Luxe Nails LLC"), node(3n, NodeKindKey.Location, "Plano"), node(4n, NodeKindKey.Location, "Frisco")];
const titles = [
  { id: 7n, name: "Nail technician", archived: false },
  { id: 8n, name: "Old title", archived: true },
] as JobTitleView[];
const none = () => ({ companies: new BigUint64Array(), places: new BigUint64Array(), job_titles: new BigUint64Array() });

const sent: AnnouncementView = {
  id: 1n,
  title: "New glove rule",
  body: "Gloves on for every pedicure.",
  ask_read: true,
  notify: true,
  sent: true,
  sent_at_ns: BigInt(NOW) * 1_000_000n,
  can_remind: true,
  audience: none(),
  created_by: "Thong Ton",
  audience_count: 12,
  audience_label: "Everyone",
  read_count: 9,
  show_until: "2026-12-30",
};
const draft: AnnouncementView = { ...sent, id: 2n, title: "Holiday hours", sent: false, sent_at_ns: undefined, can_remind: false, read_count: 0 };

function fakeApi(list: AnnouncementView[] = [sent, draft]) {
  return {
    announcements: vi.fn(async () => okv(list)),
    announcement_reach: vi.fn(async () => okv(12)),
    save_announcement: vi.fn(async () => okv(5n)),
    send_announcement: vi.fn(async () => okv(12)),
    remind_announcement: vi.fn(async () => okv(3)),
    delete_announcement: vi.fn(async () => okv(null)),
  };
}
const asApi = (a: ReturnType<typeof fakeApi>) => a as unknown as AnnouncementApi;

test("a new draft goes to everyone, asks to be read and shows for two weeks", () => {
  const d = blankDraft(NOW);
  expect(d.id).toBeUndefined();
  expect([d.ask_read, d.notify, d.show_until]).toEqual([true, true, "2026-12-30"]);
  expect([...d.audience.companies, ...d.audience.places, ...d.audience.job_titles]).toEqual([]);
});

test("toggling a pick adds it once and removes it again", () => {
  const one = toggle(new BigUint64Array(), 3n);
  expect([...one]).toEqual([3n]);
  expect([...toggle(one, 4n)]).toEqual([3n, 4n]);
  expect([...toggle(one, 3n)]).toEqual([]);
});

test("the list shows read counts, drafts and the actions each one allows", async () => {
  wrap(<AnnouncementsScreen api={asApi(fakeApi())} nodes={nodes} titles={titles} nowMs={NOW} />);
  const glove = (await screen.findByRole("rowheader", { name: /New glove rule/ })).closest("tr")!;
  expect(within(glove).getByText("9 of 12 read")).toBeTruthy();
  expect(within(glove).getByRole("button", { name: "Remind 3" })).toBeTruthy();
  expect(within(glove).queryByRole("button", { name: "Send" })).toBeNull();
  const holiday = screen.getByRole("rowheader", { name: /Holiday hours/ }).closest("tr")!;
  expect(within(holiday).getByText("Draft")).toBeTruthy();
  expect(within(holiday).getByRole("button", { name: "Send" })).toBeTruthy();
  expect(within(holiday).getByRole("button", { name: "Delete" })).toBeTruthy();
});

test("sending a draft from the list says how many it reached", async () => {
  const api = fakeApi();
  wrap(<AnnouncementsScreen api={asApi(api)} nodes={nodes} titles={titles} nowMs={NOW} />);
  const holiday = (await screen.findByRole("rowheader", { name: /Holiday hours/ })).closest("tr")!;
  fireEvent.click(within(holiday).getByRole("button", { name: "Send" }));
  await waitFor(() => expect(api.send_announcement).toHaveBeenCalledWith(2n));
  expect(await within(holiday).findByText("Sent to 12 people")).toBeTruthy();
});

test("writing one for a place previews the reach, then saves and sends it", async () => {
  const api = fakeApi([]);
  wrap(<AnnouncementsScreen api={asApi(api)} nodes={nodes} titles={titles} nowMs={NOW} />);
  expect(await screen.findByText(/No announcements yet/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "New announcement" }));
  const form = screen.getByRole("form", { name: "Announcement" });
  // Archived titles aren't offered.
  expect(within(form).queryByLabelText("Old title")).toBeNull();
  fireEvent.change(within(form).getByLabelText("Title"), { target: { value: "Plano closes early Friday" } });
  fireEvent.change(within(form).getByLabelText("Message"), { target: { value: "We close at 5." } });
  fireEvent.click(within(form).getByLabelText("Plano"));
  await waitFor(() => expect(api.announcement_reach).toHaveBeenLastCalledWith(expect.objectContaining({ places: BigUint64Array.from([3n]) })));
  fireEvent.click(await within(form).findByRole("button", { name: "Send to 12 people" }));
  await waitFor(() => expect(api.send_announcement).toHaveBeenCalledWith(5n));
  expect(api.save_announcement).toHaveBeenCalledWith(
    expect.objectContaining({ title: "Plano closes early Friday", body: "We close at 5.", audience: expect.objectContaining({ places: BigUint64Array.from([3n]) }) }),
  );
});

test("editing a sent one only saves, and says it won't send again", async () => {
  const api = fakeApi();
  wrap(<AnnouncementsScreen api={asApi(api)} nodes={nodes} titles={titles} nowMs={NOW} />);
  const glove = (await screen.findByRole("rowheader", { name: /New glove rule/ })).closest("tr")!;
  fireEvent.click(within(glove).getByRole("button", { name: "Edit" }));
  const form = screen.getByRole("form", { name: "Announcement" });
  expect(within(form).getByText(/doesn't send it again/)).toBeTruthy();
  expect(within(form).queryByRole("button", { name: /Send to/ })).toBeNull();
  fireEvent.click(within(form).getByRole("button", { name: "Save" }));
  await waitFor(() => expect(api.save_announcement).toHaveBeenCalledWith(expect.objectContaining({ id: 1n })));
  expect(api.send_announcement).not.toHaveBeenCalled();
});

const mine = (id: bigint, ask_read: boolean, read = false): MyAnnouncementView => ({ id, title: `News ${id}`, body: "Body", ask_read, read, sent_at_ns: 1n, show_until: "2026-12-30" });

test("Today shows only unread announcements, with the right button", async () => {
  expect(unreadOnly([mine(1n, true, true), mine(2n, true)]).map((a) => a.id)).toEqual([2n]);
  const read_announcement = vi.fn(async () => okv(null));
  const api = { my_announcements: vi.fn(async () => okv([mine(1n, true), mine(2n, false), mine(3n, true, true)])), read_announcement };
  wrap(<MyAnnouncementsCard api={api as never} />);
  const one = await screen.findByRole("article", { name: "News 1" });
  expect(screen.getByRole("article", { name: "News 2" })).toBeTruthy();
  expect(screen.queryByRole("article", { name: "News 3" })).toBeNull();
  expect(within(screen.getByRole("article", { name: "News 2" })).getByRole("button", { name: "Got it" })).toBeTruthy();
  fireEvent.click(within(one).getByRole("button", { name: "I've read it" }));
  await waitFor(() => expect(read_announcement).toHaveBeenCalledWith(1n));
});

test("Today shows nothing when there's no news", async () => {
  const api = { my_announcements: vi.fn(async () => okv([])), read_announcement: vi.fn() };
  const { container } = wrap(<MyAnnouncementsCard api={api as never} />);
  await waitFor(() => expect(api.my_announcements).toHaveBeenCalled());
  expect(container.textContent).toBe("");
});
