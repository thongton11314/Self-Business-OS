// Guided setup (#74; mockup board 4): the steps on the left, the current step on
// the right. Progress saves as you go; every step but the first can be skipped.
import { AppLink } from "../nav/AppLink";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState, type ReactNode } from "react";
import { SetupChange, SetupStatus, SetupStepKey, type SetupStepView } from "../bindings/organization/organization";
import { STEP_INFO, managesOrganization, minutesLeft, summarize } from "../setup/steps";
import { useChangeStep, useSetup } from "../setup/data";
import { useMe, useNodes } from "../shell/data";
import { WorkStyleKey, useSetWorkStyle, useWorkStyle } from "../setup/workStyle";
import { WorkStylePicker } from "../setup/WorkStylePicker";
import { useT } from "../i18n";

const primary = "rounded-md bg-teal-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-teal-700 disabled:opacity-60";
const secondary = "rounded-md border border-slate-300 px-3 py-1.5 text-sm hover:bg-slate-100 disabled:opacity-60 dark:border-slate-700 dark:hover:bg-slate-800";

export function SetupPage() {
  const me = useMe();
  const nodes = useNodes(true);
  const manages = managesOrganization(me.data?.grants ?? [], nodes.data ?? []);
  const setup = useSetup(manages);
  const change = useChangeStep();
  const style = useWorkStyle();
  const setStyle = useSetWorkStyle();
  const navigate = useNavigate();
  if (me.isLoading || nodes.isLoading || setup.isLoading || style.isLoading) return <p>Loading…</p>;
  if (!manages) return <p>Setup is for the owner and admins.</p>;
  if (setup.error) return <p role="alert">{setup.error.message}</p>;
  return (
    <SetupScreen
      steps={setup.data ?? []}
      busy={change.isPending}
      error={change.error?.message}
      onChange={(step, c) => change.mutateAsync({ step, change: c })}
      onFinishLater={() => navigate({ to: "/home" })}
      workStyle={style.data ?? null}
      styleBusy={setStyle.isPending}
      styleError={setStyle.error?.message}
      onWorkStyle={(s) => setStyle.mutateAsync(s)}
    />
  );
}

