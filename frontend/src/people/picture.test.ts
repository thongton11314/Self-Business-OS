import { centerSquare, initials, MAX_PICTURE_BYTES, PictureError, squarePicture, TARGET_PICTURE_BYTES } from "./picture";

function fakeCanvas(sizes: number[], drawn: unknown[][]) {
  return () => ({
    width: 0,
    height: 0,
    getContext: () => ({ drawImage: (...a: unknown[]) => drawn.push(a) }),
    toBlob(cb: (b: Blob | null) => void) {
      cb(new Blob([new Uint8Array(sizes.shift() ?? 1)], { type: "image/jpeg" }));
    },
  });
}
const load = (width: number, height: number) => async () => ({ image: {} as CanvasImageSource, width, height });

test("the middle square of a photo is kept", () => {
  expect(centerSquare(4000, 3000)).toEqual([500, 0, 3000]);
  expect(centerSquare(300, 500)).toEqual([0, 100, 300]);
});

test("a picture is cropped square at 256 px and shrunk to about 50 KB", async () => {
  const drawn: unknown[][] = [];
  const out = await squarePicture(new Blob([new Uint8Array(3_000_000)]), load(4000, 3000), fakeCanvas([200_000, 90_000, 40_000], drawn));
  expect(out.size).toBeLessThanOrEqual(TARGET_PICTURE_BYTES);
  expect(drawn).toHaveLength(3);
  expect(drawn[0]).toEqual([{}, 500, 0, 3000, 3000, 0, 0, 256, 256]);
});

test("a picture that won't open or won't shrink is refused with a reason", async () => {
  await expect(squarePicture(new Blob(["x"]), async () => Promise.reject(new Error("HEIC")))).rejects.toThrow(PictureError);
  await expect(squarePicture(new Blob(["x"]), load(100, 100), fakeCanvas(Array(6).fill(MAX_PICTURE_BYTES + 1), []))).rejects.toThrow("too big");
});

test("initials stand in for a picture", () => {
  expect(initials("Thong Ton")).toBe("TT");
  expect(initials("  ann  ")).toBe("A");
  expect(initials("Nguyễn Văn Đức")).toBe("NĐ");
  expect(initials("")).toBe("?");
});
