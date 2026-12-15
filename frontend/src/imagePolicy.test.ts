// Images the app shows from stored files (#424): the site's Content-Security-Policy
// allows `data:` images and not `blob:` ones, so pictures and receipt photos are shown
// as data: addresses. If this policy changes, revisit blobToDataUrl in api/files.ts.
import headersFile from "../public/_headers?raw";
import { blobToDataUrl } from "./api/files";

function imgSrc(): string[] {
  const csp = headersFile.split("\n").find((l) => l.trim().startsWith("Content-Security-Policy:"))!;
  const directive = csp.split(";").find((d) => d.trim().startsWith("img-src"))!;
  return directive.trim().split(/\s+/).slice(1);
}

test("the policy lets the app show data: images", () => {
  expect(imgSrc()).toContain("data:");
});

test("stored images become data: addresses", async () => {
  const url = await blobToDataUrl(new Blob([new Uint8Array([1, 2, 3])], { type: "image/jpeg" }));
  expect(url).toBe("data:image/jpeg;base64,AQID");
});

test("no screen shows a stored image through a blob: address the policy blocks", () => {
  const sources = import.meta.glob(["./**/*.tsx", "!./**/*.test.tsx"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;
  const offenders = Object.entries(sources)
    .filter(([, text]) => /createObjectURL\(await downloadFile/.test(text))
    .map(([path]) => path);
  expect(offenders).toEqual([]);
});
