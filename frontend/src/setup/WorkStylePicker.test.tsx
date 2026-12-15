import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import { WorkStyleKey } from "../bindings/organization/organization";
import { WorkStylePicker } from "./WorkStylePicker";

test("switching a remote business back to places says remote jobs stay remote", async () => {
  const onSave = vi.fn(async () => undefined);
  render(<WorkStylePicker current={WorkStyleKey.Remote} remoteJobs={3} onSave={onSave} />);
  expect(screen.queryByText(/keep it \(3 now\)/)).toBeNull();
  fireEvent.click(screen.getAllByRole("radio")[0]);
  expect(screen.getByText(/keep it \(3 now\)/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(onSave).toHaveBeenCalledWith(WorkStyleKey.Places));
  expect(await screen.findByText("Saved")).toBeInTheDocument();
});
