import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { pickTab, recordFromAddress, tabFromAddress, tabSlug, useSluggedTabParam, useTabParam, withTab } from "./tabs";

afterEach(() => window.history.replaceState(null, "", "/"));

test("the asked-for tab shows only when it is visible", () => {
  expect(pickTab("reconcile", ["inbox", "reconcile"], "inbox")).toBe("reconcile");
  expect(pickTab("reconcile", ["inbox"], "inbox")).toBe("inbox");
  expect(pickTab("nonsense", ["inbox"], "inbox")).toBe("inbox");
  expect(pickTab(null, ["inbox"], "inbox")).toBe("inbox");
});

test("setting a tab keeps the other parameters", () => {
  expect(withTab("?company=3&tab=inbox", "rules")).toBe("?company=3&tab=rules");
  expect(withTab("", "rules")).toBe("?tab=rules");
  expect(tabFromAddress("?tab=feeds")).toBe("feeds");
});

test("labels become address slugs", () => {
  expect(tabSlug("General ledger")).toBe("general-ledger");
  expect(tabSlug("Programs and ROI")).toBe("programs-and-roi");
});

test("record ids are read only when they are whole numbers", () => {
  expect(recordFromAddress("bill", "?tab=bills&bill=7")).toBe(7n);
  expect(recordFromAddress("bill", "?bill=7x")).toBeUndefined();
  expect(recordFromAddress("bill", "")).toBeUndefined();
});

test("the hook reads the address and writes the tab back to it", () => {
  window.history.replaceState(null, "", "/bank?tab=rules");
  const { result } = renderHook(() => useTabParam(["inbox", "rules"] as const, "inbox"));
  expect(result.current[0]).toBe("rules");
  act(() => result.current[1]("inbox"));
  expect(result.current[0]).toBe("inbox");
  expect(window.location.search).toBe("?tab=inbox");
});

test("a tab the person can't see falls back to the default", () => {
  window.history.replaceState(null, "", "/bank?tab=reconcile");
  const { result } = renderHook(() => useTabParam(["inbox"] as const, "inbox"));
  expect(result.current[0]).toBe("inbox");
});

test("labelled tabs use slugs in the address", () => {
  window.history.replaceState(null, "", "/books?tab=general-ledger");
  const tabs = ["Journals", "General ledger"] as const;
  const { result } = renderHook(() => useSluggedTabParam(tabs, "Journals"));
  expect(result.current[0]).toBe("General ledger");
  act(() => result.current[1]("Journals"));
  expect(window.location.search).toBe("?tab=journals");
});
