import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import type { MonthReviewView } from "../bindings/organization/organization";
import { MonthReviews, ReviewBody } from "./MonthReview";

vi.mock("@tanstack/react-router", () => ({ Link: ({ to, children }: { to: string; children: ReactNode }) => <a href={to}>{children}</a> }));

const review: MonthReviewView = {
  id: 3n,
  version_id: 9n,
  legal_entity_id: 2n,
  company_name: "Company A",
  period: 202611,
  body: "## Sales\nSales were **$500**.\n\n## What to watch\n- Rent is due\n- Cash is thin",
  written_at_ns: 0n,
};

const Ok = <T,>(v: T) => ({ __kind__: "Ok" as const, Ok: v });

function wrap(ui: ReactNode) {
  return render(<QueryClientProvider client={new QueryClient()}>{ui}</QueryClientProvider>);
}

beforeEach(() => sessionStorage.clear());

test("the review reads as headings, paragraphs and bullets", () => {
  render(<ReviewBody body={review.body} />);
  expect(screen.getByRole("heading", { name: "Sales" })).toBeInTheDocument();
  expect(screen.getByText("$500").tagName).toBe("STRONG");
  expect(screen.getAllByRole("listitem").map((l) => l.textContent)).toEqual(["Rent is due", "Cash is thin"]);
});

test("Home writes a waiting review once, then shows it with a PDF and the numbers", async () => {
  const api = {
    month_reviews: vi
      .fn()
      .mockResolvedValueOnce(Ok([]))
      .mockResolvedValue(Ok([review])),
    month_review_to_write: vi.fn(async () => Ok(9n)),
    write_month_review: vi.fn(async () => Ok({ written: true, message: "" })),
    month_review_pdf: vi.fn(async () => Ok(new Uint8Array([37]))),
  };
  wrap(<MonthReviews api={api as never} write />);
  expect(await screen.findByRole("heading", { name: "November 2026 in review" })).toBeInTheDocument();
  expect(api.write_month_review).toHaveBeenCalledTimes(1);
  expect(api.write_month_review).toHaveBeenCalledWith(9n);
  expect(screen.getByRole("link", { name: "See the numbers" })).toHaveAttribute("href", "/reports?scope=c2&from=202611&to=202611&kind=pnl");
});

test("when Ask can't go ahead, the owner is told why and nothing is written", async () => {
  const api = {
    month_reviews: vi.fn(async () => Ok([])),
    month_review_to_write: vi.fn(async () => Ok(9n)),
    write_month_review: vi.fn(async () => Ok({ written: false, message: "this month's spend limit is reached." })),
    month_review_pdf: vi.fn(),
  };
  wrap(<MonthReviews api={api as never} write />);
  expect(await screen.findByText(/wasn't written: this month's spend limit is reached/)).toBeInTheDocument();
  // Reports only shows; it never starts a write.
  sessionStorage.clear();
  const reports = { ...api, write_month_review: vi.fn() };
  wrap(<MonthReviews api={reports as never} />);
  await waitFor(() => expect(reports.month_reviews).toHaveBeenCalled());
  expect(reports.write_month_review).not.toHaveBeenCalled();
});
