import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider } from "../auth/auth";
import { JoinBanner, JoinStep, mustJoin } from "../shell/Shell";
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
  expect(await screen.findByRole("status")).toHaveTextContent("Picture saved.");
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

test("everyone with access and no directory record adds themselves before the app opens (0100)", async () => {
  expect(mustJoin({ person: undefined }, false)).toBe(true);
  expect(mustJoin({ person: { id: 1n } }, false)).toBe(false);
  // Frozen: nothing can be saved, so they get the banner and carry on.
  expect(mustJoin({ person: undefined }, true)).toBe(false);
  // Profile not loaded yet: don't block.
  expect(mustJoin(undefined, false)).toBe(false);
  const join_directory = vi.fn(async () => ({ __kind__: "Ok", Ok: 7n }));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AuthValueProvider value={{ api: { join_directory }, principal: "p" } as never}>
        <JoinStep />
      </AuthValueProvider>
    </QueryClientProvider>,
  );
  fireEvent.change(screen.getByLabelText("Name people see"), { target: { value: "Thanh" } });
  fireEvent.click(screen.getByRole("button", { name: "Add me to the directory" }));
  await waitFor(() => expect(join_directory).toHaveBeenCalledWith("Thanh", null));
});

test("the banner asks people with no directory record who they are", () => {
  wrap(<JoinBanner />);
  expect(screen.getByRole("note")).toHaveTextContent("Your team can't see who you are yet.");
  expect(screen.getByRole("link")).toHaveTextContent("Tell your team who you are");
});

test("the picture shows as a data: address the site's policy allows, and initials if it can't be shown (#424)", async () => {
  vi.resetModules();
  vi.doMock("../api/files", async (orig) => ({ ...(await orig<typeof import("../api/files")>()), downloadFile: async () => new Blob([new Uint8Array([0xff, 0xd8, 0xff])], { type: "image/jpeg" }) }));
  const { Avatar } = await import("./Avatar");
  const { AuthValueProvider: Provider } = await import("../auth/auth");
  const { container } = render(
    <QueryClientProvider client={new QueryClient()}>
      <Provider value={{ api: {}, files: () => ({}) } as never}>
        <Avatar name="Thong Ton" fileId={7n} />
      </Provider>
    </QueryClientProvider>,
  );
  await waitFor(() => expect(container.querySelector("img")?.getAttribute("src")).toMatch(/^data:image\/jpeg;base64,/));
  fireEvent.error(container.querySelector("img")!);
  expect(await screen.findByText("TT")).toBeInTheDocument();
  vi.doUnmock("../api/files");
});
