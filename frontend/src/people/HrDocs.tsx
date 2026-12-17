// Onboarding documents signed on the phone (#588, board 95). HR writes the
// documents at People › Documents (policies, the offer letter, uploads such as
// a photo ID) and publishes versions; a new hire reads and signs from the
// invite before day one by ticking "I agree" and typing their name; the
// person's page shows signed or not, and HR reviews uploads there. Text is
// shown as plain text, never as HTML.
import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ok, type Api } from "../api/organization";
import { uploadFile, type FilesApi } from "../api/files";
import { useAuth } from "../auth/auth";
import { FileKind, HrDocKind, HrDocState, NodeKindKey } from "../bindings/organization/enums";
import { type HrDocView, type JobTitleView, type NodeView, type PersonHrDocView, type PersonView } from "../bindings/organization/organization";
import { dateLocale, useT } from "../i18n";
import { useNodes } from "../shell/data";
import { Button, FIELD } from "../ui/controls";
import { StatusChip, type Tone } from "../ui/StatusChip";

export type HrDocsApi = Pick<Api, "hr_docs" | "save_hr_doc" | "publish_hr_doc">;
export type MyDocsApi = Pick<Api, "my_hr_docs" | "sign_hr_doc" | "signed_hr_doc_pdf">;
export type PersonDocsApi = Pick<Api, "person_hr_docs" | "review_hr_doc_upload" | "add_hr_doc_upload" | "signed_hr_doc_pdf" | "request_file_upload" | "request_file_download">;
type T = ReturnType<typeof useT>["t"];

export const HR_DOCS_KEY = ["hr_docs"];
/** What the offer letter fills in, as HR types it. */
export const OFFER_FIELDS = ["{name}", "{company}", "{place}", "{title}", "{start_date}", "{pay_type}", "{manager}"];
const card = "rounded-lg border border-slate-200 bg-white p-4 dark:border-slate-800 dark:bg-slate-950";
const label = "text-xs font-medium text-slate-600 dark:text-slate-300";

const on = (ns: bigint) => new Date(Number(ns / 1_000_000n)).toLocaleDateString(dateLocale(), { month: "short", day: "numeric", year: "numeric" });

/** A document's state for one person, as a chip. */
export function docChip(d: Pick<PersonHrDocView, "state" | "kind" | "done_at_ns">, t: T): { text: string; tone: Tone } {
  switch (d.state) {
    case HrDocState.Signed:
      return { text: d.done_at_ns ? t("hrDoc.signedOn", { date: on(d.done_at_ns) }) : t("hrDoc.signed"), tone: "good" };
    case HrDocState.NewVersion:
      return { text: t("hrDoc.newVersion"), tone: "wait" };
    case HrDocState.WithHr:
      return { text: t("hrDoc.withHr"), tone: "wait" };
    case HrDocState.Reviewed:
      return { text: t("hrDoc.reviewed"), tone: "good" };
    default:
      return { text: d.kind === HrDocKind.Upload ? t("hrDoc.needed") : t("hrDoc.toSign"), tone: "wait" };
  }
}

