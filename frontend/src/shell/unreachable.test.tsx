import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { watchMaintenance } from "./maintenance";
import { UnreachableBanner, isUnreachableError, setUnreachable } from "./unreachable";

afterEach(() => {
  act(() => setUnreachable(false));
  vi.useRealTimers();
});

const BAD_GATEWAY = 'HTTP request failed:\n  Status: 502 (Bad Gateway)\n  Headers: [["content-length","0"]]\n  Body: ';

function show(client = new QueryClient()) {
  render(
    <QueryClientProvider client={client}>
      <UnreachableBanner />
    </QueryClientProvider>,
  );
  return client;
}

test("a 5xx from the gateway or a dropped network counts; a canister error doesn't", () => {
  expect(isUnreachableError(new Error(BAD_GATEWAY))).toBe(true);
  expect(isUnreachableError(new TypeError("Failed to fetch"))).toBe(true);
  expect(isUnreachableError(new Error("HTTP request failed: Status: 404 (Not Found)"))).toBe(false);
  expect(isUnreachableError(new Error("Not allowed"))).toBe(false);
  expect(isUnreachableError(undefined)).toBe(false);
});

test("given a 502, the screen says it can't reach Business OS, with Try again and no headers", async () => {
  let fail = true;
  const api = watchMaintenance({
    whoami: async () => {
      if (fail) throw new Error(BAD_GATEWAY);
      return "ok";
    },
  });
  show();
  let thrown: unknown;
  await act(async () => {
    thrown = await api.whoami().catch((e: unknown) => e);
  });
  expect((thrown as Error).message).toMatch(/can't be reached right now/);
  expect((thrown as Error).message).not.toMatch(/Headers|502/);
  const banner = screen.getByRole("alert");
  expect(banner).toHaveTextContent("Business OS can't be reached right now");
  expect(banner).not.toHaveTextContent("Headers");

  fail = false;
  await act(async () => {
    await api.whoami();
  });
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

test("Try again hides the banner and asks again", async () => {
  act(() => setUnreachable(true));
  const client = show();
  const refetch = vi.spyOn(client, "refetchQueries");
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(refetch).toHaveBeenCalled();
});

test("a screen still loading after 20 s gives way to the message", async () => {
  vi.useFakeTimers();
  const client = new QueryClient();
  void client.prefetchQuery({ queryKey: ["never"], queryFn: () => new Promise(() => {}) });
  show(client);
  await act(async () => {
    vi.advanceTimersByTime(19_000);
  });
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  await act(async () => {
    vi.advanceTimersByTime(2_000);
  });
  expect(screen.getByRole("alert")).toHaveTextContent("can't be reached right now");
});
