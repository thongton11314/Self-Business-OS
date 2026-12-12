// Guided setup checklist (#74; design doc "Guided setup", mockup board 4). The
// canister decides each step's status; this file holds the words and links.
import {
  AccessMode,
  NodeKindKey,
  RoleKey,
  SetupStatus,
  SetupStepKey,
  type GrantView,
  type NodeView,
  type SetupStepView,
} from "../bindings/organization/organization";

export interface StepInfo {
  title: string;
  minutes: number;
  desc: string;
  /** Where the step's work happens, when its screen exists. */
  path?: string;
  cta?: string;
  /** Shown instead of the link while the feature hasn't shipped. */
  later?: string;
}

export const STEP_INFO: Record<SetupStepKey, StepInfo> = {
  [SetupStepKey.Entities]: {
    title: "Business and entities",
    minutes: 3,
    desc: "Add each company, its fiscal year and time zone.",
    path: "/admin/business",
    cta: "Add a company",
  },
  [SetupStepKey.Locations]: {
    title: "Locations",
    minutes: 4,
    desc: "Add each office and location with its street address.",
    path: "/admin/business",
    cta: "Add a location",
  },
  [SetupStepKey.Banks]: {
    title: "Bank accounts",
    minutes: 5,
    desc: "Connect your business bank accounts so cash and transactions update every morning. Business OS can only read transactions; it never moves money.",
    later: "Bank connections arrive with the Bank screens. Skip this for now and come back later.",
  },
  [SetupStepKey.OpeningBalances]: {
    title: "Opening balances",
    minutes: 5,
    desc: "Enter what each bank account and location holds on your start date, or upload a trial balance from your CPA.",
    later: "Opening balances arrive with the Books screens. Skip this for now and come back later.",
  },
  [SetupStepKey.Team]: {
    title: "Invite your team",
    minutes: 5,
    desc: "Invite people one at a time by email or QR code. Each invite carries its role and place, and codes expire after 7 days.",
    path: "/admin/invitations",
    cta: "Invite people",
  },
  [SetupStepKey.Limits]: {
    title: "Roles and approval limits",
    minutes: 3,
    desc: "Suggested: managers approve expenses and bills up to $500, accountants up to $2,500, the controller up to $10,000. Anything larger comes to you.",
    path: "/admin",
    cta: "Review limits",
  },
  [SetupStepKey.PointOfSale]: {
    title: "Point of sale and customers",
    minutes: 3,
    desc: "Connect Square for each location, or upload sales files from any point of sale.",
    later: "Point-of-sale connections arrive with the Sales screens. Skip this for now and come back later.",
  },
  [SetupStepKey.Dashboard]: {
    title: "Your dashboard",
    minutes: 2,
    desc: "Pick a starting dashboard. You can add or remove charts any time.",
    later: "Dashboards arrive with the dashboard builder. Skip this for now and come back later.",
  },
};

export interface Summary {
  done: number;
  skipped: number;
  total: number;
  /** Every step is done or skipped: the checklist leaves Home. */
  finished: boolean;
  /** The first step still to do, if any. */
  next?: SetupStepKey;
}

export function summarize(steps: readonly SetupStepView[]): Summary {
  const done = steps.filter((s) => s.status === SetupStatus.Done).length;
  const skipped = steps.filter((s) => s.status === SetupStatus.Skipped).length;
  return {
    done,
    skipped,
    total: steps.length,
    finished: steps.length > 0 && done + skipped === steps.length,
    next: steps.find((s) => s.status === SetupStatus.NotStarted)?.step,
  };
}

export function minutesLeft(steps: readonly SetupStepView[]): number {
  return steps.filter((s) => s.status === SetupStatus.NotStarted).reduce((m, s) => m + STEP_INFO[s.step].minutes, 0);
}

/** Owner or Admin in operate mode at the organization: the people setup is for. */
export function managesOrganization(grants: readonly GrantView[], nodes: readonly NodeView[]): boolean {
  const root = nodes.find((n) => n.kind === NodeKindKey.Organization)?.id;
  return (
    root !== undefined &&
    grants.some((g) => g.node_id === root && g.mode === AccessMode.Operate && (g.role === RoleKey.Owner || g.role === RoleKey.Admin))
  );
}