function savePdf(bytes: Uint8Array | number[], name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([new Uint8Array(bytes) as BlobPart], { type: "application/pdf" }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

const fileName = (name: string) => `${name.replace(/[^\w-]+/g, "-").replace(/^-|-$/g, "") || "document"}-signed.pdf`;

/** Read it, tick "I agree", type your name, Sign. */
export function SignSheet({ api, doc, onClose }: { api: Pick<Api, "sign_hr_doc">; doc: PersonHrDocView; onClose: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [agree, setAgree] = useState(false);
  const [name, setName] = useState("");
  const sign = useMutation({
    mutationFn: async () => ok(await api.sign_hr_doc(doc.version_id!, name.trim())),
    onSuccess: onClose,
    onSettled: () => qc.invalidateQueries({ queryKey: HR_DOCS_KEY }),
  });
  return (
    <form
      aria-label={t("hrDoc.signTitle", { name: doc.name })}
      className={`${card} space-y-3`}
      onSubmit={(e) => {
        e.preventDefault();
        sign.mutate();
      }}
    >
      <h3 className="font-semibold">
        {doc.name}
        {doc.version !== undefined && <span className="ml-2 text-sm font-normal text-slate-500">{t("hrDoc.version", { n: Number(doc.version) })}</span>}
      </h3>
      <div role="region" aria-label={t("hrDoc.text")} className="max-h-[55vh] overflow-y-auto whitespace-pre-wrap rounded-md border border-slate-200 p-3 text-sm dark:border-slate-800">
        {doc.body}
      </div>
      <label className="flex items-start gap-2 text-sm">
        <input type="checkbox" className="mt-1" checked={agree} onChange={(e) => setAgree(e.target.checked)} />
        <span>{t("hrDoc.agree")}</span>
      </label>
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{t("hrDoc.typeName")}</span>
        <input className={FIELD} maxLength={120} autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={!agree || !name.trim() || sign.isPending}>
          {t("hrDoc.sign")}
        </Button>
        <Button onClick={onClose}>{t("hrDoc.cancel")}</Button>
      </div>
      <p className="text-xs text-slate-500">{t("hrDoc.signHelp")}</p>
      {sign.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {sign.error.message}
        </p>
      )}
    </form>
  );
}

/** The caller's own documents: sign what's waiting, open what's signed. */
export function MyDocsList({ api, docs }: { api: MyDocsApi; docs: PersonHrDocView[] }) {
  const { t } = useT();
  const [open, setOpen] = useState<bigint | null>(null);
  const pdf = useMutation({ mutationFn: async (d: PersonHrDocView) => savePdf(ok(await api.signed_hr_doc_pdf(d.signature_id!)), fileName(d.name)) });
  const reading = docs.find((d) => d.doc_id === open);
  return (
    <>
      <ul className="divide-y divide-slate-200 dark:divide-slate-800">
        {docs.map((d) => {
          const chip = docChip(d, t);
          const toSign = d.kind !== HrDocKind.Upload && (d.state === HrDocState.ToDo || d.state === HrDocState.NewVersion) && d.version_id !== undefined;
          return (
            <li key={String(d.doc_id)} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <div className="min-w-0">
                <p className="font-medium">{d.name}</p>
                {d.kind === HrDocKind.Upload && d.state === HrDocState.ToDo && <p className="text-sm text-slate-600 dark:text-slate-400">{t("hrDoc.uploadHelp")}</p>}
              </div>
              <span className="flex items-center gap-2">
                <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
                {toSign && (
                  <Button variant="primary" onClick={() => setOpen(d.doc_id)} aria-label={t("hrDoc.readSign", { name: d.name })}>
                    {t("hrDoc.read")}
                  </Button>
                )}
                {d.signature_id !== undefined && !toSign && (
                  <Button disabled={pdf.isPending} onClick={() => pdf.mutate(d)} aria-label={t("hrDoc.copyOf", { name: d.name })}>
                    {t("hrDoc.copy")}
                  </Button>
                )}
              </span>
            </li>
          );
        })}
      </ul>
      {reading && <SignSheet api={api} doc={reading} onClose={() => setOpen(null)} />}
      {pdf.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {pdf.error.message}
        </p>
      )}
    </>
  );
}

/** Me › Documents, and the new hire's phone page. */
export function MyHrDocsScreen({ api, phone = false }: { api: MyDocsApi; phone?: boolean }) {
  const { t } = useT();
  const q = useQuery({ queryKey: [...HR_DOCS_KEY, "mine"], queryFn: async () => ok(await api.my_hr_docs()), retry: false });
  const docs = q.data ?? [];
  if (docs.length === 0) return null;
  const left = docs.filter((d) => d.kind !== HrDocKind.Upload && (d.state === HrDocState.ToDo || d.state === HrDocState.NewVersion)).length;
  return (
    <section aria-labelledby="my-hr-docs" className={phone ? "space-y-2" : "mt-8 space-y-2"}>
      <h2 id="my-hr-docs" className="text-lg font-semibold">
        {phone ? t("hrDoc.toSignTitle") : t("hrDoc.mine")}
      </h2>
      <p className="text-sm text-slate-600 dark:text-slate-400">{left > 0 ? t("hrDoc.leftCount", { n: left }) : t("hrDoc.allDone")}</p>
      <MyDocsList api={api} docs={docs} />
    </section>
  );
}

export function MyHrDocs() {
  const { api } = useAuth();
  if (!api) return null;
  return <MyHrDocsScreen api={api} />;
}

/** HR: add a document. */
function AddDoc({ api, company, titles, onDone }: { api: HrDocsApi; company: bigint; titles: JobTitleView[]; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [name, setName] = useState("");
  const [kind, setKind] = useState<HrDocKind>(HrDocKind.Sign);
  const [picked, setPicked] = useState<string[]>([]);
  const save = useMutation({
    mutationFn: async () => ok(await api.save_hr_doc({ id: undefined, company_id: company, name: name.trim(), kind, archived: false, title_ids: BigUint64Array.from(picked.map(BigInt)) })),
    onSuccess: onDone,
    onSettled: () => qc.invalidateQueries({ queryKey: HR_DOCS_KEY }),
  });
  return (
    <form
      aria-label={t("hrDoc.add")}
      className={`${card} space-y-3`}
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <div className="flex flex-wrap items-end gap-2">
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("hrDoc.name")}</span>
          <input className={FIELD} required maxLength={80} value={name} onChange={(e) => setName(e.target.value)} />
        </label>
        <label className="flex flex-col gap-1 text-sm">
          <span className={label}>{t("hrDoc.kind")}</span>
          <select className={FIELD} value={kind} onChange={(e) => setKind(e.target.value as HrDocKind)}>
            <option value={HrDocKind.Sign}>{t("hrDoc.kind.sign")}</option>
            <option value={HrDocKind.Offer}>{t("hrDoc.kind.offer")}</option>
            <option value={HrDocKind.Upload}>{t("hrDoc.kind.upload")}</option>
          </select>
        </label>
      </div>
      <fieldset className="text-sm">
        <legend className={label}>{t("hrDoc.forTitles")}</legend>
        <div className="mt-1 flex flex-wrap gap-3">
          {titles
            .filter((x) => !x.archived && x.id !== undefined)
            .map((x) => (
              <label key={String(x.id)} className="flex items-center gap-1">
                <input type="checkbox" checked={picked.includes(String(x.id))} onChange={(e) => setPicked(e.target.checked ? [...picked, String(x.id)] : picked.filter((p) => p !== String(x.id)))} />
                {x.name}
              </label>
            ))}
        </div>
        <p className="mt-1 text-xs text-slate-500">{t("hrDoc.everyTitleHelp")}</p>
      </fieldset>
      <Button type="submit" variant="primary" disabled={!name.trim() || save.isPending}>
        {t("hrDoc.save")}
      </Button>
      {save.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {save.error.message}
        </p>
      )}
    </form>
  );
}

