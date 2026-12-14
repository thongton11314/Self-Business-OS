import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { ClaimStatus, NodeKindKey, type ClaimView, type NodeView } from "../bindings/organization/organization";
import { ClaimForm, MyClaims, ReviewClaims } from "./ExpensesPage";
import { loadVietnamese, setLanguage } from "../i18n";

const nodes: NodeView[] = [
  {
    id: 3n,
    kind: NodeKindKey.Location,
    name: "North",
    parent_id: 2n,
    time_zone: "America/Chicago",
    archived: false,
  },
];
const wrap = (ui: ReactNode) => render(<QueryClientProvider client={new QueryClient()}>{ui}</QueryClientProvider>);
const claim = (c: Partial<ClaimView> = {}): ClaimView => ({
  id: 5n,
  person_id: 1n,
  person_name: "Ann",
  company_id: 2n,
  location_id: 3n,
  spent_on: "2026-12-10",
  vendor: "Corner Cafe",
  amount_cents: 9_000n,
  account_id: 40n,
  account_name: "Meals",
  status: ClaimStatus.Submitted,
  mine: true,
  approvals: [],
  ...c,
});

function form(onSave = vi.fn(async () => {}), upload = vi.fn(async () => 77n)) {
  wrap(<ClaimForm locations={[3n]} nodes={nodes} loadCategories={async () => [{ account_id: 40n, code: "6100", name: "Meals" }]} upload={upload} onSave={onSave} onCancel={() => {}} />);
  return { onSave, upload };
}

async function fill(amount: string) {
  fireEvent.change(screen.getByLabelText("Amount (USD)"), {
    target: { value: amount },
  });
  fireEvent.change(screen.getByLabelText("Vendor"), {
    target: { value: "Corner Cafe" },
  });
  await screen.findByRole("option", { name: "Meals" });
  fireEvent.change(screen.getByLabelText("Category"), {
    target: { value: "40" },
  });
}

test("a claim over $75 without a receipt can't be submitted, but can be saved", async () => {
  const { onSave } = form();
  await fill("90.00");
  expect(screen.getByText("Claims over $75 need a receipt before you submit.")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Submit" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("A receipt is required for claims over $75.");
  expect(onSave).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Save draft" }));
  await waitFor(() =>
    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({
        amount_cents: 9_000n,
        account_id: 40n,
        location_id: 3n,
      }),
      false,
    ),
  );
});

test("attaching a receipt uploads it and lets the claim go", async () => {
  const { onSave, upload } = form();
  await fill("90");
  const photo = new File([new Uint8Array(10)], "r.jpg", { type: "image/jpeg" });
  fireEvent.change(screen.getByLabelText("Receipt photo"), {
    target: { files: [photo] },
  });
  expect(await screen.findByText("Receipt attached.")).toBeInTheDocument();
  expect(upload).toHaveBeenCalledWith(photo, 3n);
  fireEvent.click(screen.getByRole("button", { name: "Submit" }));
  await waitFor(() => expect(onSave).toHaveBeenCalledWith(expect.objectContaining({ file_id: 77n }), true));
});

test("my claims show status, notes and the duplicate-receipt warning", () => {
  render(
    <MyClaims
      claims={[claim({ status: ClaimStatus.SentBack, decision_note: "Which client?" }), claim({ id: 6n, status: ClaimStatus.Draft, duplicate_receipt_of: 5n })]}
      nodes={nodes}
      onEdit={() => {}}
      onDelete={async () => {}}
    />,
  );
  expect(screen.getByText("Note: Which client?")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Fix and resubmit" })).toBeInTheDocument();
  expect(screen.getByText("Same receipt as claim 5")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Delete" })).toBeInTheDocument();
});

test("reviewers send a claim back only with a note", async () => {
  const onSendBack = vi.fn(async () => {});
  render(<ReviewClaims claims={[claim({ mine: false })]} nodes={nodes} onSendBack={onSendBack} onApprove={vi.fn()} />);
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Say what to fix");
  fireEvent.change(screen.getByLabelText("Note for Ann"), {
    target: { value: "Add the client" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send back" }));
  await waitFor(() => expect(onSendBack).toHaveBeenCalledWith(5n, "Add the client"));
});

test("approving over your limit says it moves on; within it, it's done", async () => {
  const onApprove = vi.fn(async () =>
    claim({
      mine: false,
      approvals: [{ by: {} as never, limit_cents: 50_000n, at_ns: 1n }],
    }),
  );
  render(<ReviewClaims claims={[claim({ mine: false, amount_cents: 70_000n })]} nodes={nodes} onSendBack={vi.fn()} onApprove={onApprove} />);
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByRole("status")).toHaveTextContent("someone with a higher limit");
  expect(onApprove).toHaveBeenCalledWith(5n);
});

test("a final approval points to bills to pay, and the receipt shows on the card", async () => {
  const onApprove = vi.fn(async () => claim({ status: ClaimStatus.Approved, bill_id: 9n }));
  const openReceipt = vi.fn(async () => ({ url: "blob:r", pdf: false }));
  render(<ReviewClaims claims={[claim({ mine: false, file_id: 77n })]} nodes={nodes} onSendBack={vi.fn()} onApprove={onApprove} openReceipt={openReceipt} />);
  fireEvent.click(screen.getByRole("button", { name: "Show receipt" }));
  expect(await screen.findByRole("img", { name: "Receipt for Corner Cafe" })).toHaveAttribute("src", "blob:r");
  expect(openReceipt).toHaveBeenCalledWith(77n);
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByRole("status")).toHaveTextContent("bills to pay");
});

test("in Vietnamese, my claims read in Vietnamese", async () => {
  await loadVietnamese();
  setLanguage("vi");
  try {
    render(<MyClaims claims={[claim({ status: ClaimStatus.SentBack, decision_note: "x" })]} nodes={nodes} onEdit={() => {}} onDelete={async () => {}} />);
    expect(screen.getByRole("button", { name: "Sửa và gửi lại" })).toBeInTheDocument();
  } finally {
    setLanguage("en");
  }
});
