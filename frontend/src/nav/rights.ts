import { RoleKey } from "../bindings/organization/enums";
import { hasOwnerPowers } from "./roles";

/**
 * What a person's roles let them do on the money and people screens, in one
 * place so every screen gives a Global Admin what it gives the owner (decision
 * 0088, #739). The canister decides; these only choose what to show.
 */
export function pageRights(roles: readonly RoleKey[]) {
  const has = (...r: RoleKey[]) => r.some((x) => roles.includes(x));
  const top = hasOwnerPowers(roles);
  return {
    bills: {
      enter: top || has(RoleKey.Accountant, RoleKey.FinanceController),
      approve: top || has(RoleKey.Accountant, RoleKey.FinanceController, RoleKey.LocationManager),
      pay: top || has(RoleKey.Accountant, RoleKey.FinanceController),
    },
    invoices: { work: top || has(RoleKey.Accountant), approveCredits: top },
    books: {
      draft: has(RoleKey.Accountant),
      share: top || has(RoleKey.Accountant, RoleKey.Cpa),
      approve: top || has(RoleKey.Accountant, RoleKey.FinanceController),
      close: has(RoleKey.Accountant),
      signOff: top || has(RoleKey.FinanceController),
      reopen: top,
      setBank: top,
    },
    reports: { share: top || has(RoleKey.Accountant, RoleKey.Cpa), audit: top || has(RoleKey.FinanceController, RoleKey.Cpa) },
    payroll: { approve: top, timeOff: top || has(RoleKey.HrManager) },
    payStubs: top || has(RoleKey.HrManager),
    time: {
      sees: top || has(RoleKey.LocationManager, RoleKey.HrManager),
      manages: top,
      approves: top || has(RoleKey.LocationManager),
      leads: top,
      readsBooks: top || has(RoleKey.FinanceController, RoleKey.Accountant, RoleKey.Cpa),
    },
  };
}

export type PageRights = ReturnType<typeof pageRights>;
