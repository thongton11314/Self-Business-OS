// Guided setup (#74; mockup board 4): the steps on the left, the current step on
// the right. Progress saves as you go; every step but the first can be skipped.
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { SetupChange, SetupStatus, SetupStepKey, type SetupStepView } from "../bindings/organization/organization";
import { STEP_INFO, managesOrganization, minutesLeft, summarize } from "../setup/steps";
import { useChangeStep, useSetup } from "../setup/data";
import { useMe, useNodes } from "../shell/data";

const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";
const secondary =
  "rounded-md border border-slate-300 px-3 py-1.5 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

export function SetupPage() {
  const me = useMe();
  const nodes = useNodes(true);
  const manages = managesOrganization(me.data?.grants ?? [], nodes.data ?? []);
  const setup = useSetup(manages);
  const change = useChangeStep();
  const navigate = useNavigate();
  if (me.isLoading || nodes.isLoading || setup.isLoading) return <p>Loading…</p>;
  if (!manages) return <p>Setup is for the owner and admins.</p>;
  if (setup.error) return <p role="alert">{setup.error.message}</p>;
  return (
    <SetupScreen
      steps={setup.data ?? []}
      busy={change.isPending}
      error={change.error?.message}
      onChange={(step, c) => change.mutateAsync({ step, change: c })}
      onFinishLater={() => navigate({ to: "/home" })}
    />
  );
}

export function SetupScreen({
  steps,
  busy = false,
  error,
  onChange,
  onFinishLater,
}: {
  steps: readonly SetupStepView[];
  busy?: boolean;
  error?: string;
  onChange: (step: SetupStepKey, change: SetupChange) => Promise<unknown>;
  onFinishLater: () => void;
}) {
  const s = summarize(steps);
  const [cur, setCur] = useState<SetupStepKey | undefined>(s.next ?? steps[0]?.step);
  // Start at the first open step once the list loads.
  useEffect(() => {
    if (cur === undefined && steps.length) setCur(s.next ?? steps[0].step);
  }, [cur, steps, s.next]);
  const i = Math.max(0, steps.findIndex((x) => x.step === cur));
  const step = steps[i];
  if (!step) return null;
  const info = STEP_INFO[step.step];
  const go = (d: number) => setCur(steps[Math.min(steps.length - 1, Math.max(0, i + d))].step);
  const act = async (c: SetupChange) => {
    try {
      await onChange(step.step, c);
      if (c !== SetupChange.Reopen) go(1);
    } catch {
      // Shown from `error`.
    }
  };

  return (
    <section className="max-w-5xl">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <div>
          <h1 className="text-2xl font-semibold">Business OS setup</h1>
          <p className="text-sm text-slate-500">
            Your progress saves as you go · {s.done} of {s.total} done · about {minutesLeft(steps)} minutes left
          </p>
        </div>
        <button type="button" className={secondary} onClick={onFinishLater}>
          Finish later
        </button>
      </div>
      <div className="mt-6 grid gap-6 md:grid-cols-[16rem_1fr]">
        <ol className="space-y-1">
          {steps.map((st, n) => (
            <li key={st.step}>
              <button
                type="button"
                onClick={() => setCur(st.step)}
                aria-current={st.step === step.step ? "step" : undefined}
                className={`flex w-full items-center gap-3 rounded-md border px-3 py-2 text-left text-sm ${
                  st.step === step.step ? "border-teal-600 bg-white dark:bg-slate-900" : "border-transparent hover:bg-slate-100 dark:hover:bg-slate-800"
                }`}
              >
                <span
                  className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs ${
                    st.status === SetupStatus.Done ? "bg-teal-600 text-white" : "bg-slate-200 dark:bg-slate-800"
                  }`}
                >
                  {st.status === SetupStatus.Done ? "✓" : st.status === SetupStatus.Skipped ? "–" : n + 1}
                </span>
                <span className="flex-1">
                  {STEP_INFO[st.step].title}
                  <span className="block text-xs text-slate-500">
                    {st.status === SetupStatus.Skipped ? "Skipped" : `${STEP_INFO[st.step].minutes} min`}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ol>
        <div className="rounded-lg border border-slate-200 p-5 dark:border-slate-800">
          <p className="text-xs uppercase tracking-wide text-slate-500">Step {i + 1}</p>
          <h2 className="mt-1 text-xl font-semibold">{info.title}</h2>
          <p className="mt-2 text-slate-700 dark:text-slate-300">{info.desc}</p>
          <p className="mt-3 text-sm" data-testid="step-status">
            {step.status === SetupStatus.Done
              ? "Done."
              : step.status === SetupStatus.Skipped
                ? "Skipped. You can come back to it any time."
                : step.available
                  ? "Not started yet."
                  : info.later}
          </p>
          {error && (
            <p role="alert" className="mt-3 text-sm text-red-700 dark:text-red-400">
              {error}
            </p>
          )}
          <div className="mt-5 flex flex-wrap gap-2">
            {step.available && info.path && (
              <Link to={info.path} className={primary}>
                {info.cta}
              </Link>
            )}
            {step.manual_done && step.status !== SetupStatus.Done && (
              <button type="button" className={secondary} disabled={busy} onClick={() => act(SetupChange.MarkDone)}>
                Use suggested limits
              </button>
            )}
            {step.skippable && step.status === SetupStatus.NotStarted && (
              <button type="button" className={secondary} disabled={busy} onClick={() => act(SetupChange.Skip)}>
                Skip for now
              </button>
            )}
            {step.status === SetupStatus.Skipped && (
              <button type="button" className={secondary} disabled={busy} onClick={() => act(SetupChange.Reopen)}>
                Undo skip
              </button>
            )}
          </div>
          <div className="mt-6 flex justify-between border-t border-slate-200 pt-4 dark:border-slate-800">
            <button type="button" className={secondary} disabled={i === 0} onClick={() => go(-1)}>
              Back
            </button>
            <button type="button" className={secondary} disabled={i === steps.length - 1} onClick={() => go(1)}>
              Next
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}
