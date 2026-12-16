import { fireEvent, render, screen } from "@testing-library/react";
import { Button, FileDrop, Select } from "./controls";

test("a dropdown has its label above it and is named by it", () => {
  render(
    <Select label="Bank account" defaultValue="1">
      <option value="1">Operating</option>
    </Select>,
  );
  const select = screen.getByRole("combobox", { name: "Bank account" });
  expect(select.className).toContain("min-h-10");
  expect(select.className).toContain("pointer-coarse:min-h-11");
});

test("a button disabled for a reason says why beside it", () => {
  render(<Button disabledReason="Enter the ending balance to reconcile">Reconcile</Button>);
  const button = screen.getByRole("button", { name: "Reconcile" });
  expect(button).toBeDisabled();
  expect(button).toHaveAccessibleDescription("Enter the ending balance to reconcile");
});

test("a file dropped on the zone is taken, and its name shows", () => {
  const onFile = vi.fn();
  const { rerender } = render(<FileDrop label="Statement file" hint="PDF or photo" onFile={onFile} />);
  const zone = screen.getByRole("button", { name: "Statement file" });
  const file = new File(["%PDF"], "november.pdf", { type: "application/pdf" });
  fireEvent.drop(zone, { dataTransfer: { files: [file] } });
  expect(onFile).toHaveBeenCalledWith(file);
  rerender(<FileDrop label="Statement file" onFile={onFile} fileName="november.pdf" />);
  expect(screen.getByText("november.pdf")).toBeInTheDocument();
});
