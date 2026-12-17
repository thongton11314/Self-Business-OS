// Insights › Directives and reviews (#315, decision 0035; #703, decision 0097).
// Directives go out to locations and come back answered; periodic reviews are
// signed off each month. Compare locations was taken out at the owner's request
// (0097): Insights › Overview already sets locations side by side. The tab bar
// sits under the title, from the left, as on every other screen (#371).
import { Crumbs } from "../nav/Crumbs";
import { Tabs } from "../nav/Tabs";
import { useTabParam } from "../nav/tabs";
import { useT } from "../i18n";
import { Directives } from "./Directives";
import { Reviews } from "./Reviews";
import { useRoles } from "../shell/Shell";
import { hasOwnerPowers } from "../nav/roles";

type Tab = "directives" | "reviews";

export function OversightPage() {
  const { t } = useT();
  const roles = useRoles();
  // An old `?tab=compare` link opens Directives.
  const [tab, setTab] = useTabParam<Tab>(["directives", "reviews"], "directives");
  return (
    <div className="space-y-4">
      <div>
        <Crumbs parent="insights" />
        <h1 className="text-2xl font-semibold">{t("menu.sub.oversight")}</h1>
      </div>
      <Tabs
        tabs={(
          [
            ["directives", "ov.tabDirectives"],
            ["reviews", "ov.tabReviews"],
          ] as const
        ).map(([k, label]) => [k, t(label)] as const)}
        value={tab}
        onChange={setTab}
        label={t("menu.sub.oversight")}
      />
      {tab === "directives" ? <Directives /> : <Reviews isOwner={hasOwnerPowers(roles)} onCorrection={() => setTab("directives")} />}
    </div>
  );
}
