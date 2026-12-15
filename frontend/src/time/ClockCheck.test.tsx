// Clock-in check (#444, board 56): Face ID set up once per phone, or a photo; a
// missed check never blocks the clock-in.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { AuthValueProvider, type Auth } from "../auth/auth";
import { ClockCheckKind, ClockCheckMode } from "../bindings/organization/enums";
import type { MyTimeView } from "../bindings/organization/organization";
import { CheckBadge, uncheckedCount } from "./CheckBadge";
import { ClockCheckSettings } from "./ClockCheckSettings";
import { ClockInButtons } from "./ClockInButtons";
import { keysOnThisPhone, toBase64 } from "./clockCheck";

const ME = "aaaaa-aa";
const KEY = new Uint8Array([1, 2, 3, 4]);

function wrap(api: Record<string, unknown> = {}) {
  const value = { state: "signed-in", principal: ME, api, signIn: async () => {}, signOut: async () => {} } as unknown as Auth;
  return ({ children }: { children: ReactNode }) => <AuthValueProvider value={value}>{children}</AuthValueProvider>;
}

const my = (check: ClockCheckMode, passkeys: Uint8Array[] = []): MyTimeView => ({
  in_directory: true,
  places: [{ job_id: 5n, place_id: 3n, tag_required: false, check }],
  passkeys,
  recent: [],
});

function buttons(m: MyTimeView, api: Record<string, unknown> = {}) {
  const clockIn = vi.fn(async () => undefined);
  const run = async (f: () => Promise<unknown>) => f();
  render(<ClockInButtons my={m} placeName={() => "Austin"} clockIn={clockIn} busy={false} run={run} big="big" />, { wrapper: wrap(api) });
  return clockIn;
}

beforeEach(() => localStorage.clear());

test("a place that doesn't check clocks in with one tap, as before", async () => {
  const clockIn = buttons(my(ClockCheckMode.Off));
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  await waitFor(() => expect(clockIn).toHaveBeenCalledWith(5n));
});

