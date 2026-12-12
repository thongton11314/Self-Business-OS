import { fireEvent, render, screen } from "@testing-library/react";
import { ThemeToggle } from "./ThemeToggle";

test("every theme switch shows the same state", () => {
  localStorage.clear();
  render(
    <>
      <ThemeToggle />
      <ThemeToggle />
    </>,
  );
  const [a, b] = screen.getAllByRole("button");
  const before = a.textContent;
  fireEvent.click(a);
  expect(a.textContent).not.toBe(before);
  expect(b.textContent).toBe(a.textContent);
  expect(document.documentElement.classList.contains("dark")).toBe(a.textContent === "Light");
  fireEvent.click(b);
  expect(a.textContent).toBe(before);
});
