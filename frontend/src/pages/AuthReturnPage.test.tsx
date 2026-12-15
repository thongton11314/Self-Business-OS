import type { Identity } from "@icp-sdk/core/agent";
import { readSession, writeSession } from "../auth/session";
import { lastWay } from "../auth/ways";
import { runReturn, type ReturnClient } from "./AuthReturnPage";

function fakeClient(principal = "aaaaa-aa") {
  const identity = { getPrincipal: () => ({ toText: () => principal }) } as unknown as Identity;
  const calls: string[] = [];
  const client = {
    memoize: vi.fn(async (produce: () => unknown) => produce()),
    signIn: vi.fn(async () => {
      calls.push("signIn");
      return identity;
    }),
    requestAttributes: vi.fn(async () => {
      calls.push("attributes");
      return { data: new Uint8Array([1]), signature: new Uint8Array([2]) };
    }),
    getIdentity: vi.fn(async () => identity),
    signOut: vi.fn(async () => {}),
  };
  return { client: client as unknown as ReturnClient, raw: client, calls };
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

test("a sign-in comes back to where the person was and remembers the way", async () => {
  const { client, raw } = fakeClient();
  const share = vi.fn(async () => {});
  expect(await runReturn(client, "google", "?mode=sign-in&next=%2Ftime", share)).toBe("/time");
  expect(raw.signIn).toHaveBeenCalledOnce();
  expect(raw.requestAttributes).not.toHaveBeenCalled();
  expect(share).not.toHaveBeenCalled();
  expect(lastWay()).toBe("google");
  expect(readSession()?.principal).toBe("aaaaa-aa");
});

test("joining asks for the sign-in and the verified email together, then hands the email over", async () => {
  const { client, calls } = fakeClient();
  const share = vi.fn(async () => {});
  expect(await runReturn(client, "google", "?mode=join&next=%2Fjoin", share)).toBe("/join");
  expect(calls).toEqual(["signIn", "attributes"]);
  expect(share).toHaveBeenCalledOnce();
});

test("sharing the email for someone signed in doesn't sign in again", async () => {
  const { client, raw } = fakeClient();
  const share = vi.fn(async () => {});
  await runReturn(client, "apple", "?mode=email&next=%2Fjoin", share);
  expect(raw.signIn).not.toHaveBeenCalled();
  expect(share).toHaveBeenCalledOnce();
});

test("a return path outside the app goes home, and the passkey never asks for email", async () => {
  const { client, raw } = fakeClient();
  expect(await runReturn(client, "passkey", "?mode=join&next=https%3A%2F%2Fevil.example", vi.fn())).toBe("/");
  expect(raw.requestAttributes).not.toHaveBeenCalled();
});

test("someone else on this device starts over at one hour", async () => {
  writeSession({ startedAtMs: 0, hours: 8, privileged: false, principal: "someone-else", allowedHours: 8 });
  const { client, raw } = fakeClient();
  expect(await runReturn(client, "google", "?mode=sign-in&next=%2Ftime", vi.fn())).toBe("/");
  expect(raw.signOut).toHaveBeenCalledOnce();
  expect(sessionStorage.getItem("bos.signInNotice")).toMatch(/someone else/);
  expect(readSession()?.hours).toBe(1);
});
