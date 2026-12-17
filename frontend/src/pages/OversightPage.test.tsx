import { fireEvent, render, screen, within } from "@testing-library/react";
import { OversightPage } from "./OversightPage";

vi.mock("../nav/Crumbs", () => ({ Crumbs: () => <nav>Insights ›</nav> }));
vi.mock("./Directives", () => ({ Directives: () => <p>directives list</p> }));
vi.mock("./Reviews", () => ({ Reviews: () => <p>reviews list</p> }));

afterEach(() => window.history.replaceState(null, "", "/"));

test("Directives and reviews opens on Directives, with only those two tabs under the title (#703)", () => {
  window.history.replaceState(null, "", "/oversight");
  const { container } = render(<OversightPage />);
  expect(screen.getByRole("heading", { level: 1, name: "Directives and reviews" })).toBeInTheDocument();
  const bar = screen.getByRole("tablist", { name: "Directives and reviews" });
  expect(
    within(bar)
      .getAllByRole("tab")
      .map((x) => x.textContent),
  ).toEqual(["Directives", "Reviews"]);
  expect(screen.getByText("directives list")).toBeInTheDocument();
  expect(screen.queryByText(/Compare/)).toBeNull();
  // The tab bar is its own row under the title, not beside it on the right.
  const heading = screen.getByRole("heading", { level: 1 });
  expect(heading.parentElement!.contains(bar)).toBe(false);
  expect(heading.compareDocumentPosition(bar) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(container.querySelector(".justify-between")).toBeNull();
  fireEvent.click(within(bar).getByRole("tab", { name: "Reviews" }));
  expect(screen.getByText("reviews list")).toBeInTheDocument();
});

test("an old Compare link opens Directives", () => {
  window.history.replaceState(null, "", "/oversight?tab=compare");
  render(<OversightPage />);
  expect(screen.getByRole("tab", { name: "Directives" })).toHaveAttribute("aria-selected", "true");
});
