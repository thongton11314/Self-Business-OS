// A person's face (#389): their profile picture, or their initials when they
// have none or it can't be opened. The canister lets only people who can see
// the person open the picture, so the browser never asks for one it can't have.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { blobToDataUrl, downloadFile } from "../api/files";
import { useAuth } from "../auth/auth";
import { initials } from "./picture";

const SIZES = { sm: "h-6 w-6 text-[10px]", md: "h-8 w-8 text-xs", lg: "h-20 w-20 text-2xl" } as const;

/** A `data:` address for a stored picture (#424); kept for the session, never saved to the device. */
export function usePicture(fileId?: bigint): string | undefined {
  const { api, files } = useAuth();
  const q = useQuery({
    queryKey: ["picture", fileId?.toString()],
    enabled: fileId !== undefined && !!api && !!files,
    retry: false,
    staleTime: Infinity,
    queryFn: async () => blobToDataUrl(await downloadFile(api!, files!, fileId!)),
  });
  return q.data;
}

export function Avatar({ name, fileId, size = "md" }: { name: string; fileId?: bigint; size?: keyof typeof SIZES }) {
  const url = usePicture(fileId);
  const [broken, setBroken] = useState<string>();
  const box = `inline-flex shrink-0 items-center justify-center overflow-hidden rounded-full bg-teal-100 font-semibold text-teal-800 dark:bg-teal-900 dark:text-teal-100 ${SIZES[size]}`;
  return url && broken !== url ? (
    <img src={url} alt="" className={`${box} object-cover`} onError={() => setBroken(url)} />
  ) : (
    <span aria-hidden="true" className={box}>
      {initials(name)}
    </span>
  );
}
