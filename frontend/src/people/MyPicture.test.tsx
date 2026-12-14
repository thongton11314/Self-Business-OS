import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider } from "../auth/auth";
import { JoinBanner } from "../shell/Shell";
import { JoinDirectory, PictureCard } from "./MyPicture";

vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <a href="/me">{children}</a> }));

function wrap(ui: ReactNode) {
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <AuthValueProvider value={{} as never}>{ui}</AuthValueProvider>
    </QueryClientProvider>,
  );
}

test("someone not in the directory adds their name and phone", async () => {
  const onJoin = vi.fn(async () => {});
  wrap(<JoinDirectory onJoin={onJoin} />);
  expect(screen.getByRole("button", { name: "Add me to the directory" })).toBeDisabled();
  fireEvent.change(screen.getByLabelText("Name people see"), { target: { value: " Thong " } });
  fireEvent.change(screen.getByLabelText("Work phone"), { target: { value: "555 0100" } });
  fireEvent.click(screen.getByRole("button", { name: "Add me to the directory" }));
  await waitFor(() => expect(onJoin).toHaveBeenCalledWith("Thong", "555 0100"));
});

test("without a picture, initials show and Remove is hidden", async () => {
  const onUpload = vi.fn(async () => {});
  wrap(<PictureCard name="Thong Ton" onUpload={onUpload} onRemove={async () => {}} />);
  expect(screen.getByText("TT")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Remove" })).not.toBeInTheDocument();
  const file = new File(["x"], "me.heic", { type: "image/heic" });
  fireEvent.change(screen.getByLabelText("Profile picture", { selector: "input" }), { target: { files: [file] } });
  await waitFor(() => expect(onUpload).toHaveBeenCalledWith(file));
});

test("a picture can be removed, and a failed upload says why", async () => {
  const onRemove = vi.fn(async () => {});
  const { PictureError } = await import("./picture");
  wrap(<PictureCard name="Ann" fileId={4n} onUpload={async () => Promise.reject(new PictureError("unreadable"))} onRemove={onRemove} />);
  fireEvent.click(screen.getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(onRemove).toHaveBeenCalled());
  fireEvent.change(screen.getByLabelText("Profile picture", { selector: "input" }), { target: { files: [new File(["x"], "a.png")] } });
  expect(await screen.findByRole("alert")).toHaveTextContent("couldn't be opened");
});

test("the banner asks people with no directory record who they are", () => {
  wrap(<JoinBanner />);
  expect(screen.getByRole("status")).toHaveTextContent("Your team can't see who you are yet.");
  expect(screen.getByRole("link")).toHaveTextContent("Tell your team who you are");
});
