import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach } from "vitest";
import { RowActions } from "./RowActions";

const real = window.matchMedia;
afterEach(() => {
  window.matchMedia = real;
});
function phone(on: boolean) {
  window.matchMedia = ((q: string) => ({ matches: on && q.includes("max-width: 639px"), addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia;
}

test("two or more row actions fold into one ⋯ menu on a desktop too (#577); one stays a button", () => {
  phone(false);
  const { container, rerender } = render(
    <RowActions>
      <button>Record payment</button>
      <button>Comments</button>
    </RowActions>,
  );
  expect(screen.getByLabelText("More actions").className).toContain("h-8");
  expect(container.querySelector("details")).not.toBeNull();
  rerender(
    <RowActions>
      <button>Record payment</button>
    </RowActions>,
  );
  expect(screen.getByRole("button", { name: "Record payment" })).toBeVisible();
  expect(screen.queryByText("⋯")).not.toBeInTheDocument();
});

test("on a phone they fold into one More actions menu that closes after a choice (#507)", () => {
  phone(true);
  const pay = vi.fn();
  const { container } = render(
    <RowActions>
      <button onClick={pay}>Record payment</button>
      <button>Comments</button>
    </RowActions>,
  );
  const details = container.querySelector("details")!;
  const summary = screen.getByLabelText("More actions");
  expect(summary.className).toContain("h-11");
  fireEvent.click(summary);
  details.open = true;
  fireEvent.click(screen.getByRole("button", { name: "Record payment" }));
  expect(pay).toHaveBeenCalled();
  expect(details.open).toBe(false);
});

test("no buttons, no menu", () => {
  phone(true);
  const { container } = render(<RowActions>{false}</RowActions>);
  expect(container).toBeEmptyDOMElement();
});
