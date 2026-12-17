// Each install's Internet Identity alternative origins (#252, #37): written by
// frontend/scripts/ii-origins.mjs at build time, never another install's.
import { APP_METADATA, MAX_ORIGINS, WAYS as SCRIPT_WAYS, architectureFor, callbacksFor, originsFor, parseDomains } from "../scripts/ii-origins.mjs";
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

test("Internet Identity shows our name and logo, within its limits (#421)", () => {
  // One bad field makes Internet Identity ignore the whole file.
  expect([...APP_METADATA.name].length).toBeLessThanOrEqual(40);
  expect([...APP_METADATA.description].length).toBeLessThanOrEqual(120);
  expect(APP_METADATA.description).not.toMatch(/ICP|Internet Computer|Internet Identity|principal|canister/i);
  expect(APP_METADATA.logo).toMatch(/^\/[\w-]+\.png$/);
  // The logo ships from public/, so it is on this same origin.
  expect(Object.keys(import.meta.glob("../public/*.png"))).toContain(`../public${APP_METADATA.logo}`);
});

test("the app metadata and its logo are readable by Internet Identity", () => {
  for (const path of ["/.well-known/ii-app-metadata", APP_METADATA.logo]) {
    const block = headersFile.split(/\n(?=\S)/).find((b) => b.startsWith(path));
    expect(block).toBeDefined();
    expect(block).toMatch(/^\s+Access-Control-Allow-Origin: \*$/m);
  }
  const doc = headersFile.split(/\n(?=\S)/).find((b) => b.startsWith("/.well-known/ii-app-metadata"));
  expect(doc).toMatch(/^\s+Content-Type: application\/json$/m);
});

test("the agent manifest lists only the assistant gateway, and only once it exists (#522)", () => {
  expect(architectureFor(undefined)).toBeNull();
  const m = architectureFor("aaaaa-bbbbb-ccccc-ddddd-cai");
  expect(m?.version).toBe("1.0.0");
  expect(m?.canisters.map((c) => [c.id, c.name])).toEqual([["aaaaa-bbbbb-ccccc-ddddd-cai", "assistant"]]);
  expect(m?.canisters[0].description).toMatch(/get_api_doc/);
  expect(() => architectureFor("not-a-canister")).toThrow(/canister id/);
  const block = headersFile.split(/\n(?=\S)/).find((b) => b.startsWith("/.well-known/ic-architecture"));
  expect(block).toMatch(/^\s+Content-Type: application\/json$/m);
  expect(block).toMatch(/^\s+Access-Control-Allow-Origin: \*$/m);
});
