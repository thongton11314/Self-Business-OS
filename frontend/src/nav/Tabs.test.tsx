import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, test } from "vitest";
import { Tabs } from "./Tabs";

function Harness() {
  const [tab, setTab] = useState<"a" | "b" | "c">("a");
  return (
    <Tabs
      tabs={[
        ["a", "Alpha"],
        ["b", "Beta"],
        ["c", "Gamma"],
      ]}
      value={tab}
      onChange={setTab}
      label="Sections"
    />
  );
}

test("tabs are a named tablist with one selected tab (#371)", () => {
  render(<Harness />);
  expect(screen.getByRole("tablist", { name: "Sections" })).toBeInTheDocument();
  expect(screen.getByRole("tab", { name: "Alpha" })).toHaveAttribute("aria-selected", "true");
  fireEvent.click(screen.getByRole("tab", { name: "Beta" }));
  expect(screen.getByRole("tab", { name: "Beta" })).toHaveAttribute("aria-selected", "true");
});

test("arrow keys, Home and End move between tabs and wrap", () => {
  render(<Harness />);
  const alpha = screen.getByRole("tab", { name: "Alpha" });
  fireEvent.keyDown(alpha, { key: "ArrowLeft" });
  expect(screen.getByRole("tab", { name: "Gamma" })).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("tab", { name: "Gamma" })).toHaveFocus();
  fireEvent.keyDown(screen.getByRole("tab", { name: "Gamma" }), { key: "ArrowRight" });
  expect(alpha).toHaveAttribute("aria-selected", "true");
  fireEvent.keyDown(alpha, { key: "End" });
  expect(screen.getByRole("tab", { name: "Gamma" })).toHaveAttribute("aria-selected", "true");
  fireEvent.keyDown(screen.getByRole("tab", { name: "Gamma" }), { key: "Home" });
  expect(alpha).toHaveAttribute("aria-selected", "true");
});

test("the tab row never wraps; it scrolls sideways instead (#511)", () => {
  render(<Harness />);
  const row = screen.getByRole("tablist", { name: "Sections" });
  expect(row.className).not.toContain("flex-wrap");
  expect(row.className).toContain("overflow-x-auto");
});
