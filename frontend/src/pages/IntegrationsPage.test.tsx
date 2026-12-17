import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { IntegrationStatus, type IntegrationCard, type IntegrationsView } from "../bindings/organization/organization";
import { AlertAddress, IntegrationsScreen, statusText } from "./IntegrationsPage";
import { loadVietnamese, setLanguage } from "../i18n";

const card = (c: Partial<IntegrationCard> = {}): IntegrationCard => ({
  service: "resend",
  name: "Email (Resend)",
  needs_sender: true,
  connected: false,
  ...c,
});

const view = (c: Partial<IntegrationCard> = {}): IntegrationsView => ({
  cards: [card(c)],
  emails_queued: 0n,
  emails_failed: 0n,
});

function show(
  v: IntegrationsView,
  isOwner = true,
  test: (s: string) => Promise<IntegrationCard> = async () => card({ connected: true, status: IntegrationStatus.Ok, status_detail: "Test email accepted by Resend." }),
) {
  const actions = {
    connect: vi.fn(async () => {}),
    test: vi.fn(test),
    disconnect: vi.fn(async () => {}),
    setAlertAddress: vi.fn(async () => {}),
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <IntegrationsScreen view={v} actions={actions} />
      <AlertAddress view={v} isOwner={isOwner} actions={actions} />
    </QueryClientProvider>,
  );
  return actions;
}

/** Connections only, as the page shows it since the alert address moved to Alerts and emails (0102). */
function showConnections(v: IntegrationsView) {
  const actions = { connect: vi.fn(async () => {}), test: vi.fn(), disconnect: vi.fn(async () => {}), setAlertAddress: vi.fn(async () => {}) };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <IntegrationsScreen view={v} actions={actions} />
    </QueryClientProvider>,
  );
}

test("Connections holds services only: the alert address lives on Alerts and emails (0102)", () => {
  showConnections({ ...view(), owner_alert_address: "owner@example.com" });
  expect(screen.getByRole("heading", { level: 1, name: "Connections" })).toBeInTheDocument();
  expect(screen.queryByText("Owner alerts")).not.toBeInTheDocument();
});

test("status lines are plain and never show more than the last 4 characters", () => {
  expect(statusText(card())).toBe("Not connected");
  expect(statusText(card({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Ok }))).toBe("Connected · key ending WXYZ · working");
  expect(statusText(card({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Error, status_detail: "Resend did not accept the key." }))).toBe(
    "Connected · key ending WXYZ · problem: Resend did not accept the key.",
  );
  const now = Date.UTC(2026, 0, 1);
  const starts = BigInt(now + 24 * 3_600_000) * 1_000_000n;
  expect(statusText(card({ connected: true, key_last4: "1234", starts_at_ns: starts }), now)).toMatch(/starts in about 24 hours/);
});

test("a new connection shows the guided steps and saves key and sender", async () => {
  const actions = show(view());
  expect(screen.getByText(/Resend's free test sender needs no domain/)).toBeInTheDocument();
  // Decision 0047: the free test sender is filled in, so no domain is needed to start.
  expect((screen.getByLabelText("Sender") as HTMLInputElement).value).toBe("Business OS <onboarding@resend.dev>");
  expect(screen.getByText("Use your company domain")).toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Key"), { target: { value: "re_secret_key" } });
  fireEvent.change(screen.getByLabelText("Sender"), { target: { value: "Biz <hi@example.com>" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(actions.connect).toHaveBeenCalledWith({ service: "resend", key: "re_secret_key", sender: "Biz <hi@example.com>" }));
});

test("a connected card offers test, replace and disconnect, and shows errors plainly", async () => {
  const actions = show(view({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Error, status_detail: "Your sending domain isn't verified in Resend yet." }));
  expect(screen.getByTestId("status-resend")).toHaveTextContent("Your sending domain isn't verified");
  expect(screen.queryByLabelText("Key")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  await waitFor(() => expect(actions.test).toHaveBeenCalledWith("resend"));
  fireEvent.click(screen.getByRole("button", { name: "Disconnect" }));
  await waitFor(() => expect(actions.disconnect).toHaveBeenCalledWith("resend"));
});

test("a test press always answers by the button: OK with the detail", async () => {
  show(view({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Ok }));
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  expect(await screen.findByTestId("test-result-resend")).toHaveTextContent("✓ Connection OK. Test email accepted by Resend.");
});

test("a failed test says why, whether the service refused or the call failed", async () => {
  show(view({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Ok }), true, async () =>
    card({ connected: true, status: IntegrationStatus.Error, status_detail: "Resend did not accept the key." }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  expect(await screen.findByTestId("test-result-resend")).toHaveTextContent("✗ Connection failed: Resend did not accept the key.");
  cleanup();
  show(view({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Ok }), true, async () => {
    throw new Error("add a sender address first");
  });
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("✗ Connection failed: add a sender address first");
});

test("only the owner can change where alerts go", () => {
  show({ ...view(), owner_alert_address: "owner@example.com" }, false);
  expect(screen.getByText("Sent to owner@example.com")).toBeInTheDocument();
  expect(screen.queryByLabelText("Owner alert email")).not.toBeInTheDocument();
});

test("in Vietnamese, integrations read in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    show(view());
    expect(screen.getByRole("heading", { name: "Kết nối" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});

test("while the test sender is in use, the card says who it reaches and how to use a company domain", () => {
  show(view({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Ok, sender: "Business OS <onboarding@resend.dev>" }));
  expect(screen.getByText(/emails reach only the address your Resend account was made with/)).toBeInTheDocument();
  expect(screen.getByText("Use your company domain")).toBeInTheDocument();
  expect(screen.getByText(/add the DNS records|DNS records Resend shows/)).toBeInTheDocument();
});

test("a company sender doesn't show the test-sender note", () => {
  show(view({ connected: true, key_last4: "WXYZ", status: IntegrationStatus.Ok, sender: "Biz <hi@biz.com>" }));
  expect(screen.queryByText(/emails reach only the address/)).not.toBeInTheDocument();
});

test("saving the alert address says it saved, so it isn't pressed again", async () => {
  const actions = show({ ...view(), owner_alert_address: "owner@example.com" });
  fireEvent.click(screen.getByRole("button", { name: "Save address" }));
  expect(await screen.findByTestId("alert-saved")).toHaveTextContent("✓ Saved. Owner alerts go to owner@example.com.");
  expect(actions.setAlertAddress).toHaveBeenCalledWith("owner@example.com");
});
