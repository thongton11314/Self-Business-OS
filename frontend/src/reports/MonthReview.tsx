// Month in review (#392, board 49): when a month is signed off, Ask writes a
// one-page summary from the signed-off books, once. The first visit to Home by
// someone who reads those books starts the writing; Home and Reports show the
// newest review of each company, with a PDF of the same page and a link to the
// numbers. When Ask can't go ahead (no key, the spend limit), Home says why.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import { ok, type Api } from "../api/organization";
import type { MonthReviewView } from "../bindings/organization/organization";
import { dateLocale, useT } from "../i18n";

type ReviewApi = Pick<Api, "month_reviews" | "month_review_to_write" | "write_month_review" | "month_review_pdf">;

const TRIED = "bos.monthReview.tried";

/** "November 2026" for 202611, in the app's language. */
export function monthLabel(period: number): string {
  return new Date(Math.floor(period / 100), (period % 100) - 1, 15).toLocaleDateString(dateLocale(), { month: "long", year: "numeric" });
}

/** The few markdown forms the review uses: headings, bullets, bold and paragraphs. */
export function ReviewBody({ body }: { body: string }) {
  const bold = (s: string): ReactNode[] => s.split(/\*\*(.+?)\*\*/g).map((part, i) => (i % 2 ? <strong key={i}>{part}</strong> : <Fragment key={i}>{part}</Fragment>));
  const blocks: ReactNode[] = [];
  let bullets: string[] = [];
  const flush = () => {
    if (bullets.length)
      blocks.push(
        <ul key={`u${blocks.length}`} className="list-disc space-y-1 pl-5">
          {bullets.map((b, i) => (
            <li key={i}>{bold(b)}</li>
          ))}
        </ul>,
      );
    bullets = [];
  };
  for (const raw of body.split("\n")) {
    const line = raw.trim();
    if (/^[-*] /.test(line)) {
      bullets.push(line.slice(2));
      continue;
    }
    flush();
    if (!line) continue;
    const h = /^#{1,4}\s+(.*)$/.exec(line);
    if (h)
      blocks.push(
        <h3 key={blocks.length} className="mt-3 text-sm font-semibold uppercase tracking-wide text-slate-600 dark:text-slate-300">
          {h[1]}
        </h3>,
      );
    else blocks.push(<p key={blocks.length}>{bold(line)}</p>);
  }
  flush();
  return <div className="space-y-2 text-sm leading-relaxed">{blocks}</div>;
}

export function MonthReviewCard({ review, onPdf }: { review: MonthReviewView; onPdf: () => Promise<unknown> }) {
  const { t } = useT();
  const [error, setError] = useState("");
  const p = review.period;
  return (
    <article aria-label={t("monthReview.title", { month: monthLabel(p) })} className="rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <header className="mb-2 flex flex-wrap items-baseline gap-x-3">
        <h2 className="text-lg font-semibold">{t("monthReview.title", { month: monthLabel(p) })}</h2>
        <span className="text-xs text-slate-500">{t("monthReview.byline", { company: review.company_name })}</span>
      </header>
      <ReviewBody body={review.body} />
      <footer className="mt-3 flex flex-wrap gap-3 text-sm">
        <button
          type="button"
          className="underline"
          onClick={() => {
            setError("");
            onPdf().catch((e: Error) => setError(e.message));
          }}
        >
          {t("monthReview.pdf")}
        </button>
        <Link to={`/reports?scope=c${review.legal_entity_id}&from=${p}&to=${p}&kind=pnl`} className="underline">
          {t("monthReview.numbers")}
        </Link>
        {error && (
          <span role="alert" className="text-red-700 dark:text-red-300">
            {error}
          </span>
        )}
      </footer>
    </article>
  );
}

function save(bytes: Uint8Array, name: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "application/pdf" }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

/** The newest reviews; with `write`, starts writing one that waits (once per tab). */
export function MonthReviews({ api, write = false }: { api: ReviewApi; write?: boolean }) {
  const { t } = useT();
  const qc = useQueryClient();
  const reviews = useQuery({ queryKey: ["month_reviews"], retry: false, queryFn: async () => ok(await api.month_reviews()) });
  const waiting = useQuery({ queryKey: ["month_review_to_write"], enabled: write, retry: false, queryFn: async () => ok(await api.month_review_to_write()) ?? null });
  const [state, setState] = useState<{ writing: boolean; note: string }>({ writing: false, note: "" });
  const version = waiting.data ?? undefined;
  useEffect(() => {
    if (!write || version === undefined) return;
    const key = `${TRIED}.${version}`;
    if (sessionStorage.getItem(key)) return;
    sessionStorage.setItem(key, "1");
    setState({ writing: true, note: "" });
    api
      .write_month_review(version)
      .then((r) => {
        const out = ok(r);
        setState({ writing: false, note: out.message });
        if (out.written) void qc.invalidateQueries({ queryKey: ["month_reviews"] });
      })
      .catch((e: Error) => setState({ writing: false, note: e.message }));
  }, [api, qc, version, write]);
  const list = reviews.data ?? [];
  if (list.length === 0 && !state.writing && !state.note) return null;
  return (
    <section aria-label={t("monthReview.section")} className="space-y-3">
      {state.writing && (
        <p role="status" className="text-sm text-slate-500">
          {t("monthReview.writing")}
        </p>
      )}
      {state.note && (
        <p role="status" className="rounded-md bg-amber-50 p-2 text-sm text-amber-900 dark:bg-amber-950 dark:text-amber-200">
          {t("monthReview.notWritten", { why: state.note })}
        </p>
      )}
      {list.map((r) => (
        <MonthReviewCard key={r.id.toString()} review={r} onPdf={async () => save(ok(await api.month_review_pdf(r.id)), `month-in-review-${r.period}.pdf`)} />
      ))}
    </section>
  );
}
