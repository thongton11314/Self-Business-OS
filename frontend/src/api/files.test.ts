import { Principal } from "@icp-sdk/core/principal";
import { downloadFile, MAX_IMAGE_BYTES, sha256, shrinkImage, shrinkScale, uploadFile, type FilesApi } from "./files";

const okR = <T>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const FILES = Principal.fromText("aaaaa-aa");

test("the shrink scale lands a 4 MB photo near 200 KB and never upscales", () => {
  const s = shrinkScale(4_000_000, 4000, 3000);
  // Pixel count (and so JPEG bytes, roughly) goes down by s squared.
  expect(4_000_000 * s * s).toBeLessThan(600_000);
  expect(4000 * s).toBeLessThanOrEqual(2000);
  expect(shrinkScale(50_000, 800, 600)).toBe(1);
});

test("a 4 MB photo is stored at about 200 KB", async () => {
  const photo = new Blob([new Uint8Array(4_000_000)], { type: "image/png" });
  const sizes: number[] = [];
  const out = await shrinkImage(
    photo,
    async () => ({ image: {} as CanvasImageSource, width: 4000, height: 3000 }),
    () => {
      const c = {
        width: 0,
        height: 0,
        getContext: () => ({ drawImage: () => {} }),
        // A fake encoder: about 0.6 bytes a pixel at this quality.
        toBlob: (cb: (b: Blob | null) => void, _t: string, q: number) => {
          const n = Math.round(c.width * c.height * q * 0.7);
          sizes.push(n);
          cb(new Blob([new Uint8Array(n)], { type: "image/jpeg" }));
        },
      };
      return c;
    },
  );
  expect(out.size).toBeLessThanOrEqual(MAX_IMAGE_BYTES);
  expect(out.size).toBeGreaterThan(100_000);
  expect(out.size).toBeLessThan(260_000);
});

function fakeFiles(have: number[] = []) {
  const stored = new Map<number, Uint8Array>();
  const api: FilesApi = {
    begin_upload: vi.fn(async () => okR({ file_id: 9n, size: 0n, chunk_bytes: 4n, chunks: 3, have })),
    put_chunk: vi.fn(async (_id: bigint, i: number, b: Uint8Array) => {
      stored.set(i, b.slice());
      return okR(null);
    }),
    finish_upload: vi.fn(async () => okR(null)),
    open_download: vi.fn(async () => okR({ file_id: 9n, mime: "application/pdf", size: 10n, chunks: 3, sha256: new Uint8Array(), open_until_ns: 0n })),
    get_chunk: vi.fn(async (_id: bigint, i: number) => okR(stored.get(i)!)),
  } as unknown as FilesApi;
  return { api, stored };
}

test("uploads in chunks, skipping the ones the canister already has", async () => {
  const { api } = fakeFiles([1]);
  const org = {
    request_file_upload: vi.fn(async () => okR({ file_id: 9n, ticket: new Uint8Array(32), expires_at_ns: 1n, already_stored: false, files_canister: FILES, chunk_bytes: 4n })),
    request_file_download: vi.fn(),
  };
  const file = new File([new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10])], "bill.pdf", { type: "application/pdf" });
  const r = await uploadFile(org as never, () => api, file, 3n);
  expect(r).toEqual({ fileId: 9n, size: 10, alreadyStored: false });
  const req = org.request_file_upload.mock.calls[0] as unknown as [{ size: bigint; sha256: Uint8Array; mime: string }];
  expect(req[0].size).toBe(10n);
  expect(req[0].mime).toBe("application/pdf");
  expect(Array.from(req[0].sha256)).toEqual(Array.from(await sha256(new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]))));
  expect((api.put_chunk as ReturnType<typeof vi.fn>).mock.calls.map((c) => c[1])).toEqual([0, 2]);
  expect(api.finish_upload).toHaveBeenCalledWith(9n);
});

test("a file already stored isn't sent again", async () => {
  const { api } = fakeFiles();
  const org = { request_file_upload: async () => okR({ file_id: 4n, ticket: new Uint8Array(), expires_at_ns: 0n, already_stored: true, chunk_bytes: 4n }), request_file_download: vi.fn() };
  const r = await uploadFile(org as never, () => api, new File([new Uint8Array([1])], "a.pdf", { type: "application/pdf" }), 3n);
  expect(r.alreadyStored).toBe(true);
  expect(api.begin_upload).not.toHaveBeenCalled();
});

test("a damaged download is refused", async () => {
  const { api, stored } = fakeFiles();
  [0, 1, 2].forEach((i) => stored.set(i, new Uint8Array([i])));
  const org = { request_file_upload: vi.fn(), request_file_download: async () => okR({ file_id: 9n, ticket: new Uint8Array(32), expires_at_ns: 1n, already_stored: false, files_canister: FILES, chunk_bytes: 4n }) };
  await expect(downloadFile(org as never, () => api, 9n)).rejects.toThrow("damaged");
});