export function SetupScreen({
  steps,
  busy = false,
  error,
  onChange,
  onFinishLater,
  workStyle,
  styleBusy = false,
  styleError,
  onWorkStyle,
}: {
  steps: readonly SetupStepView[];
  busy?: boolean;
  error?: string;
  onChange: (step: SetupStepKey, change: SetupChange) => Promise<unknown>;
  onFinishLater: () => void;
  /** How the business works (0056): null until picked; leave out to hide the step. */
  workStyle?: WorkStyleKey | null;
  styleBusy?: boolean;
  styleError?: string;
  onWorkStyle?: (s: WorkStyleKey) => Promise<unknown>;
}) {
  const { t } = useT();
  // "How your team works" sits after the first step; it is done once picked.
  const showStyle = workStyle !== undefined && !!onWorkStyle;
  const STYLE = "work_style";
  const ids: string[] = steps.map((x) => x.step as string);
  if (showStyle) ids.splice(Math.min(1, ids.length), 0, STYLE);
  const styleDone = showStyle && workStyle !== null;
  const s0 = summarize(steps);
  const s = showStyle ? { ...s0, done: s0.done + (styleDone ? 1 : 0), total: s0.total + 1 } : s0;
  const first = showStyle && !styleDone && steps[0]?.status === SetupStatus.Done ? STYLE : (s.next ?? ids[0]);
  const [cur, setCur] = useState<string | undefined>(first);
  // Start at the first open step once the list loads.
  useEffect(() => {
    if (cur === undefined && ids.length) setCur(first);
  }, [cur, ids.length, first]);
  const i = Math.max(0, ids.indexOf(cur ?? ""));
  const go = (d: number) => setCur(ids[Math.min(ids.length - 1, Math.max(0, i + d))]);
  const remote = workStyle === WorkStyleKey.Remote;
  const infoOf = (k: SetupStepKey) =>
    remote && k === SetupStepKey.Locations
      ? {
          ...STEP_INFO[k],
          title: "Business address",
          desc: "Add your business address to the head office. A registered agent, virtual office or mailbox address is fine: it goes on invoices and checks, and never on the map.",
          cta: "Add the address",
        }
      : STEP_INFO[k];
  if (ids[i] === STYLE) {
    return (
      <SetupFrame ids={ids} steps={steps} cur={STYLE} setCur={setCur} s={s} styleDone={styleDone} infoOf={infoOf} onFinishLater={onFinishLater} minutes={minutesLeft(steps) + (styleDone ? 0 : 1)}>
        <p className="text-xs uppercase tracking-wide text-slate-500">Step {i + 1}</p>
        <h2 className="mt-1 text-xl font-semibold">{t("workStyle.title")}</h2>
        <p className="mt-2 mb-4 text-slate-700 dark:text-slate-300">{t("workStyle.intro")}</p>
        <WorkStylePicker
          current={workStyle ?? null}
          busy={styleBusy}
          error={styleError}
          onSave={async (k) => {
            await onWorkStyle!(k);
            go(1);
          }}
        />
        <div className="mt-6 flex justify-between border-t border-slate-200 pt-4 dark:border-slate-800">
          <button type="button" className={secondary} disabled={i === 0} onClick={() => go(-1)}>
            Back
          </button>
          <button type="button" className={secondary} disabled={i === ids.length - 1} onClick={() => go(1)}>
            Next
          </button>
        </div>
      </SetupFrame>
    );
  }
  const step = steps.find((x) => x.step === ids[i]);
  if (!step) return null;
  const info = infoOf(step.step);
  const act = async (c: SetupChange) => {
    try {
      await onChange(step.step, c);
      if (c !== SetupChange.Reopen) go(1);
    } catch {
      // Shown from `error`.
    }
  };

  return (
    <SetupFrame
      ids={ids}
      steps={steps}
      cur={step.step}
      setCur={setCur}
      s={s}
      styleDone={styleDone}
      infoOf={infoOf}
      onFinishLater={onFinishLater}
      minutes={minutesLeft(steps) + (showStyle && !styleDone ? 1 : 0)}
    >
      <p className="text-xs uppercase tracking-wide text-slate-500">Step {i + 1}</p>
      <h2 className="mt-1 text-xl font-semibold">{info.title}</h2>
      <p className="mt-2 text-slate-700 dark:text-slate-300">{info.desc}</p>
      <p className="mt-3 text-sm" data-testid="step-status">
        {step.status === SetupStatus.Done ? "Done." : step.status === SetupStatus.Skipped ? "Skipped. You can come back to it any time." : step.available ? "Not started yet." : info.later}
      </p>
      {error && (
        <p role="alert" className="mt-3 text-sm text-red-700 dark:text-red-400">
          {error}
        </p>
      )}
      <div className="mt-5 flex flex-wrap gap-2">
        {step.available && info.path && (
          <AppLink path={info.path} className={primary}>
            {info.cta}
          </AppLink>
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
        <button type="button" className={secondary} disabled={i === ids.length - 1} onClick={() => go(1)}>
          Next
        </button>
      </div>
    </SetupFrame>
  );
}

/** The header, the list of steps and the box the current step shows in. */
function SetupFrame({
  ids,
  steps,
  cur,
  setCur,
  s,
  styleDone,
  infoOf,
  onFinishLater,
  minutes,
  children,
}: {
  ids: readonly string[];
  steps: readonly SetupStepView[];
  cur: string;
  setCur: (id: string) => void;
  s: { done: number; total: number };
  styleDone: boolean;
  infoOf: (k: SetupStepKey) => { title: string; minutes: number };
  onFinishLater: () => void;
  minutes: number;
  children: ReactNode;
}) {
  const { t } = useT();
  return (
    <section className="max-w-5xl">
      <div className="flex flex-wrap items-baseline justify-between gap-2">
        <div>
          <h1 className="text-2xl font-semibold">Business OS setup</h1>
          <p className="text-sm text-slate-500">
            Your progress saves as you go · {s.done} of {s.total} done · about {minutes} minutes left
          </p>
        </div>
        <button type="button" className={secondary} onClick={onFinishLater}>
          Finish later
        </button>
      </div>
      <div className="mt-6 grid gap-6 md:grid-cols-[16rem_1fr]">
        <ol className="space-y-1">
          {ids.map((id, n) => {
            const st = steps.find((x) => x.step === id);
            const status = st ? st.status : styleDone ? SetupStatus.Done : SetupStatus.NotStarted;
            const title = st ? infoOf(st.step).title : t("workStyle.step");
            const mins = st ? infoOf(st.step).minutes : 1;
            return (
              <li key={id}>
                <button
                  type="button"
                  onClick={() => setCur(id)}
                  aria-current={id === cur ? "step" : undefined}
                  className={`flex w-full items-center gap-3 rounded-md border px-3 py-2 text-left text-sm ${
                    id === cur ? "border-teal-600 bg-white dark:bg-slate-900" : "border-transparent hover:bg-slate-100 dark:hover:bg-slate-800"
                  }`}
                >
                  <span
                    className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs ${
                      status === SetupStatus.Done ? "bg-teal-600 text-white" : "bg-slate-200 dark:bg-slate-800"
                    }`}
                  >
                    {status === SetupStatus.Done ? "✓" : status === SetupStatus.Skipped ? "–" : n + 1}
                  </span>
                  <span className="flex-1">
                    {title}
                    <span className="block text-xs text-slate-500">{status === SetupStatus.Skipped ? "Skipped" : `${mins} min`}</span>
                  </span>
                </button>
              </li>
            );
          })}
        </ol>
        <div className="rounded-lg border border-slate-200 p-5 dark:border-slate-800">{children}</div>
      </div>
    </section>
  );
}
