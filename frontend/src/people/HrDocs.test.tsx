import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { ReactNode } from "react";
import { HrDocKind, HrDocState, NodeKindKey, PayTypeKey, RoleKey, type HrDocView, type JobTitleView, type NodeView, type PersonHrDocView } from "../bindings/organization/organization";
import { docChip, HrDocsScreen, MyHrDocsScreen, PersonHrDocsScreen } from "./HrDocs";
import { translate } from "../i18n";

const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>{ui}</QueryClientProvider>);
const okv = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });
const t = ((k: string, v?: Record<string, unknown>) => translate("en", k as never, v as never)) as never;

const pd = (doc: bigint, name: string, more: Partial<PersonHrDocView> = {}): PersonHrDocView => ({
  doc_id: doc,
  name,
  kind: HrDocKind.Sign,
  state: HrDocState.ToDo,
  version_id: doc * 10n,
  version: 1n,
  ...more,
});

test("each state reads as a chip", () => {
  expect(docChip({ state: HrDocState.ToDo, kind: HrDocKind.Sign }, t)).toEqual({ text: "To sign", tone: "wait" });
  expect(docChip({ state: HrDocState.ToDo, kind: HrDocKind.Upload }, t).text).toBe("Needed");
  expect(docChip({ state: HrDocState.NewVersion, kind: HrDocKind.Sign }, t).text).toBe("New version to sign");
  expect(docChip({ state: HrDocState.WithHr, kind: HrDocKind.Upload }, t).text).toBe("With HR");
  expect(docChip({ state: HrDocState.Reviewed, kind: HrDocKind.Upload }, t).tone).toBe("good");
  expect(docChip({ state: HrDocState.Signed, kind: HrDocKind.Sign, done_at_ns: 1_797_000_000_000_000_000n }, t).text).toMatch(/^Signed /);
});

test("Mai reads the tips policy as plain text, ticks I agree, types her name and signs", async () => {
  const api = {
    my_hr_docs: vi.fn(async () =>
      okv([
        pd(1n, "Tips policy", { body: "Tips are pooled.\n<b>Paid weekly.</b>" }),
        pd(2n, "Offer letter", { kind: HrDocKind.Offer, state: HrDocState.Signed, signature_id: 5n, done_at_ns: 1_797_000_000_000_000_000n }),
        pd(3n, "Photo ID", { kind: HrDocKind.Upload, version_id: undefined, version: undefined }),
      ]),
    ),
    sign_hr_doc: vi.fn(async () => okv(9n)),
    signed_hr_doc_pdf: vi.fn(async () => okv(new Uint8Array([37, 80, 68, 70]))),
  };
  wrap(<MyHrDocsScreen api={api as never} phone />);
  expect(await screen.findByRole("heading", { name: "Documents to sign" })).toBeInTheDocument();
  expect(screen.getByText("1 left for you")).toBeInTheDocument();
  expect(screen.getByText("HR adds this for you. Bring it on your first day.")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Signed copy of Offer letter" })).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Read and sign Tips policy" }));
  const form = screen.getByRole("form", { name: "Sign Tips policy" });
  // The text is shown as text, never as HTML.
  expect(within(form).getByLabelText("Text")).toHaveTextContent("<b>Paid weekly.</b>");
  const sign = within(form).getByRole("button", { name: "Sign" });
  expect(sign).toBeDisabled();
  fireEvent.click(within(form).getByLabelText("I have read this and I agree."));
  expect(sign).toBeDisabled();
  fireEvent.change(within(form).getByLabelText("Type your full name to sign"), { target: { value: " Mai Pham " } });
  fireEvent.click(sign);
  await waitFor(() => expect(api.sign_hr_doc).toHaveBeenCalledWith(10n, "Mai Pham"));
});