/** HR: publish a new version of a document's text. */
function Publish({ api, doc, onDone }: { api: HrDocsApi; doc: HrDocView; onDone: () => void }) {
  const { t } = useT();
  const qc = useQueryClient();
  const [body, setBody] = useState(doc.latest?.body ?? "");
  const publish = useMutation({
    mutationFn: async () => ok(await api.publish_hr_doc(doc.id, body)),
    onSuccess: onDone,
    onSettled: () => qc.invalidateQueries({ queryKey: HR_DOCS_KEY }),
  });
  return (
    <form
      aria-label={t("hrDoc.publishTitle", { name: doc.name })}
      className="mt-2 space-y-2"
      onSubmit={(e) => {
        e.preventDefault();
        publish.mutate();
      }}
    >
      <label className="flex flex-col gap-1 text-sm">
        <span className={label}>{doc.kind === HrDocKind.Upload ? t("hrDoc.instructions") : t("hrDoc.text")}</span>
        <textarea className={`${FIELD} min-h-48 font-mono`} value={body} onChange={(e) => setBody(e.target.value)} />
      </label>
      {doc.kind === HrDocKind.Offer && <p className="text-xs text-slate-500">{t("hrDoc.offerFields", { fields: OFFER_FIELDS.join(" ") })}</p>}
      {doc.latest && doc.kind !== HrDocKind.Upload && <p className="text-xs text-slate-500">{t("hrDoc.republishHelp")}</p>}
      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={publish.isPending || (doc.kind !== HrDocKind.Upload && !body.trim())}>
          {doc.latest ? t("hrDoc.publishNew", { n: Number(doc.latest.version) + 1 }) : t("hrDoc.publish")}
        </Button>
        <Button onClick={onDone}>{t("hrDoc.cancel")}</Button>
      </div>
      {publish.error && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {publish.error.message}
        </p>
      )}
    </form>
  );
}

const kindLabel = (k: HrDocKind, t: T) => (k === HrDocKind.Offer ? t("hrDoc.kind.offer") : k === HrDocKind.Upload ? t("hrDoc.kind.upload") : t("hrDoc.kind.sign"));

