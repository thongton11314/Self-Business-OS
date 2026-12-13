// Files attached to a journal or an invoice (#80).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { FilesApi } from "../api/files";
import { ApiFailure, ok, type Api } from "../api/organization";
import type { RecordKind } from "../bindings/organization/organization";
import { button, input } from "../books/style";
import { saveFile, sizeText } from "./save";

type Props = {
  api: Api;
  files?: (id: string) => FilesApi;
  kind: RecordKind;
  recordId: bigint;
  entity: bigint;
  canEdit: boolean;
};

export function Attachments({ api, files, kind, recordId, entity, canEdit }: Props) {
  const qc = useQueryClient();
  const key = ["attachments", kind, String(recordId)];
  const list = useQuery({ queryKey: key, queryFn: async () => ok(await api.list_attachments(kind, recordId)) });
  const [picking, setPicking] = useState(false);
  const [pick, setPick] = useState("");
  const [error, setError] = useState<string>();
  const choices = useQuery({
    queryKey: ["company-files", String(entity)],
    enabled: picking,
    queryFn: async () => ok(await api.company_files(entity, null, 100)),
  });
  const run = useMutation({
    mutationFn: async (f: () => Promise<unknown>) => f(),
    onSuccess: () => {
      setError(undefined);
      qc.invalidateQueries({ queryKey: key });
    },
    onError: (e) => setError(e instanceof ApiFailure ? e.message : e instanceof Error ? e.message : "Something went wrong."),
  });
  const attached = new Set((list.data ?? []).map((a) => a.file.id));
  return (
    <div aria-label="Attachments" className="mt-3 text-sm print:hidden">
      <p className="font-medium">Attachments</p>
      <ul className="mt-1 space-y-1">
        {(list.data ?? []).map((a) => (
          <li key={String(a.id)} className="flex flex-wrap items-center gap-2">
            <span className="mr-auto">
              {a.file.name} <span className="text-slate-500">({sizeText(a.file.size)})</span>
            </span>
            {files && (
              <button className={button} onClick={() => run.mutate(() => saveFile(api, files, a.file.id, a.file.name))}>
                Download
              </button>
            )}
            {canEdit && (
              <button className={button} aria-label={`Remove ${a.file.name}`} onClick={() => run.mutate(async () => ok(await api.detach_file(a.id)))}>
                Remove
              </button>
            )}
          </li>
        ))}
        {list.data?.length === 0 && <li className="text-slate-500">None.</li>}
      </ul>
      {canEdit &&
        (picking ? (
          <div className="mt-2 flex flex-wrap items-center gap-2">
            <select aria-label="File to attach" className={input} value={pick} onChange={(e) => setPick(e.target.value)}>
              <option value="">Pick a file…</option>
              {(choices.data ?? [])
                .filter((f) => !attached.has(f.id))
                .map((f) => (
                  <option key={String(f.id)} value={String(f.id)}>
                    {f.name}
                  </option>
                ))}
            </select>
            <button
              className={button}
              disabled={!pick || run.isPending}
              onClick={() =>
                run.mutate(async () => {
                  ok(await api.attach_file(BigInt(pick), kind, recordId));
                  setPick("");
                  setPicking(false);
                })
              }
            >
              Attach
            </button>
            <button className={button} onClick={() => setPicking(false)}>
              Cancel
            </button>
          </div>
        ) : (
          <button className={`${button} mt-2`} onClick={() => setPicking(true)}>
            Attach a file
          </button>
        ))}
      {error && (
        <p role="alert" className="mt-1 text-red-600">
          {error}
        </p>
      )}
    </div>
  );
}
