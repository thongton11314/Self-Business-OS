import { loadReturnPages, redirectTo, safeNext, setReturnPages } from "./redirect";

const here = (path: string) => new URL(`https://abc.icp0.io${path}`) as unknown as Location;

function phone(on: boolean) {
  window.matchMedia = ((q: string) => ({ matches: on && q === "(pointer: coarse)" })) as unknown as typeof window.matchMedia;
}

afterEach(() => setReturnPages([]));

test("a phone on a listed address goes to its return page and back to where it was", () => {
  phone(true);
  setReturnPages(["https://abc.icp0.io/auth/google"]);
  const to = redirectTo("google", "join", here("/join"));
  expect(to).toBe("/auth/google?mode=join&next=%2Fjoin");
  // Not listed for this way, or another address: the window as before.
  expect(redirectTo("apple", "sign-in", here("/"))).toBeUndefined();
  expect(redirectTo("google", "sign-in", new URL("https://abc.ic0.app/") as unknown as Location)).toBeUndefined();
});

test("a computer keeps the window", () => {
  phone(false);
  setReturnPages(["https://abc.icp0.io/auth/google"]);
  expect(redirectTo("google", "sign-in", here("/"))).toBeUndefined();
});

test("only paths inside the app are returned to", () => {
  expect(safeNext("/time?tab=time-off")).toBe("/time?tab=time-off");
  for (const bad of [null, "", "https://evil.example", "//evil.example", "/\\evil.example", "/auth/google"]) expect(safeNext(bad)).toBe("/");
});

test("the list is read from the app's own address; a missing or odd file means none", async () => {
  phone(true);
  await loadReturnPages((async () => new Response(JSON.stringify({ callbacks: ["https://abc.icp0.io/auth/passkey", 7] }))) as typeof fetch);
  expect(redirectTo("passkey", "sign-in", here("/"))).toBe("/auth/passkey?mode=sign-in&next=%2F");
  await loadReturnPages((async () => new Response("<html>", { status: 200 })) as typeof fetch);
  expect(redirectTo("passkey", "sign-in", here("/"))).toBeUndefined();
});
