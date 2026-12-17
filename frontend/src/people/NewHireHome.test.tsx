import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { ChecklistKind, type HrTaskView, type MyOnboardingView } from "../bindings/organization/organization";
import { OnboardingScreen } from "./NewHireHome";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);

const task = (id: bigint, item: string, by_new_hire: boolean, extra: Partial<HrTaskView> = {}): HrTaskView => ({
  id,
  kind: ChecklistKind.Onboarding,
  item,
  by_new_hire,
  done: false,
  needs_review: false,
  submitted: false,
  ...extra,
});

const data = (tasks: HrTaskView[], more: Partial<MyOnboardingView> = {}): MyOnboardingView => ({
  person_id: 5n,
  display_name: "Mai",
  company: "Lotus Nails LLC",
  place: "North",
  job_title: "Nail technician",
  manager: "Tina Vo",
  start_date: "2026-12-21",
  starts_at_ns: 1_797_660_000_000_000_000n,
  signed_in_at_ns: 1_797_400_000_000_000_000n,
  tasks,
  ...more,
});

test("board 92: start, manager, own items first, and the manager's items read-only", () => {
  const onTick = vi.fn();
  wrap(
    <OnboardingScreen
      data={data([
        task(1n, "Personal and tax details", true, { due_date: "2026-12-18" }),
        task(2n, "Documents uploaded", true, { needs_review: true, submitted: true }),
        task(3n, "Equipment ready", false, { done: true }),
        task(4n, "Uniform", false),
        task(5n, "Cash drawer custody", false, { skip_reason: "No drawer here" }),
      ])}
      email={{ confirmed: "mai@example.com", pending: undefined, work_email: undefined, link_expires_at_ns: undefined }}
      onTick={onTick}
    />,
  );
  expect(screen.getByText("Lotus Nails LLC · North")).toBeInTheDocument();
  expect(screen.getByRole("heading", { name: "Welcome, Mai" })).toBeInTheDocument();
  expect(screen.getByText(/You start .*Dec 21 as a Nail technician\. Tina Vo is your manager\./)).toBeInTheDocument();
  // 1 own item open; done: signed in, email, equipment, the skipped drawer = 4 of 7.
  expect(screen.getByText("1 for you")).toBeInTheDocument();
  expect(screen.getByRole("progressbar", { name: "Getting ready progress" })).toHaveAttribute("aria-valuenow", "57");
  // Own items come first, before the manager's section.
  const headings = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
  expect(headings).toEqual(["For you", "Tina Vo is getting ready", "First day"]);
  fireEvent.click(screen.getByRole("button", { name: "Mark Personal and tax details done" }));
  expect(onTick).toHaveBeenCalledWith(expect.objectContaining({ id: 1n }), true);
  expect(screen.getByText("With HR")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Undo Documents uploaded" }));
  expect(onTick).toHaveBeenCalledWith(expect.objectContaining({ id: 2n }), false);
  // The manager's items have no buttons.
  const theirs = screen.getByRole("heading", { name: "Tina Vo is getting ready" }).parentElement!;
  expect(within(theirs).queryByRole("button")).toBeNull();
  expect(within(theirs).getByText("Ready")).toBeInTheDocument();
  expect(within(theirs).getByText("Not started")).toBeInTheDocument();
  expect(within(theirs).getByText("Not needed")).toBeInTheDocument();
  expect(screen.getByText(/The app opens fully .*Until then you see only this page\./)).toBeInTheDocument();
  expect(screen.getByText(/never typed into this page/)).toBeInTheDocument();
});

test("an unconfirmed email can be sent again from the page", async () => {
  const api = { send_email_confirmation: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })) };
  wrap(
    <OnboardingScreen
      data={data([task(1n, "Policies signed", true)])}
      api={api as never}
      email={{ confirmed: undefined, pending: "mai@example.com", work_email: undefined, link_expires_at_ns: undefined }}
      onTick={() => {}}
    />,
  );
  expect(screen.getByText("2 for you")).toBeInTheDocument();
  expect(screen.getByText(/We sent a link to mai@example.com/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Resend" }));
  await waitFor(() => expect(api.send_email_confirmation).toHaveBeenCalledWith("mai@example.com", window.location.origin));
  expect(await screen.findByText("A new link is on its way.")).toBeInTheDocument();
});

test("with no email on file, the hire types one; without a title or manager the lead still reads", async () => {
  const api = { send_email_confirmation: vi.fn(async () => ({ __kind__: "Ok" as const, Ok: null })) };
  wrap(
    <OnboardingScreen
      data={data([], { job_title: undefined, manager: undefined, signed_in_at_ns: undefined })}
      api={api as never}
      email={{ confirmed: undefined, pending: undefined, work_email: undefined, link_expires_at_ns: undefined }}
      onTick={() => {}}
    />,
  );
  expect(screen.getByText(/^You start .*Dec 21\.$/)).toBeInTheDocument();
  expect(screen.queryByText(/getting ready$/)).toBeNull();
  fireEvent.change(screen.getByLabelText("Email address"), { target: { value: " mai@example.com " } });
  fireEvent.click(screen.getByRole("button", { name: "Send confirmation link" }));
  await waitFor(() => expect(api.send_email_confirmation).toHaveBeenCalledWith("mai@example.com", window.location.origin));
});