test("a manager sees signed or not only; HR reviews an upload and opens the signed copy", async () => {
  const person = { id: 9n, jobs: [{ id: 40n, location_id: 3n, company_id: 2n, title_archived: false, pay_type: PayTypeKey.Hourly, start_date: "2026-12-21", person_id: 9n, current: true }] };
  const managerApi = {
    person_hr_docs: vi.fn(async () => okv([pd(1n, "Tips policy", { state: HrDocState.Signed }), pd(3n, "Photo ID", { kind: HrDocKind.Upload, state: HrDocState.WithHr })])),
  };
  const { unmount } = wrap(<PersonHrDocsScreen api={managerApi as never} person={person} canManage={false} />);
  expect(await screen.findByText("With HR")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /Signed copy/ })).toBeNull();
  expect(screen.queryByRole("button", { name: /reviewed/ })).toBeNull();
  expect(screen.getByText(/The documents themselves stay with HR/)).toBeInTheDocument();
  unmount();

  const hrApi = {
    person_hr_docs: vi.fn(async () =>
      okv([pd(1n, "Tips policy", { state: HrDocState.Signed, signature_id: 5n }), pd(3n, "Photo ID", { kind: HrDocKind.Upload, state: HrDocState.WithHr, upload_id: 7n, file_id: 70n })]),
    ),
    review_hr_doc_upload: vi.fn(async () => okv(null)),
    signed_hr_doc_pdf: vi.fn(async () => okv(new Uint8Array([37, 80, 68, 70]))),
  };
  URL.createObjectURL = vi.fn(() => "blob:x");
  URL.revokeObjectURL = vi.fn();
  wrap(<PersonHrDocsScreen api={hrApi as never} person={person} canManage />);
  fireEvent.click(await screen.findByRole("button", { name: "Mark Photo ID reviewed" }));
  await waitFor(() => expect(hrApi.review_hr_doc_upload).toHaveBeenCalledWith(7n));
  fireEvent.click(screen.getByRole("button", { name: "Signed copy of Tips policy" }));
  await waitFor(() => expect(hrApi.signed_hr_doc_pdf).toHaveBeenCalledWith(5n));
  expect(screen.getByLabelText("Upload Photo ID for them")).toBeInTheDocument();
});

test("HR adds a document for a job title and publishes a new version", async () => {
  const nodes: NodeView[] = [{ id: 2n, kind: NodeKindKey.LegalEntity, name: "Lotus Petal", time_zone: "America/Chicago", archived: false }];
  const titles: JobTitleView[] = [{ id: 7n, name: "Nail technician", pay_type: PayTypeKey.Hourly, billable: false, default_role: RoleKey.Staff, archived: false }];
  const handbook: HrDocView = {
    id: 1n,
    company_id: 2n,
    name: "Handbook",
    kind: HrDocKind.Sign,
    archived: false,
    title_ids: BigUint64Array.from([7n]),
    latest: { id: 11n, version: 3n, body: "Version three.", sha256: "a".repeat(64), published_at_ns: 1_797_000_000_000_000_000n },
    people: 4,
    done: 3,
  };
  const api = {
    hr_docs: vi.fn(async () => okv([handbook])),
    save_hr_doc: vi.fn(async () => okv(2n)),
    publish_hr_doc: vi.fn(async () => okv(12n)),
  };
  wrap(<HrDocsScreen api={api as never} nodes={nodes} titles={titles} />);
  expect(await screen.findByText("3 of 4 signed")).toBeInTheDocument();
  expect(screen.getByText(/Read and sign · Nail technician · version 3/)).toBeInTheDocument();

  fireEvent.click(screen.getByRole("button", { name: "Write the text of Handbook" }));
  const pub = screen.getByRole("form", { name: "New version of Handbook" });
  expect(within(pub).getByText(/Their older signatures stay/)).toBeInTheDocument();
  fireEvent.change(within(pub).getByLabelText("Text"), { target: { value: "Version four." } });
  fireEvent.click(within(pub).getByRole("button", { name: "Publish version 4" }));
  await waitFor(() => expect(api.publish_hr_doc).toHaveBeenCalledWith(1n, "Version four."));

  fireEvent.click(screen.getByRole("button", { name: "Add document" }));
  const add = screen.getByRole("form", { name: "Add document" });
  fireEvent.change(within(add).getByLabelText("Name"), { target: { value: "Tips policy" } });
  fireEvent.click(within(add).getByLabelText("Nail technician"));
  fireEvent.click(within(add).getByRole("button", { name: "Save document" }));
  await waitFor(() =>
    expect(api.save_hr_doc).toHaveBeenCalledWith(expect.objectContaining({ id: undefined, company_id: 2n, name: "Tips policy", kind: HrDocKind.Sign, title_ids: BigUint64Array.from([7n]) })),
  );
});