/** People › Documents: a company's documents, versions and how many signed. */
export function HrDocsScreen({ api, nodes, titles }: { api: HrDocsApi; nodes: NodeView[]; titles: JobTitleView[] }) {
  const { t } = useT();
  const qc = useQueryClient();
  const companies = nodes.filter((n) => n.kind === NodeKindKey.LegalEntity && !n.archived);
  const [company, setCompany] = useState(companies[0] ? String(companies[0].id) : "");
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<bigint | null>(null);
  const list = useQuery({ queryKey: [...HR_DOCS_KEY, "company", company], enabled: !!company, queryFn: async () => ok(await api.hr_docs(BigInt(company))), retry: false });
  const archive = useMutation({
    mutationFn: async (d: HrDocView) => ok(await api.save_hr_doc({ id: d.id, company_id: d.company_id, name: d.name, kind: d.kind, archived: !d.archived, title_ids: d.title_ids })),
    onSettled: () => qc.invalidateQueries({ queryKey: HR_DOCS_KEY }),
  });
  const titleName = (id: bigint) => titles.find((x) => x.id === id)?.name ?? `#${id}`;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-end gap-2">
        <h1 className="flex-1 text-2xl font-semibold">{t("hrDoc.title")}</h1>
        {companies.length > 1 && (
          <label className="flex flex-col gap-1 text-sm">
            <span className={label}>{t("hrDoc.company")}</span>
            <select className={FIELD} value={company} onChange={(e) => setCompany(e.target.value)}>
              {companies.map((n) => (
                <option key={String(n.id)} value={String(n.id)}>
                  {n.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <Button variant="primary" disabled={!company} onClick={() => setAdding((a) => !a)}>
          {t("hrDoc.add")}
        </Button>
      </div>
      <p className="text-sm text-slate-600 dark:text-slate-400">{t("hrDoc.intro")}</p>
      {adding && company && <AddDoc api={api} company={BigInt(company)} titles={titles} onDone={() => setAdding(false)} />}
      {list.error && <p role="alert">{list.error.message}</p>}
      {list.data && (
        <section className={card} aria-label={t("hrDoc.title")}>
          {list.data.length === 0 ? (
            <p className="text-sm">{t("hrDoc.none")}</p>
          ) : (
            <ul className="divide-y divide-slate-100 text-sm dark:divide-slate-900">
              {list.data.map((d) => (
                <li key={String(d.id)} className={`py-2 ${d.archived ? "opacity-60" : ""}`}>
                  <div className="flex flex-wrap items-center gap-3">
                    <div className="min-w-0 flex-1">
                      <p className="font-medium">{d.name}</p>
                      <p className="text-xs text-slate-600 dark:text-slate-400">
                        {[
                          kindLabel(d.kind, t),
                          d.title_ids.length === 0 ? t("hrDoc.everyTitle") : Array.from(d.title_ids).map(titleName).join(", "),
                          d.latest ? t("hrDoc.versionOn", { n: Number(d.latest.version), date: on(d.latest.published_at_ns) }) : t("hrDoc.notPublished"),
                        ].join(" · ")}
                      </p>
                    </div>
                    {(d.latest || d.kind === HrDocKind.Upload) && (
                      <StatusChip tone={d.people > 0 && d.done >= d.people ? "good" : "wait"}>
                        {d.kind === HrDocKind.Upload ? t("hrDoc.reviewedCount", { done: d.done, n: d.people }) : t("hrDoc.signedCount", { done: d.done, n: d.people })}
                      </StatusChip>
                    )}
                    {!d.archived && (
                      <Button onClick={() => setEditing(editing === d.id ? null : d.id)} aria-label={t("hrDoc.editText", { name: d.name })}>
                        {d.latest ? t("hrDoc.newVersionBtn") : t("hrDoc.write")}
                      </Button>
                    )}
                    <Button disabled={archive.isPending} onClick={() => archive.mutate(d)}>
                      {d.archived ? t("hrDoc.restore") : t("hrDoc.archive")}
                    </Button>
                  </div>
                  {editing === d.id && <Publish api={api} doc={d} onDone={() => setEditing(null)} />}
                </li>
              ))}
            </ul>
          )}
          {archive.error && (
            <p role="alert" className="text-sm text-red-700 dark:text-red-400">
              {archive.error.message}
            </p>
          )}
        </section>
      )}
    </div>
  );
}

export function HrDocsPage() {
  const { api, principal } = useAuth();
  const nodes = useNodes(true);
  const catalogs = useQuery({ queryKey: ["catalogs", principal], enabled: !!api, queryFn: async () => ok(await api!.list_catalogs()) });
  if (!api || !nodes.data) return null;
  return <HrDocsScreen api={api} nodes={nodes.data} titles={catalogs.data?.job_titles ?? []} />;
}

/** The person's page: signed or not; HR also opens copies, uploads and reviews. */
export function PersonHrDocsScreen({ api, person, canManage, files }: { api: PersonDocsApi; person: Pick<PersonView, "id" | "jobs">; canManage: boolean; files?: (canisterId: string) => FilesApi }) {
  const { t } = useT();
  const qc = useQueryClient();
  const q = useQuery({ queryKey: [...HR_DOCS_KEY, "person", String(person.id)], queryFn: async () => ok(await api.person_hr_docs(person.id)), retry: false });
  const review = useMutation({ mutationFn: async (id: bigint) => ok(await api.review_hr_doc_upload(id)), onSettled: () => qc.invalidateQueries({ queryKey: HR_DOCS_KEY }) });
  const pdf = useMutation({ mutationFn: async (d: PersonHrDocView) => savePdf(ok(await api.signed_hr_doc_pdf(d.signature_id!)), fileName(d.name)) });
  const job = person.jobs.find((j) => j.current) ?? person.jobs[0];
  const upload = useMutation({
    mutationFn: async ({ doc, file }: { doc: bigint; file: File }) => {
      if (!files || !job) throw new Error(t("hrDoc.noFiles"));
      const up = await uploadFile(api, files, file, job.location_id ?? job.company_id, FileKind.Document);
      return ok(await api.add_hr_doc_upload(doc, person.id, up.fileId));
    },
    onSettled: () => qc.invalidateQueries({ queryKey: HR_DOCS_KEY }),
  });
  const docs = q.data ?? [];
  if (docs.length === 0) return null;
  const err = review.error ?? pdf.error ?? upload.error;
  return (
    <section aria-labelledby={`hr-docs-${person.id}`} className={`${card} mt-4`}>
      <h3 id={`hr-docs-${person.id}`} className="font-semibold">
        {t("hrDoc.personTitle")}
      </h3>
      <ul className="mt-1 divide-y divide-slate-100 text-sm dark:divide-slate-900">
        {docs.map((d) => {
          const chip = docChip(d, t);
          return (
            <li key={String(d.doc_id)} className="flex flex-wrap items-center justify-between gap-2 py-2">
              <span className="font-medium">{d.name}</span>
              <span className="flex flex-wrap items-center gap-2">
                <StatusChip tone={chip.tone}>{chip.text}</StatusChip>
                {d.signature_id !== undefined && (
                  <Button disabled={pdf.isPending} onClick={() => pdf.mutate(d)} aria-label={t("hrDoc.copyOf", { name: d.name })}>
                    {t("hrDoc.copy")}
                  </Button>
                )}
                {canManage && d.state === HrDocState.WithHr && d.upload_id !== undefined && (
                  <Button variant="primary" disabled={review.isPending} onClick={() => review.mutate(d.upload_id!)} aria-label={t("hrDoc.reviewOf", { name: d.name })}>
                    {t("hrDoc.markReviewed")}
                  </Button>
                )}
                {canManage && d.kind === HrDocKind.Upload && d.state !== HrDocState.Reviewed && (
                  <label className="cursor-pointer text-teal-700 underline dark:text-teal-400">
                    {t("hrDoc.uploadFor")}
                    <input
                      type="file"
                      className="sr-only"
                      accept="image/jpeg,image/png,image/webp,application/pdf"
                      aria-label={t("hrDoc.uploadOf", { name: d.name })}
                      onChange={(e) => {
                        const file = e.target.files?.[0];
                        if (file) upload.mutate({ doc: d.doc_id, file });
                        e.target.value = "";
                      }}
                    />
                  </label>
                )}
              </span>
            </li>
          );
        })}
      </ul>
      {!canManage && <p className="mt-1 text-xs text-slate-500">{t("hrDoc.managerHelp")}</p>}
      {err && (
        <p role="alert" className="text-sm text-red-700 dark:text-red-400">
          {err.message}
        </p>
      )}
    </section>
  );
}

export function PersonHrDocs({ person }: { person: PersonView }) {
  const { api, files } = useAuth();
  if (!api) return null;
  return <PersonHrDocsScreen api={api} person={person} canManage={person.can_manage} files={files} />;
}
