// Announcements on Today (#628; decision 0081; board 110): news sent to the
// person's company, place or job title that they haven't confirmed yet. "I've
// read it" (or "Got it" when the sender didn't ask) takes it off Today.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import type { MyAnnouncementView } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { button } from "../books/style";

export type MyAnnouncementApi = Pick<Api, "my_announcements" | "read_announcement">;

const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";

export function unreadOnly(list: readonly MyAnnouncementView[]): MyAnnouncementView[] {
  return list.filter((a) => !a.read);
}

export function MyAnnouncementsCard({ api, principal }: { api: MyAnnouncementApi; principal?: string }) {
  const { t } = useT();
  const qc = useQueryClient();
  const mine = useQuery({ queryKey: ["my_announcements", principal], queryFn: async () => ok(await api.my_announcements()), retry: false });
  const read = useMutation({
    mutationFn: async (id: bigint) => ok(await api.read_announcement(id)),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["my_announcements"] }),
  });
  const list = unreadOnly(mine.data ?? []);
  if (list.length === 0) return null;
  return (
    <>
      {list.map((a) => (
        <article key={String(a.id)} className={`${card} space-y-2`} aria-label={a.title}>
          <div className="flex items-center justify-between gap-2">
            <h2 className="font-semibold">{a.title}</h2>
            <span className="rounded-md border border-slate-200 px-2 text-xs text-slate-600 dark:border-slate-700 dark:text-slate-400">{t("ann.badge")}</span>
          </div>
          <p className="whitespace-pre-line text-sm text-slate-700 dark:text-slate-300">{a.body}</p>
          <button type="button" className={button} disabled={read.isPending} onClick={() => read.mutate(a.id)}>
            {a.ask_read ? t("ann.iveRead") : t("ann.gotIt")}
          </button>
        </article>
      ))}
    </>
  );
}
