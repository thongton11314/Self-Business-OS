// Backups (#73; design doc "Admin portal"; decisions 0002 #6 and 0017 #3). The
// canister encrypts the database to the owner's age public key, 1 MiB at a time
// as this page downloads it, so the plaintext never leaves the canister and only
// the owner's private key opens the file (`age -d -i key.txt file.age`).
// Snapshots before every deploy are taken by the release pipeline, not here.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ok, type Api } from "../api/organization";
import type { ExportStarted } from "../bindings/organization/organization";
import { bytes } from "./OperationsPage";
import { dateLocale, useT } from "../i18n";

const card = "rounded-lg border border-slate-200 p-4 dark:border-slate-800";
const input = "rounded border border-slate-300 px-2 py-1 dark:border-slate-700 dark:bg-slate-900";
const button = "rounded border border-slate-300 px-3 py-1 text-sm dark:border-slate-700";

type BackupsApi = Pick<Api, "backups" | "set_export_key" | "start_export" | "export_chunk" | "finish_export">;

/** Downloads every chunk (each retried up to 3 times), returning the file's parts in order. */
export async function downloadExport(api: Pick<Api, "export_chunk">, s: ExportStarted, onProgress: (done: number) => void): Promise<Uint8Array[]> {
  const parts: Uint8Array[] = [s.header];
  for (let i = 0; i < s.run.chunks; i++) {
    for (let attempt = 1; ; attempt++) {
      try {
        parts.push(ok(await api.export_chunk(s.run.id, i)));
        break;
      } catch (e) {
        if (attempt >= 3) throw e;
      }
    }
    onProgress(i + 1);
  }
  return parts;
}

export function when(ns: bigint): string {
  return new Date(Number(ns / 1_000_000n)).toLocaleString(dateLocale(), { dateStyle: "medium", timeStyle: "short" });
}

export function Backups({ api, isOwner }: { api: BackupsApi; isOwner: boolean }) {
  const qc = useQueryClient();
  const status = useQuery({ queryKey: ["backups"], queryFn: async () => ok(await api.backups()), retry: false });
  const [key, setKey] = useState("");
  const [progress, setProgress] = useState<string>();
  const { t } = useT();
  const setRecipient = useMutation({
    mutationFn: async () => ok(await api.set_export_key(key.trim())),
    onSuccess: () => {
      setKey("");
      void qc.invalidateQueries({ queryKey: ["backups"] });
    },
  });
  const exportNow = useMutation({
    mutationFn: async () => {
      setProgress(t("backup.copying"));
      const s = ok(await api.start_export());
      try {
        const parts = await downloadExport(api, s, (n) => setProgress(t("backup.downloading", { n, total: s.run.chunks })));
        const url = URL.createObjectURL(new Blob(parts as BlobPart[], { type: "application/octet-stream" }));
        const a = document.createElement("a");
        a.href = url;
        a.download = `business-os-${new Date().toISOString().slice(0, 10)}.db.age`;
        a.click();
        URL.revokeObjectURL(url);
      } finally {
        await api.finish_export(s.run.id);
      }
      return s;
    },
    onSuccess: (s) => setProgress(t("backup.saved", { size: bytes(s.run.file_bytes) })),
    onError: () => setProgress(undefined),
    onSettled: () => void qc.invalidateQueries({ queryKey: ["backups"] }),
  });
  if (!status.data) return null;
  const { recipient, runs, recipient_active_from_ns: activeFrom } = status.data;
  const waiting = activeFrom !== undefined && Number(activeFrom / 1_000_000n) > Date.now();
  const last = runs.find((r) => r.finished_at_ns !== undefined);
  return (
    <section aria-labelledby="backups" className={card}>
      <h2 id="backups" className="text-lg font-semibold">
        {t("backup.title")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("backup.help")}</p>
      <p className="mt-2 text-sm">
        {last
          ? last.by_name
            ? t("backup.lastBy", { when: when(last.started_at_ns), name: last.by_name, size: bytes(last.file_bytes) })
            : t("backup.last", { when: when(last.started_at_ns), size: bytes(last.file_bytes) })
          : t("backup.none")}
      </p>
      {recipient ? (
        <>
          <p className="mt-1 break-all text-xs text-slate-500">{t("backup.encryptedTo", { key: recipient })}</p>
          {waiting && <p className="mt-1 text-sm text-amber-800 dark:text-amber-300">{t("backup.keyChanged", { when: when(activeFrom) })}</p>}
        </>
      ) : (
        <p className="mt-1 text-sm text-amber-800 dark:text-amber-300">{isOwner ? t("backup.addKey") : t("backup.noKey")}</p>
      )}
      {isOwner && (
        <div className="mt-3 flex flex-wrap gap-2">
          <input aria-label={t("backup.keyLabel")} className={`${input} flex-1 font-mono text-xs`} placeholder="age1…" value={key} onChange={(e) => setKey(e.target.value)} />
          <button type="button" className={button} disabled={!key.trim().startsWith("age1") || setRecipient.isPending} onClick={() => setRecipient.mutate()}>
            {recipient ? t("backup.replace") : t("backup.saveKey")}
          </button>
        </div>
      )}
      {setRecipient.isError && <p className="mt-2 text-sm text-red-700">{setRecipient.error.message}</p>}
      {recipient && (
        <div className="mt-3 flex items-center gap-3">
          <button type="button" className={button} disabled={exportNow.isPending || waiting} onClick={() => exportNow.mutate()}>
            {t("backup.download")}
          </button>
          {progress && <p className="text-sm text-slate-500">{progress}</p>}
        </div>
      )}
      {exportNow.isError && <p className="mt-2 text-sm text-red-700">{t("backup.failed", { error: exportNow.error.message })}</p>}
    </section>
  );
}
