// Home (#74): the guided setup checklist for the owner and admins until every
// step is done or skipped. The rest of Home arrives with its own issues.
import { Link } from "@tanstack/react-router";
import { SetupStatus, type SetupStepView } from "../bindings/organization/organization";
import { STEP_INFO, managesOrganization, minutesLeft, summarize } from "../setup/steps";
import { useSetup } from "../setup/data";
import { useMe, useNodes } from "../shell/data";

export function HomePage() {
  const grants = useMe().data?.grants ?? [];
  const nodes = useNodes(true).data ?? [];
  const manages = managesOrganization(grants, nodes);
  const setup = useSetup(manages);
  return (
    <section className="max-w-3xl space-y-6">
      <h1 className="text-2xl font-semibold">Home</h1>
      {manages && setup.data && <SetupCard steps={setup.data} />}
      <p className="text-slate-600 dark:text-slate-400">Cash, approvals and alerts arrive here with their Release 1 features.</p>
    </section>
  );
}

const MARK: Record<SetupStatus, string> = {
  [SetupStatus.Done]: "✓",
  [SetupStatus.Skipped]: "–",
  [SetupStatus.NotStarted]: "",
};

/** Progress and each step's mark; hidden once every step is done or skipped. */
export function SetupCard({ steps }: { steps: readonly SetupStepView[] }) {
  const s = summarize(steps);
  if (s.finished) return null;
  const pct = s.total ? Math.round((s.done / s.total) * 100) : 0;
  return (
    <div className="rounded-lg border border-slate-200 p-4 dark:border-slate-800" data-testid="setup-card">
      <div className="flex items-baseline justify-between gap-4">
        <h2 className="text-lg font-semibold">Set up Business OS</h2>
        <span className="text-sm text-slate-500">
          {s.done} of {s.total} done · about {minutesLeft(steps)} minutes left
        </span>
      </div>
      <div className="mt-2 h-2 rounded bg-slate-200 dark:bg-slate-800" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
        <div className="h-2 rounded bg-teal-600" style={{ width: `${pct}%` }} />
      </div>
      <ol className="mt-3 grid gap-1 text-sm sm:grid-cols-2">
        {steps.map((st, i) => (
          <li key={st.step} className="flex items-center gap-2">
            <span
              className={`inline-flex h-5 w-5 items-center justify-center rounded-full text-xs ${
                st.status === SetupStatus.Done ? "bg-teal-600 text-white" : "bg-slate-200 dark:bg-slate-800"
              }`}
            >
              {MARK[st.status] || i + 1}
            </span>
            <span className={st.status === SetupStatus.Skipped ? "text-slate-500" : ""}>
              {STEP_INFO[st.step].title}
              {st.status === SetupStatus.Skipped && " (skipped)"}
            </span>
          </li>
        ))}
      </ol>
      <Link to="/setup" className="mt-4 inline-block rounded-md bg-teal-700 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-800">
        {s.done === 0 ? "Start setup" : "Continue setup"}
      </Link>
    </div>
  );
}
