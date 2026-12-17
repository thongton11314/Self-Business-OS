// Promote from the Team list (decision 0094 point 10, board 136): on a
// person's page, Make Global Admin is the same direct grant as Settings ›
// Access (starts at once, owners emailed) and shows for Global Admins, or an
// owner while there is none. Make owner opens Add owner with the person picked
// and shows for owners and Global Admins. The canister checks both again.
import { Principal } from "@icp-sdk/core/principal";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useState } from "react";
import { ok } from "../api/organization";
import { useAuth } from "../auth/auth";
import { AccessMode, NodeKindKey, RoleKey, type OwnersView, type PersonView } from "../bindings/organization/organization";
import { useT } from "../i18n";
import { useMe, useNodes, useOwners } from "../shell/data";
import { SECONDARY } from "../ui/controls";

/** Which promotions `me` may offer for `person`. */
export function promotions(me: string, myRoles: readonly RoleKey[], person: Pick<PersonView, "principal">, overview: OwnersView | undefined): { admin: boolean; owner: boolean } {
  const who = person.principal;
  if (!who || who === me || !overview) return { admin: false, owner: false };
  const owners = overview.owners.map((o) => o.principal.toText());
  const admins = overview.admins.map((a) => a.principal.toText());
  const iOwn = myRoles.includes(RoleKey.Owner);
  const iAdmin = myRoles.includes(RoleKey.Admin);
  const actsAsAdmin = iAdmin || (iOwn && admins.length === 0);
  return {
    admin: actsAsAdmin && !admins.includes(who),
    owner: (iOwn || iAdmin) && !owners.includes(who),
  };
}

export function PersonPromote({ person }: { person: PersonView }) {
  const { api, principal } = useAuth();
  const me = useMe();
  const myRoles = (me.data?.grants ?? []).map((g) => g.role);
  const allowed = myRoles.includes(RoleKey.Owner) || myRoles.includes(RoleKey.Admin);
  const overview = useOwners(allowed);
  const nodes = useNodes(allowed);
  const root = nodes.data?.find((n) => n.kind === NodeKindKey.Organization)?.id;
  const qc = useQueryClient();
  const { t } = useT();
  const [done, setDone] = useState(false);
  const can = promotions(principal ?? "", myRoles, person, overview.data);
  const makeAdmin = useMutation({
    mutationFn: async () =>
      ok(
        await api!.grant_access({
          principal: Principal.fromText(person.principal!),
          role: RoleKey.Admin,
          node_id: root!,
          mode: AccessMode.Operate,
          valid_to_ns: undefined,
          valid_from_ns: undefined,
          custom_role_id: undefined,
        }),
      ),
    onSuccess: async () => {
      setDone(true);
      await qc.invalidateQueries({ queryKey: ["owners"] });
    },
  });
  if (!can.admin && !can.owner && !done) return null;
  return (
    <section aria-labelledby="promote" className="rounded-lg border border-slate-200 p-4 dark:border-slate-800">
      <h2 id="promote" className="font-semibold">
        {t("promote.title")}
      </h2>
      <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">{t("promote.help")}</p>
      <div className="mt-3 flex flex-wrap gap-2">
        {can.admin && root !== undefined && (
          <button type="button" className={SECONDARY} disabled={makeAdmin.isPending} onClick={() => makeAdmin.mutate()}>
            {t("promote.admin")}
          </button>
        )}
        {can.owner && (
          <Link to="/admin/owner" search={{ to: person.principal }} className={SECONDARY}>
            {t("promote.owner")}
          </Link>
        )}
      </div>
      {done && (
        <p role="status" className="mt-2 text-sm text-teal-700 dark:text-teal-300">
          {t("promote.adminDone", { name: person.display_name })}
        </p>
      )}
      {makeAdmin.error && (
        <p role="alert" className="mt-2 text-sm text-red-700 dark:text-red-400">
          {makeAdmin.error.message.replace(/^code-(setup-)?required:\s*/, "")}
        </p>
      )}
    </section>
  );
}
