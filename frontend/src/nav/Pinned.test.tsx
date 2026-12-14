import { fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { RoleKey } from "../bindings/organization/enums";
import { PinButton, PinnedAndRecent } from "./Pinned";

vi.mock("@tanstack/react-router", () => ({ Link: ({ to, children }: { to: string; children: ReactNode }) => <a href={to}>{children}</a> }));

test("Home shows pinned first, then recent, only screens still open to the person", () => {
  render(
    <PinnedAndRecent
      roles={[RoleKey.Accountant]}
      pins={[
        { path: "/bank?tab=inbox", title: "Bank · Inbox" },
        { path: "/admin/audit", title: "Audit trail" },
      ]}
      recent={[
        { path: "/bank?tab=inbox", title: "Bank · Inbox" },
        { path: "/books", title: "Books" },
      ]}
    />,
  );
  const pinned = screen.getByRole("region", { name: "Pinned" });
  expect(pinned).toHaveTextContent("Bank · Inbox");
  expect(pinned).not.toHaveTextContent("Audit trail");
  const recent = screen.getByRole("region", { name: "Recent" });
  expect(recent).toHaveTextContent("Books");
  expect(recent).not.toHaveTextContent("Bank");
  expect(screen.getByRole("link", { name: "Books" })).toHaveAttribute("href", "/books");
});

test("nothing pinned or recent shows nothing", () => {
  const { container } = render(<PinnedAndRecent roles={[RoleKey.Owner]} pins={[]} recent={[]} />);
  expect(container).toBeEmptyDOMElement();
});

test("the pin button pins and unpins this screen", () => {
  const onChange = vi.fn();
  const place = { path: "/bank", title: "Bank" };
  const { rerender } = render(<PinButton place={place} pins={[]} onChange={onChange} />);
  fireEvent.click(screen.getByRole("button", { name: "Pin Bank" }));
  expect(onChange).toHaveBeenCalledWith([place]);
  rerender(<PinButton place={place} pins={[place]} onChange={onChange} />);
  expect(screen.getByRole("button", { name: "Unpin Bank" })).toHaveAttribute("aria-pressed", "true");
  fireEvent.click(screen.getByRole("button", { name: "Unpin Bank" }));
  expect(onChange).toHaveBeenLastCalledWith([]);
});
