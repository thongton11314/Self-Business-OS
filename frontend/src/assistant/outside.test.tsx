import { fireEvent, render, screen } from "@testing-library/react";
import { Principal } from "@icp-sdk/core/principal";
import { OutsideAssistantForm, CONNECTOR_URL } from "./OutsideAssistant";

const gateway = Principal.fromText("aaaaa-aa");

test("the owner turns outside assistants on; others only see the setting", () => {
  const onChange = vi.fn();
  const { rerender } = render(<OutsideAssistantForm status={{ enabled: false, can_change: true }} saving={false} onChange={onChange} />);
  const box = screen.getByRole("checkbox");
  expect(box).not.toBeChecked();
  fireEvent.click(box);
  expect(onChange).toHaveBeenCalledWith(true);
  rerender(<OutsideAssistantForm status={{ enabled: false, can_change: false }} saving={false} onChange={onChange} />);
  expect(screen.getByRole("checkbox")).toBeDisabled();
  expect(screen.getByText(/Only the owner/)).toBeInTheDocument();
});

test("once on, it says how to connect, or that the gateway isn't set up yet", () => {
  const { rerender } = render(<OutsideAssistantForm status={{ enabled: true, can_change: true, gateway }} saving={false} onChange={() => {}} />);
  expect(screen.getByTestId("outside-how")).toHaveTextContent(CONNECTOR_URL);
  rerender(<OutsideAssistantForm status={{ enabled: true, can_change: true }} saving={false} onChange={() => {}} />);
  expect(screen.getByTestId("outside-how")).toHaveTextContent(/isn't set up/);
});
