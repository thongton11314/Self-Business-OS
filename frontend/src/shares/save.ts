// Saving a downloaded file in the browser.
import { downloadFile, type FilesApi } from "../api/files";
import type { Api } from "../api/organization";

/** Hands a Blob to the browser as a download. */
export function saveBlob(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** Downloads a file the signed-in person may read and saves it. */
type Org = Parameters<typeof downloadFile>[0];

export async function saveFile(api: Pick<Api, "request_file_download">, files: (id: string) => FilesApi, fileId: bigint, name: string) {
  saveBlob(await downloadFile(api as Org, files, fileId), name);
}

/** Downloads one file of a share link and saves it (the attempt is logged). */
export async function saveSharedFile(
  api: Pick<Api, "download_shared_file">,
  files: (id: string) => FilesApi,
  code: string,
  fileId: bigint,
  name: string,
) {
  const viaLink = { request_file_download: (id: bigint) => api.download_shared_file(code, id) };
  saveBlob(await downloadFile(viaLink as unknown as Org, files, fileId), name);
}

/** "1.2 MB". */
export function sizeText(bytes: bigint): string {
  const n = Number(bytes);
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}