test("first time at a Face ID place: set it up once, or clock in without it", async () => {
  const clockIn = buttons(my(ClockCheckMode.FaceId));
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  expect(await screen.findByRole("heading", { name: "One quick step before you clock in" })).toBeInTheDocument();
  expect(screen.getByText(/Your face stays on your phone/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Not now, clock in without it" }));
  await waitFor(() => expect(clockIn).toHaveBeenCalledWith(5n, { __kind__: "Skipped", Skipped: "skipped setting up Face ID" }));
});

test("a phone without Face ID or a screen lock says so and still clocks in", async () => {
  const clockIn = buttons(my(ClockCheckMode.FaceId));
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  expect(await screen.findByText(/can't use Face ID or a fingerprint here/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  await waitFor(() => expect(clockIn).toHaveBeenCalledWith(5n, { __kind__: "Skipped", Skipped: "no Face ID or screen lock on this phone" }));
});

test("with Face ID set up on this phone, the clock-in carries the phone's signed answer", async () => {
  localStorage.setItem("bos.clockFaceId", JSON.stringify({ [ME]: [toBase64(KEY)] }));
  const assertion = {
    rawId: KEY.buffer,
    response: { authenticatorData: new Uint8Array([9]).buffer, clientDataJSON: new Uint8Array([7]).buffer, signature: new Uint8Array([8]).buffer },
  };
  const get = vi.fn(async () => assertion);
  Object.defineProperty(navigator, "credentials", { value: { get }, configurable: true });
  const challenge = vi.fn(async () => ({ __kind__: "Ok", Ok: new Uint8Array(32) }));
  const clockIn = buttons(my(ClockCheckMode.FaceId, [KEY]), { clock_check_challenge: challenge });
  expect(screen.getByText(/confirm with Face ID or your fingerprint/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  await waitFor(() => expect(clockIn).toHaveBeenCalled());
  expect(challenge).toHaveBeenCalledWith(false);
  const [, proof] = clockIn.mock.calls[0] as unknown as [bigint, { __kind__: string; FaceId: { credential_id: Uint8Array; signature: Uint8Array } }];
  expect(proof.__kind__).toBe("FaceId");
  expect([...proof.FaceId.credential_id]).toEqual([...KEY]);
  expect([...proof.FaceId.signature]).toEqual([8]);
});

test("if Face ID fails, try again or clock in without it", async () => {
  localStorage.setItem("bos.clockFaceId", JSON.stringify({ [ME]: [toBase64(KEY)] }));
  Object.defineProperty(navigator, "credentials", { value: { get: vi.fn(async () => Promise.reject(new Error("NotAllowedError"))) }, configurable: true });
  const clockIn = buttons(my(ClockCheckMode.FaceId, [KEY]), { clock_check_challenge: async () => ({ __kind__: "Ok", Ok: new Uint8Array(32) }) });
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Face ID didn't work");
  fireEvent.click(screen.getByRole("button", { name: "Clock in without it" }));
  await waitFor(() => expect(clockIn).toHaveBeenCalledWith(5n, { __kind__: "Skipped", Skipped: "Face ID didn't work" }));
});

test("a photo place takes a front-camera photo, or clocks in without one", async () => {
  const clockIn = buttons(my(ClockCheckMode.Photo));
  expect(screen.getByText(/deleted after 30 days/)).toBeInTheDocument();
  const input = screen.getByLabelText("Clock-in photo") as HTMLInputElement;
  expect(input).toHaveAttribute("capture", "user");
  fireEvent.click(screen.getByRole("button", { name: "Clock in" }));
  const jpeg = new File([new Uint8Array([0xff, 0xd8, 0xff, 1])], "me.jpg", { type: "image/jpeg" });
  fireEvent.change(input, { target: { files: [jpeg] } });
  await waitFor(() => expect(clockIn).toHaveBeenCalled());
  const [job, proof] = clockIn.mock.calls[0] as unknown as [bigint, { __kind__: string; Photo: Uint8Array }];
  expect(job).toBe(5n);
  expect(proof.__kind__).toBe("Photo");
  expect([...proof.Photo]).toEqual([0xff, 0xd8, 0xff, 1]);
  fireEvent.click(screen.getByRole("button", { name: "Camera not working? Clock in without it" }));
  await waitFor(() => expect(clockIn).toHaveBeenCalledWith(5n, { __kind__: "Skipped", Skipped: "camera not working" }));
});

test("only this phone's keys that the canister still knows are used", () => {
  localStorage.setItem("bos.clockFaceId", JSON.stringify({ [ME]: [toBase64(KEY)], other: [toBase64(new Uint8Array([5]))] }));
  expect(keysOnThisPhone(ME, [KEY, new Uint8Array([5])])).toEqual([KEY]);
  expect(keysOnThisPhone("someone-else", [KEY])).toEqual([]);
  expect(keysOnThisPhone(ME, [])).toEqual([]);
});

test("managers see how each clock-in was checked, and open a photo", async () => {
  const photo = vi.fn(async () => ({ __kind__: "Ok", Ok: new Uint8Array([0xff, 0xd8]) }));
  const { container } = render(
    <>
      <CheckBadge entryId={1n} check={ClockCheckKind.NotAsked} newDevice={false} hasPhoto={false} />
      <CheckBadge entryId={2n} check={ClockCheckKind.FaceId} newDevice hasPhoto={false} />
      <CheckBadge entryId={3n} check={ClockCheckKind.NotChecked} newDevice={false} reason="skipped setting up Face ID" hasPhoto={false} />
      <CheckBadge entryId={4n} check={ClockCheckKind.Photo} newDevice={false} hasPhoto />
    </>,
    { wrapper: wrap({ clock_photo: photo }) },
  );
  expect(container.textContent).toContain("✓ Face ID");
  expect(screen.getByText("new phone")).toBeInTheDocument();
  expect(screen.getByText("! Not checked: skipped setting up Face ID")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "✓ Photo" }));
  expect(await screen.findByRole("img", { name: "Clock-in photo" })).toHaveAttribute("src", expect.stringMatching(/^data:image\/jpeg;base64,/));
  expect(photo).toHaveBeenCalledWith(4n);
  expect(uncheckedCount([{ check: ClockCheckKind.NotChecked }, { check: ClockCheckKind.FaceId }])).toBe(1);
});

test("the owner picks the check for each place", async () => {
  const onSet = vi.fn(async () => undefined);
  const nodes = [
    { id: 1n, kind: "Organization", name: "Org", time_zone: "UTC", archived: false },
    { id: 3n, kind: "Location", name: "Austin", parent_id: 1n, time_zone: "UTC", archived: false },
  ] as never;
  render(<ClockCheckSettings settings={[{ place_id: 3n, mode: ClockCheckMode.Photo }]} nodes={nodes} onSet={onSet} />);
  const select = screen.getByRole("combobox", { name: /Austin/ }) as HTMLSelectElement;
  expect(select.value).toBe(ClockCheckMode.Photo);
  fireEvent.change(select, { target: { value: ClockCheckMode.FaceId } });
  expect(onSet).toHaveBeenCalledWith(3n, ClockCheckMode.FaceId);
  expect(screen.getByText(/No face matching/)).toBeInTheDocument();
});
