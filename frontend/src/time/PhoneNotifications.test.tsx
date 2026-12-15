import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { deviceLabel, keyBytes, pushSupport, PhoneNotifications } from "./PhoneNotifications";
import type { Api } from "../api/organization";

const iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15";
const android = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0 Mobile";

test("an iPhone outside the Home Screen is told to add the app first", () => {
  expect(pushSupport({ userAgent: iphone }, {})).toBe("homeScreen");
  expect(pushSupport({ userAgent: iphone, standalone: true }, {})).toBe("unsupported");
});

test("a browser with push can turn it on unless the person blocked it", () => {
  const nav = { userAgent: android, serviceWorker: {} };
  expect(pushSupport(nav, { PushManager: {}, Notification: { permission: "default" } })).toBe("ok");
  expect(pushSupport(nav, { PushManager: {}, Notification: { permission: "denied" } })).toBe("denied");
  expect(pushSupport({ userAgent: android }, {})).toBe("unsupported");
});

test("the app key is read from base64url", () => {
  expect(Array.from(keyBytes("-_8"))).toEqual([0xfb, 0xff]);
  expect(keyBytes("BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8").length).toBe(65);
});

test("phones get a plain name", () => {
  expect(deviceLabel(iphone)).toBe("iPhone");
  expect(deviceLabel(android)).toBe("Android");
  expect(deviceLabel("curl")).toBe("Phone");
});

test("the switch lists the person's phones", async () => {
  const api = {
    my_push_devices: async () => ({ __kind__: "Ok", Ok: [{ id: 1n, label: "iPhone", service: "web.push.apple.com", created_ns: 0n }] }),
  } as unknown as Api;
  render(
    <QueryClientProvider client={new QueryClient()}>
      <PhoneNotifications api={api} />
    </QueryClientProvider>,
  );
  expect(screen.getByRole("heading", { name: "Phone notifications" })).toBeInTheDocument();
  expect(await screen.findByRole("button", { name: "Remove iPhone" })).toBeInTheDocument();
});
