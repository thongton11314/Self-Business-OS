// Each install's Internet Identity alternative origins (#252, #37): written by
// frontend/scripts/ii-origins.mjs at build time, never another install's.
import { MAX_ORIGINS, WAYS as SCRIPT_WAYS, callbacksFor, originsFor, parseDomains } from "../scripts/ii-origins.mjs";
import { WAYS } from "./auth/ways";
import headersFile from "../public/_headers?raw";

const ID = "7exqs-eyaaa-aaaay-aafrq-cai";

test("an install lists its own ic0.app address and its custom domains only", () => {
  expect(originsFor(ID, [])).toEqual([`https://${ID}.ic0.app`]);
  expect(originsFor(ID, ["books.example.com"])).toEqual([`https://${ID}.ic0.app`, "https://books.example.com"]);
});

test("a build with no frontend canister lists no origins", () => {
  expect(originsFor(undefined, [])).toEqual([]);
});

test("the domains file takes bare host names, one per line", () => {
  expect(parseDomains("# ours\nbooks.example.com\n\nBooks.example.com # dup?\nbooks.example.com\n")).toEqual(["books.example.com"]);
  for (const bad of ["https://books.example.com", "books.example.com/x", "localhost", "a b.com"]) {
    expect(() => parseDomains(bad)).toThrow(/bare host name/);
  }
});

test("more origins than Internet Identity reads stop the build", () => {
  const many = Array.from({ length: MAX_ORIGINS }, (_, i) => `d${i}.example.com`);
  expect(() => originsFor(ID, many)).toThrow(/at most/);
  expect(() => originsFor("not-a-canister", [])).toThrow(/canister id/);
});

test("the file is served as JSON that Internet Identity can read, not as the app shell", () => {
  const block = headersFile.split(/\n(?=\S)/).find((b) => b.startsWith("/.well-known/ii-alternative-origins"));
  expect(block).toBeDefined();
  expect(block).toMatch(/^\s+Content-Type: application\/json$/m);
  expect(block).toMatch(/^\s+Access-Control-Allow-Origin: \*$/m);
});

test("the sign-in return pages are this install's icp0.io pages, one per way (#416)", () => {
  expect(callbacksFor(ID)).toEqual(WAYS.map((w) => `https://${ID}.icp0.io/auth/${w}`));
  expect(SCRIPT_WAYS).toEqual([...WAYS]);
  expect(callbacksFor(undefined)).toEqual([]);
  expect(() => callbacksFor("not-a-canister")).toThrow(/canister id/);
});

test("the return-page list is JSON Internet Identity can read, never cached", () => {
  const block = headersFile.split(/\n(?=\S)/).find((b) => b.startsWith("/.well-known/ii-auth-callbacks"));
  expect(block).toBeDefined();
  expect(block).toMatch(/^\s+Content-Type: application\/json$/m);
  expect(block).toMatch(/^\s+Access-Control-Allow-Origin: \*$/m);
  expect(block).toMatch(/^\s+Cache-Control: no-store$/m);
});
